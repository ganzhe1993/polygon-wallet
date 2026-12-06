//! The only secret store: the operating system's protected key vault.
//!
//! Two secrets live here and nowhere else: the app-wide password and the Cloudflare API token.
//! They are stored as opaque bytes, so the platform layer (Keychain, Credential Manager, Secret
//! Service, Android Keystore) does the at-rest encryption. Wallet keys do **not** live here any
//! more: [`crate::keys`] seals them under a master key and writes them to the cloud database,
//! and only the password in this vault can open that master.
//!
//! | Target  | Vault                                                |
//!
//! | Target  | Vault                                                |
//! |---------|------------------------------------------------------|
//! | Linux   | Secret Service (the desktop keyring)                 |
//! | macOS   | Keychain                                            |
//! | Windows | Credential Manager                                   |
//! | iOS     | Keychain (via the same keychain store)               |
//! | Android | Android Keystore (record wrapped by Keystore)        |
//!
//! There is deliberately **no filesystem fallback**. If a target cannot offer a vault, it
//! reports [`VaultError::Unavailable`] and the app refuses to run: a device without a vault can
//! neither keep the password nor keep the token, and this app will not write either in the
//! clear.

#[cfg(test)]
use std::sync::Mutex;
use std::sync::{Arc, OnceLock};

use zeroize::Zeroizing;

/// The service name every platform backend uses for this app.
pub const SERVICE: &str = "polygon-wallet";
/// The vault account that holds the app-wide password that seals the cloud master key.
pub const PASSWORD_ACCOUNT: &str = "@app-password";
/// The vault account that holds the Cloudflare API token.
pub const TOKEN_ACCOUNT: &str = "@cf-token";

/// Why a vault operation did not happen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VaultError {
    /// No platform backend is compiled in, or it could not be initialised.
    Unavailable,
    /// The platform asked for authentication and it was refused or cancelled.
    Denied,
    /// There is no record for that account in the vault.
    NotFound,
}

/// Opaque records in the platform vault.
///
/// The vault never parses a record; encryption and key handling live in [`crate::keys`] and
/// [`crate::seal`]. A backend only stores bytes, reads bytes and deletes them. The returned
/// buffer is zeroized when the caller drops it.
pub trait Vault: Send + Sync {
    /// Stores (or replaces) the record for `account`.
    fn store(&self, account: &str, record: &[u8]) -> Result<(), VaultError>;

    /// Reads the record for `account` into a zeroizing buffer.
    fn load(&self, account: &str) -> Result<Zeroizing<Vec<u8>>, VaultError>;

    /// Deletes the record for `account`. Irreversible. Nothing in the running app removes a
    /// secret yet — setup only writes — but the platform backends implement it and a "forget this
    /// device" action is the obvious caller.
    #[allow(dead_code)]
    fn remove(&self, account: &str) -> Result<(), VaultError>;
}

/// The platform vault, when one is compiled in.
pub fn platform() -> Option<Arc<dyn Vault>> {
    static PLATFORM: OnceLock<Option<Arc<dyn Vault>>> = OnceLock::new();
    PLATFORM
        .get_or_init(|| {
            #[cfg(any(
                target_os = "linux",
                target_os = "windows",
                target_os = "macos",
                target_os = "android",
                target_os = "ios"
            ))]
            {
                Some(Arc::new(PlatformVault) as Arc<dyn Vault>)
            }
            #[cfg(not(any(
                target_os = "linux",
                target_os = "windows",
                target_os = "macos",
                target_os = "android",
                target_os = "ios"
            )))]
            {
                None
            }
        })
        .clone()
}

// ---------------------------------------------------------------- platform

#[cfg(any(
    target_os = "linux",
    target_os = "windows",
    target_os = "macos",
    target_os = "android",
    target_os = "ios"
))]
struct PlatformVault;

#[cfg(any(
    target_os = "linux",
    target_os = "windows",
    target_os = "macos",
    target_os = "android",
    target_os = "ios"
))]
fn init_store() -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        let store = zbus_secret_service_keyring_store::Store::new()
            .map_err(|error| format!("Secret Service unavailable: {error}"))?;
        keyring_core::set_default_store(store);
    }
    #[cfg(target_os = "windows")]
    {
        let store = windows_native_keyring_store::Store::new()
            .map_err(|error| format!("Credential Manager unavailable: {error}"))?;
        keyring_core::set_default_store(store);
    }
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    {
        let store = apple_native_keyring_store::keychain::Store::new()
            .map_err(|error| format!("Keychain unavailable: {error}"))?;
        keyring_core::set_default_store(store);
    }
    #[cfg(target_os = "android")]
    {
        // Android Keystore cannot hold secp256k1 keys directly. The store keeps an AES key in
        // the Keystore (hardware-backed where the device has it) and the sealed record as
        // ciphertext in the app's private preferences: the record never reaches a plain file.
        crate::android_jni::ensure_ndk_context()?;
        let store = android_native_keyring_store::Store::new()
            .map_err(|error| format!("Android Keystore unavailable: {error}"))?;
        let store: Arc<keyring_core::CredentialStore> = store;
        keyring_core::set_default_store(store);
    }
    Ok(())
}

