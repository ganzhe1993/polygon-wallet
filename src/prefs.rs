//! Preferences that are not wallet data: the chosen language and the bottom-bar layout.
//!
//! They live beside the public wallet records and never hold key material. The file is small and
//! user-initiated, so it is written through the same ordered writer as the wallet records rather
//! than from a frame.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::store;

/// The handful of settings that should survive a restart.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Prefs {
    /// The catalog tag (`zh-CN`, `ru`); empty means "use the system locale".
    #[serde(default)]
    pub locale: String,
    #[serde(default = "default_bottom_h")]
    pub bottom_h: f32,
    #[serde(default)]
    pub bottom_offset: f32,
    /// Whether an app-wide password has been set on this device. This is public metadata; the
    /// sealed master record in the key vault remains the authority.
    pub password_set: bool,
}

fn default_bottom_h() -> f32 {
    crate::theme::metrics::MENU_H
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            locale: String::new(),
            bottom_h: default_bottom_h(),
            bottom_offset: 0.0,
            password_set: false,
        }
    }
}

/// `prefs.json` in the app's data directory, next to `wallets.json`.
pub fn path() -> Option<PathBuf> {
    store::data_dir().map(|dir| dir.join("prefs.json"))
}

/// The stored preferences, or the defaults when the file is absent, unreadable or corrupt.
#[allow(dead_code)]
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
            bottom_h: 86.0,
            bottom_offset: -4.0,
            password_set: true,
        };
        save_to(&path, &prefs).unwrap();
        assert_eq!(load_from(&path), prefs);
        let text = fs::read_to_string(&path).unwrap();
        assert!(
            !text.contains("private"),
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
