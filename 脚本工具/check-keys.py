#!/usr/bin/env python3
"""Check that every translation key the UI asks for exists in all nine catalogs.

`build.rs` already proves the catalogs agree with each other. This script proves the *code* and
the catalogs agree: a `t!("…")`/`tn!("…")` call must name a key that is really there, in the
right shape, in every locale.

Usage:  python3 scripts/check-keys.py [--quiet]

Exits 1 and lists every problem when anything is missing.
"""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SRC = ROOT / "src"
LOCALES = ROOT / "locales" / "app"

LOCALE_CODES = ["en", "zh-CN", "zh-TW", "ko", "ja", "ru", "es", "pt", "hi"]

# The plural categories each locale's `i18n::plural()` can actually return.
PLURAL_CATEGORIES = {
    "en": {"one", "other"},
    "es": {"one", "other"},
    "pt": {"one", "other"},
    "ru": {"one", "few", "many", "other"},
    "hi": {"one", "other"},
    "zh-CN": {"other"},
    "zh-TW": {"other"},
    "ja": {"other"},
    "ko": {"other"},
}

# `t!` and `tn!` are exported at the crate root; match them only when they are not the tail of a
# longer macro name such as `assert!`, `format!` or `print!`.
T_MACRO = re.compile(r'(?<![A-Za-z0-9_])t!\(\s*"([^"]+)"')
TN_MACRO = re.compile(r'(?<![A-Za-z0-9_])tn!\(\s*"([^"]+)"')
# The functions behind the macros, for the keys built without a macro.
T_FN = re.compile(r'i18n::t\(\s*"([^"]+)"')
TF_FN = re.compile(r'i18n::tf\(\s*"([^"]+)"')
TN_FN = re.compile(r'i18n::tn\(\s*"([^"]+)"')

PLACEHOLDER = re.compile(r"\{\{\s*([A-Za-z0-9_]+)\s*\}\}")


def placeholders(text: str) -> set[str]:
    return set(PLACEHOLDER.findall(text))


def used_keys() -> tuple[set[str], set[str], set[str]]:
    """The keys the code uses: plain, formatted (placeholders), and plural bases."""
    plain: set[str] = set()
    formatted: set[str] = set()
    plural: set[str] = set()

    for path in sorted(SRC.rglob("*.rs")):
        text = path.read_text(encoding="utf-8")
        # Skip the tests' own fixtures: they only re-read keys that the UI already uses.
        plain.update(T_MACRO.findall(text))
        plain.update(T_FN.findall(text))
        formatted.update(TF_FN.findall(text))
        plural.update(TN_MACRO.findall(text))
        plural.update(TN_FN.findall(text))

    return plain, formatted, plural


def main() -> int:
    quiet = "--quiet" in sys.argv

    catalogs = {}
    for code in LOCALE_CODES:
        path = LOCALES / f"{code}.json"
        if not path.exists():
            print(f"missing catalog: {path.relative_to(ROOT)}", file=sys.stderr)
            return 1
        catalogs[code] = json.loads(path.read_text(encoding="utf-8"))

    plain, formatted, plural = used_keys()
    source = catalogs["en"]
    problems: list[str] = []

    # 1. Every key the code names exists in English, the source and the fallback.
    for key in sorted(plain | formatted):
        if key not in source:
            problems.append(f"en.json has no `{key}`")
    for base in sorted(plural):
        if not any(k.startswith(f"{base}.") for k in source):
            problems.append(f"en.json has no plural forms for `{base}`")

    # 2. `t!` must not be used for a string with placeholders: they would be shown raw.
    for key in sorted(plain):
        if key in source and placeholders(source[key]):
            names = ", ".join(sorted(placeholders(source[key])))
            problems.append(f"`{key}` has {names}: use i18n::tf, not t!/i18n::t")

    # 3. `tf` is pointless on a string with no placeholder.
    for key in sorted(formatted):
        if key in source and not placeholders(source[key]):
            problems.append(f"`{key}` has no placeholder: use t!, not i18n::tf")

    # 4. Every locale carries the plain and formatted keys, with the same placeholders.
    for code in LOCALE_CODES[1:]:
        catalog = catalogs[code]
        for key in sorted(plain | formatted):
            if key not in catalog:
                problems.append(f"{code}.json is missing `{key}`")
            elif key in source and placeholders(catalog[key]) != placeholders(source[key]):
                problems.append(
                    f"{code}.json `{key}` uses "
                    f"{sorted(placeholders(catalog[key]))}, en uses {sorted(placeholders(source[key]))}"
                )
        for base in sorted(plural):
            missing = [
                f"{base}.{category}"
                for category in sorted(PLURAL_CATEGORIES[code])
                if f"{base}.{category}" not in catalog
            ]
            if missing:
                problems.append(f"{code}.json is missing {', '.join(missing)}")

    # 5. A plural base is a family, never a key of its own.
    for base in sorted(plural):
        for code in LOCALE_CODES:
            if base in catalogs[code]:
                problems.append(f"{code}.json has `{base}` as well as its plural forms")

    if problems:
        print(f"{len(problems)} translation problem(s):", file=sys.stderr)
        for problem in problems:
            print(f"  {problem}", file=sys.stderr)
        return 1

    if not quiet:
        print(
            f"ok: {len(plain)} keys, {len(formatted)} formatted, {len(plural)} plural families "
            f"across {len(LOCALE_CODES)} locales"
        )
    return 0


if __name__ == "__main__":
    sys.exit(main())
