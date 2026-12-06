//! Shared drawing: the phone's chrome, cards, buttons, rows, fields, badges and small opinions.
//!
//! Everything here is a pure function of its arguments plus `AppTheme`; handlers are closures the
//! caller supplies, so `view` stays a description of the screen.

use rune::tok::motion;
use rune::{
    Align, Color, Drag, El, Phase, Shape, TextCase, TextStyle, Transition, canvas_with, col, el,
    row, text,
};
use rune_kit::{Field, Kit, TextInput};

use crate::app::{Menu, State};
use crate::model;
use crate::theme::{AppTheme, metrics};

pub mod backup;
pub mod create;
pub mod guide;
pub mod home;
pub mod icons;
pub mod list;
pub mod lock;
pub mod password;
pub mod scan;
pub mod settings;
pub mod setup;

// ------------------------------------------------------------------- type

pub const TITLE: TextStyle = TextStyle::new(21.0, 600.0);
pub const HEADING: TextStyle = TextStyle::new(16.0, 600.0);
pub const AMOUNT: TextStyle = TextStyle::new(18.0, 600.0);
pub const BODY: TextStyle = TextStyle::new(14.0, 450.0);
pub const LABEL: TextStyle = TextStyle::new(13.0, 550.0);
pub const CAPTION: TextStyle = TextStyle::new(12.0, 450.0);
pub const MICRO: TextStyle = TextStyle::new(10.5, 600.0);
pub const MONO: TextStyle = TextStyle::new(12.5, 450.0).mono();
pub const BODY_LH: TextStyle = TextStyle::new(14.0, 450.0).lh(20.0);
pub const CAPTION_LH: TextStyle = TextStyle::new(12.0, 450.0).lh(17.0);

// ------------------------------------------------------------------ chrome

/// A section title above a card: small, upper-cased, quiet.
pub fn section(t: &AppTheme, label: impl Into<String>) -> El {
    text(label.into())
        .font(MICRO)
        .color(t.faint)
        .w_full()
        .px(4.0)
        .text_case(TextCase::Uppercase)
}

