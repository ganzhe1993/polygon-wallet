//! App-level key handling over the system vault and the cloud store.
//!
//! Two secrets live in the system vault and nowhere else:
//!
//! * the app-wide password, and
//! * the Cloudflare API token.
//!
//! The password derives the key that opens the master record in the cloud database
//! ([`crate::seal`]); the master seals every wallet key. Before either secret reaches the vault,
//! [`crate::pepper`] wraps it under a fixed in-binary key, so the vault holds ciphertext that a
//! plain credential dump cannot use. The vault is still the device's own crypto layer
//! (Credential Manager, Keychain, Secret Service, Android Keystore).
//!
//! That inner layer is deliberately only obfuscation (see [`crate::pepper`]): it raises the cost
//! of a leaked vault record but stops no one who can run code as this user. The trade is
//! documented in `AGENTS.md`: because the password is stored, the device is the only thing
//! between an attacker and the keys on this machine. What is still protected is the copy in
//! Cloudflare: it is sealed under the password and the server never sees the key that opens it.
//!
//! Nothing here touches Rune.

use std::sync::Arc;

use zeroize::Zeroizing;

use crate::evm;
use crate::keystore::{self, Vault, VaultError};
use crate::model::Wallet;
use crate::pepper;
use crate::remote::{self, Remote, RemoteError};
use crate::seal::{self, SealError};
use crate::store;

/// The shortest app password this build accepts. Argon2id makes a short password expensive to
/// attack, and the password also guards a portable keystore file, so the floor is deliberately
/// above a four-digit PIN.
pub const MIN_PASSWORD: usize = 8;

/// The digit this build keeps out of every value it generates. `4` reads as death in Chinese,
/// so a generated password and a generated wallet address are drawn without it. This is a
/// preference about what the app hands the user, never a property of the key: a typed password,
/// an imported key and an address that already exists are never rewritten.
const UNLUCKY_DIGIT: char = '4';

/// Characters a generated password is drawn from: the alphanumerics a person can read back
/// without confusing one for another. `0`, `O`, `1`, `I` and `l` are gone, and so is `4` (see
/// [`UNLUCKY_DIGIT`]); lowercase `o` stays, and with the digit gone it is unambiguous. The count
/// is not a power of two, so [`generate_password`] rejects the biased tail instead of folding it
/// in.
const PASSWORD_ALPHABET: &[u8] =
    b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz2356789";
/// 32 random characters, written in eight groups of four. At log2(56) ≈ 5.81 bits per character
/// that is about 186 bits: far beyond what an offline attack on the Argon2id master record can
/// reach, and still short enough to copy or write down by hand.
const PASSWORD_CHARS: usize = 32;
const PASSWORD_GROUP: usize = 4;

