//! Polygon access: balances, nonce, fees, activity and broadcast.
//!
//! `Chain` is the seam the UI talks to. `LiveChain` implements it with JSON-RPC and Blockscout;
//! tests use a small fake. Every method is blocking, so callers run it on a worker thread and
//! hand the result back through a channel; nothing here touches `State`.
//!
//! This file is the seam itself: the types and the `Chain` trait. `live` is the network client,
//! `activity` decodes the explorer and the RPC logs, `tx` builds the EIP-1559 transaction and
//! `fake` is the deterministic double tests install.

use std::fmt;

use crate::model::{Asset, Transfer};

mod activity;
#[cfg(test)]
mod fake;
mod live;
mod tx;

pub use live::LiveChain;
pub use tx::build_transfer;
#[cfg(test)]
pub use fake::FakeChain;

/// A native POL transfer costs about this much gas.
pub const NATIVE_GAS: u64 = 21_000;
/// An ERC-20 transfer costs more: the token contract call plus the balance update.
pub const TOKEN_GAS: u64 = 65_000;

/// The fee market the next transfer is priced against.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fees {
    pub base_fee: u128,
    pub priority_fee: u128,
    pub gas_price: u128,
}

impl Default for Fees {
    fn default() -> Self {
        // A sensible pre-fetch default, so the compose screen can show a fee before the first
        // refresh lands. 30 gwei is Polygon's usual legacy price.
        Self {
            base_fee: 0,
            priority_fee: 30_000_000_000,
            gas_price: 30_000_000_000,
        }
    }
}

impl Fees {
    /// The EIP-1559 cap: twice the base fee plus the tip, or the legacy price when the RPC did
    /// not report a base fee.
    pub fn max_fee(&self) -> u128 {
        if self.base_fee > 0 {
            self.base_fee
                .saturating_mul(2)
                .saturating_add(self.priority_fee)
        } else {
            self.gas_price
        }
    }

    pub fn max_priority_fee(&self) -> u128 {
        if self.priority_fee > 0 {
            self.priority_fee
        } else {
            self.gas_price / 2
        }
    }
}

/// One consistent read of an address: balances, the next nonce and current fees.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub balances: [u128; 3],
    pub nonce: u64,
    pub fees: Fees,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub success: bool,
}

/// One page of activity and where the next one starts, if the explorer has one.
///
/// Blockscout paginates with the `next_page_params` object it returns: the next request repeats
/// the same endpoint with those values as query parameters. The two endpoints (native
/// transactions and token transfers) paginate independently, so the cursor carries both.
#[derive(Clone, Debug, Default)]
pub struct ActivityPage {
    pub transfers: Vec<Transfer>,
    pub next: Option<ActivityCursor>,
}

/// An opaque resume point for [`Chain::activity`]. The UI clones it, never inspects it, and
/// keeps the previous one when a request fails so a retry asks for the same page.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ActivityCursor {
    pub transactions: Option<String>,
    pub token_transfers: Option<String>,
}