/// A section title with one compact action on the right, for "See all" beside a list heading.
pub fn section_row(t: &AppTheme, label: impl Into<String>, action: Option<El>) -> El {
    let mut head = row().w_full().px(4.0).center_y();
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

/// Whether this build runs on a phone, where the screen is the whole window.
///
/// The Settings interface block tunes the bottom menu against a phone's screen edge. A desktop
/// window already lays the same fixed frame out below its own titlebar band, so there the block
/// is hidden — a knob whose effect is already decided by the window's chrome. The stored values
/// still apply on every target, so a preference written on a phone keeps its bar.
pub const PHONE: bool = cfg!(not(any(
    target_os = "linux",
    target_os = "windows",
    target_os = "macos"
)));

/// The desktop window's titlebar: our band, the app name, and only minimize and close. The
/// fixed phone frame has nothing to maximize, so no maximize control exists at all. The band
/// itself drags the window; the buttons keep their own presses.
pub fn titlebar(t: &AppTheme) -> El {
    row()
        .key("window/titlebar")
        .w_full()
        .h(metrics::TITLEBAR_H)
        .pl(metrics::PAD)
        .pr(8.0)
        .gap(2.0)
        .center_y()
        .fill(t.surface)
        .border_sides([0.0, 0.0, 1.0, 0.0], t.line)
        .window_drag()
        .child(
            text(crate::i18n::t("app.name"))
                .font(CAPTION)
                .color(t.faint)
                .grow(1.0)
                .truncate(),
        )
        .child(window_button(
            t,
            "window/minimize",
            crate::i18n::t("common.minimize"),
            icons::minimize(14.0, t.muted),
            |tx| tx.minimize(),
        ))
        .child(window_button(
            t,
            "window/close",
            crate::i18n::t("common.close"),
            icons::close(14.0, t.muted),
            |tx| tx.close_window(),
        ))
}

fn window_button(
    t: &AppTheme,
    key: &'static str,
    label: impl Into<String>,
    icon: El,
    action: impl Fn(&mut rune::Tx) + 'static,
) -> El {
    el().key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .size(28.0, 28.0)
        .radius(14.0)
        .center()
        .hover(t.surface_2)
        .press(t.line_strong)
        .motion(motion::SNAPPY)
        .on_press_tx_any(move |tx: &mut rune::Tx| action(tx))
        .child(icon)
}

/// The screen's top bar: a back chevron, a title, and at most one trailing control.
pub fn header(t: &AppTheme, title: impl Into<String>, back: bool, trailing: Option<El>) -> El {
    let mut bar = row()
        .key("header")
        .w_full()
        .h(metrics::HEADER_H)
        .center_y()
        .gap(6.0)
        .px(metrics::PAD);
    if back {
        bar = bar.child(
            row()
                .key("header/back")
                .role("button")
                .label(crate::i18n::t("common.back"))
                .focusable(true)
                .size(34.0, 34.0)
                .radius(17.0)
                .center()
                .hover(t.surface_2)
                .press(t.line_strong)
                .motion(motion::SNAPPY)
                .on_press(|s: &mut State| s.back())
                .child(icons::back(18.0, t.text)),
        );
    } else {
        bar = bar.child(el().w(6.0));
    }
    bar = bar.child(
        text(title.into())
            .font(HEADING)
            .color(t.text)
            .grow(1.0)
            .truncate(),
    );
    if let Some(trailing) = trailing {
        bar = bar.child(trailing);
    }
    bar
}

/// 底部大导航菜单：钱包 / 设置，常驻所有屏幕。
pub fn bottom_menu(s: &State, t: &AppTheme) -> El {
    let menu = s.menu();
    // The button fills the whole bar: with a zero offset its content is centered in the
    // bar itself, not in a shorter area above a hard-coded safe-area inset. Device-specific
    // clearance is handled by the height/offset sliders instead.
    let button_h = s.layout.bottom_h;
    let offset = s.layout.bottom_offset;
    row()
        .key("menu")
        .role("tablist")
        .w_full()
        .h(s.layout.bottom_h)
        .px(metrics::PAD)
        .gap(10.0)
        .center_y()
        .fill(t.surface)
        .child(menu_button(
            t,
            "menu/wallet",
            icons::wallet(
                21.0,
                if menu == Menu::Wallet {
                    t.brand
                } else {
                    t.faint
                },
            ),
            crate::i18n::t("menu.wallet"),
            menu == Menu::Wallet,
            button_h,
            offset,
            |s: &mut State, tx: &mut rune::Tx| s.press_menu(Menu::Wallet, tx),
        ))
        .child(menu_button(
            t,
            "menu/settings",
            icons::settings(
                21.0,
                if menu == Menu::Settings {
                    t.brand
                } else {
                    t.faint
                },
            ),
            crate::i18n::t("menu.settings"),
            menu == Menu::Settings,
            button_h,
            offset,
            |s: &mut State, tx: &mut rune::Tx| s.press_menu(Menu::Settings, tx),
        ))
}

fn menu_button<F>(
    t: &AppTheme,
    key: &str,
    icon: El,
    label: impl Into<String>,
    active: bool,
    height: f32,
    offset: f32,
    on: F,
) -> El
where
    F: Fn(&mut State, &mut rune::Tx) + 'static,
{
    let label = label.into();
    let color = if active { t.brand } else { t.faint };
    col()
        .key(key)
        .role("tab")
        .label(label.clone())
        .checked(active)
        .focusable(true)
        .grow(1.0)
        .min_w(0.0)
        .h(height)
        .gap(4.0)
        .center()
        .radius(14.0)
        .offset(0.0, offset)
        .motion(motion::SNAPPY)
        .on_press_tx(on)
        .child(icon)
        .child(text(label).font(CAPTION).color(color).truncate())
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
                .gap(14.0)
                .padding(metrics::PAD)
                .pb(metrics::PAD + 8.0)
                .children(children),
        )
}

/// The screen's main actions, now inside the scrollable body above the bottom menu.
pub fn footer(children: impl IntoIterator<Item = El>) -> El {
    col()
        .key("footer")
        .w_full()
        .gap(8.0)
        .pt(10.0)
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
    row()
        .key("footer")
        .w_full()
        .gap(8.0)
        .pt(10.0)
        .children(children.into_iter().map(|button| {
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(button.h(48.0).radius(14.0))
        }))
}

// ------------------------------------------------------------------- cards