/// Why a key operation could not finish.
#[derive(Debug, PartialEq, Eq)]
pub enum KeyError {
    Vault(VaultError),
    Cloud(RemoteError),
    /// The vault has no app password yet: the setup gate has not been completed.
    NoPassword,
    /// The database has no master record yet.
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

impl From<RemoteError> for KeyError {
    fn from(error: RemoteError) -> Self {
        KeyError::Cloud(error)
    }
}

// ------------------------------------------------------------------ the vault

/// The password saved in the system vault. It is the app's only copy: the setup screen asks the
/// user to write it down, because losing the vault and the password loses the funds.
pub fn saved_password(vault: &dyn Vault) -> Result<Zeroizing<String>, KeyError> {
    read_secret(vault, keystore::PASSWORD_ACCOUNT).ok_or(KeyError::NoPassword)
}

/// Stores the password in the system vault, replacing any previous one.
pub fn save_password(vault: &dyn Vault, password: &str) -> Result<(), KeyError> {
    if password.is_empty() {
        return Err(KeyError::Key);
    }
    let record = pepper::seal(keystore::PASSWORD_ACCOUNT, password.as_bytes())?;
    vault.store(keystore::PASSWORD_ACCOUNT, &record)?;
    Ok(())
}

/// The Cloudflare API token saved in the system vault.
pub fn saved_token(vault: &dyn Vault) -> Result<Zeroizing<String>, KeyError> {
    read_secret(vault, keystore::TOKEN_ACCOUNT).ok_or(KeyError::NoPassword)
}

fn read_secret(vault: &dyn Vault, account: &str) -> Option<Zeroizing<String>> {
    let record = vault.load(account).ok()?;
    let plain = pepper::open(account, &record).ok()?;
    let text = std::str::from_utf8(&plain).ok()?.to_string();
    Some(Zeroizing::new(text))
}

/// Whether this device has both secrets, so the setup gate can stay closed. Only the launch
/// path asks, which the test build replaces with fixtures, hence the allow.
pub fn is_configured(vault: &dyn Vault) -> bool {
    read_secret(vault, keystore::PASSWORD_ACCOUNT).is_some()
        && read_secret(vault, keystore::TOKEN_ACCOUNT).is_some()
}

// ------------------------------------------------------------------- the keys

/// Opens the master with the password saved in this device's vault.
pub fn master(vault: &dyn Vault, remote: &dyn Remote) -> Result<Zeroizing<[u8; 32]>, KeyError> {
    let password = saved_password(vault)?;
    master_with(remote, &password)
}

/// Opens the master record in the cloud with an explicit password. Used by the one flow that
/// has a password before it has a vault entry: setup.
pub fn master_with(
    remote: &dyn Remote,
    password: &str,
) -> Result<Zeroizing<[u8; 32]>, KeyError> {
    let record = match remote.master()? {
        Some(record) => record,
        None => return Err(KeyError::NoMaster),
    };
    if !seal::is_master_record(&record) {
        return Err(KeyError::Record);
    }
    seal::open_master(&record, password).map_err(Into::into)
}

/// A fresh app password. The setup gate shows it once, the user copies it somewhere outside this
/// device, and the vault keeps the copy this device needs. It is never derived from something a
/// person has to remember.
pub fn generate_password() -> Result<Zeroizing<String>, KeyError> {
    let groups = PASSWORD_CHARS / PASSWORD_GROUP;
    let mut out = String::with_capacity(PASSWORD_CHARS + groups - 1);
    let mut drawn = 0usize;
    // A multiple of the alphabet that fits below 256; the tail is dropped so the modulo cannot
    // favour the first letters. A full batch is all but certain to finish 32 characters.
    let limit = 256 - (256 % PASSWORD_ALPHABET.len());
    while drawn < PASSWORD_CHARS {
        // The batch is the raw entropy the password is selected from; keep it in a zeroizing
        // buffer so a dropped or failed draw does not leave it behind on the stack.
        let mut batch = Zeroizing::new([0u8; 64]);
        getrandom::getrandom(&mut batch[..]).map_err(|_| KeyError::Key)?;
        for &byte in batch.iter() {
            if drawn == PASSWORD_CHARS {
                break;
            }
            if (byte as usize) >= limit {
                continue;
            }
            if drawn > 0 && drawn.is_multiple_of(PASSWORD_GROUP) {
                out.push('-');
            }
            out.push(PASSWORD_ALPHABET[byte as usize % PASSWORD_ALPHABET.len()] as char);
            drawn += 1;
        }
    }
    Ok(Zeroizing::new(out))
}

/// Verifies the password against the database's master, creating the master when the database
/// has never been set up. An existing master is opened before anything is written, so a typo on a
/// second device cannot lock the vault to a wrong password. A brand-new master is the exception:
/// the vault copy goes in first, because a launch that dies between the two writes must leave a
/// password with no master (the next launch finishes with that same password) and never a master
/// whose password existed only on a screen.
pub fn bind(vault: &dyn Vault, remote: &dyn Remote, password: &str) -> Result<(), KeyError> {
    if password.chars().count() < MIN_PASSWORD {
        return Err(KeyError::Key);
    }
    match master_with(remote, password) {
        Ok(master) => drop(master),
        Err(KeyError::NoMaster) => {
            let master = random_key()?;
            let record = seal::seal_master(&master, password)?;
            save_password(vault, password)?;
            remote.put_master(&record)?;
            return Ok(());
        }
        Err(error) => return Err(error),
    }
    save_password(vault, password)
}

/// Verifies a password against a master that already exists, and never creates one. The setup
/// gate's "existing database" mode uses it: a typed password must not become a new master over a
/// database that already holds wallets, because every one of those rows is sealed under the
/// master that is there now.
pub fn bind_existing(
    vault: &dyn Vault,
    remote: &dyn Remote,
    password: &str,
) -> Result<(), KeyError> {
    if password.chars().count() < MIN_PASSWORD {
        return Err(KeyError::Key);
    }
    drop(master_with(remote, password)?);
    save_password(vault, password)
}

/// Connects to Cloudflare, finds or creates the database, proves the password and stores both
/// secrets in the system vault. This is the whole setup worker. An empty `account` is resolved
/// from the token when Cloudflare will name the token's one account.
///
/// `create_master` is false when the user says the database already exists: the password is then
/// checked against the master that is there and a missing master is an error, never a new one.
pub fn establish(
    vault: &dyn Vault,
    token: Zeroizing<String>,
    account: &str,
    database: Option<&str>,
    password: &str,
    create_master: bool,
) -> Result<(Arc<dyn Remote>, String, String), KeyError> {
    if token.trim().is_empty() {
        return Err(KeyError::Key);
    }
    let account = match account.trim() {
        "" => remote::account_for(&token)?,
        given => given.to_string(),
    };
    let (client, database) = remote::discover(token.clone(), &account, database)?;
    if create_master {
        bind(vault, &client, password)?;
    } else {
        bind_existing(vault, &client, password)?;
    }
    let record = pepper::seal(keystore::TOKEN_ACCOUNT, token.as_bytes())?;
    vault.store(keystore::TOKEN_ACCOUNT, &record)?;
    debug_assert_eq!(client.database(), database);
    Ok((Arc::new(client), account, database))
}

/// Changes the app password. The typed current password must open the master in the cloud;
/// that, not the vault copy, is what is being replaced. Only the 32-byte master is re-sealed,
/// so no wallet key is downloaded or rewritten: the master seals every wallet key, and it stays
/// the same. Backups already made keep the password they were made with.
pub fn change_password(
    vault: &dyn Vault,
    remote: &dyn Remote,
    current: &str,
    new: &str,
) -> Result<(), KeyError> {
    if new.chars().count() < MIN_PASSWORD {
        return Err(KeyError::Key);
    }
    let master = master_with(remote, current)?;
    let record = seal::seal_master(&master, new)?;
    // The vault may keep the new password only after the cloud has the record that it opens;
    // a write that lost the revision guard leaves the old master in place.
    remote.put_master(&record)?;
    save_password(vault, new)
}

/// A fresh wallet key and the address it derives to, redrawn until the address has no
/// [`UNLUCKY_DIGIT`]. The address is derived rather than chosen, so the only way to skip an
/// unlucky one is another key. Each draw clears the filter with probability (15/16)^40 ≈ 1 in
/// 13, so a few derivations are expected and the key keeps all 256 random bits.
fn new_key_and_address() -> Result<(Zeroizing<[u8; 32]>, String), KeyError> {
    loop {
        let key = evm::generate_key().map_err(|_| KeyError::Key)?;
        let address = evm::address_from_key(&key).map_err(|_| KeyError::Key)?;
        if !address.contains(UNLUCKY_DIGIT) {
            return Ok((key, address));
        }
    }
}

/// Generates a wallet key, seals it and its profile, and writes the one row that holds them.
/// Returns the public address.
pub fn create_wallet(
    remote: &dyn Remote,
    master: &[u8; 32],
    name: &str,
    order: i64,
) -> Result<String, KeyError> {
    let (key, address) = new_key_and_address()?;
    let wallet = Wallet {
        address: address.clone(),
        name: name.to_string(),
        created_at: crate::model::now_ms(),
        order,
        balances: [0; 3],
        transfers: Vec::new(),
    };
    let key_record = seal::seal_wallet(master, &address, seal::SLOT_KEY, &key[..])?;
    let profile_record = seal::seal_wallet(
        master,
        &address,
        seal::SLOT_PROFILE,
        store::encode(&wallet).as_bytes(),
    )?;
    remote.put_wallet(&address, Some(&key_record), &profile_record)?;
    Ok(address)
}

/// The reserved record id for app-wide send preferences. It is bound as the AAD address so
/// the settings record cannot be swapped with a wallet row (and vice versa).
const SETTINGS_ID: &str = "app-settings";
/// The slot name that separates the settings record from a wallet's key/profile records.
const SETTINGS_SLOT: &str = "send";

/// Seals and writes the send preferences into the one `send_settings` meta row.
pub fn save_send_settings(
    remote: &dyn Remote,
    master: &[u8; 32],
    settings: &crate::model::SendSettingsData,
) -> Result<(), KeyError> {
    let json = serde_json::to_vec(settings).map_err(|_| KeyError::Record)?;
    let record = seal::seal_wallet(master, SETTINGS_ID, SETTINGS_SLOT, &json)?;
    remote.put_send_settings(&record)?;
    Ok(())
}

/// Opens the send preferences, or `None` in a database that has never saved them.
pub fn load_send_settings(
    remote: &dyn Remote,
    master: &[u8; 32],
) -> Result<Option<crate::model::SendSettingsData>, KeyError> {
    let Some(record) = remote.send_settings()? else {
        return Ok(None);
    };
    let plain = seal::open_wallet(master, SETTINGS_ID, SETTINGS_SLOT, &record)?;
    let settings = serde_json::from_slice(&plain).map_err(|_| KeyError::Record)?;
    Ok(Some(settings))
}

/// Opens one wallet key.
pub fn wallet_key(
    remote: &dyn Remote,
    master: &[u8; 32],
    address: &str,
) -> Result<Zeroizing<[u8; 32]>, KeyError> {
    let row = remote
        .wallets()?
        .into_iter()
        .find(|row| row.address.eq_ignore_ascii_case(address))
        .ok_or(KeyError::Cloud(RemoteError::NotFound))?;
    let plain = seal::open_wallet(master, address, seal::SLOT_KEY, &row.key)?;
    if plain.len() != 32 {
        return Err(KeyError::Record);
    }
    let mut key = Zeroizing::new([0u8; 32]);
    key.copy_from_slice(&plain);
    Ok(key)
}

/// Re-seals and writes the profile half of one wallet row. The key record is left untouched.
pub fn save_profile(
    remote: &dyn Remote,
    master: &[u8; 32],
    wallet: &Wallet,
) -> Result<(), KeyError> {
    let record = seal::seal_wallet(
        master,
        &wallet.address,
        seal::SLOT_PROFILE,
        store::encode(wallet).as_bytes(),
    )?;
    remote.put_wallet(&wallet.address, None, &record)?;
    Ok(())
}

/// Opens the profile half of a row.
pub fn open_profile(
    master: &[u8; 32],
    address: &str,
    record: &[u8],
) -> Result<String, KeyError> {
    let plain = seal::open_wallet(master, address, seal::SLOT_PROFILE, record)?;
    String::from_utf8(plain.to_vec()).map_err(|_| KeyError::Record)
}

/// Deletes one wallet row from the cloud. There is no local copy to delete as well.
pub fn remove_wallet(remote: &dyn Remote, address: &str) -> Result<(), KeyError> {
    remote.delete_wallet(address)?;
    Ok(())
}

fn random_key() -> Result<Zeroizing<[u8; 32]>, KeyError> {
    // Drawn in place so the only copy of the master lives in a buffer that wipes itself.
    let mut key = Zeroizing::new([0u8; 32]);
    getrandom::getrandom(&mut key[..]).map_err(|_| KeyError::Key)?;
    Ok(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PASSWORD: &str = "correct horse battery";

    #[test]
    fn setup_creates_a_master_and_verifies_it_on_the_next_device() {
        let vault = keystore::memory();
        let cloud = crate::remote::memory();
        bind(&*vault, &*cloud, PASSWORD).unwrap();
        assert!(cloud.master().unwrap().is_some());
        assert_eq!(*saved_password(&*vault).unwrap(), PASSWORD);

        // A second device with the same database must use the same password.
        let other = keystore::memory();
        assert_eq!(
            bind(&*other, &*cloud, "another long password").map(|_| ()),
            Err(KeyError::WrongPassword)
        );
        assert!(saved_password(&*other).is_err(), "nothing was saved");
        bind(&*other, &*cloud, PASSWORD).unwrap();
        assert_eq!(*saved_password(&*other).unwrap(), PASSWORD);
    }

    /// A cloud that refuses the master write, to see what `bind` left behind.
    struct RefuseMaster<'a>(&'a dyn Remote);

    impl Remote for RefuseMaster<'_> {
        fn ensure(&self) -> Result<(), RemoteError> {
            self.0.ensure()
        }

        fn master(&self) -> Result<Option<Vec<u8>>, RemoteError> {
            self.0.master()
        }

        fn put_master(&self, _record: &[u8]) -> Result<(), RemoteError> {
            Err(RemoteError::Network)
        }

        fn send_settings(&self) -> Result<Option<Vec<u8>>, RemoteError> {
            self.0.send_settings()
        }

        fn put_send_settings(&self, record: &[u8]) -> Result<(), RemoteError> {
            self.0.put_send_settings(record)
        }

        fn wallets(&self) -> Result<Vec<crate::remote::Row>, RemoteError> {
            self.0.wallets()
        }

        fn put_wallet(
            &self,
            address: &str,
            key: Option<&[u8]>,
            profile: &[u8],
        ) -> Result<(), RemoteError> {
            self.0.put_wallet(address, key, profile)
        }

        fn delete_wallet(&self, address: &str) -> Result<(), RemoteError> {
            self.0.delete_wallet(address)
        }
    }

