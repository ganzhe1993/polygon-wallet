//! Pure UI types: networks, assets, wallets, amounts, addresses and every formatted string.
//!
//! Nothing here touches Rune, the filesystem, the network or a key. A wallet record holds public
//! data only: its address, balances and activity. The private key lives in the operating
//! system's key vault (see `src/keystore.rs`) and never appears in these types.

use crate::i18n;

pub const APP_VERSION: &str = "0.2.0";
/// Logical viewport of the desktop window, and the width of the wallet column everywhere.
pub const PHONE_W: f32 = 390.0;
pub const PHONE_H: f32 = 844.0;

/// Shortest window side that counts as a tablet: Android's `sw600dp` breakpoint, and below an
/// iPad's shortest side (744). A phone turned sideways keeps this side short and stays a phone.
pub const TABLET_MIN_SIDE: f32 = 600.0;

// ------------------------------------------------------------- appearance

/// Which palette the view draws. `System` is the default and is re-read on every frame, so the
/// app follows a host that switches its dark mode while running; the other two pin a palette for
/// a user who wants the opposite of the device's setting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

impl Appearance {
    /// Settings-control order, and the order the value is read back in from `prefs.json`.
    pub const ALL: [Appearance; 3] = [Appearance::System, Appearance::Light, Appearance::Dark];

    pub fn index(self) -> usize {
        self as usize
    }

    /// A hand-edited preference outside the three choices falls back to `System`.
    pub fn from_index(index: usize) -> Appearance {
        Self::ALL.get(index).copied().unwrap_or(Appearance::System)
    }

    /// The palette to draw: the explicit choice, or the host's current setting for `System`.
    pub fn dark(self, system_dark: bool) -> bool {
        match self {
            Appearance::System => system_dark,
            Appearance::Light => false,
            Appearance::Dark => true,
        }
    }
}

// ---------------------------------------------------------------- networks

/// The app talks to one chain only: Polygon PoS mainnet. No testnet mode, no switching.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Network {
    Mainnet,
}

impl Network {
    /// Kept as chain metadata for the backend seam; the UI has no chain choices.
    #[allow(dead_code)]
    pub fn chain_id(self) -> u64 {
        137
    }

    pub fn name_key(self) -> &'static str {
        "create.network_mainnet"
    }

    pub fn label(self) -> &'static str {
        i18n::t(self.name_key())
    }

    pub fn explorer_tx(self, hash: &str) -> String {
        format!("https://polygonscan.com/tx/{hash}")
    }
}

// ------------------------------------------------------------------ assets

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asset {
    Pol,
    Usdt,
    Usdc,
}

impl Asset {
    pub const ALL: [Asset; 3] = [Asset::Pol, Asset::Usdt, Asset::Usdc];

    pub fn symbol(self) -> &'static str {
        match self {
            Asset::Pol => "POL",
            Asset::Usdt => "USDT",
            Asset::Usdc => "USDC",
        }
    }

    pub fn decimals(self) -> u8 {
        match self {
            Asset::Pol => 18,
            Asset::Usdt | Asset::Usdc => 6,
        }
    }

    /// Fractional digits a balance line draws. The two tokens keep all six so a dust balance
    /// (0.0001 USDC is 100 base units) is not rounded down to `0`; POL keeps four, which is the
    /// precision the home card was designed around.
    pub fn display_frac(self) -> usize {
        match self {
            Asset::Pol => 4,
            Asset::Usdt | Asset::Usdc => self.decimals() as usize,
        }
    }

    pub fn index(self) -> usize {
        match self {
            Asset::Pol => 0,
            Asset::Usdt => 1,
            Asset::Usdc => 2,
        }
    }

    pub fn is_native(self) -> bool {
        self == Asset::Pol
    }

    /// The ERC-20 contract on Polygon mainnet, for the two tokens the app supports.
    pub fn contract(self) -> Option<&'static str> {
        match self {
            Asset::Pol => None,
            Asset::Usdt => Some(crate::evm::USDT),
            Asset::Usdc => Some(crate::evm::USDC),
        }
    }
}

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

