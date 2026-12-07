//! Preferences that are not wallet data: the chosen language, the bottom-bar layout, the
//! non-secret half of the Cloudflare connection (account id and database id), and the cache of
//! the send picker's order, caps and Max shortcut (whose authoritative copy is one sealed D1
//! `meta` row).
//!
//! They never hold key material: the password and the API token live in the system vault. The
//! file is small and user-initiated, so it is written through the app's ordered writer rather
//! than from a frame.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::model::SendSettingsData;
use crate::store;

/// The handful of settings that should survive a restart.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Prefs {
    /// The catalog tag (`zh-CN`, `ru`); empty means "use the system locale".
    #[serde(default)]
    pub locale: String,
    /// 0 = follow the system theme, 1 = light, 2 = dark (`model::Appearance::index`).
    #[serde(default)]
    pub appearance: u8,
    #[serde(default = "default_bottom_h")]
    pub bottom_h: f32,
    #[serde(default)]
    pub bottom_offset: f32,
    /// The Cloudflare account the database belongs to. Public: the API token that can use it is
    /// in the system vault.
    #[serde(default)]
    pub cf_account: String,
    /// The D1 database id. Public, and only a cache of discovery: when Cloudflare no longer
    /// knows it, setup finds or creates the database again.
    #[serde(default)]
    pub cf_database: String,
    /// The send picker's order, caps and Max shortcut. The same record is kept sealed in one
    /// D1 `meta` row; this copy is the offline cache and the value drawn before the first cloud
    /// answer.
    #[serde(default)]
    pub send: SendSettingsData,
}

fn default_bottom_h() -> f32 {
    crate::model::DEFAULT_MENU_H
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            locale: String::new(),
            appearance: 0,
            bottom_h: default_bottom_h(),
            bottom_offset: 0.0,
            cf_account: String::new(),
            cf_database: String::new(),
            send: SendSettingsData::default(),
        }
    }
}

/// `prefs.json` in the app's data directory.
pub fn path() -> Option<PathBuf> {
    store::data_dir().map(|dir| dir.join("prefs.json"))
}

/// The stored preferences, or the defaults when the file is absent, unreadable or corrupt.
#[cfg_attr(test, allow(dead_code))] // the test build installs its own layers
pub fn load() -> Prefs {
    path().map(|path| load_from(&path)).unwrap_or_default()
}

pub fn save(prefs: &Prefs) -> io::Result<()> {
    let Some(path) = path() else {
        // The test build has no data directory; its store is in memory.
        return Ok(());
    };
    save_to(&path, prefs)
}

fn load_from(path: &Path) -> Prefs {
    match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
        Err(_) => Prefs::default(),
    }
}

fn save_to(path: &Path, prefs: &Prefs) -> io::Result<()> {
    let text = serde_json::to_string_pretty(prefs)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    store::write_atomic(path, &text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn temp_path() -> PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        std::env::temp_dir().join(format!(
            "polygon-wallet-prefs-{}-{}.json",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ))
    }

    #[test]
    fn preferences_round_trip() {
        let path = temp_path();
        let prefs = Prefs {
            locale: "zh-CN".into(),
            appearance: 2,
            bottom_h: 86.0,
            bottom_offset: -4.0,
            cf_account: "023e105f4ecef8ad9ca31a8372d0c353".into(),
            cf_database: "8d2f7e2a-0000-4000-8000-000000000000".into(),
            send: SendSettingsData {
                order: vec![2, 0, 1],
                limits: vec!["5".into(), "".into(), "1250000".into()],
                show_max: false,
            },
        };
        save_to(&path, &prefs).unwrap();
        assert_eq!(load_from(&path), prefs);
        let text = fs::read_to_string(&path).unwrap();
        assert!(
            !text.contains("private") && !text.contains("token"),
            "no key material in prefs: {text}"
        );
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn a_missing_or_broken_file_falls_back_to_the_defaults() {
        let path = temp_path();
        assert_eq!(load_from(&path), Prefs::default());
        fs::write(&path, "not json").unwrap();
        assert_eq!(load_from(&path), Prefs::default());
        fs::remove_file(&path).unwrap();
    }
}