    #[test]
    fn a_master_write_that_fails_leaves_the_password_in_the_vault() {
        // A launch can die between the two writes in `bind`. The vault copy goes in first, so the
        // leftover state is a password with no master: the next launch finishes with that same
        // password. The other order would leave a master whose password existed only on a screen.
        let vault = keystore::memory();
        let cloud = crate::remote::memory();
        let refusing = RefuseMaster(&*cloud);
        assert_eq!(
            bind(&*vault, &refusing, PASSWORD),
            Err(KeyError::Cloud(RemoteError::Network))
        );
        assert_eq!(
            *saved_password(&*vault).unwrap(),
            PASSWORD,
            "the vault copy is written before the master"
        );
        assert!(cloud.master().unwrap().is_none());

        bind(&*vault, &*cloud, PASSWORD).unwrap();
        assert!(cloud.master().unwrap().is_some());
        assert_eq!(*saved_password(&*vault).unwrap(), PASSWORD);
    }

    #[test]
    fn a_generated_password_is_32_characters_in_groups() {
        let password = generate_password().expect("random");
        let other = generate_password().expect("random");
        assert_ne!(password.as_str(), other.as_str());
        assert_eq!(
            password.chars().filter(|c| *c != '-').count(),
            PASSWORD_CHARS
        );
        assert_eq!(
            password.len(),
            PASSWORD_CHARS + PASSWORD_CHARS / PASSWORD_GROUP - 1
        );
        for (i, c) in password.chars().enumerate() {
            if i % (PASSWORD_GROUP + 1) == PASSWORD_GROUP {
                assert_eq!(c, '-', "a separator every {PASSWORD_GROUP} characters");
            } else {
                assert!(
                    PASSWORD_ALPHABET.contains(&(c as u8)),
                    "`{c}` is outside the readable alphabet"
                );
            }
        }
        assert!(
            !password.contains(UNLUCKY_DIGIT),
            "a generated password never carries a 4"
        );
    }

