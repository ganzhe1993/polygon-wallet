//! Amount formatting and parsing in the active locale's number style. Pure integer math on
//! base units: no `f64` ever carries a balance.

use crate::i18n;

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
                left == 3 || (left > 3 && (left - 3).is_multiple_of(2))
            } else {
                left.is_multiple_of(3)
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
fn split_amount(style: NumberStyle, text: &str) -> Option<(&str, &str)> {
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
