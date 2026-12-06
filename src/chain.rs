//! Polygon access: balances, nonce, fees, activity and broadcast.
//!
//! `Chain` is the seam the UI talks to. `LiveChain` implements it with JSON-RPC and Blockscout;
//! tests use a small fake. Every method is blocking, so callers run it on a worker thread and
//! hand the result back through a channel; nothing here touches `State`.

use std::fmt;
use std::time::Duration;

use serde_json::{Value, json};

use crate::evm::{self, Eip1559Tx};
use crate::model::{Asset, Transfer};

/// Public Polygon PoS RPC endpoints, tried in order. The first that answers wins.
///
/// Every entry was checked to answer both a single call and the batch `snapshot` sends
/// (`eth_getBalance` + `balanceOf` calls) on 2026-12-07. `polygon-rpc.com` (401, API key
/// disabled) and `1rpc.io/matic` (discontinued) were dropped rather than kept as extra
/// round trips on every failed call.
const RPC_URLS: &[&str] = &[
    "https://polygon-bor-rpc.publicnode.com",
    "https://rpc-mainnet.matic.quiknode.pro",
    "https://polygon.gateway.tenderly.co",
    "https://gateway.tenderly.co/public/polygon",
    "https://poly.api.pocket.network",
    "https://polygon.drpc.org",
];

/// Blockscout's public Explorer API, used for activity because a plain node has no address index.
const BLOCKSCOUT: &str = "https://polygon.blockscout.com/api/v2";

/// keccak256("Transfer(address,address,uint256)"), the ERC-20 transfer topic.
const TRANSFER_TOPIC: &str = "0xddf252ad1be2c89b69c2b068fc378daa952ba7f163c4a11628f55a4df523b3ef";

/// How far back the log fallback looks when no explorer is reachable (~2.2 hours on Polygon).
const LOG_WINDOW: u128 = 4_000;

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

/// The real Polygon client.
pub struct LiveChain {
    agent: ureq::Agent,
    rpc: Vec<&'static str>,
    explorer: &'static str,
}

impl Default for LiveChain {
    fn default() -> Self {
        Self::new()
    }
}