    #[test]
    fn generated_values_avoid_the_digit_four() {
        assert!(!PASSWORD_ALPHABET.contains(&(UNLUCKY_DIGIT as u8)));
        for _ in 0..8 {
            let password = generate_password().unwrap();
            assert!(
                !password.contains(UNLUCKY_DIGIT),
                "the generated password carries a 4"
            );
        }
        // Eight addresses that all avoid 4 by chance are a ~1e-9 coincidence, so this fails if
        // the filter is ever dropped from the draw.
        for _ in 0..8 {
            let (key, address) = new_key_and_address().unwrap();
            assert_eq!(evm::address_from_key(&key).unwrap(), address);
            assert!(!address.contains(UNLUCKY_DIGIT), "`{address}` carries a 4");
        }
    }

    #[test]
    fn an_existing_database_is_never_given_a_new_master() {
        let vault = keystore::memory();
        let cloud = crate::remote::memory();
        assert_eq!(
            bind_existing(&*vault, &*cloud, PASSWORD),
            Err(KeyError::NoMaster),
            "a typed password must never become a new master here"
        );
        assert!(cloud.master().unwrap().is_none());
        assert!(saved_password(&*vault).is_err());

        bind(&*vault, &*cloud, PASSWORD).unwrap();
        let other = keystore::memory();
        bind_existing(&*other, &*cloud, PASSWORD).unwrap();
        assert_eq!(*saved_password(&*other).unwrap(), PASSWORD);
        assert_eq!(
            bind_existing(&*other, &*cloud, "another long password"),
            Err(KeyError::WrongPassword)
        );
    }

