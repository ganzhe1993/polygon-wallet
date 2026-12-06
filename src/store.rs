//! Public wallet records on disk: the name, address and last-seen balances/activity.
//!
//! No key material is stored here and there is no file fallback for keys: a vault-less target
//! cannot create a wallet. This file is only the convenience layer that keeps the wallet list
//! across launches.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::model::{Asset, Transfer, Wallet};

#[derive(Serialize, Deserialize)]
struct StoredWallet {
    address: String,
    name: String,
    created_at: i64,
    #[serde(default)]
    balances: [String; 3],
    #[serde(default)]
    transfers: Vec<StoredTransfer>,
}

#[derive(Serialize, Deserialize)]
struct StoredTransfer {
    hash: String,
    counterparty: String,
    asset: u8,
    amount: String,
    at: i64,
    incoming: bool,
}

/// The app's own data directory: `~/.local/share/polygon-wallet` on Linux, the platform
/// equivalent elsewhere. Public wallet records and non-secret preferences live here.
#[cfg(all(not(test), not(target_os = "android")))]
pub fn data_dir() -> Option<PathBuf> {
    directories::ProjectDirs::from("", "", "polygon-wallet")
        .map(|dirs| dirs.data_dir().to_path_buf())
}

/// Android has no XDG data dir. `/data/user/0/<package>/files` is this app's private sandbox
/// storage; the process command line holds the package (and a `:remote` suffix for a private
/// process, which still owns the same `files` directory).
#[cfg(all(not(test), target_os = "android"))]
pub fn data_dir() -> Option<PathBuf> {
    let package = std::fs::read("/proc/self/cmdline")
        .ok()
        .and_then(|raw| {
            raw.split(|byte| *byte == 0)
                .next()
                .map(|name| String::from_utf8_lossy(name).into_owned())
        })
        .filter(|name| !name.is_empty())?;
    let package = package.split(':').next().unwrap_or(&package);
    Some(PathBuf::from(format!(
        "/data/user/0/{package}/files/polygon-wallet"
    )))
}

/// The test build keeps the store in memory and has no directory to write to.
#[cfg(test)]
pub fn data_dir() -> Option<PathBuf> {
    None
}

/// `wallets.json` inside [`data_dir`].
#[allow(dead_code)]
pub fn path() -> Option<PathBuf> {
    data_dir().map(|dir| dir.join("wallets.json"))
}

/// Tests must never read or write the developer's real wallet list, so the test build keeps
/// the store in memory. The file format itself is covered by `save_to`/`load_from` tests.
#[cfg(test)]
mod memory {
    use std::sync::Mutex;

    use super::Wallet;

    static WALLETS: Mutex<Vec<Wallet>> = Mutex::new(Vec::new());

    pub fn load() -> Vec<Wallet> {
        WALLETS.lock().expect("test store lock").clone()
    }

    pub fn save(wallets: &[Wallet]) {
        *WALLETS.lock().expect("test store lock") = wallets.to_vec();
    }
}

#[cfg(test)]
#[allow(dead_code)]
pub fn load() -> Vec<Wallet> {
    memory::load()
}

#[cfg(not(test))]
#[allow(dead_code)]
pub fn load() -> Vec<Wallet> {
    match path() {
        Some(path) => load_from(&path).unwrap_or_default(),
        None => Vec::new(),
    }
}

#[cfg(test)]
pub fn save(wallets: &[Wallet]) -> Result<(), io::Error> {
    memory::save(wallets);
    Ok(())
}

#[cfg(not(test))]
pub fn save(wallets: &[Wallet]) -> Result<(), io::Error> {
    match path() {
        Some(path) => save_to(&path, wallets),
        None => Err(io::Error::new(
            io::ErrorKind::NotFound,
            "no application data directory",
        )),
    }
}

fn load_from(path: &Path) -> Result<Vec<Wallet>, io::Error> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let stored: Vec<StoredWallet> = serde_json::from_str(&text)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    Ok(stored.into_iter().filter_map(wallet_from).collect())
}