/// Where a send is in its one and only signing path: the system confirms the user, this device
/// signs, then the transfer is broadcast and its receipt is awaited.
///
/// `Authorizing`, `Signing` and `Broadcast` are the three live phases; `Settled` is kept for
/// layouts that want a single completed step.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignPhase {
    /// The operating system's own unlock prompt (Windows Hello, Touch ID, …) is up. On a target
    /// without a system gate this phase is skipped and the worker goes straight to `Signing`.
    Authorizing,
    Signing,
    Broadcast,
    Settled,
}

impl SignPhase {
    pub fn label_key(self) -> &'static str {
        match self {
            SignPhase::Authorizing => "send.phase_auth",
            SignPhase::Signing => "send.phase_sign",
            SignPhase::Broadcast => "send.phase_broadcast",
            SignPhase::Settled => "send.sent_title",
        }
    }

    pub fn index(self) -> usize {
        match self {
            SignPhase::Authorizing => 0,
            SignPhase::Signing => 1,
            SignPhase::Broadcast => 2,
            SignPhase::Settled => 3,
        }
    }
}

/// Why a send stopped. Every failure keeps the transaction unsigned and unbroadcast.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SendFailure {
    /// The system unlock did not confirm the user; nothing was signed or broadcast.
    Auth,
    /// The transfer was signed but the RPC could not broadcast it.
    Broadcast,
    /// The system vault refused or could not sign; nothing left the device.
    Signing,
    /// Polygon included the transaction but it reverted.
    Reverted,
    /// The fresh balance no longer covers the amount plus the fee.
    Balance,
    /// The app password did not open the sealed key.
    Password,
    /// No app password has been set (or the vault has no master record).
    Locked,
}

impl SendFailure {
    pub fn title_key(self) -> &'static str {
        match self {
            SendFailure::Auth => "send.err_auth_title",
            SendFailure::Broadcast => "send.err_broadcast_title",
            SendFailure::Signing => "send.err_signing_title",
            SendFailure::Reverted => "send.err_reverted_title",
            SendFailure::Balance => "send.err_balance_title",
            SendFailure::Password => "send.err_password_title",
            SendFailure::Locked => "send.err_locked_title",
        }
    }

    pub fn body_key(self) -> &'static str {
        match self {
            SendFailure::Auth => "send.err_auth_body",
            SendFailure::Broadcast => "send.err_broadcast_body",
            SendFailure::Signing => "send.err_signing_body",
            SendFailure::Reverted => "send.err_reverted_body",
            SendFailure::Balance => "send.err_balance_body",
            SendFailure::Password => "send.err_password_body",
            SendFailure::Locked => "send.err_locked_body",
        }
    }
}

// ----------------------------------------------------------------- amounts

/// How a locale writes a decimal number: which character separates the fraction and where the
/// digit groups break. The three styles the nine catalogs need.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NumberStyle {
    /// Between the whole and the fractional part: `.` or `,`.
    pub decimal: char,
    /// Between digit groups: the other of the two.
    pub group: char,
    /// Hindi groups the last three digits and then pairs: `12,34,567`.
    pub indian: bool,
}

impl NumberStyle {
    /// English, Chinese, Japanese, Korean and Hindi: `1,234.5`.
    pub const WESTERN: NumberStyle = NumberStyle {
        decimal: '.',
        group: ',',
        indian: false,
    };
    /// Russian, Spanish and Portuguese: `1.234,5`.
    pub const DECIMAL_COMMA: NumberStyle = NumberStyle {
        decimal: ',',
        group: '.',
        indian: false,
    };
    /// Hindi grouping with the western decimal mark: `1,23,456.5`.
    pub const INDIAN: NumberStyle = NumberStyle {
        decimal: '.',
        group: ',',
        indian: true,
    };
}

/// The number style of the active locale. Three catalogs write a decimal comma; Hindi groups in
/// pairs after the last three digits.
pub fn number_style() -> NumberStyle {
    match i18n::LOCALES[i18n::locale()].0 {
        "ru" | "es" | "pt" => NumberStyle::DECIMAL_COMMA,
        "hi" => NumberStyle::INDIAN,
        _ => NumberStyle::WESTERN,
    }
}