    #[test]
    fn a_wallet_round_trips_through_the_cloud() {
        let vault = keystore::memory();
        let cloud = crate::remote::memory();
        bind(&*vault, &*cloud, PASSWORD).unwrap();
        let app_master = master(&*vault, &*cloud).unwrap();
        let address = create_wallet(&*cloud, &app_master, "Daily", 0).unwrap();
        assert_eq!(address.len(), 42);
        assert!(
            !address.contains(UNLUCKY_DIGIT),
            "a generated address never carries a 4"
        );

        let key = wallet_key(&*cloud, &app_master, &address).unwrap();
        assert_eq!(evm::address_from_key(&key).unwrap(), address);

        let rows = cloud.wallets().unwrap();
        assert_eq!(rows.len(), 1);
        let json = open_profile(&app_master, &rows[0].address, &rows[0].profile).unwrap();
        let wallet = store::decode(&rows[0].address, &json).unwrap();
        assert_eq!(wallet.name, "Daily");
    }

    #[test]
    fn changing_the_password_keeps_wallets_readable() {
        let vault = keystore::memory();
        let cloud = crate::remote::memory();
        bind(&*vault, &*cloud, PASSWORD).unwrap();
        let app_master = master(&*vault, &*cloud).unwrap();
        let address = create_wallet(&*cloud, &app_master, "Daily", 0).unwrap();

        change_password(&*vault, &*cloud, PASSWORD, "a new long password").unwrap();
        assert_eq!(*saved_password(&*vault).unwrap(), "a new long password");
        assert_eq!(
            master_with(&*cloud, PASSWORD).map(|_| ()),
            Err(KeyError::WrongPassword)
        );
        let reopened = master(&*vault, &*cloud).unwrap();
        let key = wallet_key(&*cloud, &reopened, &address).unwrap();
        assert_eq!(evm::address_from_key(&key).unwrap(), address);
    }

