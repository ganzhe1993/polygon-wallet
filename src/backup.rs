//! The portable key backup: a standard Ethereum keystore v3 JSON file.
//!
//! The app password is the file password, so turning a key into a backup asks for exactly the
//! password the user already uses for sending and revealing the QR. The file is readable by
//! MetaMask, Geth, MyEtherWallet and any other wallet that imports Web3 Secret Storage v3.
//!
//! Layout (the standard, not an app-specific envelope):
//!
//! ```json
//! {
//!   "version": 3,
//!   "id": "<uuid-v4>",
//!   "address": "<40 hex, no 0x>",
//!   "crypto": {
//!     "cipher": "aes-128-ctr",
//!     "cipherparams": { "iv": "<16 bytes hex>" },
//!     "ciphertext": "<32 bytes hex>",
//!     "kdf": "pbkdf2",
//!     "kdfparams": { "c": 262144, "dklen": 32, "prf": "hmac-sha256", "salt": "<32 bytes hex>" },
//!     "mac": "<keccak256(dk[16..32] || ciphertext)>"
//!   }
//! }
//! ```
//!
//! PBKDF2-HMAC-SHA256 is the memory-light KDF in the standard, which matters on phones; the
//! reader also accepts scrypt files produced by other wallets. The key never appears in the file
//! in the clear, and every buffer that held the private key or the derived key is zeroized.
//!
//! The QR path does not use this file: it shows the raw key, because the other device scans it
//! directly. Both paths live behind the same app-password gate in `ui::backup`.

use std::path::{Path, PathBuf};

use aes::Aes128;
use ctr::Ctr128BE;
use ctr::cipher::{KeyIvInit, StreamCipher};
use pbkdf2::pbkdf2_hmac;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use sha3::{Digest, Keccak256};
use uuid::Uuid;
use zeroize::Zeroizing;
#[cfg(test)]
use zeroize::Zeroize;

use crate::evm;

/// The standard's KDF work factor. Geth and the v3 examples use 262144 PBKDF2 rounds.
const PBKDF2_ROUNDS: u32 = 262_144;
const SALT_LEN: usize = 32;
const IV_LEN: usize = 16;

#[derive(Debug, PartialEq, Eq)]
pub enum BackupError {
    /// Not a v3 keystore, an unsupported cipher/KDF, or a truncated field.
    Format,
    /// The password was wrong, or the ciphertext/MAC was altered. PBKDF2 + the MAC cannot tell
    /// the two apart, and neither should the screen. Only the test-only reader produces it.
    #[cfg(test)]
    PasswordOrCorrupt,
    /// The key inside the file does not control the address the file names.
    Mismatch,
    /// The key could not be generated or parsed.
    Key,
    /// The destination could not be found or written.
    Io,
}

#[derive(Serialize, Deserialize)]
struct KeystoreFile {
    version: u8,
    #[serde(default)]
    id: String,
    #[serde(default)]
    address: Option<String>,
    #[serde(alias = "Crypto")]
    crypto: CryptoFile,
}

#[derive(Serialize, Deserialize)]
struct CryptoFile {
    cipher: String,
    cipherparams: CipherParams,
    ciphertext: String,
    kdf: String,
    kdfparams: KdfParams,
    mac: String,
}

#[derive(Serialize, Deserialize)]
struct CipherParams {
    iv: String,
}

#[derive(Serialize, Deserialize)]
struct KdfParams {
    #[serde(default)]
    c: Option<u32>,
    #[serde(default)]
    dklen: Option<u32>,
    #[serde(default)]
    prf: Option<String>,
    #[serde(default)]
    n: Option<u32>,
    #[serde(default)]
    r: Option<u32>,
    #[serde(default)]
    p: Option<u32>,
    salt: String,
}