/// The example amount the compose field shows, in the active locale's style: `0.0` or `0,0`.
pub fn amount_hint() -> &'static str {
    if number_style().decimal == ',' {
        "0,0"
    } else {
        "0.0"
    }
}

/// `raw` base units as a decimal string with up to `max_frac` fractional digits, grouped with
/// the active locale's separators. Trailing zeros are dropped, so `1000000000000000000 / 18`
/// prints `1`.
pub fn format_amount(raw: u128, decimals: u8, max_frac: usize) -> String {
    format_amount_in(number_style(), raw, decimals, max_frac)
}

/// [`format_amount`] with an explicit style. Tests use it so they do not depend on the locale.
pub fn format_amount_in(style: NumberStyle, raw: u128, decimals: u8, max_frac: usize) -> String {
    let ten = 10u128;
    let divisor = ten.checked_pow(decimals as u32).unwrap_or(u128::MAX);
    let whole = raw / divisor;
    let mut frac = raw % divisor;
    let mut digits = String::new();
    if frac > 0 && max_frac > 0 {
        let mut scale = decimals as usize;
        while scale > max_frac {
            frac /= 10;
            scale -= 1;
        }
        digits = format!("{:0width$}", frac, width = scale);
        while digits.ends_with('0') {
            digits.pop();
        }
    }
    let mut out = group(whole, style);
    if !digits.is_empty() {
        out.push(style.decimal);
        out.push_str(&digits);
    }
    out
}

fn group(n: u128, style: NumberStyle) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 2);
    let len = s.len();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 {
            let left = len - i;
            let break_here = if style.indian {
                left == 3 || (left > 3 && (left - 3) % 2 == 0)
            } else {
                left % 3 == 0
            };
            if break_here {
                out.push(style.group);
            }
        }
        out.push(ch);
    }
    out
}

/// Parses `input` ("12.5", ".5", "1,200") into base units with the active locale's separators,
/// refusing more fractional digits than the asset has and any other character.
pub fn parse_amount(input: &str, decimals: u8) -> Option<u128> {
    parse_amount_in(number_style(), input, decimals)
}

/// [`parse_amount`] with an explicit style. Tests use it so they do not depend on the locale.
pub fn parse_amount_in(style: NumberStyle, input: &str, decimals: u8) -> Option<u128> {
    let cleaned: String = input
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '_' && *c != '\u{00a0}' && *c != '\u{202f}')
        .collect();
    let (whole, frac) = split_amount(style, cleaned.trim())?;
    let whole: String = whole.chars().filter(|c| *c != style.group).collect();
    if !whole.chars().all(|c| c.is_ascii_digit()) || !frac.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    if whole.is_empty() && frac.is_empty() {
        return None;
    }
    if frac.len() > decimals as usize {
        return None;
    }
    let whole: u128 = if whole.is_empty() {
        0
    } else {
        whole.parse().ok()?
    };
    let mut frac_value: u128 = if frac.is_empty() {
        0
    } else {
        frac.parse().ok()?
    };
    for _ in frac.len()..decimals as usize {
        frac_value = frac_value.checked_mul(10)?;
    }
    whole
        .checked_mul(10u128.checked_pow(decimals as u32)?)?
        .checked_add(frac_value)
}

/// Splits `text` into whole and fractional digits and proves the group marks are where a
/// grouped number would put them.
fn split_amount<'a>(style: NumberStyle, text: &'a str) -> Option<(&'a str, &'a str)> {
    let group = style.group;
    if let Some((whole, frac)) = text.split_once(style.decimal) {
        // A second decimal mark, or a group mark inside the fraction, is an error.
        if frac.contains(style.decimal) || frac.contains(group) {
            return None;
        }
        if !whole.is_empty() && !valid_groups(whole, style) {
            return None;
        }
        return Some((whole, frac));
    }
    if text.contains(group) {
        // A lone group mark that cannot be grouping is a decimal from the other convention:
        // "1,5" in English and "1.5" in Russian are 1.5, never 15. The whole part stays short
        // so "1234,567" (a missing group) is refused instead of read as 1234.567.
        if text.matches(group).count() == 1
            && let Some((whole, frac)) = text.split_once(group)
            && whole.chars().count() <= 3
            && whole.chars().all(|c| c.is_ascii_digit())
            && !valid_groups(text, style)
        {
            return Some((whole, frac));
        }
        if !valid_groups(text, style) {
            return None;
        }
        return Some((text, ""));
    }
    if !valid_groups(text, style) {
        return None;
    }
    Some((text, ""))
}

