//! Decoding for everything the chain returns: JSON-RPC quantities, Blockscout activity pages
//! and their ISO 8601 timestamps. Pure functions, no I/O, so the decoders are tested directly.

use serde_json::{Value, json};

use crate::evm;
use crate::model::{Asset, Transfer};

use super::{ActivityCursor, ActivityPage, ChainError, LiveChain};

/// keccak256("Transfer(address,address,uint256)"), the ERC-20 transfer topic.
const TRANSFER_TOPIC: &str = "0xddf252ad1be2c89b69c2b068fc378daa952ba7f163c4a11628f55a4df523b3ef";

/// How far back the log fallback looks when no explorer is reachable (~2.2 hours on Polygon).
const LOG_WINDOW: u128 = 4_000;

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
pub(crate) fn page_path(address: &str, endpoint: &str, query: &str) -> String {
    if query.is_empty() {
        format!("/addresses/{address}/{endpoint}")
    } else {
        format!("/addresses/{address}/{endpoint}?{query}")
    }
}

/// Turns Blockscout's `next_page_params` into the query string for the next page.
pub(crate) fn next_query(value: &Value) -> Option<String> {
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
pub(crate) fn encode_query_value(value: &str) -> String {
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
pub(crate) fn sort_activity(mut transfers: Vec<Transfer>) -> Vec<Transfer> {
    transfers.sort_by_key(|transfer| std::cmp::Reverse(transfer.at));
    transfers.dedup_by(|a, b| {
        a.hash.eq_ignore_ascii_case(&b.hash) && a.asset == b.asset && a.incoming == b.incoming
    });
    transfers
}

pub(crate) fn parse_activity(value: &Value, address: &str) -> Vec<Transfer> {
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

pub(crate) fn parse_token_activity(value: &Value, address: &str) -> Vec<Transfer> {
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
pub(crate) fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let month = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * month + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

impl LiveChain {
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

    pub(crate) fn activity_page(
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
}
