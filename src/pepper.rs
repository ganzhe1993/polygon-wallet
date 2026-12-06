//! A fixed pepper between the system vault and the two secrets stored in it.
//!
//! The app-wide password and the Cloudflare API token are the only secrets in
//! [`crate::keystore::Vault`]. Before either reaches the vault, [`seal`] wraps it with
//! XChaCha20-Poly1305 under a key assembled from [`SEG0`], [`SEG1`] and [`SEG2`];
//! [`open`] is the only way back. A record is bound to its vault account, so the password's
//! record cannot be replayed as the token's.
//!
//! This is **obfuscation, not a second factor**. The key ships in every build, and a process
//! running as the user can call this module or copy its assembly. What it does change is the
//! value of a vault record that leaks on its own: a keyring file copied off disk, a credential
//! backup, or a commodity dumper that reads generic credentials gets ciphertext instead of a
//! working password and token, and has to reverse this app to use it. It stops no targeted
//! attacker, no root, and no one who can read the binary together with the record.
//!
//! Never change the segments or their order: every sealed record in every install is bound to
//! the assembled key. [`tests::the_assembled_key_never_changes`] pins it so a refactor cannot
//! rotate it by accident. The segments are combined at run time on purpose: `concat!` would put
//! one complete key in `.rodata` and make the split pointless.

use chacha20poly1305::aead::{Aead, Payload};
use chacha20poly1305::{Key, KeyInit, XChaCha20Poly1305, XNonce};
use zeroize::Zeroizing;

use crate::seal::SealError;

/// Identifies a pepper-wrapped secret record in the system vault.
const MAGIC: &[u8; 8] = b"PWMSEC01";
/// Bumped only if the record layout changes. A new version leaves old records unreadable.
const VERSION: u8 = 1;
const NONCE_LEN: usize = 24;
const TAG_LEN: usize = 16;
const HEADER: usize = MAGIC.len() + 1 + NONCE_LEN;

// Three thirds of the pepper. Every byte of the key mixes all three; no segment is a key on its
// own, and the order below is part of the record format.
const SEG0: [u8; 32] = [
    0xc1, 0x91, 0xec, 0xa1, 0x9e, 0xca, 0xb8, 0x09, 0xc3, 0xc6, 0x08, 0x46, 0x54, 0x16, 0xa1, 0xac,
    0x73, 0x93, 0x75, 0x27, 0x3a, 0xe6, 0x65, 0xdf, 0x12, 0xf0, 0x51, 0x3b, 0xcb, 0x0c, 0x48, 0xec,
];
const SEG1: [u8; 32] = [
    0x78, 0x44, 0x62, 0x0f, 0xcf, 0x10, 0x94, 0x5d, 0x2e, 0xc9, 0x98, 0x2d, 0x64, 0xf2, 0xf5, 0xcc,
    0xf2, 0x23, 0xe9, 0x34, 0xd2, 0xbd, 0x16, 0x04, 0xa4, 0x93, 0x26, 0x7d, 0x14, 0x72, 0xb8, 0x92,
];
const SEG2: [u8; 32] = [
    0xe4, 0x66, 0x73, 0x9e, 0x34, 0x7b, 0x02, 0x0a, 0x5f, 0xce, 0xc2, 0x60, 0x7e, 0x12, 0xc9, 0x06,
    0x2c, 0x1e, 0x67, 0xd3, 0xc7, 0x34, 0xe9, 0x3b, 0x6c, 0xfb, 0xbf, 0xb1, 0xdd, 0xee, 0xb9, 0x26,
];

/// Assembles the pepper into a zeroizing buffer. Called per operation; nothing keeps it alive.
fn key() -> Zeroizing<[u8; 32]> {
    let mut key = Zeroizing::new([0u8; 32]);
    for (i, byte) in key.iter_mut().enumerate() {
        *byte = SEG0[i] ^ SEG1[(i + 7) % 32] ^ SEG2[(i + 19) % 32];
    }
    key
}

