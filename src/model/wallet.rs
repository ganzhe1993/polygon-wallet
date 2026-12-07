//! The public wallet record: one address, its name, cached balances and recent activity.
//! No key material lives here.

use super::Asset;
use super::text::short_address;

// ----------------------------------------------------------------- wallets

/// One transfer in or out of the wallet, as the home screen lists it.
#[derive(Clone, Debug)]
pub struct Transfer {
    pub hash: String,
    pub counterparty: String,
    pub asset: Asset,
    /// Raw base units of `asset`.
    pub amount: u128,
    pub at: i64,
    pub incoming: bool,
    /// Whether the chain has confirmed this transfer. Explorer pages only return mined
    /// transfers, so they are `Some(true)`; our own broadcast is inserted as `None` until its
    /// receipt arrives. A reverted transfer is removed, never stored as `Some(false)`.
    pub confirmed: Option<bool>,
}

/// One single-signature account on Polygon mainnet.
///
/// The address is the account: it is the EOA derived from the key in the system vault. There is
/// no contract, no owner list and no threshold, and no key material is stored here.
#[derive(Clone, Debug)]
pub struct Wallet {
    /// `0x` + 40 hex — the account address and the wallet's id.
    pub address: String,
    pub name: String,
    pub created_at: i64,
    /// The manual position in the wallet list, ascending. A drag or the move-to-top shortcut
    /// rewrites the ranks of the rows it shifts; it is a list position, never a pin.
    pub order: i64,
    /// Raw base units in `Asset::ALL` order.
    pub balances: [u128; 3],
    pub transfers: Vec<Transfer>,
}

impl Wallet {
    pub fn balance(&self, asset: Asset) -> u128 {
        self.balances[asset.index()]
    }

    /// The address in the shortened form a row shows: `0xdecf…7498`.
    pub fn short_address(&self) -> String {
        short_address(&self.address)
    }

    /// Whether this wallet is a hit for the list's search box: a case-insensitive substring of
    /// its name or address. An empty query matches every wallet.
    pub fn matches(&self, query: &str) -> bool {
        let query = query.trim().to_lowercase();
        query.is_empty()
            || self.name.to_lowercase().contains(&query)
            || self.address.to_lowercase().contains(&query)
    }
}