    #[test]
    fn changing_the_password_requires_the_one_that_opens_the_master() {
        let vault = keystore::memory();
        let cloud = crate::remote::memory();
        bind(&*vault, &*cloud, PASSWORD).unwrap();
        let before = cloud.master().unwrap();

        assert_eq!(
            change_password(&*vault, &*cloud, "not the password", "a new long password"),
            Err(KeyError::WrongPassword)
        );
        assert_eq!(
            cloud.master().unwrap(),
            before,
            "a rejected current password writes nothing"
        );
        assert_eq!(
            *saved_password(&*vault).unwrap(),
            PASSWORD,
            "and the vault keeps the old password"
        );

        change_password(&*vault, &*cloud, PASSWORD, "a new long password").unwrap();
        assert_eq!(*saved_password(&*vault).unwrap(), "a new long password");
    }

    #[test]
    fn a_profile_write_never_drops_the_key_record() {
        let vault = keystore::memory();
        let cloud = crate::remote::memory();
        bind(&*vault, &*cloud, PASSWORD).unwrap();
        let app_master = master(&*vault, &*cloud).unwrap();
        let address = create_wallet(&*cloud, &app_master, "Daily", 0).unwrap();

        let key = wallet_key(&*cloud, &app_master, &address).unwrap();
        assert_eq!(evm::address_from_key(&key).unwrap(), address);

        let rows = cloud.wallets().unwrap();
        let json = open_profile(&app_master, &address, &rows[0].profile).unwrap();
        let mut wallet = store::decode(&address, &json).unwrap();
        wallet.name = "Renamed".into();
        save_profile(&*cloud, &app_master, &wallet).unwrap();

        let key = wallet_key(&*cloud, &app_master, &address).unwrap();
        assert_eq!(evm::address_from_key(&key).unwrap(), address);
    }