impl LiveChain {
    pub fn new() -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(12)))
            .build()
            .new_agent();
        Self {
            agent,
            rpc: RPC_URLS.to_vec(),
            explorer: BLOCKSCOUT,
        }
    }

    fn post(&self, url: &str, body: &Value) -> Result<Value, ChainError> {
        let mut response = self
            .agent
            .post(url)
            .header("content-type", "application/json")
            .header("accept", "application/json")
            .send_json(body)
            .map_err(|error| ChainError::new(format!("{}: {error}", url)))?;
        response
            .body_mut()
            .read_json()
            .map_err(|error| ChainError::new(format!("{}: {error}", url)))
    }

    fn get(&self, url: &str) -> Result<Value, ChainError> {
        let mut response = self
            .agent
            .get(url)
            .header("accept", "application/json")
            .call()
            .map_err(|error| ChainError::new(format!("{url}: {error}")))?;
        response
            .body_mut()
            .read_json()
            .map_err(|error| ChainError::new(format!("{url}: {error}")))
    }

    /// One JSON-RPC call, across the endpoint list.
    fn rpc_call(&self, method: &str, params: Value) -> Result<Value, ChainError> {
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
        let mut last = ChainError::new("no Polygon RPC endpoint configured");
        for url in &self.rpc {
            match self.post(url, &body) {
                Ok(value) => {
                    if let Some(error) = value.get("error") {
                        last = ChainError::new(format!("{method}: {error}"));
                        continue;
                    }
                    return value
                        .get("result")
                        .cloned()
                        .ok_or_else(|| ChainError::new(format!("{method}: no result")));
                }
                Err(error) => last = error,
            }
        }
        Err(last)
    }

    /// A batch of JSON-RPC calls, across the endpoint list. Each slot is the call's `result` or
    /// the error message for that one call.
    fn rpc_batch(
        &self,
        calls: Vec<(u64, &'static str, Value)>,
    ) -> Result<Vec<Result<Value, String>>, ChainError> {
        let body = Value::Array(
            calls
                .iter()
                .map(|(id, method, params)| {
                    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
                })
                .collect(),
        );
        let mut last = ChainError::new("no Polygon RPC endpoint configured");
        for url in &self.rpc {
            match self.post(url, &body) {
                Ok(value) => {
                    let Some(items) = value.as_array() else {
                        last = ChainError::new("batch response was not an array");
                        continue;
                    };
                    let mut out: Vec<Result<Value, String>> =
                        vec![Err("missing batch response".to_string()); calls.len()];
                    for item in items {
                        let Some(id) = item.get("id").and_then(Value::as_u64) else {
                            continue;
                        };
                        if let Some(index) = calls.iter().position(|(call_id, _, _)| *call_id == id)
                        {
                            out[index] = match item.get("result") {
                                Some(result) => Ok(result.clone()),
                                None => Err(item
                                    .get("error")
                                    .map(|error| error.to_string())
                                    .unwrap_or_else(|| "unknown RPC error".to_string())),
                            };
                        }
                    }
                    return Ok(out);
                }
                Err(error) => last = error,
            }
        }
        Err(last)
    }

    fn activity_path(&self, path: &str) -> Result<Value, ChainError> {
        let value = self.get(&format!("{}{path}", self.explorer))?;
        if value.is_object() {
            Ok(value)
        } else {
            Err(ChainError::new("activity response was not an object"))
        }
    }

    /// The fallback when no explorer is reachable: recent ERC-20 Transfer logs over JSON-RPC.
    /// It cannot see native POL transfers, so the app keeps those locally as well.
    fn recent_token_activity(&self, address: &str) -> Result<Vec<Transfer>, ChainError> {
        let latest = self.rpc_call("eth_blockNumber", json!([]))?;
        let latest = parse_quantity(&latest)
            .ok_or_else(|| ChainError::new("block number was not a quantity"))?;
        let from = latest.saturating_sub(LOG_WINDOW);
        let hex = address.to_ascii_lowercase();
        let padded = format!("0x000000000000000000000000{}", &hex[2..]);
        let mut transfers = Vec::new();
        let mut blocks = std::collections::HashMap::new();
        for contract in [evm::USDT, evm::USDC] {
            let asset = if contract == evm::USDT {
                Asset::Usdt
            } else {
                Asset::Usdc
            };
            for incoming in [true, false] {
                let topics = if incoming {
                    json!([TRANSFER_TOPIC, Value::Null, padded.clone()])
                } else {
                    json!([TRANSFER_TOPIC, padded.clone(), Value::Null])
                };
                let filter = json!([{
                    "fromBlock": format!("0x{:x}", from),
                    "toBlock": "latest",
                    "address": contract,
                    "topics": topics,
                }]);
                let Ok(value) = self.rpc_call("eth_getLogs", filter) else {
                    continue;
                };
                let Some(logs) = value.as_array() else {
                    continue;
                };
                for log in logs {
                    let Some(topics) = log.get("topics").and_then(Value::as_array) else {
                        continue;
                    };
                    let topic_address = |index: usize| -> Option<String> {
                        let topic = topics.get(index)?.as_str()?;
                        if topic.len() < 42 {
                            return None;
                        }
                        Some(format!("0x{}", &topic[topic.len() - 40..]))
                    };
                    let (Some(source), Some(destination)) = (topic_address(1), topic_address(2))
                    else {
                        continue;
                    };
                    let Some(amount) = log
                        .get("data")
                        .and_then(Value::as_str)
                        .and_then(|data| parse_quantity(&Value::String(data.to_string())))
                    else {
                        continue;
                    };
                    if amount == 0 {
                        continue;
                    }
                    let Some(hash) = log.get("transactionHash").and_then(Value::as_str) else {
                        continue;
                    };
                    let block = log
                        .get("blockNumber")
                        .and_then(Value::as_str)
                        .and_then(|value| {
                            u64::from_str_radix(value.trim_start_matches("0x"), 16).ok()
                        })
                        .unwrap_or(0);
                    let at = if blocks.len() < 16 || blocks.contains_key(&block) {
                        *blocks
                            .entry(block)
                            .or_insert_with(|| self.block_time(block))
                    } else {
                        // A busy address can have dozens of distinct blocks; stop spending RPC
                        // calls on timestamps and let the relative label be approximate.
                        let now = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_millis() as i64)
                            .unwrap_or(0);
                        now
                    };
                    transfers.push(Transfer {
                        hash: hash.to_string(),
                        counterparty: if incoming { source } else { destination },
                        asset,
                        amount,
                        at,
                        incoming,
                        confirmed: Some(true),
                    });
                }
            }
        }
        Ok(transfers)
    }

    fn block_time(&self, block: u64) -> i64 {
        self.rpc_call(
            "eth_getBlockByNumber",
            json!([format!("0x{block:x}"), false]),
        )
        .ok()
        .and_then(|value| value.get("timestamp").and_then(parse_quantity))
        .map(|seconds| (seconds as i64) * 1_000)
        .unwrap_or_else(|| {
            use std::time::{SystemTime, UNIX_EPOCH};
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0)
        })
    }
}

