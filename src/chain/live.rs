//! The real Polygon client: JSON-RPC across the public endpoints, Blockscout for activity, and
//! the recent-log fallback when the explorer cannot answer.

use std::time::Duration;

use serde_json::{Value, json};

use crate::evm;
use crate::model::{Asset, Transfer};

use super::activity::{
    next_query, page_path, parse_activity, parse_quantity, parse_token_activity, sort_activity,
};
use super::{ActivityCursor, ActivityPage, Chain, ChainError, Fees, Receipt, Snapshot};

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
