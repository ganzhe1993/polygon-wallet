//! The wallet profile codec: the part of a wallet row that is not the key.
//!
//! A row in the cloud database holds two independently sealed records. The key record is 32
//! secret bytes; this file is the other one, a JSON profile with the name, the creation time and
//! the cached balances/activity. It is sealed too, so the database never shows a wallet label to
//! anyone who holds only the API token.
//!
//! No key material is ever part of a profile. This module also owns the app's data directory and
//! the atomic-write helper the preferences file uses.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::model::{Asset, Transfer, Wallet};

/// The JSON that goes into the profile slot. Field names are local to this encryption envelope,
/// so they can change with the code: no other wallet reads it.
#[derive(Serialize, Deserialize)]
struct Profile {
    name: String,
    created_at: i64,
    /// Ascending list position. A missing field (a row written before ordering existed, or by
    /// an older build) falls back to `0` and the list tie-breaks by address, which is the
    /// order the cloud returned before this field.
    #[serde(default)]
    order: i64,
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
    #[serde(default)]
    confirmed: Option<bool>,
}

/// The app's own data directory: `~/.local/share/polygon-wallet` on Linux, the platform
/// equivalent elsewhere. Only non-secret preferences live here now; wallet records are in the
/// cloud.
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

/// The profile half of a wallet row, ready to be sealed.
pub fn encode(wallet: &Wallet) -> String {
    let profile = Profile {
        name: wallet.name.clone(),
        created_at: wallet.created_at,
        order: wallet.order,
        balances: wallet.balances.map(|value| value.to_string()),
        transfers: wallet.transfers.iter().map(transfer_to).collect(),
    };
    serde_json::to_string(&profile).unwrap_or_default()
}

/// Rebuilds a wallet from its address and the opened profile. An unreadable profile is dropped
/// rather than drawn as half a wallet: the key record is still intact, so the address can be
/// recovered with a fresh profile.
pub fn decode(address: &str, text: &str) -> Option<Wallet> {
    if !crate::model::is_address(address) {
        return None;
    }
    let profile: Profile = serde_json::from_str(text).ok()?;
    let balances = [
        profile.balances[0].parse().unwrap_or(0),
        profile.balances[1].parse().unwrap_or(0),
        profile.balances[2].parse().unwrap_or(0),
    ];
    let transfers = profile
        .transfers
        .into_iter()
        .filter_map(transfer_from)
        .collect();
    Some(Wallet {
        // Keys are stored under the lower-case address, so normalise on the way in.
        address: address.to_ascii_lowercase(),
        name: profile.name,
        created_at: profile.created_at,
        order: profile.order,
        balances,
        transfers,
    })
}

/// Writes a file beside its target and renames it into place, so a crash cannot leave half a
/// document. Used by the preferences file.
pub(crate) fn write_atomic(path: &Path, text: &str) -> Result<(), io::Error> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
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

fn transfer_to(transfer: &Transfer) -> StoredTransfer {
    StoredTransfer {
        hash: transfer.hash.clone(),
        counterparty: transfer.counterparty.clone(),
        asset: transfer.asset.index() as u8,
        amount: transfer.amount.to_string(),
        at: transfer.at,
        incoming: transfer.incoming,
        confirmed: transfer.confirmed,
    }
}

fn transfer_from(stored: StoredTransfer) -> Option<Transfer> {
    let asset = match stored.asset {
        0 => Asset::Pol,
        1 => Asset::Usdt,
        2 => Asset::Usdc,
        _ => return None,
    };
    Some(Transfer {
        hash: stored.hash,
        counterparty: stored.counterparty,
        asset,
        amount: stored.amount.parse().ok()?,
        at: stored.at,
        incoming: stored.incoming,
        confirmed: stored.confirmed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wallet() -> Wallet {
        Wallet {
            address: "0x7e5f4552091a69125d5dfcb7b8c2659029395bdf".into(),
            name: "Daily".into(),
            created_at: 123,
            order: 7,
            balances: [1, 2, 3],
            transfers: vec![Transfer {
                hash: "0xabc".into(),
                counterparty: "0x1111111111111111111111111111111111111111".into(),
                asset: Asset::Usdc,
                amount: 4,
                at: 99,
                incoming: true,
                confirmed: Some(true),
            }],
        }
    }

    #[test]
    fn a_profile_round_trips_without_key_material() {
        let source = wallet();
        let json = encode(&source);
        assert!(!json.contains("private"), "no key field in the profile: {json}");
        let loaded = decode(&source.address, &json).expect("profile decodes");
        assert_eq!(loaded.name, "Daily");
        assert_eq!(loaded.order, 7, "the list position round-trips");
        assert_eq!(loaded.balances, [1, 2, 3]);
        assert_eq!(loaded.transfers.len(), 1);
        assert_eq!(loaded.transfers[0].confirmed, Some(true));
        assert_eq!(loaded.address, source.address);
    }

    #[test]
    fn a_broken_or_foreign_profile_is_dropped() {
        assert!(decode("0xnot-an-address", "{}").is_none());
        assert!(decode(&wallet().address, "not json").is_none());
    }
}