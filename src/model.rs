//! Pure UI types: networks, assets, wallets, amounts, addresses and every formatted string.
//!
//! Nothing here touches Rune, the filesystem, the network or a key. A wallet record holds public
//! data only: its address, balances and activity. The private key lives in the operating
//! system's key vault (see `src/keystore.rs`) and never appears in these types.


use crate::i18n;

mod amount;
mod send;
mod send_settings;
mod text;
mod wallet;

pub use amount::{amount_hint, format_amount, parse_amount};
pub use send::{SendFailure, SignPhase};
pub use send_settings::SendSettingsData;
pub use text::{is_address, now_ms, relative_time, scan_address, short_address};
pub use wallet::{Transfer, Wallet};

pub const APP_VERSION: &str = "0.2.0";

/// The D1 database this build creates and reads. Discovery is by this name, so a database
/// created by hand with the same name is the same one.
pub const DATABASE_NAME: &str = "polygon-wallet";
/// Logical viewport of the desktop window, and the width of the wallet column everywhere.
pub const PHONE_W: f32 = 390.0;
pub const PHONE_H: f32 = 844.0;

/// Shortest window side that counts as a tablet: Android's `sw600dp` breakpoint, and below an
/// iPad's shortest side (744). A phone turned sideways keeps this side short and stays a phone.
pub const TABLET_MIN_SIDE: f32 = 600.0;
/// Default height of the bottom menu, the starting point of the app settings slider.
pub const DEFAULT_MENU_H: f32 = 70.0;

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
    /// The chain id every transaction and EIP-681 payload names. The one literal lives in
    /// `evm::CHAIN_ID`; this accessor is how the chain layer reads it.
    pub fn chain_id(self) -> u64 {
        crate::evm::CHAIN_ID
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
    /// Canonical order, and the order of [`Wallet::balances`](crate::model::Wallet::balances).
    /// This is an index, not a display choice: the send picker follows
    /// [`SendSettingsData::order_assets`](crate::model::SendSettingsData::order_assets).
    pub const ALL: [Asset; 3] = [Asset::Pol, Asset::Usdt, Asset::Usdc];

    /// The send picker's default order: USDT first and POL last. The user can drag the rows to
    /// change it; this is only the starting point for a device that has no saved choice.
    pub const DEFAULT_SEND_ORDER: [Asset; 3] = [Asset::Usdt, Asset::Usdc, Asset::Pol];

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

    /// The asset whose [`index`](Self::index) is `index`, or `None` for a corrupt record.
    pub fn from_index(index: usize) -> Option<Asset> {
        Self::ALL.get(index).copied()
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

#[cfg(test)]
mod tests {
    use super::amount::{NumberStyle, format_amount_in, parse_amount_in};
    use super::text::fee_wei;
    use super::*;

    /// Keys built by these functions are invisible to the translation-key test, which only reads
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