/// The plaintext a backup protects. Fields are zeroized when this is dropped.
///
/// A restore screen is not part of this build yet; [`decrypt`] and this type keep the export
/// honest and are covered by the tests here.
#[cfg(test)]
pub struct Secret {
    pub address: Zeroizing<String>,
    pub private_key: Zeroizing<String>,
}

#[cfg(test)]
impl Drop for Secret {
    fn drop(&mut self) {
        self.address.zeroize();
        self.private_key.zeroize();
    }
}

/// Seals `key` (the secp256k1 secret for `address`) under `password` and returns the standard
/// keystore JSON. The caller writes it with [`save`]; nothing here touches the disk.
pub fn encrypt(key: &[u8; 32], address: &str, password: &str) -> Result<Vec<u8>, BackupError> {
    check_key(key, address, password)?;

    let mut salt = [0u8; SALT_LEN];
    let mut iv = [0u8; IV_LEN];
    random_bytes(&mut salt)?;
    random_bytes(&mut iv)?;

    let mut derived = Zeroizing::new([0u8; 32]);
    pbkdf2_hmac::<Sha256>(
        password.as_bytes(),
        &salt,
        PBKDF2_ROUNDS,
        &mut derived[..],
    );

    let mut ciphertext = Zeroizing::new(*key);
    let mut cipher = Ctr128BE::<Aes128>::new_from_slices(&derived[..16], &iv)
        .map_err(|_| BackupError::Key)?;
    cipher.apply_keystream(&mut ciphertext[..]);

    let mut mac = Keccak256::new();
    mac.update(&derived[16..]);
    mac.update(&ciphertext[..]);
    let mac = mac.finalize();

    let file = KeystoreFile {
        version: 3,
        id: Uuid::new_v4().to_string(),
        address: Some(address_without_prefix(address)),
        crypto: CryptoFile {
            cipher: "aes-128-ctr".to_string(),
            cipherparams: CipherParams {
                iv: bare_hex(&iv),
            },
            ciphertext: bare_hex(&ciphertext[..]),
            kdf: "pbkdf2".to_string(),
            kdfparams: KdfParams {
                c: Some(PBKDF2_ROUNDS),
                dklen: Some(32),
                prf: Some("hmac-sha256".to_string()),
                n: None,
                r: None,
                p: None,
                salt: bare_hex(&salt),
            },
            mac: bare_hex(&mac[..]),
        },
    };
    serde_json::to_vec_pretty(&file).map_err(|_| BackupError::Format)
}

/// Opens a standard keystore file. Used by the tests today and by a future restore flow.
#[cfg(test)]
pub fn decrypt(blob: &[u8], password: &str) -> Result<Secret, BackupError> {
    let file: KeystoreFile = serde_json::from_slice(blob).map_err(|_| BackupError::Format)?;
    if file.version != 3
        || file.crypto.cipher != "aes-128-ctr"
        || file.crypto.kdfparams.dklen != Some(32)
    {
        return Err(BackupError::Format);
    }
    let salt = decode_bare(&file.crypto.kdfparams.salt)?;
    let iv = decode_bare(&file.crypto.cipherparams.iv)?;
    let ciphertext = decode_bare(&file.crypto.ciphertext)?;
    let mac = decode_bare(&file.crypto.mac)?;
    if iv.len() != IV_LEN || ciphertext.len() != 32 || mac.len() != 32 {
        return Err(BackupError::Format);
    }

    let derived = derive(&file.crypto.kdf, &file.crypto.kdfparams, &salt, password)?;

    let mut expected = Keccak256::new();
    expected.update(&derived[16..]);
    expected.update(&ciphertext);
    let expected = expected.finalize();
    if expected[..] != mac[..] {
        return Err(BackupError::PasswordOrCorrupt);
    }

    let mut plain = Zeroizing::new(ciphertext);
    let mut cipher = Ctr128BE::<Aes128>::new_from_slices(&derived[..16], &iv)
        .map_err(|_| BackupError::Format)?;
    cipher.apply_keystream(&mut plain);
    // Keep the opened key in a zeroizing buffer instead of a plain local, so restoring a
    // keystore does not leave a stack copy behind after the length check above.
    let mut key = Zeroizing::new([0u8; 32]);
    key.copy_from_slice(&plain);

    let derived_address = evm::address_from_key(&key).map_err(|_| BackupError::Key)?;
    if let Some(named) = &file.address
        && !named.eq_ignore_ascii_case(&address_without_prefix(&derived_address))
    {
        return Err(BackupError::Mismatch);
    }
    Ok(Secret {
        address: Zeroizing::new(derived_address),
        private_key: Zeroizing::new(evm::hex_encode(&key[..])),
    })
}

