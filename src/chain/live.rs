//! The real Polygon client: JSON-RPC across the public endpoints, Blockscout for activity, and
//! the recent-log fallback when the explorer cannot answer.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use serde_json::{Value, json};

use crate::evm;
use crate::model::Asset;

use super::activity::parse_quantity;
use super::{ActivityCursor, ActivityPage, Chain, ChainError, Fees, Receipt, Snapshot};

/// Public Polygon PoS RPC endpoints, rotated per request: a request starts at the next entry and
/// falls back through the rest of the list.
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

/// The slot order one request uses: the rotation's current slot, then the rest in list order.
///
/// Every request advances the cursor, so a rate-limited or unreachable node costs one request
/// in six instead of every request. The rest of the list still follows, so a single refusal
/// gets an answer instead of failing the caller. Nothing remembers which endpoint answered:
/// that "memory" is what a round robin is meant to replace.
fn rotation(start: usize, len: usize) -> impl Iterator<Item = usize> {
    (0..len).map(move |step| start.wrapping_add(step) % len.max(1))
}

/// Blockscout's public Explorer API, used for activity because a plain node has no address index.
const BLOCKSCOUT: &str = "https://polygon.blockscout.com/api/v2";

/// The real Polygon client.
pub struct LiveChain {
    agent: ureq::Agent,
    rpc: Vec<&'static str>,
    explorer: &'static str,
    /// The slot the next request starts at. Rotation is the whole of this client's endpoint
    /// memory: no health flag, no cooldown and no backoff, so each request spreads the load
    /// without any state that could go stale.
    next: AtomicUsize,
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
            next: AtomicUsize::new(0),
        }
    }

    /// The endpoint slots one request walks, starting at the rotation's current slot.
    fn slots(&self) -> impl Iterator<Item = usize> + '_ {
        rotation(self.next.fetch_add(1, Ordering::Relaxed), self.rpc.len())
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

    pub(crate) fn get(&self, url: &str) -> Result<Value, ChainError> {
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
    pub(crate) fn rpc_call(&self, method: &str, params: Value) -> Result<Value, ChainError> {
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
        let mut last = ChainError::new("no Polygon RPC endpoint configured");
        for url in self.slots().map(|index| self.rpc[index]) {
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
        for url in self.slots().map(|index| self.rpc[index]) {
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

    /// One Blockscout page, with the explorer base the client was built with.
    pub(crate) fn activity_path(&self, path: &str) -> Result<Value, ChainError> {
        let value = self.get(&format!("{}{path}", self.explorer))?;
        if value.is_object() {
            Ok(value)
        } else {
            Err(ChainError::new("activity response was not an object"))
        }
    }
}

impl Chain for LiveChain {
    fn token_balances(&self, addresses: &[String]) -> Vec<Option<[u128; 2]>> {
        // Two `eth_call`s (USDT, USDC) per address, all in one batch. An address whose calls
        // did not answer stays `None`; the caller keeps the number it already shows rather than
        // presenting a failed read as a zero balance.
        let usdt = evm::address_bytes(evm::USDT).expect("USDT contract literal");
        let usdc = evm::address_bytes(evm::USDC).expect("USDC contract literal");
        let call = |to: [u8; 20], data: Vec<u8>| {
            json!([{"to": evm::hex_encode(&to), "data": evm::hex_encode(&data)}, "latest"])
        };
        let mut calls = Vec::with_capacity(addresses.len() * 2);
        // Which address and which of its two assets each batch slot answers for.
        let mut owners: Vec<(usize, usize)> = Vec::with_capacity(addresses.len() * 2);
        for (index, address) in addresses.iter().enumerate() {
            let Some(to) = evm::address_bytes(address) else {
                continue;
            };
            let id = (index as u64) * 2 + 1;
            calls.push((id, "eth_call", call(usdt, evm::erc20_balance_of(&to))));
            calls.push((id + 1, "eth_call", call(usdc, evm::erc20_balance_of(&to))));
            owners.push((index, 0));
            owners.push((index, 1));
        }
        let mut seen: Vec<[Option<u128>; 2]> = vec![[None, None]; addresses.len()];
        if calls.is_empty() {
            return vec![None; addresses.len()];
        }
        let Ok(results) = self.rpc_batch(calls) else {
            return vec![None; addresses.len()];
        };
        for (slot, (owner, asset)) in owners.iter().enumerate() {
            if let Some(amount) = results.get(slot).and_then(|result| result.as_ref().ok())
                .and_then(parse_quantity)
            {
                seen[*owner][*asset] = Some(amount);
            }
        }
        seen.into_iter()
            .map(|[usdt, usdc]| match (usdt, usdc) {
                (Some(usdt), Some(usdc)) => Some([usdt, usdc]),
                _ => None,
            })
            .collect()
    }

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
        self.activity_page(address, cursor)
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

#[cfg(test)]
mod tests {
    use super::rotation;

    /// One request starts at the rotation's slot and walks the rest of the list from there.
    #[test]
    fn a_request_starts_at_the_next_slot_and_wraps() {
        assert_eq!(rotation(0, 3).collect::<Vec<_>>(), vec![0, 1, 2]);
        assert_eq!(rotation(1, 3).collect::<Vec<_>>(), vec![1, 2, 0]);
        assert_eq!(rotation(2, 3).collect::<Vec<_>>(), vec![2, 0, 1]);
        // The cursor is a plain counter, so it does not reset when it passes the end.
        assert_eq!(rotation(7, 3).collect::<Vec<_>>(), vec![1, 2, 0]);
    }

    /// Consecutive requests get consecutive slots, which is the whole point of the rotation.
    #[test]
    fn consecutive_requests_move_to_the_next_endpoint() {
        let chain = super::LiveChain::new();
        let first: Vec<usize> = chain.slots().collect();
        let second: Vec<usize> = chain.slots().collect();
        assert_eq!(first[0], 0);
        assert_eq!(second[0], 1);
        assert_eq!(first.len(), second.len());
    }
}
