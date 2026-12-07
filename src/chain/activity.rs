//! Decoding for everything the chain returns: JSON-RPC quantities, Blockscout activity pages
//! and their ISO 8601 timestamps. Pure functions, no I/O, so the decoders are tested directly.

use serde_json::Value;

use crate::evm;
use crate::model::{Asset, Transfer};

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