#[cfg(test)]
fn derive(
    kdf: &str,
    params: &KdfParams,
    salt: &[u8],
    password: &str,
) -> Result<Zeroizing<[u8; 32]>, BackupError> {
    let mut derived = Zeroizing::new([0u8; 32]);
    match kdf {
        "pbkdf2" => {
            if params.prf.as_deref() != Some("hmac-sha256") {
                return Err(BackupError::Format);
            }
            let rounds = params.c.ok_or(BackupError::Format)?;
            if rounds == 0 {
                return Err(BackupError::Format);
            }
            pbkdf2_hmac::<Sha256>(password.as_bytes(), salt, rounds, &mut derived[..]);
        }
        "scrypt" => {
            let n = params.n.ok_or(BackupError::Format)?;
            let log_n = u8::try_from(n.ilog2()).map_err(|_| BackupError::Format)?;
            if !n.is_power_of_two() || n < 2 {
                return Err(BackupError::Format);
            }
            let r = params.r.ok_or(BackupError::Format)?;
            let p = params.p.ok_or(BackupError::Format)?;
            let scrypt_params = scrypt::Params::new(log_n, r, p, 32)
                .map_err(|_| BackupError::Format)?;
            scrypt::scrypt(password.as_bytes(), salt, &scrypt_params, &mut derived[..])
                .map_err(|_| BackupError::Key)?;
        }
        _ => return Err(BackupError::Format),
    }
    Ok(derived)
}

/// Confirms that `key` really controls `address` before anything is written. A wrong record
/// must fail loudly instead of exporting the wrong key.
fn check_key(key: &[u8; 32], address: &str, password: &str) -> Result<(), BackupError> {
    let derived = evm::address_from_key(key).map_err(|_| BackupError::Key)?;
    if !derived.eq_ignore_ascii_case(address) {
        return Err(BackupError::Mismatch);
    }
    if password.is_empty() {
        return Err(BackupError::Key);
    }
    Ok(())
}

fn random_bytes(out: &mut [u8]) -> Result<(), BackupError> {
    getrandom::getrandom(out).map_err(|_| BackupError::Key)
}

fn bare_hex(bytes: &[u8]) -> String {
    evm::hex_encode(bytes)
        .strip_prefix("0x")
        .unwrap_or_default()
        .to_string()
}

#[cfg(test)]
fn decode_bare(text: &str) -> Result<Vec<u8>, BackupError> {
    evm::hex_decode(text).ok_or(BackupError::Format)
}

fn address_without_prefix(address: &str) -> String {
    address
        .trim_start_matches("0x")
        .trim_start_matches("0X")
        .to_ascii_lowercase()
}

