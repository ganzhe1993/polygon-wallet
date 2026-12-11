use rune::{El, TextStyle, col, el, row, text};
use crate::app::State;
use crate::i18n;
use crate::model::SignPhase;
use crate::t;
use crate::theme::{metrics, AppTheme};
use crate::ui::{self, icons};


/// Fills the amount field with the whole balance, less the fee on the native asset. It sits in
/// the field's trailing slot so "max" reads as part of the amount, not a separate step below it.
pub(super) fn max_button(t: &AppTheme) -> El {
    row()
        .key("send/max")
        .role("button")
        .label(t!("send.max"))
        .focusable(true)
        .h(30.0)
        .px(metrics::PAD)
        .radius(9.0)
        .center()
        .fill(t.brand_soft)
        .hover(t.brand.alpha(0.24))
        .motion(rune::tok::motion::SNAPPY)
        .on_press(|s: &mut State| s.set_max_amount())
        .child(text(t!("send.max")).font(ui::MICRO).color(t.brand))
}

/// The scanner control inside the recipient field: an icon only, named for readers and tests.
/// It lives in `TextInput`'s trailing slot, so it shares the field's border and hit row.
pub(super) fn scan_icon(t: &AppTheme) -> El {
    row()
        .key("send/scan")
        .role("button")
        .label(t!("send.scan"))
        .focusable(true)
        .size(30.0, 30.0)
        .radius(9.0)
        .center()
        .fill(rune::Color::TRANSPARENT)
        .hover(t.brand_soft)
        .press(t.brand.alpha(0.24))
        .motion(rune::tok::motion::SNAPPY)
        .on_press(|s: &mut State| s.open_scan())
        .child(icons::scan(18.0, t.brand))
}

pub(super) fn info_row(t: &AppTheme, label: &'static str, value: String) -> El {
    row()
        .w_full()
        .h(30.0)
        .center_y()
        .child(
            text(label)
                .font(ui::BODY)
                .color(t.muted)
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
        .child(text(value).font(ui::MONO).color(t.text).truncate())
}

/// The same row as `info_row` for a value that is prose (a wallet name), not a figure. An
/// address, hash or amount is monospace; a name keeps the body face so it reads like a name.
pub(super) fn text_row(t: &AppTheme, label: &'static str, value: String) -> El {
    row()
        .w_full()
        .h(30.0)
        .center_y()
        .child(
            text(label)
                .font(ui::BODY)
                .color(t.muted)
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
        .child(text(value).font(ui::BODY).color(t.text).truncate())
}

pub(super) fn asset_picker(s: &State, t: &AppTheme) -> El {
    let mut track = row()
        .key("send/assets")
        .role("tablist")
        .label(t!("send.asset"))
        .w_full()
        .gap(metrics::PAD)
        .padding(metrics::PAD)
        .radius(14.0)
        .fill(t.surface);
    for asset in s.send_asset_order() {
        let selected = s.send.asset == asset;
        track = track.child(
            row()
                .key(format!("send/asset/{}", asset.symbol()))
                .role("tab")
                .label(asset.symbol())
                .checked(selected)
                .focusable(true)
                .grow(1.0)
                .h(38.0)
                .radius(10.0)
                .center()
                .fill(if selected {
                    t.surface_2
                } else {
                    rune::Color::TRANSPARENT
                })
                .hover(t.surface_2)
                .motion(rune::tok::motion::SNAPPY)
                .on_press(move |s: &mut State| s.pick_asset(asset))
                .child(
                    text(asset.symbol())
                        .font(TextStyle::new(13.0, if selected { 600.0 } else { 500.0 }))
                        .color(if selected { t.text } else { t.muted }),
                ),
        );
    }
    track
}

/// The send page's transfer-settings entry in the titlebar, a round disc matching the back
/// button. A page rather than a dialog: the order is something to drag and the caps are three
/// fields, neither of which fits over the amount form without hiding it.
pub(super) fn edit_assets(t: &AppTheme) -> El {
    let label = t!("send.edit");
    row()
        .key("send/edit")
        .role("button")
        .label(label)
        .help(label)
        .focusable(true)
        .size(34.0, 34.0)
        .radius(17.0)
        .center()
        .fill(t.surface_2)
        .border(1.0, t.line)
        .hover(ui::lighten(t.surface_2, t.dark))
        .press(t.line_strong)
        .motion(rune::tok::motion::SNAPPY)
        .on_press(|s: &mut State| s.open_send_settings())
        .child(icons::pencil(16.0, t.muted))
}

pub(super) fn signing_track(t: &AppTheme, phase: SignPhase) -> El {
    // The phase in `phase` is the one in flight: everything before it is done, everything after
    // it has not started. Nothing here can claim work that has not happened.
    let steps = [
        i18n::t(SignPhase::Authorizing.label_key()),
        i18n::t(SignPhase::Signing.label_key()),
        i18n::t(SignPhase::Broadcast.label_key()),
    ];
    let mut list = col().key("send/signing").w_full().gap(0.0).pt(metrics::PAD);
    for (i, label) in steps.iter().enumerate() {
        let done = i < phase.index();
        let active = i == phase.index();
        list = list.child(
            row()
                .key(format!("send/phase/{i}"))
                .w_full()
                .h(44.0)
                .gap(metrics::PAD)
                .center_y()
                .child(if done {
                    el().size(22.0, 22.0)
                        .radius(11.0)
                        .center()
                        .fill(t.ok.alpha(0.15))
                        .child(icons::check(13.0, t.ok))
                } else if active {
                    el().size(22.0, 22.0)
                        .radius(11.0)
                        .center()
                        .fill(t.brand_soft)
                        .child(el().size(8.0, 8.0).radius(4.0).fill(t.brand))
                } else {
                    el().size(22.0, 22.0)
                        .radius(11.0)
                        .border(1.5, t.line_strong)
                })
                .child(
                    text(*label)
                        .font(ui::BODY)
                        .color(if done || active { t.text } else { t.faint })
                        .grow(1.0)
                        .min_w(0.0)
                        .wrap(),
                ),
        );
    }
    list
}