/// Whether `text` is digits with the locale's group mark only between groups of the right width:
/// three in western styles, and `12,34,567` in Hindi.
fn valid_groups(text: &str, style: NumberStyle) -> bool {
    if text.is_empty() {
        return false;
    }
    let groups: Vec<&str> = text.split(style.group).collect();
    if groups
        .iter()
        .any(|g| g.is_empty() || !g.chars().all(|c| c.is_ascii_digit()))
    {
        return false;
    }
    if groups.len() == 1 {
        return true;
    }
    let last = groups.len() - 1;
    let widths = |g: &str| g.chars().count();
    if widths(groups[last]) != 3 {
        return false;
    }
    if style.indian {
        if groups.len() == 2 {
            return (1..=3).contains(&widths(groups[0]));
        }
        if !(1..=2).contains(&widths(groups[0])) {
            return false;
        }
        groups[1..last].iter().all(|g| widths(g) == 2)
    } else {
        if !(1..=3).contains(&widths(groups[0])) {
            return false;
        }
        groups[1..last].iter().all(|g| widths(g) == 3)
    }
}

/// `0x1234…cdef`: the form an address takes inside a row or a card.
pub fn short_address(address: &str) -> String {
    let hex = address.strip_prefix("0x").unwrap_or(address);
    if hex.len() <= 10 {
        return address.to_string();
    }
    format!("0x{}…{}", &hex[..4], &hex[hex.len() - 4..])
}

/// A full `0x` + 40 hex character Polygon address.
/// Wall-clock milliseconds since the Unix epoch. Public metadata (creation time, revision
/// stamps) is stamped with this; nothing about a key depends on the clock.
pub fn now_ms() -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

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

#[cfg(test)]
mod tests {
    use super::*;

    /// Keys built by these functions are invisible to `scripts/check-keys.py`, which only reads
    /// literals. `i18n::t` returns the key itself when it is unknown, so that is the check.
    #[test]
    fn every_key_the_model_builds_is_translated() {
        let _guard = i18n::test_guard();
        let mut keys: Vec<&'static str> = Vec::new();
        keys.push(Network::Mainnet.name_key());
        for phase in [
            SignPhase::Authorizing,
            SignPhase::Signing,
            SignPhase::Broadcast,
            SignPhase::Settled,
        ] {
            keys.push(phase.label_key());
        }
        for failure in [
            SendFailure::Auth,
            SendFailure::Broadcast,
            SendFailure::Signing,
            SendFailure::Reverted,
            SendFailure::Balance,
            SendFailure::Password,
            SendFailure::Locked,
        ] {
            keys.push(failure.title_key());
            keys.push(failure.body_key());
        }
        for key in keys {
            assert_ne!(i18n::t(key), key, "`{key}` is not in en.json");
        }
    }

    #[test]
    fn amounts_format_with_grouping_and_trim_fractions() {
        let en = NumberStyle::WESTERN;
        assert_eq!(format_amount_in(en, 0, 18, 4), "0");
        assert_eq!(format_amount_in(en, 1_000_000_000_000_000_000, 18, 4), "1");
        assert_eq!(
            format_amount_in(en, 1_234_500_000_000_000_000, 18, 4),
            "1.2345"
        );
        assert_eq!(format_amount_in(en, 1_500_000, 6, 2), "1.5");
        assert_eq!(format_amount_in(en, 1_234_567_000_000, 6, 2), "1,234,567");
        assert_eq!(format_amount_in(en, 12_340_000, 6, 6), "12.34");
    }