/// Writes `bytes` beside `path` and renames it into place, owner-only where the OS supports it.
/// A crash can leave a temp file, never a half backup that looks complete.
pub fn save(path: &Path, bytes: &[u8]) -> Result<(), BackupError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|_| BackupError::Io)?;
    }
    let temp = path.with_extension("json.tmp");
    let result = (|| {
        #[cfg(unix)]
        {
            use std::io::Write;
            use std::os::unix::fs::OpenOptionsExt;
            let mut file = std::fs::OpenOptions::new()
                .create(true)
                .truncate(true)
                .write(true)
                .mode(0o600)
                .open(&temp)?;
            file.write_all(bytes)?;
            file.sync_all()?;
        }
        #[cfg(not(unix))]
        {
            std::fs::write(&temp, bytes)?;
        }
        // Unix replaces the target atomically; Windows refuses an existing target, so a
        // second save removes the old file first rather than failing.
        if std::fs::rename(&temp, path).is_err() {
            let _ = std::fs::remove_file(path);
            std::fs::rename(&temp, path)?;
        }
        Ok::<(), std::io::Error>(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result.map_err(|_| BackupError::Io)
}

/// The file name a save dialog offers, and the name the mobile destination ends with.
pub fn file_name(address: &str) -> String {
    format!("polygon-wallet-{address}.json")
}

/// Whether this build can ask the user where to save, with the window's native Save dialog.
///
/// Desktop shells have one; Android and iOS have no browsable writable folder in this app, so
/// they write into the app data directory and never claim a picker they cannot show.
pub const fn can_pick_path() -> bool {
    cfg!(any(
        target_os = "linux",
        target_os = "windows",
        target_os = "macos"
    ))
}

/// Where a backup goes when this build cannot ask the user: the app's own data directory.
///
/// A desktop run always asks with the native Save dialog, so this path is the mobile
/// destination; the success card shows whichever path was actually written.
#[cfg(not(test))]
pub fn destination(address: &str) -> Option<PathBuf> {
    let dir = backup_dir()?;
    Some(dir.join(file_name(address)))
}

/// Tests never write to the developer's home directory; the save path is exercised through
/// [`save`] with a temporary file.
#[cfg(test)]
pub fn destination(_address: &str) -> Option<PathBuf> {
    None
}

/// The folder the desktop Save dialog opens in. Downloads is where a person looks first.
#[cfg(all(
    not(test),
    any(target_os = "linux", target_os = "windows", target_os = "macos")
))]
pub fn suggested_dir() -> Option<PathBuf> {
    backup_dir()
}

/// A target without a save dialog, and the test build, have no directory to suggest.
#[cfg(any(
    test,
    not(any(target_os = "linux", target_os = "windows", target_os = "macos"))
))]
pub fn suggested_dir() -> Option<PathBuf> {
    None
}

#[cfg(all(
    not(test),
    any(target_os = "linux", target_os = "windows", target_os = "macos")
))]
#[cfg_attr(test, allow(dead_code))] // destination/suggested_dir are test stubs
fn backup_dir() -> Option<PathBuf> {
    let dirs = directories::UserDirs::new()?;
    Some(
        dirs.download_dir()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| dirs.home_dir().to_path_buf()),
    )
}

