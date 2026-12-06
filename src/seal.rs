//! The app-wide password envelope.
//!
//! One password protects every wallet. Rather than deriving a key from the password for every
//! wallet record, the app keeps one random 32-byte master key:
//!
//! * `seal_master` derives a key encryption key from the password with Argon2id (19 MiB, two
//!   passes), then seals the master with XChaCha20-Poly1305;
//! * `seal_wallet` seals each wallet's secp256k1 secret under that master, binding the record to
//!   the account address as associated data so records cannot be swapped.
//!
//! Changing the password only re-seals the one master record; existing wallet records stay valid.
//! Backups made before the change still need the old password, because a backup has to be
//! self-contained on another device.
//!
//! Nothing here touches Rune or the disk: these are bytes in, bytes out, so the envelope is
//! unit-testable without a keyring. Every buffer that holds a password-derived key, the master or
//! a private key is a `Zeroizing` value.

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, Payload as AeadPayload};
use chacha20poly1305::{Key, KeyInit, XChaCha20Poly1305, XNonce};
use zeroize::{Zeroize, Zeroizing};

/// Identifies the sealed master-key record in the system vault.
pub const MASTER_MAGIC: &[u8; 8] = b"PWMKEY01";
/// Identifies a sealed wallet-key record in the system vault.
pub const WALLET_MAGIC: &[u8; 8] = b"PWWKEY01";
/// Bumped only when the envelope layout or KDF parameters change.
pub const VERSION: u8 = 1;

const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 24;
const KEY_LEN: usize = 32;
const TAG_LEN: usize = 16;
const MASTER_HEADER: usize = MASTER_MAGIC.len() + 1 + SALT_LEN + NONCE_LEN;
const WALLET_HEADER: usize = WALLET_MAGIC.len() + 1 + NONCE_LEN;
/// OWASP's Argon2id minimum: 19 MiB, two passes, one lane.
const KDF_MEMORY_KIB: u32 = 19 * 1024;
const KDF_PASSES: u32 = 2;
const KDF_LANES: u32 = 1;

#[derive(Debug, PartialEq, Eq)]
pub enum SealError {
    /// Wrong magic, version or length.
    Format,
    /// The password did not open the record, or the record was altered. XChaCha20-Poly1305
    /// cannot tell the two apart, and neither should the screen.
    WrongPassword,
    /// The KDF or the RNG failed.
    Key,
}

/// Seals `master` under `password`. The record is safe to store in the key vault as opaque bytes.
pub fn seal_master(master: &[u8; KEY_LEN], password: &str) -> Result<Vec<u8>, SealError> {
    if password.is_empty() {
        return Err(SealError::Key);
    }
    let mut salt = [0u8; SALT_LEN];
    let mut nonce = [0u8; NONCE_LEN];
    random_bytes(&mut salt)?;
    random_bytes(&mut nonce)?;

    let key = derive_key(password, &salt)?;
    let mut header = Vec::with_capacity(MASTER_HEADER);
    header.extend_from_slice(MASTER_MAGIC);
    header.push(VERSION);
    header.extend_from_slice(&salt);
    header.extend_from_slice(&nonce);

    let aad = header.clone();
    seal(&key, &nonce, &aad, master, header)
}

/// Opens a master record made by [`seal_master`].
pub fn open_master(record: &[u8], password: &str) -> Result<Zeroizing<[u8; KEY_LEN]>, SealError> {
    if record.len() < MASTER_HEADER + TAG_LEN || &record[..MASTER_MAGIC.len()] != MASTER_MAGIC {
        return Err(SealError::Format);
    }
    if record[MASTER_MAGIC.len()] != VERSION {
        return Err(SealError::Format);
    }
    let salt_at = MASTER_MAGIC.len() + 1;
    let nonce_at = salt_at + SALT_LEN;
    let salt = &record[salt_at..nonce_at];
    let header = &record[..MASTER_HEADER];
    let key = derive_key(password, salt)?;
    let plain = open(&key, &record[nonce_at..MASTER_HEADER], header, &record[MASTER_HEADER..])?;
    into_key(plain)
}