pub fn card(t: &AppTheme) -> El {
    col()
        .w_full()
        .gap(10.0)
        .padding(16.0)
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

// ----------------------------------------------------------------- buttons

/// The screen's main action: brand fill, full width, 52 pt tall.
pub fn primary<F>(t: &AppTheme, label: impl Into<String>, key: &str, enabled: bool, on: F) -> El
where
    F: Fn(&mut State) + 'static,
{
    let label = label.into();
    let base = row()
        .key(key)
        .role("button")
        .label(label.clone())
        .focusable(enabled)
        .w_full()
        .h(52.0)
        .radius(16.0)
        .center()
        .motion(motion::SNAPPY)
        .child(
            text(label)
                .font(TextStyle::new(15.0, 600.0))
                .color(if enabled { t.on_brand } else { t.faint }),
        );
    if enabled {
        base.fill(t.brand)
            .hover(lighten(t.brand, t.dark))
            .press(lighten(lighten(t.brand, t.dark), t.dark))
            .press_scale(0.985)
            .on_press(on)
    } else {
        base.fill(t.surface_2).border(1.0, t.line)
    }
}

/// [`primary`] for an action that needs the runtime clock or the clipboard.
pub fn primary_tx<F>(t: &AppTheme, label: impl Into<String>, key: &str, enabled: bool, on: F) -> El
where
    F: Fn(&mut State, &mut rune::Tx) + 'static,
{
    let label = label.into();
    let base = row()
        .key(key)
        .role("button")
        .label(label.clone())
        .focusable(enabled)
        .w_full()
        .h(52.0)
        .radius(16.0)
        .center()
        .motion(motion::SNAPPY)
        .child(
            text(label)
                .font(TextStyle::new(15.0, 600.0))
                .color(if enabled { t.on_brand } else { t.faint }),
        );
    if enabled {
        base.fill(t.brand)
            .hover(lighten(t.brand, t.dark))
            .press(lighten(lighten(t.brand, t.dark), t.dark))
            .press_scale(0.985)
            .on_press_tx(on)
    } else {
        base.fill(t.surface_2).border(1.0, t.line)
    }
}

/// A quieter action: outlined, same height as `primary`.
pub fn secondary<F>(t: &AppTheme, label: impl Into<String>, key: &str, on: F) -> El
where
    F: Fn(&mut State) + 'static,
{
    let label = label.into();
    row()
        .key(key)
        .role("button")
        .label(label.clone())
        .focusable(true)
        .w_full()
        .h(46.0)
        .radius(14.0)
        .center()
        .fill(t.surface)
        .border(1.0, t.line_strong)
        .hover(t.surface_2)
        .press(t.line)
        .motion(motion::SNAPPY)
        .on_press(on)
        .child(text(label).font(LABEL).color(t.text))
}

/// [`secondary`] for an action that needs the runtime (a file dialog or clipboard read).
pub fn secondary_tx<F>(t: &AppTheme, label: impl Into<String>, key: &str, on: F) -> El
where
    F: Fn(&mut State, &mut rune::Tx) + 'static,
{
    let label = label.into();
    row()
        .key(key)
        .role("button")
        .label(label.clone())
        .focusable(true)
        .w_full()
        .h(46.0)
        .radius(14.0)
        .center()
        .fill(t.surface)
        .border(1.0, t.line_strong)
        .hover(t.surface_2)
        .press(t.line)
        .motion(motion::SNAPPY)
        .on_press_tx(on)
        .child(text(label).font(LABEL).color(t.text))
}

/// The compact pill both `*_fit` actions are built on: hugs its label instead of filling the
/// width, so it fits beside a one-line note in a `row()`. Height and padding are smaller than
/// `primary`/`secondary` because the row also carries text, not just actions.
fn fit_button(label: String, key: &str) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .w_fit()
        .h(34.0)
        .px(12.0)
        .radius(12.0)
        .center()
        .motion(motion::SNAPPY)
}

/// A brand action sized to its label: for a compact row that already holds text.
pub fn primary_fit<F>(t: &AppTheme, label: impl Into<String>, key: &str, on: F) -> El
where
    F: Fn(&mut State) + 'static,
{
    let label = label.into();
    fit_button(label.clone(), key)
        .fill(t.brand)
        .hover(lighten(t.brand, t.dark))
        .press(lighten(lighten(t.brand, t.dark), t.dark))
        .press_scale(0.985)
        .on_press(on)
        .child(text(label).font(LABEL).color(t.on_brand))
}