/// Wraps `plain` for `account`. The record is safe to hand to the vault.
pub fn seal(account: &str, plain: &[u8]) -> Result<Vec<u8>, SealError> {
    let mut nonce = [0u8; NONCE_LEN];
    getrandom::getrandom(&mut nonce).map_err(|_| SealError::Key)?;

    let mut header = Vec::with_capacity(HEADER);
    header.extend_from_slice(MAGIC);
    header.push(VERSION);
    header.extend_from_slice(&nonce);

    let mut aad = header.clone();
    aad.extend_from_slice(account.as_bytes());
    let key = key();
    let cipher = XChaCha20Poly1305::new(Key::from_slice(&*key));
    let ciphertext = cipher
        .encrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: plain,
                aad: &aad,
            },
        )
        .map_err(|_| SealError::Key)?;
    header.extend_from_slice(&ciphertext);
    Ok(header)
}

/// Opens a record made by [`seal`] for the same `account`.
pub fn open(account: &str, record: &[u8]) -> Result<Zeroizing<Vec<u8>>, SealError> {
    if record.len() < HEADER + TAG_LEN || &record[..MAGIC.len()] != MAGIC {
        return Err(SealError::Format);
    }
    if record[MAGIC.len()] != VERSION {
        return Err(SealError::Format);
    }
    let nonce_at = MAGIC.len() + 1;
    let mut aad = record[..HEADER].to_vec();
    aad.extend_from_slice(account.as_bytes());
    let key = key();
    let cipher = XChaCha20Poly1305::new(Key::from_slice(&*key));
    cipher
        .decrypt(
            XNonce::from_slice(&record[nonce_at..HEADER]),
            Payload {
                msg: &record[HEADER..],
                aad: &aad,
            },
        )
        .map(Zeroizing::new)
        .map_err(|_| SealError::WrongPassword)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PASSWORD_ACCOUNT: &str = "@app-password";
    const TOKEN_ACCOUNT: &str = "@cf-token";
    const EXPECTED: [u8; 32] = [
        0x4f, 0x78, 0x11, 0xd0, 0x88, 0xc2, 0xb1, 0x43, 0xbe, 0xe9, 0xc5, 0x16, 0x46, 0x20, 0x7a,
        0xc9, 0xe9, 0x03, 0x9d, 0x03, 0x4d, 0xad, 0xd9, 0xa5, 0xe0, 0xf6, 0x07, 0x90, 0xc2, 0xef,
        0x46, 0x1f,
    ];

    /// The pepper is immutable for the life of the app: every sealed record depends on it.
    #[test]
    fn the_assembled_key_never_changes() {
        assert_eq!(&*key(), &EXPECTED);
    }

    #[test]
    fn a_secret_round_trips_and_hides_the_plaintext() {
        let record = seal(PASSWORD_ACCOUNT, b"correct horse battery").unwrap();
        assert!(
            !record
                .windows(21)
                .any(|window| window == b"correct horse battery"),
            "the vault record is not the plaintext"
        );
        assert_eq!(
            &*open(PASSWORD_ACCOUNT, &record).unwrap(),
            b"correct horse battery"
        );
        let again = seal(PASSWORD_ACCOUNT, b"correct horse battery").unwrap();
        assert_ne!(record, again, "a random nonce makes every record different");
    }

    #[test]
    fn a_record_is_bound_to_its_account() {
        let record = seal(PASSWORD_ACCOUNT, b"secret").unwrap();
        assert_eq!(
            open(TOKEN_ACCOUNT, &record).map(|_| ()),
            Err(SealError::WrongPassword)
        );
    }

    #[test]
    fn a_changed_byte_is_rejected() {
        let mut record = seal(TOKEN_ACCOUNT, b"secret").unwrap();
        let last = record.len() - 1;
        record[last] ^= 0x01;
        assert_eq!(
            open(TOKEN_ACCOUNT, &record).map(|_| ()),
            Err(SealError::WrongPassword)
        );
    }

    #[test]
    fn an_unrelated_record_is_rejected_before_the_cipher() {
        assert_eq!(
            open(PASSWORD_ACCOUNT, b"short").map(|_| ()),
            Err(SealError::Format)
        );
        assert_eq!(
            open(PASSWORD_ACCOUNT, b"NOTPEPPER").map(|_| ()),
            Err(SealError::Format)
        );
    }
}
