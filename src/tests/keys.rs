//! Proves the code and the translation catalogs agree.
//!
//! `build.rs` proves the nine catalogs agree with each other. This test proves the *code* and
//! the catalogs agree: every `t!` or `tn!` key and every `i18n::tf` key names a string that is
//! really there, in the right shape. It runs under `cargo test`, so the check cannot be skipped
//! on a machine without Python.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::i18n;

// The call shapes this test looks for. Kept as `concat!` so the scanner does not find these
// literals in its own source.
const T_MACRO: &str = concat!("t", "!(");
const T_FN: &str = concat!("i18n::t", "(");
const TF_FN: &str = concat!("i18n::tf", "(");
const TN_MACRO: &str = concat!("tn", "!(");
const TN_FN: &str = concat!("i18n::tn", "(");

#[test]
fn every_key_the_code_names_exists_in_every_catalog() {
    let (plain, formatted, plural) = keys_in_source();
    assert!(
        !plain.is_empty() && !formatted.is_empty() && !plural.is_empty(),
        "the source scanner found no keys"
    );
    let source = i18n::LOCALES[0].1;
    let mut problems = Vec::new();

    // 1. Every key the code names exists in English, the source and the fallback.
    for key in plain.iter().chain(&formatted) {
        if lookup(source, key).is_none() {
            problems.push(format!("en.json has no `{key}`"));
        }
    }
    for base in &plural {
        if !has_plural_family(source, base) {
            problems.push(format!("en.json has no plural forms for `{base}`"));
        }
    }

    // 2. A plain lookup must not name a string with placeholders: they would be shown raw.
    for key in &plain {
        if let Some(text) = lookup(source, key) {
            let found = placeholders(text);
            if !found.is_empty() {
                problems.push(format!(
                    "`{key}` has {}: use i18n::tf, not t!/i18n::t",
                    sorted(&found)
                ));
            }
        }
    }

    // 3. The placeholder function is pointless on a string with no placeholder.
    for key in &formatted {
        if let Some(text) = lookup(source, key)
            && placeholders(text).is_empty()
        {
            problems.push(format!("`{key}` has no placeholder: use t!, not i18n::tf"));
        }
    }

    // 4. Every catalog carries the plain and formatted keys with the same placeholders, and the
    //    plural categories its language needs.
    for &(tag, catalog) in i18n::LOCALES {
        for key in plain.iter().chain(&formatted) {
            match lookup(catalog, key) {
                None => problems.push(format!("{tag}.json is missing `{key}`")),
                Some(text) => {
                    if let Some(reference) = lookup(source, key)
                        && placeholders(text) != placeholders(reference)
                    {
                        problems.push(format!(
                            "{tag}.json `{key}` uses {}, en uses {}",
                            sorted(&placeholders(text)),
                            sorted(&placeholders(reference))
                        ));
                    }
                }
            }
        }
        for base in &plural {
            for category in plural_categories(tag) {
                let key = format!("{base}.{category}");
                if lookup(catalog, &key).is_none() {
                    problems.push(format!("{tag}.json is missing `{key}`"));
                }
            }
        }
    }

    // 5. A plural base is a family, never a key of its own.
    for base in &plural {
        for &(tag, catalog) in i18n::LOCALES {
            if lookup(catalog, base).is_some() {
                problems.push(format!(
                    "{tag}.json has `{base}` as well as its plural forms"
                ));
            }
        }
    }

    assert!(
        problems.is_empty(),
        "{} translation problem(s):\n  {}",
        problems.len(),
        problems.join("\n  ")
    );
}

#[test]
fn the_scanner_reads_literal_keys_and_ignores_other_macros() {
    let mut plain = BTreeSet::new();
    collect(
        r#"assert!(x); format!("{}", y); t!("home.send"); i18n::t("home.receive")"#,
        T_MACRO,
        true,
        &mut plain,
    );
    collect(r#"i18n::t("home.receive")"#, T_FN, false, &mut plain);
    assert!(plain.contains("home.send"));
    assert!(plain.contains("home.receive"));
    assert_eq!(plain.len(), 2);
}

/// The plural categories each catalog must carry, matching `i18n::plural`.
fn plural_categories(tag: &str) -> &'static [&'static str] {
    match tag {
        "ru" => &["one", "few", "many", "other"],
        "zh-CN" | "zh-TW" | "ja" | "ko" => &["other"],
        _ => &["one", "other"],
    }
}

fn has_plural_family(table: &[(&str, &str)], base: &str) -> bool {
    let prefix = format!("{base}.");
    table.iter().any(|(key, _)| key.starts_with(&prefix))
}

/// The keys the code uses: plain, formatted (placeholders), and plural bases.
fn keys_in_source() -> (BTreeSet<String>, BTreeSet<String>, BTreeSet<String>) {
    let mut plain = BTreeSet::new();
    let mut formatted = BTreeSet::new();
    let mut plural = BTreeSet::new();
    let mut files = Vec::new();
    rust_sources(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut files,
    );
    for path in files {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        collect(&text, T_MACRO, true, &mut plain);
        collect(&text, T_FN, false, &mut plain);
        collect(&text, TF_FN, false, &mut formatted);
        collect(&text, TN_MACRO, true, &mut plural);
        collect(&text, TN_FN, false, &mut plural);
    }
    (plain, formatted, plural)
}

fn rust_sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_sources(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

/// Collects the string literal that follows `pattern`, when the pattern is a call and not the
/// tail of a longer macro name (`assert!`, `format!`). A dynamic key is skipped.
fn collect(text: &str, pattern: &str, macro_call: bool, out: &mut BTreeSet<String>) {
    let mut from = 0;
    while let Some(offset) = text[from..].find(pattern) {
        let at = from + offset;
        from = at + pattern.len();
        if macro_call
            && text[..at]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            continue;
        }
        if let Some(key) = literal_after(text, at + pattern.len()) {
            out.insert(key.to_string());
        }
    }
}

fn literal_after(text: &str, at: usize) -> Option<&str> {
    let rest = text[at..].trim_start();
    let rest = rest.strip_prefix('"')?;
    let end = rest.find('"')?;
    Some(&rest[..end])
}

fn lookup<'a>(table: &'a [(&'a str, &'a str)], key: &str) -> Option<&'a str> {
    table
        .iter()
        .find(|(candidate, _)| *candidate == key)
        .map(|(_, text)| *text)
}

fn placeholders(text: &str) -> BTreeSet<&str> {
    let mut found = BTreeSet::new();
    let mut rest = text;
    while let Some(start) = rest.find("{{") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else {
            break;
        };
        found.insert(after[..end].trim());
        rest = &after[end + 2..];
    }
    found
}

fn sorted(set: &BTreeSet<&str>) -> String {
    set.iter().copied().collect::<Vec<_>>().join(", ")
}
