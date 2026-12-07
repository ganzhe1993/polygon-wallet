use rune::{Color, El, row, text};
use crate::theme::{AppTheme};
use super::typography::{LABEL, CAPTION_LH};

pub fn notice(t: &AppTheme, glyph: El, message: impl Into<String>) -> El {
    row()
        .w_full()
        .gap(10.0)
        .padding(12.0)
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
        .label(message)
        .h(38.0)
        .max_w(330.0)
        .px(16.0)
        .radius(19.0)
        .center()
        .fill(t.dark.then_some(t.surface_2).unwrap_or(t.text))
        .border(1.0, t.line_strong)
        .shadow(12.0, 24.0, t.shadow)
        .child(
            text(message.to_string())
                .font(LABEL)
                .color(t.dark.then_some(t.text).unwrap_or(Color::WHITE))
                .truncate(),
        )
}

