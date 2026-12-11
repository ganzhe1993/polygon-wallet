use rune::tok::motion;
use rune::{El, row, text};
use crate::app::{State};
use crate::model;
use crate::theme::{metrics, AppTheme};
use crate::ui::icons;
use super::typography::{MICRO, MONO};

pub fn network_pill(t: &AppTheme, network: crate::model::Network) -> El {
    row()
        .key("badge/network")
        .role("status")
        .label(network.label())
        .h(22.0)
        .px(metrics::PAD)
        .radius(11.0)
        .center()
        .fill(t.brand_soft)
        .child(text(network.label()).font(MICRO).color(t.brand))
}

/// An address with a copy button. `short` truncates to a row; otherwise the whole address
/// wraps instead of cutting the middle out of it.
pub fn address_chip(t: &AppTheme, address: &str, short: bool, key: &str) -> El {
    copy_chip(t, address, short, key, "toast.copied")
}

/// A transaction hash shown whole, with a copy button and the hash's own toast.
pub fn hash_chip(t: &AppTheme, hash: &str, key: &str) -> El {
    copy_chip(t, hash, false, key, "toast.hash_copied")
}

/// The shared body of `address_chip` and `hash_chip`: a monospace value that wraps whole, with
/// a copy control that reports `toast`.
fn copy_chip(t: &AppTheme, value: &str, short: bool, key: &str, toast: &'static str) -> El {
    let shown = if short {
        model::short_address(value)
    } else {
        value.to_string()
    };
    let full = value.to_string();
    let chip = row()
        .key(key)
        .min_h(30.0)
        .py(metrics::PAD)
        .px(metrics::PAD)
        .gap(metrics::PAD)
        .radius(9.0)
        .center_y()
        .fill(t.surface_2);
    let chip = if short {
        chip.child(text(shown).font(MONO).color(t.muted).truncate())
    } else {
        chip.child(
            text(shown)
                .font(MONO)
                .color(t.muted)
                .grow(1.0)
                .min_w(0.0)
                .wrap_anywhere(),
        )
    };
    chip.child(
        row()
            .key(format!("{key}/copy"))
            .role("button")
            .label(crate::i18n::t("common.copy"))
            .help(crate::i18n::t("common.copy"))
            .focusable(true)
            .size(20.0, 20.0)
            .center()
            .radius(6.0)
            .hover(t.line)
            .motion(motion::SNAPPY)
            .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                tx.copy(full.clone());
                s.show_toast(toast, tx.clock());
            })
            .child(icons::copy(14.0, t.faint)),
    )
}

/// How long a copied secret stays on the clipboard when the OS offers no shorter expiry.
/// `Tx::copy_secret` also keeps it out of clipboard histories and sync where the platform has a
/// flag for that, and clears it if it still holds the value at the deadline.
const SECRET_COPY_HOLD: std::time::Duration = std::time::Duration::from_secs(90);

/// A generated secret shown once: monospace, wrapping, with a copy button that writes it as a
/// secret instead of a plain `Tx::copy`. The value is already on screen; this keeps the copy out
/// of the history and off the sync channel as far as the OS allows.
pub fn secret_value(t: &AppTheme, key: &str, value: &str) -> El {
    let copy = value.to_string();
    // The generated shape is eight groups of four. Breaking it deliberately after the fourth
    // group keeps a wrapped line from looking like a different value; the copy still carries the
    // string whole.
    let groups: Vec<&str> = value.split('-').collect();
    let shown = if groups.len() == 8 {
        format!("{}-\n{}", groups[..4].join("-"), groups[4..].join("-"))
    } else {
        value.to_string()
    };
    row()
        .key(key)
        .w_full()
        .min_h(46.0)
        .gap(metrics::PAD)
        .py(metrics::PAD)
        .px(metrics::PAD)
        .radius(12.0)
        .center_y()
        .fill(t.surface_2)
        .border(1.0, t.line)
        .child(
            text(shown)
                .font(MONO)
                .color(t.text)
                .grow(1.0)
                .min_w(0.0)
                .wrap_anywhere(),
        )
        .child(
            row()
                .key(format!("{key}/copy"))
                .role("button")
                .label(crate::i18n::t("common.copy"))
                .help(crate::i18n::t("common.copy"))
                .focusable(true)
                .h(28.0)
                .px(metrics::PAD)
                .gap(metrics::PAD)
                .radius(8.0)
                .center()
                .fill(t.surface)
                .border(1.0, t.line_strong)
                .hover(t.line)
                .motion(motion::SNAPPY)
                .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                    tx.copy_secret(copy.clone(), SECRET_COPY_HOLD);
                    s.show_toast("toast.copied", tx.clock());
                })
                .child(icons::copy(13.0, t.muted))
                .child(text(crate::i18n::t("common.copy")).font(MICRO).color(t.text)),
        )
}