impl Chain for LiveChain {
    fn snapshot(&self, address: &str) -> Result<Snapshot, ChainError> {
        let to = evm::address_bytes(address)
            .ok_or_else(|| ChainError::new("not a valid Polygon address"))?;
        let usdt = evm::address_bytes(evm::USDT).expect("USDT contract literal");
        let usdc = evm::address_bytes(evm::USDC).expect("USDC contract literal");
        let call = |to: [u8; 20], data: Vec<u8>| json!([{"to": evm::hex_encode(&to), "data": evm::hex_encode(&data)}, "latest"]);
        let calls = vec![
            (1, "eth_getBalance", json!([address, "latest"])),
            (2, "eth_call", call(usdt, evm::erc20_balance_of(&to))),
            (3, "eth_call", call(usdc, evm::erc20_balance_of(&to))),
            (4, "eth_getTransactionCount", json!([address, "latest"])),
            (5, "eth_gasPrice", json!([])),
            (6, "eth_getBlockByNumber", json!(["latest", false])),
            (7, "eth_maxPriorityFeePerGas", json!([])),
        ];
        let results = self.rpc_batch(calls)?;
        let pol = results[0]
            .as_ref()
            .map_err(|error| ChainError::new(format!("balance: {error}")))
            .and_then(|value| {
                parse_quantity(value).ok_or_else(|| ChainError::new("balance was not a quantity"))
            })?;
        let usdt_balance = results[1]
            .as_ref()
            .ok()
            .and_then(parse_quantity)
            .unwrap_or(0);
        let usdc_balance = results[2]
            .as_ref()
            .ok()
            .and_then(parse_quantity)
            .unwrap_or(0);
        let nonce = results[3]
            .as_ref()
            .map_err(|error| ChainError::new(format!("nonce: {error}")))
            .and_then(|value| {
                parse_quantity(value).ok_or_else(|| ChainError::new("nonce was not a quantity"))
            })? as u64;
        let gas_price = results[4]
            .as_ref()
            .ok()
            .and_then(parse_quantity)
            .unwrap_or(30_000_000_000);
        let base_fee = results[5]
            .as_ref()
            .ok()
            .and_then(|block| block.get("baseFeePerGas"))
            .and_then(parse_quantity)
            .unwrap_or(0);
        let priority_fee = results[6]
            .as_ref()
            .ok()
            .and_then(parse_quantity)
            .unwrap_or_else(|| (gas_price / 2).max(1_000_000_000));
        Ok(Snapshot {
            balances: [pol, usdt_balance, usdc_balance],
            nonce,
            fees: Fees {
                base_fee,
                priority_fee,
                gas_price,
            },
        })
    }