#[cfg(any(
    target_os = "linux",
    target_os = "windows",
    target_os = "macos",
    target_os = "android",
    target_os = "ios"
))]
fn ensure_store() -> Result<(), VaultError> {
    static INIT: OnceLock<Result<(), String>> = OnceLock::new();
    INIT.get_or_init(init_store)
        .as_ref()
        .map(|_| ())
        .map_err(|_| VaultError::Unavailable)
}

#[cfg(any(
    target_os = "linux",
    target_os = "windows",
    target_os = "macos",
    target_os = "android",
    target_os = "ios"
))]
fn entry(account: &str) -> Result<keyring_core::Entry, VaultError> {
    ensure_store()?;
    keyring_core::Entry::new(SERVICE, account).map_err(map_error)
}

#[cfg(any(
    target_os = "linux",
    target_os = "windows",
    target_os = "macos",
    target_os = "android",
    target_os = "ios"
))]
fn map_error(error: keyring_core::Error) -> VaultError {
    match error {
        keyring_core::Error::NoEntry => VaultError::NotFound,
        keyring_core::Error::NoStorageAccess(_) => VaultError::Denied,
        _ => VaultError::Unavailable,
    }
}

#[cfg(any(
    target_os = "linux",
    target_os = "windows",
    target_os = "macos",
    target_os = "android",
    target_os = "ios"
))]
impl Vault for PlatformVault {
    fn store(&self, account: &str, record: &[u8]) -> Result<(), VaultError> {
        let entry = entry(account)?;
        entry.set_secret(record).map_err(map_error)
    }

    fn load(&self, account: &str) -> Result<Zeroizing<Vec<u8>>, VaultError> {
        let entry = entry(account)?;
        let record = entry.get_secret().map_err(map_error)?;
        Ok(Zeroizing::new(record))
    }

    fn remove(&self, account: &str) -> Result<(), VaultError> {
        let entry = entry(account)?;
        entry.delete_credential().map_err(map_error)
    }
}

// ------------------------------------------------------------------- tests

/// An in-process vault for tests. It is never compiled into the application binary.
#[cfg(test)]
pub struct MemoryVault {
    records: Mutex<std::collections::HashMap<String, Zeroizing<Vec<u8>>>>,
}

#[cfg(test)]
impl MemoryVault {
    pub fn new() -> Self {
        Self {
            records: Mutex::new(std::collections::HashMap::new()),
        }
    }

    pub fn contains(&self, account: &str) -> bool {
        self.records
            .lock()
            .expect("test vault lock")
            .contains_key(&account.to_ascii_lowercase())
    }
}

#[cfg(test)]
impl Vault for MemoryVault {
    fn store(&self, account: &str, record: &[u8]) -> Result<(), VaultError> {
        self.records
            .lock()
            .expect("test vault lock")
            .insert(account.to_ascii_lowercase(), Zeroizing::new(record.to_vec()));
        Ok(())
    }

    fn load(&self, account: &str) -> Result<Zeroizing<Vec<u8>>, VaultError> {
        self.records
            .lock()
            .expect("test vault lock")
            .get(&account.to_ascii_lowercase())
            .cloned()
            .ok_or(VaultError::NotFound)
    }

    fn remove(&self, account: &str) -> Result<(), VaultError> {
        self.records
            .lock()
            .expect("test vault lock")
            .remove(&account.to_ascii_lowercase())
            .map(|_| ())
            .ok_or(VaultError::NotFound)
    }
}

#[cfg(test)]
pub fn memory() -> Arc<MemoryVault> {
    Arc::new(MemoryVault::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_round_trip_and_delete() {
        let vault = MemoryVault::new();
        vault.store("0xabc", b"sealed record").unwrap();
        assert_eq!(&vault.load("0xabc").unwrap()[..], b"sealed record");
        assert!(vault.contains("0XABC"));
        vault.remove("0xabc").unwrap();
        assert_eq!(vault.load("0xabc").unwrap_err(), VaultError::NotFound);
        assert_eq!(vault.remove("0xabc").unwrap_err(), VaultError::NotFound);
    }

    #[test]
    fn the_secret_accounts_are_not_addresses() {
        for account in [PASSWORD_ACCOUNT, TOKEN_ACCOUNT] {
            assert!(account.starts_with('@'));
            assert!(!crate::model::is_address(account));
        }
        assert_ne!(PASSWORD_ACCOUNT, TOKEN_ACCOUNT);
    }
}