    #[test]
    fn send_settings_round_trip_as_one_sealed_meta_row() {
        let vault = keystore::memory();
        let cloud = crate::remote::memory();
        bind(&*vault, &*cloud, PASSWORD).unwrap();
        let app_master = master(&*vault, &*cloud).unwrap();
        let settings = crate::model::SendSettingsData {
            order: vec![1, 0, 2],
            limits: vec!["2000000000000000000".into(), "1500000".into(), String::new()],
            show_max: false,
        };
        save_send_settings(&*cloud, &app_master, &settings).unwrap();

        let record = cloud.send_settings().unwrap().expect("one meta row");
        let json = serde_json::to_vec(&settings).unwrap();
        assert!(
            !record.windows(json.len()).any(|window| window == json.as_slice()),
            "the row is sealed, not the plain JSON"
        );
        assert_eq!(
            load_send_settings(&*cloud, &app_master).unwrap(),
            Some(settings)
        );
        // A record sealed for the app-settings id cannot open as a wallet profile or key.
        assert!(crate::seal::open_wallet(&app_master, SETTINGS_ID, crate::seal::SLOT_KEY, &record).is_err());
    }

    #[test]
    fn a_missing_master_is_reported_before_any_wallet_is_needed() {
        let vault = keystore::memory();
        let cloud = crate::remote::memory();
        assert_eq!(
            master(&*vault, &*cloud).map(|_| ()),
            Err(KeyError::NoPassword)
        );
        save_password(&*vault, PASSWORD).unwrap();
        assert_eq!(master(&*vault, &*cloud).map(|_| ()), Err(KeyError::NoMaster));
    }

    #[test]
    fn the_vault_holds_ciphertext_not_the_secret() {
        let vault = keystore::memory();
        save_password(&*vault, PASSWORD).unwrap();
        let record = vault.load(keystore::PASSWORD_ACCOUNT).unwrap();
        assert!(
            !record.windows(PASSWORD.len()).any(|w| w == PASSWORD.as_bytes()),
            "the vault record is not the plaintext password"
        );
        assert_eq!(*saved_password(&*vault).unwrap(), PASSWORD);

        // The password's record cannot be read through the token slot.
        vault.store(keystore::TOKEN_ACCOUNT, &record).unwrap();
        assert!(saved_token(&*vault).is_err());
        assert_eq!(
            *saved_password(&*vault).unwrap(),
            PASSWORD,
            "and the password slot still opens"
        );
    }
}