fn save_to(path: &Path, wallets: &[Wallet]) -> Result<(), io::Error> {
    let stored: Vec<StoredWallet> = wallets.iter().map(wallet_to).collect();
    let text = serde_json::to_string_pretty(&stored)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    write_atomic(path, &text)
}

/// Writes a file beside its target and renames it into place, so a crash cannot leave half a
/// document. Shared with the preferences file.
pub(crate) fn write_atomic(path: &Path, text: &str) -> Result<(), io::Error> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    // Write beside the target and rename, so a crash cannot leave half a wallet list.
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let nonce = NEXT.fetch_add(1, Ordering::Relaxed);
    let temp = path.with_extension(format!("json.tmp-{}", nonce));
    fs::write(&temp, text)?;
    match fs::rename(&temp, path) {
        Ok(()) => Ok(()),
        Err(error) => {
            let _ = fs::remove_file(&temp);
            Err(error)
        }
    }
}

fn wallet_to(wallet: &Wallet) -> StoredWallet {
    StoredWallet {
        address: wallet.address.clone(),
        name: wallet.name.clone(),
        created_at: wallet.created_at,
        balances: wallet.balances.map(|value| value.to_string()),
        transfers: wallet
            .transfers
            .iter()
            .map(|transfer| StoredTransfer {
                hash: transfer.hash.clone(),
                counterparty: transfer.counterparty.clone(),
                asset: transfer.asset.index() as u8,
                amount: transfer.amount.to_string(),
                at: transfer.at,
                incoming: transfer.incoming,
            })
            .collect(),
    }
}

fn wallet_from(stored: StoredWallet) -> Option<Wallet> {
    if !crate::model::is_address(&stored.address) {
        return None;
    }
    let balances = [
        stored.balances[0].parse().unwrap_or(0),
        stored.balances[1].parse().unwrap_or(0),
        stored.balances[2].parse().unwrap_or(0),
    ];
    let transfers = stored
        .transfers
        .into_iter()
        .filter_map(|transfer| {
            let asset = match transfer.asset {
                0 => Asset::Pol,
                1 => Asset::Usdt,
                2 => Asset::Usdc,
                _ => return None,
            };
            Some(Transfer {
                hash: transfer.hash,
                counterparty: transfer.counterparty,
                asset,
                amount: transfer.amount.parse().ok()?,
                at: transfer.at,
                incoming: transfer.incoming,
            })
        })
        .collect();
    Some(Wallet {
        // Keys are stored in the vault under the lower-case address, so normalise on load.
        address: stored.address.to_ascii_lowercase(),
        name: stored.name,
        created_at: stored.created_at,
        balances,
        transfers,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path() -> PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        std::env::temp_dir().join(format!(
            "polygon-wallet-store-{}-{}.json",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ))
    }

    #[test]
    fn a_wallet_list_round_trips_without_key_material() {
        let path = temp_path();
        let wallet = Wallet {
            address: "0x7e5f4552091a69125d5dfcb7b8c2659029395bdf".into(),
            name: "Daily".into(),
            created_at: 123,
            balances: [1, 2, 3],
            transfers: vec![Transfer {
                hash: "0xabc".into(),
                counterparty: "0x1111111111111111111111111111111111111111".into(),
                asset: Asset::Usdc,
                amount: 4,
                at: 99,
                incoming: true,
            }],
        };
        save_to(&path, std::slice::from_ref(&wallet)).unwrap();
        let loaded = load_from(&path).unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].name, "Daily");
        assert_eq!(loaded[0].balances, [1, 2, 3]);
        assert_eq!(loaded[0].transfers.len(), 1);
        let text = fs::read_to_string(&path).unwrap();
        assert!(
            !text.contains("private"),
            "no key field in the store: {text}"
        );
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn a_missing_file_is_an_empty_list_and_a_broken_one_is_ignored_by_load() {
        let path = temp_path();
        assert!(load_from(&path).unwrap().is_empty());
        fs::write(&path, "not json").unwrap();
        assert!(load_from(&path).is_err());
        fs::remove_file(&path).unwrap();
    }
}