    #[test]
    fn a_dust_token_balance_is_not_rounded_away() {
        let en = NumberStyle::WESTERN;
        // 0.0001 USDC is 100 base units; the balance lines must not draw it as `0`.
        assert_eq!(
            format_amount_in(en, 100, Asset::Usdc.decimals(), Asset::Usdc.display_frac()),
            "0.0001"
        );
        // The smallest token unit stays visible too.
        assert_eq!(
            format_amount_in(en, 1, Asset::Usdc.decimals(), Asset::Usdc.display_frac()),
            "0.000001"
        );
        // POL keeps the card's four decimals.
        assert_eq!(
            format_amount_in(
                en,
                123_456_789_000_000,
                Asset::Pol.decimals(),
                Asset::Pol.display_frac()
            ),
            "0.0001"
        );
    }

    #[test]
    fn amounts_parse_at_the_asset_precision() {
        let en = NumberStyle::WESTERN;
        assert_eq!(
            parse_amount_in(en, "1", 18),
            Some(1_000_000_000_000_000_000)
        );
        assert_eq!(parse_amount_in(en, "1.5", 6), Some(1_500_000));
        assert_eq!(parse_amount_in(en, ".5", 6), Some(500_000));
        assert_eq!(parse_amount_in(en, "1,200.25", 6), Some(1_200_250_000));
        // A comma that cannot be grouping is the other convention's decimal mark.
        assert_eq!(parse_amount_in(en, "1,5", 6), Some(1_500_000));
        // A group mark in the wrong place is refused, never read as 1234.567.
        assert_eq!(parse_amount_in(en, "1234,567", 6), None);
        assert_eq!(parse_amount_in(en, "1.1234567", 6), None);
        assert_eq!(parse_amount_in(en, "abc", 6), None);
        assert_eq!(parse_amount_in(en, "", 6), None);
        assert_eq!(parse_amount_in(en, "-1", 6), None);
    }

    #[test]
    fn decimal_comma_locales_swap_the_separators() {
        let comma = NumberStyle::DECIMAL_COMMA;
        assert_eq!(
            format_amount_in(comma, 1_234_567_500_000, 6, 1),
            "1.234.567,5"
        );
        assert_eq!(parse_amount_in(comma, "1,5", 6), Some(1_500_000));
        assert_eq!(parse_amount_in(comma, "1.234,5", 6), Some(1_234_500_000));
        // The English decimal mark cannot be grouping here, so it still reads as a decimal.
        assert_eq!(parse_amount_in(comma, "1.5", 6), Some(1_500_000));
        // A misplaced group mark is refused, never silently read as 1234.567.
        assert_eq!(parse_amount_in(comma, "1234.567", 6), None);
    }

    #[test]
    fn hindi_groups_in_pairs_after_the_last_three_digits() {
        let hi = NumberStyle::INDIAN;
        assert_eq!(
            format_amount_in(hi, 12_345_600_000_000, 6, 0),
            "1,23,45,600"
        );
        assert_eq!(format_amount_in(hi, 1_000_000_000_000_000_000, 18, 4), "1");
        assert_eq!(
            parse_amount_in(hi, "1,23,45,600", 6),
            Some(12_345_600_000_000)
        );
        assert_eq!(parse_amount_in(hi, "1,23,456.5", 6), Some(123_456_500_000));
    }

    #[test]
    fn amounts_follow_the_active_locale() {
        let _guard = i18n::test_guard();
        let before = i18n::locale();
        i18n::set_locale(i18n::index_of("ru").unwrap());
        assert_eq!(format_amount(1_234_567_500_000, 6, 1), "1.234.567,5");
        assert_eq!(parse_amount("1,5", 6), Some(1_500_000));
        assert_eq!(amount_hint(), "0,0");
        i18n::set_locale(i18n::index_of("hi").unwrap());
        assert_eq!(format_amount(12_345_600_000_000, 6, 0), "1,23,45,600");
        assert_eq!(amount_hint(), "0.0");
        i18n::set_locale(0); // en
        assert_eq!(format_amount(1_234_567_000_000, 6, 2), "1,234,567");
        assert_eq!(amount_hint(), "0.0");
        i18n::set_locale(before);
    }

