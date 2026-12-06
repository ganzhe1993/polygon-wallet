//! App-level key handling over [`keystore::Vault`].
//!
//! One app-wide password seals a random master key; the master seals every wallet key. The
//! system vault stores only these opaque records (and, on Android, wraps them with a Keystore
//! AES key), so no raw private key ever reaches a file, a preference or a log.
//!
//! Nothing here touches Rune.

use zeroize::Zeroizing;

use crate::evm;
use crate::keystore::{self, Vault, VaultError};
use crate::seal::{self, SealError};

/// The shortest app password this build accepts. Argon2id makes a short password expensive to
/// attack, but a password also guards a portable keystore file, so the floor is deliberately
/// above a four-digit PIN.
pub const MIN_PASSWORD: usize = 8;

/// Why a wallet key could not be opened.
#[derive(Debug, PartialEq, Eq)]
pub enum KeyError {
    Vault(VaultError),
    /// No app password has been set (no master record).
    NoMaster,
    /// The password did not open the master record.
    WrongPassword,
    /// A stored record is malformed or was sealed under a lost master.
    Record,
    /// The method itself failed.
    Key,
}

impl From<SealError> for KeyError {
    fn from(error: SealError) -> Self {
        match error {
            SealError::Format => KeyError::Record,
            SealError::WrongPassword => KeyError::WrongPassword,
            SealError::Key => KeyError::Key,
        }
    }
}

impl From<VaultError> for KeyError {
    fn from(error: VaultError) -> Self {
        KeyError::Vault(error)
    }
}

/// Opens the app-wide master key with `password`.
pub fn master(vault: &dyn Vault, password: &str) -> Result<Zeroizing<[u8; 32]>, KeyError> {
    let record = match vault.load(keystore::MASTER_ACCOUNT) {
        Ok(record) => record,
        Err(VaultError::NotFound) => return Err(KeyError::NoMaster),
        Err(error) => return Err(KeyError::Vault(error)),
    };
    if !seal::is_master_record(&record) {
        return Err(KeyError::Record);
    }
    seal::open_master(&record, password).map_err(Into::into)
}

/// Opens the master with `password`, or creates it when this is the first password setup.
///
/// When a master already exists the password must match it. This is the path the create wizard
/// and the set-password screen use.
pub fn ensure_master(
    vault: &dyn Vault,
    password: &str,
) -> Result<Zeroizing<[u8; 32]>, KeyError> {
    match master(vault, password) {
        Ok(master) => Ok(master),
        Err(KeyError::NoMaster) => {
            let master = Zeroizing::new(random_key()?);
            let record = seal::seal_master(&master, password)?;
            vault.store(keystore::MASTER_ACCOUNT, &record)?;
            Ok(master)
        }
        Err(error) => Err(error),
    }
}

/// Changes the app-wide password. Wallet records stay sealed under the same master, so only the
/// one master record is rewritten. Backups already made keep the old password.
pub fn change_password(vault: &dyn Vault, old: &str, new: &str) -> Result<(), KeyError> {
    if new.chars().count() < MIN_PASSWORD {
        return Err(KeyError::Key);
    }
    let master = master(vault, old)?;
    let record = seal::seal_master(&master, new)?;
    vault.store(keystore::MASTER_ACCOUNT, &record)?;
    Ok(())
}

/// Generates a wallet key, seals it under `master`, and stores only the sealed record. Returns
/// the public address.
pub fn create_wallet(vault: &dyn Vault, master: &[u8; 32]) -> Result<String, KeyError> {
    let key = evm::generate_key().map_err(|_| KeyError::Key)?;
    let address = evm::address_from_key(&key).map_err(|_| KeyError::Key)?;
    let record = seal::seal_wallet(master, &address, &key)?;
    vault.store(&address, &record)?;
    Ok(address)
}

/// Opens one wallet key.
pub fn wallet_key(
    vault: &dyn Vault,
    master: &[u8; 32],
    address: &str,
) -> Result<Zeroizing<[u8; 32]>, KeyError> {
    let record = match vault.load(address) {
        Ok(record) => record,
        Err(VaultError::NotFound) => return Err(KeyError::Vault(VaultError::NotFound)),
        Err(error) => return Err(KeyError::Vault(error)),
    };
    if !seal::is_wallet_record(&record) {
        return Err(KeyError::Record);
    }
    seal::open_wallet(master, address, &record).map_err(Into::into)
}

/// Deletes one wallet record from the vault. Irreversible.
pub fn remove_wallet(vault: &dyn Vault, address: &str) -> Result<(), KeyError> {
    vault.remove(address).map_err(Into::into)
}

fn random_key() -> Result<[u8; 32], KeyError> {
    let mut key = [0u8; 32];
    getrandom::getrandom(&mut key).map_err(|_| KeyError::Key)?;
    Ok(key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keystore;

    const PASSWORD: &str = "correct horse battery";

    #[test]
    fn a_master_and_wallet_round_trip() {
        let vault = keystore::memory();
        let app_master = ensure_master(&*vault, PASSWORD).unwrap();
        let created = create_wallet(&*vault, &app_master).unwrap();
        assert_eq!(created.len(), 42);
        let opened = wallet_key(&*vault, &app_master, &created).unwrap();
        assert_eq!(evm::address_from_key(&opened).unwrap(), created);

        assert_eq!(
            master(&*vault, "wrong password").map(|_| ()),
            Err(KeyError::WrongPassword)
        );
    }

    #[test]
    fn changing_the_password_keeps_wallets_readable() {
        let vault = keystore::memory();
        let app_master = ensure_master(&*vault, PASSWORD).unwrap();
        let address = create_wallet(&*vault, &app_master).unwrap();
        change_password(&*vault, PASSWORD, "a new long password").unwrap();
        assert_eq!(
            master(&*vault, PASSWORD).map(|_| ()),
            Err(KeyError::WrongPassword)
        );
        let reopened = master(&*vault, "a new long password").unwrap();
        let key = wallet_key(&*vault, &reopened, &address).unwrap();
        assert_eq!(evm::address_from_key(&key).unwrap(), address);
    }

    #[test]
    fn a_missing_master_is_reported_before_any_wallet_is_needed() {
        let vault = keystore::memory();
        assert_eq!(
            master(&*vault, PASSWORD).map(|_| ()),
            Err(KeyError::NoMaster)
        );
    }
}
