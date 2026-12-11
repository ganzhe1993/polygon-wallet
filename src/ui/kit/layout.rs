use rune::tok::motion;
use rune::{Align, El, TextCase, col, el, row, text};
use crate::app::{State};
use crate::theme::{AppTheme, metrics};
use super::typography::{HEADING, MICRO, BODY_LH};

pub fn section(t: &AppTheme, label: impl Into<String>) -> El {
    text(label.into())
        .font(MICRO)
        .color(t.faint)
        .w_full()
        .px(metrics::PAD)
        .text_case(TextCase::Uppercase)
}

/// A section title with one compact action on the right, for "See all" beside a list heading.
pub fn section_row(t: &AppTheme, label: impl Into<String>, action: Option<El>) -> El {
    let mut head = row().w_full().px(metrics::PAD).center_y();
    head = head.child(
        text(label.into())
            .font(MICRO)
            .color(t.faint)
            .text_case(TextCase::Uppercase)
            .grow(1.0)
            .min_w(0.0)
            .truncate(),
    );
    if let Some(action) = action {
        head = head.child(action);
    }
    head
}

/// A scrollable body: grows into the space under the header and keeps the safe-area padding.
///
/// Rune measures a scroll viewport's first child and does not count the viewport's own padding
/// in the scroll range: scrolled to the bottom, the last child stops flush with the viewport
/// edge. So the padding lives on the content column, not on the viewport — otherwise the card
/// at the end of a long screen kisses the bottom menu, at any bar height.
pub fn body(children: impl IntoIterator<Item = El>) -> El {
    col()
        .key("body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(Default::default())
        .child(
            col()
                .key("body/content")
                .w_full()
                .gap(metrics::PAD)
                .padding(metrics::PAD)
                .pb(metrics::PAD)
                .children(children),
        )
}

/// The screen's main actions, now inside the scrollable body above the bottom menu.
pub fn footer(children: impl IntoIterator<Item = El>) -> El {
    col()
        .key("footer")
        .w_full()
        .gap(metrics::PAD)
        .pt(metrics::PAD)
        .children(children)
}

/// Peer actions on one line, each an equal share of the width, all the same height.
///
/// A lone main action stays full width in `footer`. When the choice is between buttons — submit
/// beside cancel — stacking two full-width buttons wastes the row and gives them two different
/// heights (`primary` is 52, `secondary` 46); this puts them side by side instead. The share
/// comes from `grow`, which sets flex-basis to 0, so the two halves are equal whatever their
/// labels: three or more buttons would divide the row the same way.
pub fn actions(children: impl IntoIterator<Item = El>) -> El {
    button_row(children).key("footer").pt(metrics::PAD)
}

/// The bare row behind `actions`, for peer buttons inside a card instead of at the screen's
/// foot: the same equal shares and one height, without the footer's name or top inset. A card
/// that offers "back it up" beside "later" should not stack them as if one outranked the other.
/// The row is as tall as a secondary action, so a submit/cancel pair reads as one bar.
pub fn button_row(children: impl IntoIterator<Item = El>) -> El {
    row()
        .w_full()
        .gap(metrics::PAD)
        .children(children.into_iter().map(|button| {
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(button.h(46.0).radius(14.0))
        }))
}

pub fn card(t: &AppTheme) -> El {
    col()
        .w_full()
        .gap(metrics::PAD)
        .padding(metrics::PAD)
        .radius(metrics::CARD_RADIUS)
        .fill(t.surface)
        .border(1.0, t.line)
}

/// A card that is one big button: `card` plus hover, press and a keyboard path.
pub fn tap_card<F>(t: &AppTheme, key: &str, label: impl Into<String>, on: F) -> El
where
    F: Fn(&mut State) + 'static,
{
    card(t)
        .key(key)
        .role("button")
        .label(label.into())
        .focusable(true)
        .hover(t.surface_2)
        .press(t.surface_2)
        .motion(motion::SNAPPY)
        .on_press(on)
}

pub fn divider(t: &AppTheme) -> El {
    el().w_full().h(1.0).fill(t.line)
}

/// An empty state: a circled glyph, a title and one quiet paragraph.
pub fn empty(t: &AppTheme, glyph: El, title: impl Into<String>, body: impl Into<String>) -> El {
    col()
        .w_full()
        .gap(metrics::PAD)
        .padding(metrics::PAD)
        .items_center()
        .child(
            el().size(56.0, 56.0)
                .radius(28.0)
                .center()
                .fill(t.surface_2)
                .child(glyph),
        )
        .child(
            text(title.into())
                .font(HEADING)
                .color(t.text)
                .align(Align::Center),
        )
        .child(
            text(body.into())
                .font(BODY_LH)
                .color(t.muted)
                .w_full()
                .wrap()
                .align(Align::Center),
        )
}