/// [`secondary`] in the danger colour, for the action a confirmation exists to guard.
/// `enabled` is how a confirmation that needs an answer says so: a disabled button keeps its
/// place and its label, takes no press and reads faint, rather than disappearing mid-dialog.
pub fn danger_tx<F>(t: &AppTheme, label: impl Into<String>, key: &str, enabled: bool, on: F) -> El
where
    F: Fn(&mut State, &mut rune::Tx) + 'static,
{
    let label = label.into();
    let base = row()
        .key(key)
        .role("button")
        .label(label.clone())
        .focusable(enabled)
        .disabled(!enabled)
        .w_full()
        .h(46.0)
        .radius(14.0)
        .center()
        .motion(motion::SNAPPY);
    if enabled {
        base.fill(t.danger_soft)
            .hover(t.danger.alpha(0.22))
            .press(t.danger_soft)
            .on_press_tx(on)
            .child(text(label).font(LABEL).color(t.danger))
    } else {
        base.fill(t.surface_2)
            .border(1.0, t.line)
            .child(text(label).font(LABEL).color(t.faint))
    }
}

/// [`nav_row`] for an action that needs the runtime (copying, opening a link).
pub fn nav_row_tx<F>(
    t: &AppTheme,
    key: &str,
    title: impl Into<String>,
    value: Option<String>,
    on: F,
) -> El
where
    F: Fn(&mut State, &mut rune::Tx) + 'static,
{
    let title = title.into();
    let mut right = row().gap(6.0).center_y();
    if let Some(value) = value {
        right = right.child(text(value).font(CAPTION).color(t.muted).truncate());
    }
    right = right.child(icons::chevron_right(16.0, t.faint));
    row()
        .key(key)
        .role("button")
        .label(title.clone())
        .focusable(true)
        .w_full()
        .min_h(46.0)
        .gap(10.0)
        .center_y()
        .radius(10.0)
        .px(2.0)
        .hover(t.surface_2)
        .press(t.line)
        .motion(motion::SNAPPY)
        .on_press_tx(on)
        .child(text(title).font(BODY).color(t.text).grow(1.0).truncate())
        .child(right)
}

// ------------------------------------------------------------------ fields

/// A labelled text field. `Field` draws the visible label; the input keeps its own for readers.
pub fn labelled(k: &Kit, label: impl Into<String>, input: El) -> El {
    Field::new().label(label).control(input).build(k)
}

/// A single-line input bound to `field`, with the kit's focus ring and invalid state.
///
/// `edit` is read for this frame's text; `field` is the write path the input calls back into.
/// `key` names the input itself, so a test or a screen reader can reach the field it types into.
pub fn input<S, F>(
    k: &Kit,
    key: &str,
    edit: &rune::TextEdit,
    field: F,
    placeholder: &str,
    secure: bool,
) -> El
where
    S: 'static,
    F: for<'a> Fn(&'a mut S) -> &'a mut rune::TextEdit + Clone + 'static,
{
    input_trailing(k, key, edit, field, placeholder, secure, None)
}

/// [`input`] with one accessory inside the box's trailing edge, such as the recipient
/// scanner in the Send form. The accessory is part of the field, not a second control beside
/// it, so it shares the border, focus ring and hit area.
pub fn input_trailing<S, F>(
    k: &Kit,
    key: &str,
    edit: &rune::TextEdit,
    field: F,
    placeholder: &str,
    secure: bool,
    trailing: Option<El>,
) -> El
where
    S: 'static,
    F: for<'a> Fn(&'a mut S) -> &'a mut rune::TextEdit + Clone + 'static,
{
    let mut input = TextInput::new(edit)
        .placeholder(placeholder)
        .width(None)
        .height(44.0)
        .on_edit(field);
    if secure {
        input = input.secure();
    }
    if let Some(trailing) = trailing {
        input = input.trailing(trailing);
    }
    input.build(k).key(key)
}

// ------------------------------------------------------------------ pieces

/// The chain pill: the app only connects to Polygon mainnet.
pub fn network_pill(t: &AppTheme, network: crate::model::Network) -> El {
    row()
        .key("badge/network")
        .role("status")
        .label(network.label())
        .h(22.0)
        .px(8.0)
        .radius(11.0)
        .center()
        .fill(t.brand_soft)
        .child(text(network.label()).font(MICRO).color(t.brand))
}

/// The dark modules of a QR code; the four-module quiet zone is added when painting.
pub(crate) struct QrCells {
    pub(crate) side: i32,
    pub(crate) dark: Vec<(i32, i32)>,
}