/// The two sealed records a wallet row holds. A record sealed for one slot cannot open as
/// the other, even though both are bound to the same address.
pub const SLOT_KEY: &str = "key";
/// The wallet's cached profile (name, balances, last transfers).
pub const SLOT_PROFILE: &str = "profile";

/// Seals one wallet secret under `master`. The address and the slot are authenticated but not
/// encrypted, so a record copied to another address or another slot fails to open instead of
/// exporting the wrong key.
pub fn seal_wallet(
    master: &[u8; KEY_LEN],
    address: &str,
    slot: &str,
    plain: &[u8],
) -> Result<Vec<u8>, SealError> {
    let mut nonce = [0u8; NONCE_LEN];
    random_bytes(&mut nonce)?;
    let mut header = Vec::with_capacity(WALLET_HEADER);
    header.extend_from_slice(WALLET_MAGIC);
    header.push(VERSION);
    header.extend_from_slice(&nonce);

    let mut aad = header.clone();
    aad.extend_from_slice(address.as_bytes());
    aad.push(0);
    aad.extend_from_slice(slot.as_bytes());
    seal(master, &nonce, &aad, plain, header)
}

/// Opens a wallet record made by [`seal_wallet`]. The caller decides how to read the plaintext:
/// a key is exactly 32 bytes, a profile is the JSON in [`crate::store`].
pub fn open_wallet(
    master: &[u8; KEY_LEN],
    address: &str,
    slot: &str,
    record: &[u8],
) -> Result<Zeroizing<Vec<u8>>, SealError> {
    if record.len() < WALLET_HEADER + TAG_LEN || &record[..WALLET_MAGIC.len()] != WALLET_MAGIC {
        return Err(SealError::Format);
    }
    if record[WALLET_MAGIC.len()] != VERSION {
        return Err(SealError::Format);
    }
    let nonce_at = WALLET_MAGIC.len() + 1;
    let header = &record[..WALLET_HEADER];
    let mut aad = header.to_vec();
    aad.extend_from_slice(address.as_bytes());
    aad.push(0);
    aad.extend_from_slice(slot.as_bytes());
    open(
        master,
        &record[nonce_at..WALLET_HEADER],
        &aad,
        &record[WALLET_HEADER..],
    )
}

/// Whether `record` starts like a sealed master key.
pub fn is_master_record(record: &[u8]) -> bool {
    record.len() >= MASTER_HEADER + TAG_LEN
        && &record[..MASTER_MAGIC.len()] == MASTER_MAGIC
        && record[MASTER_MAGIC.len()] == VERSION
}

/// Whether `record` starts like a sealed wallet key. Records are opened by
/// [`open_wallet`], which checks the same magic; this predicate is for callers that only need
/// to classify a row (and for the tests below).
#[allow(dead_code)]
pub fn is_wallet_record(record: &[u8]) -> bool {
    record.len() >= WALLET_HEADER + TAG_LEN
        && &record[..WALLET_MAGIC.len()] == WALLET_MAGIC
        && record[WALLET_MAGIC.len()] == VERSION
}

