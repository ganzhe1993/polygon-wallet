use rune::{Color, El, row, text};
use crate::theme::{metrics, AppTheme};
use super::typography::{LABEL, CAPTION_LH};

pub fn notice(t: &AppTheme, glyph: El, message: impl Into<String>) -> El {
    row()
        .w_full()
        .gap(metrics::PAD)
        .padding(metrics::PAD)
        .radius(12.0)
        .fill(t.warn_soft)
        .items_start()
        .child(glyph)
        .child(
            text(message.into())
                .font(CAPTION_LH)
                .color(t.text)
                .grow(1.0)
                .min_w(0.0)
                .wrap(),
        )
}

/// The toast pill: floats over the bottom of the screen for a couple of seconds.
pub fn toast(t: &AppTheme, message: &str) -> El {
    row()
        .key("toast")
        .role("status")
        // The app speaks the toast through `Tx::announce` from `tick`, which also reaches a
        // reader while a modal sits above this layer and prunes it. Leaving the role's own
        // polite live region on would say the same words twice whenever no modal is open.
        .live_region(rune::LiveRegion::Off)
        .label(message)
        .h(38.0)
        .max_w(330.0)
        .px(metrics::PAD)
        .radius(19.0)
        .center()
        .fill(if t.dark { t.surface_2 } else { t.text })
        .border(1.0, t.line_strong)
        .shadow(12.0, 24.0, t.shadow)
        .child(
            text(message.to_string())
                .font(LABEL)
                .color(if t.dark { t.text } else { Color::WHITE })
                .truncate(),
        )
}