pub(crate) fn qr_cells(text: &str) -> QrCells {
    let Ok(code) = qrcodegen::QrCode::encode_text(text, qrcodegen::QrCodeEcc::Medium) else {
        return QrCells {
            side: 21,
            dark: Vec::new(),
        };
    };
    let side = code.size();
    let mut dark = Vec::new();
    for y in 0..side {
        for x in 0..side {
            if code.get_module(x, y) {
                dark.push((x, y));
            }
        }
    }
    QrCells { side, dark }
}

/// A scannable QR for `text`, painted as vector modules so it stays sharp at any window scale.
/// The white field and quiet zone are part of the element, so it scans in both themes.
pub fn qr(key: &str, text: &str, size: f32) -> El {
    const QUIET: i32 = 4;
    let cells = qr_cells(text);
    canvas_with(move |[w, h], _| {
        let total = cells.side + 2 * QUIET;
        let module = (w.min(h) / total as f32).floor().max(1.0);
        let drawn = total as f32 * module;
        let ox = (w - drawn) / 2.0;
        let oy = (h - drawn) / 2.0;
        let mut shape = Shape::new().rect([ox, oy, drawn, drawn], Color::WHITE);
        for &(x, y) in &cells.dark {
            shape = shape.rect(
                [
                    ox + (x + QUIET) as f32 * module,
                    oy + (y + QUIET) as f32 * module,
                    module,
                    module,
                ],
                Color::BLACK,
            );
        }
        shape
    })
    .key(key)
    .role("img")
    .label(crate::i18n::t("receive.qr"))
    .size(size, size)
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
        .py(6.0)
        .px(10.0)
        .gap(8.0)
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
            .on_press_tx(move |s: &mut State, tx: &mut rune::Tx| {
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
        .gap(8.0)
        .py(10.0)
        .px(12.0)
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
                .px(10.0)
                .gap(6.0)
                .radius(8.0)
                .center()
                .fill(t.surface)
                .border(1.0, t.line_strong)
                .hover(t.line)
                .motion(motion::SNAPPY)
                .on_press_tx(move |s: &mut State, tx: &mut rune::Tx| {
                    tx.copy_secret(copy.clone(), SECRET_COPY_HOLD);
                    s.show_toast("toast.copied", tx.clock());
                })
                .child(icons::copy(13.0, t.muted))
                .child(text(crate::i18n::t("common.copy")).font(MICRO).color(t.text)),
        )
}

/// A labelled checkbox for an acknowledgement that gates an unrecoverable step ("I saved this
/// password"). The row is the control; the box inside is painted and hidden from readers.
pub fn ack<S: 'static, F>(
    t: &AppTheme,
    key: &str,
    label: impl Into<String>,
    checked: bool,
    on: F,
) -> El
where
    F: Fn(&mut S) + 'static,
{
    let label = label.into();
    row()
        .key(key)
        .role("checkbox")
        .label(label.clone())
        .checked(checked)
        .focusable(true)
        .w_full()
        .gap(10.0)
        .items_start()
        .on_press(on)
        .child(
            el().size(20.0, 20.0)
                .radius(6.0)
                .center()
                .fill(if checked { t.brand } else { t.surface_2 })
                .border(1.0, if checked { t.brand } else { t.line_strong })
                .child(if checked {
                    icons::check(13.0, t.bg)
                } else {
                    el()
                }),
        )
        .child(
            text(label)
                .font(CAPTION_LH)
                .color(t.text)
                .grow(1.0)
                .min_w(0.0)
                .wrap(),
        )
}