fn seal(
    key: &[u8; KEY_LEN],
    nonce: &[u8; NONCE_LEN],
    aad: &[u8],
    plain: &[u8],
    mut out: Vec<u8>,
) -> Result<Vec<u8>, SealError> {
    let cipher = XChaCha20Poly1305::new(Key::from_slice(key));
    let ciphertext = cipher
        .encrypt(
            XNonce::from_slice(nonce),
            AeadPayload { msg: plain, aad },
        )
        .map_err(|_| SealError::Key)?;
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

fn open(
    key: &[u8; KEY_LEN],
    nonce: &[u8],
    aad: &[u8],
    ciphertext: &[u8],
) -> Result<Zeroizing<Vec<u8>>, SealError> {
    let cipher = XChaCha20Poly1305::new(Key::from_slice(key));
    cipher
        .decrypt(
            XNonce::from_slice(nonce),
            AeadPayload {
                msg: ciphertext,
                aad,
            },
        )
        .map(Zeroizing::new)
        .map_err(|_| SealError::WrongPassword)
}

fn into_key(mut plain: Zeroizing<Vec<u8>>) -> Result<Zeroizing<[u8; KEY_LEN]>, SealError> {
    if plain.len() != KEY_LEN {
        plain.zeroize();
        return Err(SealError::Format);
    }
    let mut key = Zeroizing::new([0u8; KEY_LEN]);
    key.copy_from_slice(&plain);
    plain.zeroize();
    Ok(key)
}

fn derive_key(password: &str, salt: &[u8]) -> Result<Zeroizing<[u8; KEY_LEN]>, SealError> {
    let mut key = Zeroizing::new([0u8; KEY_LEN]);
    Argon2::new(
        Algorithm::Argon2id,
        Version::V0x13,
        Params::new(KDF_MEMORY_KIB, KDF_PASSES, KDF_LANES, Some(KEY_LEN))
            .map_err(|_| SealError::Key)?,
    )
    .hash_password_into(password.as_bytes(), salt, &mut key[..])
    .map_err(|_| SealError::Key)?;
    Ok(key)
}

fn random_bytes(out: &mut [u8]) -> Result<(), SealError> {
    getrandom::getrandom(out).map_err(|_| SealError::Key)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MASTER: [u8; 32] = [0x11; 32];
    const KEY: [u8; 32] = [0x22; 32];
    const ADDRESS: &str = "0x0000000000000000000000000000000000000001";
    const PASSWORD: &str = "correct horse battery";

    #[test]
    fn the_master_round_trips_through_the_password() {
        let record = seal_master(&MASTER, PASSWORD).unwrap();
        assert!(is_master_record(&record));
        assert!(!is_wallet_record(&record));
        assert_eq!(*open_master(&record, PASSWORD).unwrap(), MASTER);
        assert_eq!(
            open_master(&record, "wrong password").map(|_| ()),
            Err(SealError::WrongPassword)
        );
    }

    #[test]
    fn a_wallet_record_is_bound_to_its_address_and_slot() {
        let record = seal_wallet(&MASTER, ADDRESS, SLOT_KEY, &KEY).unwrap();
        assert!(is_wallet_record(&record));
        assert_eq!(
            &*open_wallet(&MASTER, ADDRESS, SLOT_KEY, &record).unwrap(),
            &KEY
        );
        assert_eq!(
            open_wallet(
                &MASTER,
                "0x0000000000000000000000000000000000000002",
                SLOT_KEY,
                &record
            )
            .map(|_| ()),
            Err(SealError::WrongPassword)
        );
        // The same ciphertext cannot pass as the money-free profile slot.
        assert_eq!(
            open_wallet(&MASTER, ADDRESS, SLOT_PROFILE, &record).map(|_| ()),
            Err(SealError::WrongPassword)
        );
    }

    #[test]
    fn a_profile_payload_round_trips() {
        let profile = br#"{"name":"Daily"}"#;
        let record = seal_wallet(&MASTER, ADDRESS, SLOT_PROFILE, profile).unwrap();
        assert_eq!(
            &*open_wallet(&MASTER, ADDRESS, SLOT_PROFILE, &record).unwrap(),
            profile
        );
    }

    #[test]
    fn a_changed_byte_fails_authentication() {
        let mut record = seal_master(&MASTER, PASSWORD).unwrap();
        let last = record.len() - 1;
        record[last] ^= 0x01;
        assert_eq!(
            open_master(&record, PASSWORD).map(|_| ()),
            Err(SealError::WrongPassword)
        );
    }

    #[test]
    fn an_unrelated_record_is_rejected_before_the_kdf() {
        assert_eq!(
            open_master(b"not a sealed record", PASSWORD).map(|_| ()),
            Err(SealError::Format)
        );
        assert!(!is_master_record(&[0u8; 32]));
    }

    #[test]
    fn a_record_from_another_master_does_not_open() {
        let record = seal_wallet(&MASTER, ADDRESS, SLOT_KEY, &KEY).unwrap();
        assert_eq!(
            open_wallet(&[0x33; 32], ADDRESS, SLOT_KEY, &record).map(|_| ()),
            Err(SealError::WrongPassword)
        );
    }

    #[test]
    fn an_empty_password_never_seals() {
        assert_eq!(seal_master(&MASTER, "").map(|_| ()), Err(SealError::Key));
    }
}
