//! Translations: one generated table per locale, a process-wide current locale, and `t!`/`tn!`.
//!
//! English is the source locale and the fallback. A key missing from another catalog keeps the
//! English string instead of showing the key; `build.rs` fails the build before that can happen.

use std::sync::atomic::{AtomicUsize, Ordering};

include!(concat!(env!("OUT_DIR"), "/locales.rs"));

/// The names the language picker shows, in `LOCALES` order. Each is written in its own language.
/// The order is descending by number of speakers (L1 + L2).
pub const NATIVE_NAMES: &[&str] = &[
    "English",
    "简体中文",
    "繁體中文",
    "हिन्दी",
    "Español",
    "Português",
    "Русский",
    "日本語",
    "한국어",
];

static CURRENT: AtomicUsize = AtomicUsize::new(0);

/// The active locale, as an index into `LOCALES`.
pub fn locale() -> usize {
    CURRENT
        .load(Ordering::Relaxed)
        .min(LOCALES.len().saturating_sub(1))
}

/// Switches the process-wide locale. `actions` and tests are the only callers.
pub fn set_locale(index: usize) {
    CURRENT.store(index.min(LOCALES.len() - 1), Ordering::Relaxed);
}

/// The catalog index for a locale tag (`ru`, `zh-TW`), case-insensitively.
pub fn index_of(code: &str) -> Option<usize> {
    LOCALES
        .iter()
        .position(|(tag, _)| tag.eq_ignore_ascii_case(code))
}

/// The catalog to start with: the system locale first (Android and iOS have no `LANG`), then
/// the standard POSIX/GNU locale variables in gettext's precedence order (`LANGUAGE`, `LC_ALL`,
/// `LC_MESSAGES`, `LANG`). English when none is set or no catalog matches.
pub fn detect_locale() -> usize {
    if let Some(raw) = sys_locale::get_locale()
        && let Some(index) = locale_index_for(&raw)
    {
        return index;
    }
    for name in ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"] {
        let Ok(value) = std::env::var(name) else {
            continue;
        };
        // `LANGUAGE` is a colon-separated preference list; the others hold one tag.
        for tag in value.split(':') {
            if let Some(index) = locale_index_for(tag) {
                return index;
            }
        }
    }
    0
}

/// Resolves a POSIX/GNU locale tag (`zh_CN.UTF-8`, `pt-BR`, `C`) to a catalog index.
fn locale_index_for(tag: &str) -> Option<usize> {
    let tag = tag.trim();
    if tag.is_empty() {
        return None;
    }
    // Drop the codeset and modifier: `zh_CN.UTF-8@stroke` -> `zh_CN`.
    let base = tag
        .split(['.', '@'])
        .next()?
        .trim()
        .replace('_', "-")
        .to_ascii_lowercase();
    let find = index_of;

    if base == "c" || base == "posix" {
        return Some(0);
    }
    if let Some(index) = find(&base) {
        return Some(index);
    }
    // Chinese scripts/regions that use one of the two catalogs we ship.
    let alias = match base.as_str() {
        "zh" | "zh-hans" | "zh-sg" => "zh-CN",
        "zh-hant" | "zh-hk" | "zh-mo" => "zh-TW",
        other => other,
    };
    if let Some(index) = find(alias) {
        return Some(index);
    }
    // A region we do not have (`ko_KR`, `pt_BR`, ...) falls back to its language.
    find(base.split('-').next()?)
}

