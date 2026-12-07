//! The send picker's saved preferences: coin order, per-coin caps and the Max shortcut.
//!
//! This is public data, not key material. It is kept in `prefs.json` as a local cache and, when
//! the cloud is connected, sealed into one `meta` row in D1 under the app master. The cloud is
//! read once per launch (and once after a save), never on a refresh loop: changing a cap must
//! not turn typing into a stream of D1 requests.

use serde::{Deserialize, Serialize};

use super::Asset;

/// One saved send preference set. The order is a list of `Asset::index` values; a record that
/// is missing an asset, repeats one or carries an unknown index is repaired by
/// [`order_assets`](Self::order_assets), so a hand-edited file or an older row can never hide a
/// coin from the picker.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SendSettingsData {
    #[serde(default = "default_order")]
    pub order: Vec<u8>,
    /// A cap in base units as decimal text per `Asset::index` (locale-independent); empty or
    /// unparsable means "no cap". The screen formats it into the active locale's separators.
    #[serde(default)]
    pub limits: Vec<String>,
    #[serde(default = "default_show_max")]
    pub show_max: bool,
}

fn default_order() -> Vec<u8> {
    Asset::DEFAULT_SEND_ORDER
        .iter()
        .map(|asset| asset.index() as u8)
        .collect()
}

fn default_show_max() -> bool {
    true
}

impl Default for SendSettingsData {
    fn default() -> Self {
        Self {
            order: default_order(),
            limits: vec![String::new(); Asset::ALL.len()],
            show_max: true,
        }
    }
}

impl SendSettingsData {
    /// The saved order, repaired to exactly one of each asset. Valid entries keep their place;
    /// anything missing is appended in [`Asset::DEFAULT_SEND_ORDER`] order.
    pub fn order_assets(&self) -> [Asset; 3] {
        let mut out: Vec<Asset> = Vec::with_capacity(Asset::ALL.len());
        for &index in &self.order {
            if let Some(asset) = Asset::from_index(index as usize)
                && !out.contains(&asset)
            {
                out.push(asset);
            }
        }
        for asset in Asset::DEFAULT_SEND_ORDER {
            if !out.contains(&asset) {
                out.push(asset);
            }
        }
        [out[0], out[1], out[2]]
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_order_is_usdt_then_usdc_then_pol() {
        let settings = SendSettingsData::default();
        assert_eq!(
            settings.order_assets(),
            [Asset::Usdt, Asset::Usdc, Asset::Pol]
        );
        assert!(settings.show_max);
        assert!(settings.limits.iter().all(String::is_empty));
    }

    #[test]
    fn a_broken_order_still_lists_every_asset_once() {
        let settings = SendSettingsData {
            order: vec![9, 1, 1, 0],
            ..Default::default()
        };
        assert_eq!(
            settings.order_assets(),
            [Asset::Usdt, Asset::Pol, Asset::Usdc]
        );

        let settings = SendSettingsData {
            order: Vec::new(),
            ..Default::default()
        };
        assert_eq!(
            settings.order_assets(),
            [Asset::Usdt, Asset::Usdc, Asset::Pol]
        );
    }

}