impl ActivityCursor {
    pub fn is_exhausted(&self) -> bool {
        self.transactions.is_none() && self.token_transfers.is_none()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChainError(pub String);

impl ChainError {
    fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for ChainError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ChainError {}

/// Everything the app needs from the chain. Blocking; run it off the UI thread.
pub trait Chain: Send + Sync {
    fn snapshot(&self, address: &str) -> Result<Snapshot, ChainError>;
    /// USDT and USDC for several addresses at once, for the wallet list's cards. One entry per
    /// address, in the same order; `None` is an address whose reads failed this time, so its
    /// card keeps the number already on screen. It is one JSON-RPC batch per call, which is why
    /// the list can refresh a whole screen for a round trip instead of one request per card.
    fn token_balances(&self, addresses: &[String]) -> Vec<Option<[u128; 2]>>;
    /// One page of transfers, newest first. `None` asks for the first page; pass the previous
    /// page's `next` cursor to load older transfers.
    fn activity(
        &self,
        address: &str,
        cursor: Option<&ActivityCursor>,
    ) -> Result<ActivityPage, ChainError>;
    /// The gas the transfer would use right now, from `eth_estimateGas`.
    fn estimate_gas(
        &self,
        from: &str,
        to: &str,
        asset: Asset,
        amount: u128,
    ) -> Result<u64, ChainError>;
    fn broadcast(&self, raw: &[u8]) -> Result<String, ChainError>;
    fn receipt(&self, hash: &str) -> Result<Option<Receipt>, ChainError>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use super::activity::*;

    use crate::model::Asset;

    #[test]
    fn quantities_parse_hex_and_rpc_errors_do_not() {
        assert_eq!(parse_quantity(&json!("0x0")), Some(0));
        assert_eq!(
            parse_quantity(&json!("0xde0b6b3a7640000")),
            Some(1_000_000_000_000_000_000)
        );
        assert_eq!(parse_quantity(&json!(42)), Some(42));
        assert_eq!(parse_quantity(&json!("nope")), None);
    }

    #[test]
    fn iso_timestamps_become_unix_milliseconds() {
        assert_eq!(parse_timestamp("1970-01-01T00:00:00Z"), 0);
        assert_eq!(
            parse_timestamp("2024-01-01T00:00:00.000000Z"),
            1_704_067_200_000
        );
    }

    #[test]
    fn blockscout_next_page_params_become_a_query_string() {
        let value = json!({
            "items": [],
            "next_page_params": {
                "block_number": 61_000_000,
                "index": 4,
                "items_count": 50
            }
        });
        assert_eq!(
            next_query(&value).as_deref(),
            Some("block_number=61000000&index=4&items_count=50")
        );
        assert_eq!(next_query(&json!({"items": []})), None);
    }

    #[test]
    fn activity_trims_and_orders_a_merged_page() {
        let transfer = |hash: &str, at: i64| Transfer {
            hash: hash.into(),
            counterparty: "0x1111111111111111111111111111111111111111".into(),
            asset: Asset::Pol,
            amount: 1,
            at,
            incoming: true,
            confirmed: Some(true),
        };
        let sorted = sort_activity(vec![
            transfer("0xaa", 1),
            transfer("0xbb", 3),
            transfer("0xaa", 1),
        ]);
        assert_eq!(sorted.len(), 2);
        assert_eq!(sorted[0].hash, "0xbb");
        assert_eq!(sorted[1].hash, "0xaa");
    }

    #[test]
    fn blockscout_activity_maps_to_transfers() {
        let me = "0x4d2a8f6c1b9e7305a8c4f2d61b9e0a3c7f5d8124";
        let value = json!({"items": [{
            "hash": "0xabc",
            "from": {"hash": "0x1111111111111111111111111111111111111111"},
            "to": {"hash": me},
            "value": "1000000000000000000",
            "timestamp": "2024-01-01T00:00:00.000000Z"
        }]});
        let transfers = parse_activity(&value, me);
        assert_eq!(transfers.len(), 1);
        assert!(transfers[0].incoming);
        assert_eq!(transfers[0].amount, 1_000_000_000_000_000_000);
        assert_eq!(transfers[0].asset, Asset::Pol);
        assert_eq!(transfers[0].confirmed, Some(true));
    }

    #[test]
    fn a_reverted_transaction_is_not_a_transfer() {
        let me = "0x4d2a8f6c1b9e7305a8c4f2d61b9e0a3c7f5d8124";
        let item = |hash: &str, status: &str| {
            json!({
                "hash": hash,
                "status": status,
                "from": {"hash": "0x1111111111111111111111111111111111111111"},
                "to": {"hash": me},
                "value": "1000",
                "timestamp": "2024-01-01T00:00:00.000000Z"
            })
        };
        let value = json!({"items": [item("0xbad", "error"), item("0xok", "ok")]});
        let transfers = parse_activity(&value, me);
        assert_eq!(transfers.len(), 1);
        assert_eq!(transfers[0].hash, "0xok");
    }

    #[test]
    #[ignore = "touches the public Polygon RPC"]
    fn live_token_balances_answer_for_several_addresses_at_once() {
        // One batch for two addresses, then each token read again on its own: the batch must
        // answer in the caller's order, with USDT first and USDC second, which is the part a
        // unit test cannot prove.
        use crate::evm;
        let chain = LiveChain::new();
        let address = "0x1f8b4c2d7e6a9035bd41c8f70e29a6b35d8c4e17";
        let addresses = vec![address.to_string(), "0x0000000000000000000000000000000000000001".to_string()];
        let balances = chain.token_balances(&addresses);
        assert_eq!(balances.len(), addresses.len(), "one entry per address");
        let [usdt, usdc] = balances[0].expect("a funded account answered both tokens");
        let of = |contract: &str| {
            let to = evm::address_bytes(contract).expect("a token contract literal");
            let holder = evm::address_bytes(address).expect("the test address");
            let call = json!([
                {"to": evm::hex_encode(&to), "data": evm::hex_encode(&evm::erc20_balance_of(&holder))},
                "latest"
            ]);
            parse_quantity(&chain.rpc_call("eth_call", call).expect("a live eth_call"))
                .expect("a quantity")
        };
        assert_eq!(usdt, of(evm::USDT), "the first slot is USDT");
        assert_eq!(usdc, of(evm::USDC), "the second slot is USDC");
    }

    #[test]
    #[ignore = "touches the public Polygon RPC and Blockscout"]
    fn live_polygon_read_works() {
        let chain = LiveChain::new();
        let snapshot = chain
            .snapshot("0x1f8b4c2d7e6a9035bd41c8f70e29a6b35d8c4e17")
            .expect("a live Polygon snapshot");
        assert!(snapshot.fees.max_fee() > 0);
        chain
            .activity("0x1f8b4c2d7e6a9035bd41c8f70e29a6b35d8c4e17", None)
            .expect("activity falls back to recent token logs");
    }

    #[test]
    fn a_transfer_builds_a_signed_ready_eip1559_transaction() {
        let tx = build_transfer(
            "0x4d2a8f6c1b9e7305a8c4f2d61b9e0a3c7f5d8124",
            "0x1111111111111111111111111111111111111111",
            Asset::Usdc,
            1_250_000_000,
            9,
            Fees::default(),
            65_000,
        )
        .unwrap();
        assert_eq!(tx.chain_id, 137);
        assert_eq!(tx.nonce, 9);
        assert_eq!(tx.data[..4], [0xa9, 0x05, 0x9c, 0xbb]);
    }
}