/// The active locale's text for `key`, English when it is missing there, `key` when unknown.
pub fn t(key: &'static str) -> &'static str {
    lookup(LOCALES[locale()].1, key)
        .or_else(|| lookup(LOCALES[0].1, key))
        .unwrap_or(key)
}

/// [`t`] with `{{name}}` placeholders filled from `args`.
pub fn tf(key: &'static str, args: &[(&str, &str)]) -> String {
    fill(t(key), args)
}

/// The plural form of `key` for `n` in the active locale, with `{{n}}` filled in.
pub fn tn(key: &'static str, n: u64) -> String {
    let category = plural(locale(), n);
    let mut suffixed = String::with_capacity(key.len() + 8);
    suffixed.push_str(key);
    suffixed.push('.');
    suffixed.push_str(category);
    let other = format!("{key}.other");
    let text = lookup(LOCALES[locale()].1, &suffixed)
        .or_else(|| lookup(LOCALES[locale()].1, &other))
        .or_else(|| lookup(LOCALES[0].1, &suffixed))
        .or_else(|| lookup(LOCALES[0].1, &other))
        .unwrap_or(key);
    fill(text, &[("n", &n.to_string())])
}

fn fill(text: &str, args: &[(&str, &str)]) -> String {
    let mut out = text.to_string();
    for (key, value) in args {
        if out.contains("{{") {
            out = out.replace(&format!("{{{{{key}}}}}"), value);
        }
    }
    out
}

fn lookup(table: &'static [(&'static str, &'static str)], key: &str) -> Option<&'static str> {
    table
        .binary_search_by(|(k, _)| (*k).cmp(key))
        .ok()
        .map(|i| table[i].1)
}

/// The CLDR plural category this locale uses for `n`, for the four categories the catalogs have.
fn plural(locale: usize, n: u64) -> &'static str {
    match LOCALES[locale].0 {
        // Russian: one/few/many, with the 11–14 exception.
        "ru" => {
            if n % 10 == 1 && n % 100 != 11 {
                "one"
            } else if (2..=4).contains(&(n % 10)) && !(12..=14).contains(&(n % 100)) {
                "few"
            } else {
                "many"
            }
        }
        // Hindi: CLDR has "one" for 0 and 1, "other" for the rest.
        "hi" => {
            if n <= 1 {
                "one"
            } else {
                "other"
            }
        }
        // Portuguese: CLDR's `pt` uses "one" for 0 and 1 (`pt-PT` only for 1).
        "pt" => {
            if n <= 1 {
                "one"
            } else {
                "other"
            }
        }
        // zh, ja and ko count without a singular form; "other" covers every n.
        "zh-CN" | "zh-TW" | "ja" | "ko" => "other",
        _ => {
            if n == 1 {
                "one"
            } else {
                "other"
            }
        }
    }
}

/// `t!` for a literal key: the active locale's text, English when the key is missing.
#[macro_export]
macro_rules! t {
    ($key:literal) => {
        $crate::i18n::t($key)
    };
}

/// `tn!` for a plural key and count, e.g. `tn!("time.minutes", minutes)`.
#[macro_export]
macro_rules! tn {
    ($key:literal, $n:expr) => {
        $crate::i18n::tn($key, $n as u64)
    };
}

/// Serialises tests that read or write the process-wide locale.
///
/// `CURRENT` is shared by every test in the binary, so two tests that switch languages at the
/// same time see each other's changes. Each locale-sensitive test takes this guard first.
#[cfg(test)]
pub fn test_guard() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_locale_is_complete() {
        let _guard = test_guard();
        let source = LOCALES[0].1;
        for (code, table) in LOCALES {
            for (key, _) in source {
                assert!(lookup(table, key).is_some(), "{code} is missing {key}");
            }
            // Extra keys are allowed only for the plural categories a language needs.
            for (key, _) in *table {
                if source.iter().any(|(k, _)| k == key) {
                    continue;
                }
                let (stem, category) = key.rsplit_once('.').unwrap_or((key, ""));
                assert!(
                    ["zero", "one", "two", "few", "many", "other"].contains(&category),
                    "{code} has an extra key {key}"
                );
                let prefix = format!("{stem}.");
                assert!(
                    source.iter().any(|(k, _)| k.starts_with(&prefix)),
                    "{code} has a plural for an unknown base: {key}"
                );
            }
        }
        assert_eq!(NATIVE_NAMES.len(), LOCALES.len());
    }

    #[test]
    fn linux_locale_tags_resolve_to_catalogs() {
        let cases = [
            ("zh_CN.UTF-8", "zh-CN"),
            ("zh-Hans", "zh-CN"),
            ("zh_TW", "zh-TW"),
            ("zh_HK", "zh-TW"),
            ("ko_KR.UTF-8", "ko"),
            ("ja_JP", "ja"),
            ("ru_RU.UTF-8", "ru"),
            ("es_ES@euro", "es"),
            ("pt_BR", "pt"),
            ("hi_IN.UTF-8", "hi"),
            ("hi", "hi"),
            ("en_US.UTF-8", "en"),
            ("C", "en"),
            ("POSIX", "en"),
        ];
        for (tag, expected) in cases {
            let index = locale_index_for(tag).unwrap_or_else(|| panic!("{tag} did not resolve"));
            assert_eq!(LOCALES[index].0, expected, "{tag}");
        }
        assert_eq!(locale_index_for("xx_XX"), None);
        assert_eq!(locale_index_for(""), None);
    }

    #[test]
    fn translation_switches_process_wide_and_falls_back() {
        let _guard = test_guard();
        let before = locale();
        set_locale(index_of("zh-CN").unwrap());
        assert_eq!(LOCALES[locale()].0, "zh-CN");
        assert_eq!(t("home.send"), "转账");
        assert_eq!(t("no.such.key"), "no.such.key");
        set_locale(0);
        assert_eq!(t("home.send"), "Send");
        set_locale(before);
    }

    #[test]
    fn placeholders_are_filled() {
        let _guard = test_guard();
        set_locale(0);
        assert_eq!(
            tf("home.remove_confirm", &[("name", "Test")]),
            "Delete Test from your cloud database?"
        );
        assert_eq!(tn("time.minutes", 1), "1 minute ago");
        assert_eq!(tn("time.minutes", 3), "3 minutes ago");
    }

    #[test]
    fn russian_plural_categories() {
        let _guard = test_guard();
        set_locale(index_of("ru").unwrap());
        assert_eq!(tn("time.minutes", 1), "1 минуту назад");
        assert_eq!(tn("time.minutes", 3), "3 минуты назад");
        assert_eq!(tn("time.minutes", 11), "11 минут назад");
        set_locale(0);
    }

    #[test]
    fn portuguese_counts_zero_and_one_as_one() {
        let _guard = test_guard();
        let pt = index_of("pt").unwrap();
        set_locale(pt);
        assert_eq!(plural(pt, 0), "one");
        assert_eq!(plural(pt, 1), "one");
        assert_eq!(plural(pt, 2), "other");
        assert_eq!(tn("time.minutes", 1), "há 1 minuto");
        set_locale(0);
    }

    #[test]
    fn hindi_counts_zero_and_one_as_one() {
        let _guard = test_guard();
        let hi = index_of("hi").unwrap();
        set_locale(hi);
        assert_eq!(plural(hi, 0), "one");
        assert_eq!(plural(hi, 1), "one");
        assert_eq!(plural(hi, 2), "other");
        assert_eq!(tn("time.days", 1), "1 दिन पहले");
        set_locale(0);
    }
}