/// An empty state: a circled glyph, a title and one quiet paragraph.
pub fn empty(t: &AppTheme, glyph: El, title: impl Into<String>, body: impl Into<String>) -> El {
    col()
        .w_full()
        .gap(10.0)
        .padding(24.0)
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

/// A one-line notice: warning tint for anything the user must read before going on.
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

/// A confirmation dialog: a scrim that calls `on_dismiss`, and a panel centred on both axes at
/// 90% of the screen width (the phone-sized equivalent of `90vw`), carrying a title, one line of
/// body text, optional extra content (a field the answer needs) and the actions.
/// Keys: `sheet`, `sheet/panel`.
pub fn sheet<F>(
    t: &AppTheme,
    title: impl Into<String>,
    body: impl Into<String>,
    content: Option<El>,
    actions: Vec<El>,
    on_dismiss: F,
) -> El
where
    F: Fn(&mut State) + Clone + 'static,
{
    let dismiss = on_dismiss.clone();
    let mut panel = col()
        .key("sheet/panel")
        .w_frac(0.9)
        .gap(12.0)
        .padding(20.0)
        .pb(24.0)
        .radius(24.0)
        .fill(t.surface)
        .border(1.0, t.line)
        .shadow(0.0, 40.0, t.shadow)
        // A press inside the panel is the dialog's, not a dismissal. Without this a tap on the
        // body text, or on a control that is disabled, walks up to the scrim's on_dismiss.
        .on_press(|_: &mut State| {})
        .child(
            text(title.into())
                .font(HEADING)
                .color(t.text)
                .w_full()
                .wrap(),
        )
        .child(
            text(body.into())
                .font(BODY_LH)
                .color(t.muted)
                .w_full()
                .wrap(),
        );
    if let Some(content) = content {
        panel = panel.child(content);
    }
    col()
        .key("sheet")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .center()
        .fill(Color::BLACK.alpha(0.45))
        .on_press(move |s: &mut State| dismiss(s))
        .child(panel.child(el().h(4.0)).children(actions))
}

/// A dialog whose body is a list of elements rather than a title and one paragraph, for content
/// that needs its own rows (a transfer's amount, addresses, hash and actions). The panel is the
/// modal surface, so Rune traps focus, hides the page underneath from assistive technology, and
/// dismisses on Escape or an outside press; `on_dismiss` is the one way out.
/// Keys: `{key}` (the scrim), `{key}/panel`.
pub fn dialog<F>(
    t: &AppTheme,
    key: &str,
    label: impl Into<String>,
    children: Vec<El>,
    on_dismiss: F,
) -> El
where
    F: Fn(&mut State) + 'static,
{
    col()
        .key(key)
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .center()
        .fill(Color::BLACK.alpha(0.45))
        .child(
            col()
                .key(format!("{key}/panel"))
                .role("dialog")
                .label(label.into())
                .w_frac(0.9)
                .gap(12.0)
                .padding(20.0)
                .pb(24.0)
                .radius(24.0)
                .fill(t.surface)
                .border(1.0, t.line)
                .shadow(0.0, 40.0, t.shadow)
                .modal(true, on_dismiss)
                .children(children),
        )
}

// ----------------------------------------------------------------- helpers

/// A brighter version of `c` for hover on a filled control.
pub fn lighten(c: Color, dark: bool) -> Color {
    let [l, a, b, alpha] = c.to_oklab();
    let step = if dark { 0.06 } else { -0.05 };
    Color::from_oklab([(l + step).clamp(0.0, 1.0), a, b, alpha])
}

/// The screen frame: background, a top bar (子菜单 or 标题), body, in-body actions,
/// and the always-on bottom menu. `screen` names the key so a swap animates.
pub fn screen(
    s: &State,
    screen: &'static str,
    t: &AppTheme,
    top: El,
    body: El,
    footer: Option<El>,
) -> El {
    frame(screen, t, top, body, footer).child(bottom_menu(s, t))
}

/// A left-to-right drag anywhere on the page is the same navigation as its back button.
///
/// The page still scrolls vertically: the horizontal claim only starts once sideways travel
/// leads, so a scroll that wobbles sideways stays a scroll. A finished gesture must also run
/// clearly to the right (and further than it moved vertically) before it navigates, which keeps
/// a short drag on a control from leaving the page. A press on a text field keeps its own
/// selection under a mouse.
pub fn swipe_back(root: El) -> El {
    /// How far right (points, of the 390-wide phone) a drag must travel to count as a swipe.
    const MIN_DX: f32 = 64.0;
    root.claims_drag_axis(true)
        .on_drag(|s: &mut State, d: &mut Drag, _tx: &mut rune::Tx| {
            if d.phase == Phase::Up
                && !d.cancelled()
                && d.dx >= MIN_DX
                && d.dx > d.dy.abs() * 1.2
            {
                s.back();
            }
        })
}

/// The same frame without the bottom menu: the setup gate owns the window before either tab
/// has anything to show, so a tab that only leads back to the gate is not drawn.
pub fn gate_screen(
    screen: &'static str,
    t: &AppTheme,
    top: El,
    body: El,
    footer: Option<El>,
) -> El {
    frame(screen, t, top, body, footer)
}

fn frame(screen: &'static str, t: &AppTheme, top: El, body: El, footer: Option<El>) -> El {
    let mut root = col()
        .key(format!("screen/{screen}"))
        .w_full()
        .h_full()
        .fill(t.bg)
        .transition(Transition::opacity())
        .child(top)
        .child(body);
    if let Some(footer) = footer {
        root = root.child(footer);
    }
    root
}