#[cfg(all(
    not(test),
    not(any(target_os = "linux", target_os = "windows", target_os = "macos"))
))]
fn backup_dir() -> Option<PathBuf> {
    crate::store::data_dir().map(|dir| dir.join("backups"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: [u8; 32] = [
        0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef, 0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd,
        0xef, 0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef, 0x01, 0x23, 0x45, 0x67, 0x89, 0xab,
        0xcd, 0xef,
    ];

    fn address() -> String {
        evm::address_from_key(&KEY).unwrap()
    }

    #[test]
    fn a_standard_keystore_round_trips() {
        let address = address();
        let blob = encrypt(&KEY, &address, "correct horse battery staple").unwrap();
        let file: KeystoreFile = serde_json::from_slice(&blob).unwrap();
        assert_eq!(file.version, 3);
        assert_eq!(file.crypto.kdf, "pbkdf2");
        assert_eq!(file.crypto.kdfparams.c, Some(PBKDF2_ROUNDS));
        assert_eq!(file.crypto.kdfparams.prf.as_deref(), Some("hmac-sha256"));
        assert_eq!(file.crypto.cipher, "aes-128-ctr");
        assert_eq!(
            file.address.as_deref(),
            Some(address_without_prefix(&address).as_str())
        );

        let secret = decrypt(&blob, "correct horse battery staple").unwrap();
        assert_eq!(secret.address.as_str(), address);
        assert_eq!(secret.private_key.as_str(), evm::hex_encode(&KEY));
    }

    #[test]
    fn the_wrong_password_does_not_open_the_file() {
        let blob = encrypt(&KEY, &address(), "correct horse battery staple").unwrap();
        assert_eq!(
            decrypt(&blob, "wrong password").map(|_| ()),
            Err(BackupError::PasswordOrCorrupt)
        );
    }

    #[test]
    fn a_changed_ciphertext_fails_the_mac() {
        let mut blob: KeystoreFile =
            serde_json::from_slice(&encrypt(&KEY, &address(), "correct horse battery staple").unwrap())
                .unwrap();
        let mut bytes = decode_bare(&blob.crypto.ciphertext).unwrap();
        bytes[0] ^= 0x01;
        blob.crypto.ciphertext = bare_hex(&bytes);
        let tampered = serde_json::to_vec(&blob).unwrap();
        assert_eq!(
            decrypt(&tampered, "correct horse battery staple").map(|_| ()),
            Err(BackupError::PasswordOrCorrupt)
        );
    }

    #[test]
    fn a_file_that_names_another_address_is_refused() {
        let blob = encrypt(&KEY, &address(), "correct horse battery staple").unwrap();
        let mut file: serde_json::Value = serde_json::from_slice(&blob).unwrap();
        file["address"] = serde_json::json!("0000000000000000000000000000000000000002");
        let tampered = serde_json::to_vec(&file).unwrap();
        assert_eq!(
            decrypt(&tampered, "correct horse battery staple").map(|_| ()),
            Err(BackupError::Mismatch)
        );
    }

    #[test]
    fn a_key_that_does_not_match_the_address_is_refused() {
        let other = [0x42u8; 32];
        assert_eq!(
            encrypt(&KEY, &evm::address_from_key(&other).unwrap(), "password123").map(|_| ()),
            Err(BackupError::Mismatch)
        );
    }

    /// The Web3 Secret Storage v3 PBKDF2 test vector: a standard file made by another tool must
    /// open here, which is what makes the export interoperable in the other direction too.
    #[test]
    fn the_standard_pbkdf2_test_vector_opens() {
        let blob = br#"{
          "crypto": {
            "cipher": "aes-128-ctr",
            "cipherparams": { "iv": "6087dab2f9fdbbfaddc31a909735c1e6" },
            "ciphertext": "5318b4d5bcd28de64ee5559e671353e16f075ecae9f99c7a79a38af5f869aa46",
            "kdf": "pbkdf2",
            "kdfparams": {
              "c": 262144,
              "dklen": 32,
              "prf": "hmac-sha256",
              "salt": "ae3cd4e7013836a3df6bd7241b12db061dbe2c6785853cce422d148a624ce0bd"
            },
            "mac": "517ead924a9d0dc3124507e3393d175ce3ff7c1e96529c6c555ce9e51205e9b2"
          },
          "id": "3198bc9c-6672-5ab3-d995-4942343ae5b6",
          "version": 3
        }"#;
        let secret = decrypt(blob, "testpassword").expect("the standard vector opens");
        assert_eq!(
            secret.private_key.as_str(),
            "0x7a28b5ba57c53603b0b07b56bba752f7784bf506fa95edc395f5cf6c7514fe9d"
        );
        assert_eq!(
            secret.address.as_str().to_ascii_lowercase(),
            "0x008aeeda4d805471df9b2a5b0f38a0c3bcba786b"
        );
    }

    #[test]
    fn the_file_is_owner_only_and_renames_into_place() {
        let dir = std::env::temp_dir().join(format!("keystore-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("backup.json");
        save(&path, b"not really a backup").unwrap();
        assert!(path.exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        assert!(!path.with_extension("json.tmp").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
