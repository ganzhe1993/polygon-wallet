//! Addresses, clock, relative time and the fee estimate: the small pure helpers the views and
//! the state machine share.

use crate::i18n;

/// `0x1234…cdef`: the form an address takes inside a row or a card.
pub fn short_address(address: &str) -> String {
    let hex = address.strip_prefix("0x").unwrap_or(address);
    if hex.len() <= 10 {
        return address.to_string();
    }
    format!("0x{}…{}", &hex[..4], &hex[hex.len() - 4..])
}

/// Wall-clock milliseconds since the Unix epoch. Public metadata (creation time, revision
/// stamps) is stamped with this; nothing about a key depends on the clock.
pub fn now_ms() -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// A full `0x` + 40 hex character Polygon address.
pub fn is_address(input: &str) -> bool {
    let t = input.trim();
    let Some(hex) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) else {
        return false;
    };
    hex.len() == 40 && hex.chars().all(|c| c.is_ascii_hexdigit())
}

/// The recipient address inside a scanned QR payload, or `None` when it is not an address.
///
/// A plain `0x` + 40 hex address is the common case. EIP-681 encodes a native payment as
/// `ethereum:0x…@137?value=…`, where the target before `@` is the recipient, and an ERC-20
/// transfer as `ethereum:<token>@137/transfer?address=<recipient>&uint256=…`, where the
/// `address=` query value is. The two are not interchangeable: a token URI must never fill
/// its token contract. The payload is untrusted text, so another scheme, a text note or a key
/// fails closed rather than being pasted into the form.
pub fn scan_address(input: &str) -> Option<String> {
    let text = input.trim();
    let lowered = text.to_ascii_lowercase();
    let target = if lowered.starts_with("ethereum:") {
        &text["ethereum:".len()..]
    } else {
        text
    };
    let target = target
        .strip_prefix("pay-")
        .or_else(|| target.strip_prefix("PAY-"))
        .unwrap_or(target);
    let end = target
        .find(['@', '?', '/'])
        .unwrap_or(target.len());
    let (address, tail) = target.split_at(end);
    // An ERC-20 payment URI names the token contract before the path and the real recipient
    // in `address=`. Filling the contract would send funds to the token itself, so a
    // `/transfer` URI must carry a valid recipient and never falls back to its target.
    if tail.contains("/transfer") {
        if !is_address(address) {
            return None;
        }
        let query = tail.split_once('?')?.1;
        let recipient = query.split('&').find_map(|pair| {
            let (name, value) = pair.split_once('=')?;
            name.eq_ignore_ascii_case("address").then_some(value)
        })?;
        return is_address(recipient).then(|| recipient.to_string());
    }
    let address = address.trim();
    is_address(address).then(|| address.to_string())
}

/// `3 minutes ago` in the active locale, from a millisecond timestamp.
pub fn relative_time(now_ms: i64, then_ms: i64) -> String {
    let minutes = ((now_ms - then_ms).max(0) / 60_000) as u64;
    match minutes {
        0 => i18n::t("time.now").to_string(),
        1..=59 => i18n::tn("time.minutes", minutes),
        60..=1439 => i18n::tn("time.hours", minutes / 60),
        _ => i18n::tn("time.days", minutes / 1440),
    }
}

#[allow(dead_code)]
/// A transfer's fee estimate: the gas limit an EOA transfer needs times the gas price.
pub fn fee_wei(gas_limit: u64, gwei: f64) -> u128 {
    let per_gas = (gwei * 1e9) as u128;
    per_gas.saturating_mul(gas_limit as u128)
}