    #[test]
    fn addresses_need_twenty_bytes_of_hex() {
        assert!(is_address("0x0000000000000000000000000000000000000001"));
        assert!(!is_address("0x123"));
        assert!(!is_address("0000000000000000000000000000000000000001"));
        assert!(!is_address("0xZZ00000000000000000000000000000000000001"));
    }

    #[test]
    fn short_addresses_keep_both_ends() {
        let a = "0x7a3f9c2b1d4e5f60718293a4b5c6d7e8f9012345";
        assert_eq!(short_address(a), "0x7a3f…2345");
        assert_eq!(short_address("0x1234"), "0x1234");
    }

    #[test]
    fn a_wallet_shows_its_address() {
        let wallet = Wallet {
            address: "0xdecf995af84cc37807cbc1350aa09778abbcbcfd".into(),
            name: "Test".into(),
            created_at: 0,
            order: 0,
            balances: [0; 3],
            transfers: Vec::new(),
        };
        assert_eq!(wallet.short_address(), "0xdecf…bcfd");
    }

    #[test]
    fn the_search_matches_a_name_or_an_address() {
        let wallet = Wallet {
            address: "0xdecf995af84cc37807cbc1350aa09778abbcbcfd".into(),
            name: "Monthly Ops".into(),
            created_at: 0,
            order: 0,
            balances: [0; 3],
            transfers: Vec::new(),
        };
        assert!(wallet.matches(""));
        assert!(wallet.matches("   "));
        assert!(wallet.matches("ops"));
        assert!(wallet.matches("MONTHLY"));
        assert!(wallet.matches("995a"), "a fragment of the address is enough");
        assert!(!wallet.matches("savings"));
    }

    #[test]
    fn relative_times_read_naturally() {
        let _guard = i18n::test_guard();
        i18n::set_locale(0);
        let now = 1_800_000_000_000;
        assert_eq!(relative_time(now, now - 10_000), "just now");
        assert_eq!(relative_time(now, now - 180_000), "3 minutes ago");
        assert_eq!(relative_time(now, now - 7_200_000), "2 hours ago");
        assert_eq!(relative_time(now, now - 172_800_000), "2 days ago");
    }

    #[test]
    fn fees_are_gas_times_price() {
        assert_eq!(fee_wei(100_000, 30.0), 3_000_000_000_000_000);
    }

    #[test]
    fn a_scanned_qr_yields_only_a_recipient_address() {
        let address = "0x0000000000000000000000000000000000000002";
        let token = "0x0000000000000000000000000000000000000003";
        assert_eq!(scan_address(address).as_deref(), Some(address));
        assert_eq!(
            scan_address(&format!("ethereum:{address}@137")).as_deref(),
            Some(address)
        );
        assert_eq!(
            scan_address(&format!("ethereum:pay-{address}@137?value=1")).as_deref(),
            Some(address)
        );
        assert_eq!(
            scan_address(&format!("  {}  ", address.to_uppercase())).as_deref(),
            Some(address.to_uppercase().as_str())
        );
        // EIP-681 ERC-20: the token contract is the target, so only `address=` may fill the
        // recipient. Never fill the contract itself, and never fall back to it when malformed.
        assert_eq!(
            scan_address(&format!(
                "ethereum:{token}@137/transfer?address={address}&uint256=1000000"
            ))
            .as_deref(),
            Some(address)
        );
        // Another chain's URI, a bare non-address payload and a private key fail closed.
        assert_eq!(scan_address("bitcoin:1BoatSLRHtKNngkdXEeobR76b53LETtpyT"), None);
        assert_eq!(scan_address("hello"), None);
        assert_eq!(
            scan_address("0x1111111111111111111111111111111111111111111111111111111111111111"),
            None
        );
        assert_eq!(
            scan_address(&format!("ethereum:{token}@137/transfer?uint256=1")),
            None
        );
        assert_eq!(
            scan_address(&format!("ethereum:0xdeadbeef@137/transfer?address={address}")),
            None
        );
    }
}