    fn activity(
        &self,
        address: &str,
        cursor: Option<&ActivityCursor>,
    ) -> Result<ActivityPage, ChainError> {
        let first = cursor.is_none();
        // The first page asks both endpoints; later pages follow each endpoint's own cursor.
        let transactions = match cursor {
            None => Some("filter=to%20%7C%20from".to_string()),
            Some(cursor) => cursor.transactions.clone(),
        };
        let tokens = match cursor {
            None => Some(String::new()),
            Some(cursor) => cursor.token_transfers.clone(),
        };

        let mut transfers = Vec::new();
        let mut next = ActivityCursor::default();
        let mut requested = 0usize;
        let mut answered = 0usize;
        let mut last_error = None;

        if let Some(query) = transactions {
            requested += 1;
            let path = page_path(address, "transactions", &query);
            match self.activity_path(&path) {
                Ok(value) => {
                    answered += 1;
                    transfers.extend(parse_activity(&value, address));
                    next.transactions = next_query(&value);
                }
                Err(error) => {
                    next.transactions = cursor.and_then(|cursor| cursor.transactions.clone());
                    last_error = Some(error);
                }
            }
        }
        if let Some(query) = tokens {
            requested += 1;
            let path = page_path(address, "token-transfers", &query);
            match self.activity_path(&path) {
                Ok(value) => {
                    answered += 1;
                    transfers.extend(parse_token_activity(&value, address));
                    next.token_transfers = next_query(&value);
                }
                Err(error) => {
                    next.token_transfers = cursor.and_then(|cursor| cursor.token_transfers.clone());
                    last_error = Some(error);
                }
            }
        }

        if first && answered == 0 {
            // No explorer page answered: the RPC log fallback is still better than nothing. It
            // has no cursor, so this is a single page that ends here.
            let transfers = self.recent_token_activity(address)?;
            return Ok(ActivityPage {
                transfers: sort_activity(transfers),
                next: None,
            });
        }
        if !first && requested > 0 && answered == 0 {
            // Keep the caller's cursor (it only advances on a page it actually received) so a
            // retry asks for the same page.
            return Err(last_error.unwrap_or_else(|| ChainError::new("activity request failed")));
        }

        Ok(ActivityPage {
            transfers: sort_activity(transfers),
            next: (!next.is_exhausted()).then_some(next),
        })
    }

    fn estimate_gas(
        &self,
        from: &str,
        to: &str,
        asset: Asset,
        amount: u128,
    ) -> Result<u64, ChainError> {
        let recipient =
            evm::address_bytes(to).ok_or_else(|| ChainError::new("not a valid recipient"))?;
        let (target, value, data) = if asset.is_native() {
            (recipient, amount, Vec::new())
        } else {
            let contract = asset
                .contract()
                .and_then(evm::address_bytes)
                .ok_or_else(|| ChainError::new("asset has no Polygon contract"))?;
            (contract, 0, evm::erc20_transfer(&recipient, amount))
        };
        let mut call = json!({
            "from": from,
            "to": evm::hex_encode(&target),
            "data": evm::hex_encode(&data),
        });
        if value > 0 {
            call["value"] = json!(format!("0x{value:x}"));
        }
        let result = self.rpc_call("eth_estimateGas", json!([call]))?;
        let gas = parse_quantity(&result)
            .ok_or_else(|| ChainError::new("gas estimate was not a quantity"))?;
        u64::try_from(gas).map_err(|_| ChainError::new("gas estimate is out of range"))
    }

    fn broadcast(&self, raw: &[u8]) -> Result<String, ChainError> {
        let result = self.rpc_call("eth_sendRawTransaction", json!([evm::hex_encode(raw)]))?;
        let hash = result
            .as_str()
            .ok_or_else(|| ChainError::new("broadcast returned no hash"))?;
        if !hash.starts_with("0x") || hash.len() != 66 {
            return Err(ChainError::new("broadcast returned a malformed hash"));
        }
        Ok(hash.to_string())
    }

    fn receipt(&self, hash: &str) -> Result<Option<Receipt>, ChainError> {
        let result = self.rpc_call("eth_getTransactionReceipt", json!([hash]))?;
        if result.is_null() {
            return Ok(None);
        }
        let status = result
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("0x0");
        Ok(Some(Receipt {
            success: status != "0x0",
        }))
    }
}

/// Parses a JSON-RPC quantity (`0x1a`) or a decimal string into a u128.
pub fn parse_quantity(value: &Value) -> Option<u128> {
    if let Some(text) = value.as_str() {
        let text = text
            .strip_prefix("0x")
            .or_else(|| text.strip_prefix("0X"))?;
        if text.is_empty() {
            return Some(0);
        }
        return u128::from_str_radix(text, 16).ok();
    }
    value.as_u64().map(u128::from)
}

/// Builds a Blockscout address endpoint URL path with an optional query string.
fn page_path(address: &str, endpoint: &str, query: &str) -> String {
    if query.is_empty() {
        format!("/addresses/{address}/{endpoint}")
    } else {
        format!("/addresses/{address}/{endpoint}?{query}")
    }
}

/// Turns Blockscout's `next_page_params` into the query string for the next page.
fn next_query(value: &Value) -> Option<String> {
    let params = value.get("next_page_params")?.as_object()?;
    let mut parts = Vec::new();
    for (key, value) in params {
        let text = match value {
            Value::String(text) if !text.is_empty() => text.clone(),
            Value::Number(number) => number.to_string(),
            Value::Bool(flag) => flag.to_string(),
            _ => continue,
        };
        parts.push(format!("{key}={}", encode_query_value(&text)));
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("&"))
    }
}

/// Percent-encodes a query value; the keys Blockscout returns are plain identifiers.
fn encode_query_value(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Newest first, with a transfer that both explorer endpoints report once.
fn sort_activity(mut transfers: Vec<Transfer>) -> Vec<Transfer> {
    transfers.sort_by_key(|transfer| std::cmp::Reverse(transfer.at));
    transfers.dedup_by(|a, b| {
        a.hash.eq_ignore_ascii_case(&b.hash) && a.asset == b.asset && a.incoming == b.incoming
    });
    transfers
}

fn parse_activity(value: &Value, address: &str) -> Vec<Transfer> {
    let Some(items) = value.get("items").and_then(Value::as_array) else {
        return Vec::new();
    };
    let me = address.to_ascii_lowercase();
    items
        .iter()
        .filter_map(|item| {
            // A reverted transaction is on chain but moved nothing; it is not a transfer.
            if item
                .get("status")
                .and_then(Value::as_str)
                .is_some_and(|status| status != "ok")
            {
                return None;
            }
            let hash = item.get("hash")?.as_str()?.to_string();
            let from = item
                .get("from")?
                .get("hash")?
                .as_str()?
                .to_ascii_lowercase();
            let to = item.get("to")?.get("hash")?.as_str()?.to_ascii_lowercase();
            let amount = item
                .get("value")
                .and_then(Value::as_str)
                .and_then(|v| v.parse::<u128>().ok())?;
            if amount == 0 {
                return None;
            }
            let incoming = to == me;
            let counterparty = if incoming { from } else { to };
            Some(Transfer {
                hash,
                counterparty,
                asset: Asset::Pol,
                amount,
                at: item
                    .get("timestamp")
                    .and_then(Value::as_str)
                    .map(parse_timestamp)
                    .unwrap_or(0),
                incoming,
                confirmed: Some(true),
            })
        })
        .collect()
}

fn parse_token_activity(value: &Value, address: &str) -> Vec<Transfer> {
    let Some(items) = value.get("items").and_then(Value::as_array) else {
        return Vec::new();
    };
    let me = address.to_ascii_lowercase();
    items
        .iter()
        .filter_map(|item| {
            let hash = item.get("transaction_hash")?.as_str()?.to_string();
            let from = item
                .get("from")?
                .get("hash")?
                .as_str()?
                .to_ascii_lowercase();
            let to = item.get("to")?.get("hash")?.as_str()?.to_ascii_lowercase();
            let token = item.get("token")?;
            let contract = token.get("address")?.as_str()?.to_ascii_lowercase();
            let asset = if contract == evm::USDT {
                Asset::Usdt
            } else if contract == evm::USDC {
                Asset::Usdc
            } else {
                return None;
            };
            let amount = item
                .get("total")
                .and_then(|total| total.get("value"))
                .and_then(Value::as_str)
                .and_then(|v| v.parse::<u128>().ok())?;
            if amount == 0 {
                return None;
            }
            let incoming = to == me;
            let counterparty = if incoming { from } else { to };
            Some(Transfer {
                hash,
                counterparty,
                asset,
                amount,
                at: item
                    .get("timestamp")
                    .and_then(Value::as_str)
                    .map(parse_timestamp)
                    .unwrap_or(0),
                incoming,
                confirmed: Some(true),
            })
        })
        .collect()
}

/// Parses Blockscout's ISO 8601 timestamps (`2026-12-05T12:34:56.000000Z`) to Unix ms.
pub fn parse_timestamp(value: &str) -> i64 {
    let bytes = value.as_bytes();
    if bytes.len() < 19 {
        return 0;
    }
    let number = |range: std::ops::Range<usize>| -> i64 {
        value
            .get(range)
            .and_then(|part| part.parse::<i64>().ok())
            .unwrap_or(0)
    };
    let (year, month, day) = (number(0..4), number(5..7), number(8..10));
    let (hour, minute, second) = (number(11..13), number(14..16), number(17..19));
    (days_from_civil(year, month, day) * 86_400 + hour * 3_600 + minute * 60 + second) * 1_000
}

/// Days since 1970-01-01 for a proleptic Gregorian date. Howard Hinnant's algorithm.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let month = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * month + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// A deterministic chain for unit tests: configurable snapshot, broadcast and receipt.
#[cfg(test)]
pub struct FakeChain {
    pub snapshot: Snapshot,
    pub broadcast_ok: bool,
    pub receipt: Option<bool>,
    pub activity: Vec<Transfer>,
    /// When set, `activity` serves `activity` in pages of this size with a resume cursor.
    pub activity_page_size: Option<usize>,
    /// Overrides the estimate; `None` answers with the operation's fixed gas constant.
    pub gas_estimate: Option<u64>,
    /// Makes the estimate call fail, so the caller's fallback is exercised.
    pub estimate_fails: bool,
}

#[cfg(test)]
impl Default for FakeChain {
    fn default() -> Self {
        Self {
            snapshot: Snapshot {
                balances: [0; 3],
                nonce: 3,
                fees: Fees {
                    base_fee: 30_000_000_000,
                    priority_fee: 30_000_000_000,
                    gas_price: 30_000_000_000,
                },
            },
            broadcast_ok: true,
            receipt: Some(true),
            activity: Vec::new(),
            activity_page_size: None,
            gas_estimate: None,
            estimate_fails: false,
        }
    }
}

#[cfg(test)]
impl Chain for FakeChain {
    fn snapshot(&self, _address: &str) -> Result<Snapshot, ChainError> {
        Ok(self.snapshot.clone())
    }

    fn activity(
        &self,
        _address: &str,
        cursor: Option<&ActivityCursor>,
    ) -> Result<ActivityPage, ChainError> {
        let len = self.activity.len();
        let start = cursor
            .and_then(|cursor| cursor.transactions.as_deref())
            .and_then(|offset| offset.parse::<usize>().ok())
            .unwrap_or(0)
            .min(len);
        let size = self.activity_page_size.unwrap_or(len.max(1));
        let end = start.saturating_add(size).min(len);
        let next = (end < len).then(|| ActivityCursor {
            transactions: Some(end.to_string()),
            token_transfers: None,
        });
        Ok(ActivityPage {
            transfers: self.activity[start..end].to_vec(),
            next,
        })
    }

    fn estimate_gas(
        &self,
        _from: &str,
        _to: &str,
        asset: Asset,
        _amount: u128,
    ) -> Result<u64, ChainError> {
        if self.estimate_fails {
            return Err(ChainError::new("gas estimate refused"));
        }
        Ok(self.gas_estimate.unwrap_or(if asset.is_native() {
            crate::app::NATIVE_GAS
        } else {
            crate::app::TOKEN_GAS
        }))
    }

    fn broadcast(&self, _raw: &[u8]) -> Result<String, ChainError> {
        if self.broadcast_ok {
            Ok("0x1111111111111111111111111111111111111111111111111111111111111111".to_string())
        } else {
            Err(ChainError::new("fake broadcast failed"))
        }
    }

    fn receipt(&self, _hash: &str) -> Result<Option<Receipt>, ChainError> {
        Ok(self.receipt.map(|success| Receipt { success }))
    }
}

/// Builds the EIP-1559 transaction for a transfer, without signing it.
pub fn build_transfer(
    from: &str,
    to: &str,
    asset: Asset,
    amount: u128,
    nonce: u64,
    fees: Fees,
    gas_limit: u64,
) -> Result<Eip1559Tx, ChainError> {
    let _ = from;
    let recipient =
        evm::address_bytes(to).ok_or_else(|| ChainError::new("not a valid recipient address"))?;
    let (to, value, data) = if asset.is_native() {
        (recipient, amount, Vec::new())
    } else {
        let contract = asset
            .contract()
            .and_then(evm::address_bytes)
            .ok_or_else(|| ChainError::new("asset has no Polygon contract"))?;
        (contract, 0, evm::erc20_transfer(&recipient, amount))
    };
    Ok(Eip1559Tx {
        chain_id: evm::CHAIN_ID,
        nonce,
        max_priority_fee_per_gas: fees.max_priority_fee(),
        max_fee_per_gas: fees.max_fee(),
        gas_limit,
        to,
        value,
        data,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
