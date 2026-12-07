use rune::tok::motion;
use rune::{El, TextStyle, el, row, text};
use rune_kit::{Field, Kit, TextInput};
use crate::app::{State};
use crate::theme::{AppTheme};
use crate::ui::icons;
use super::typography::{BODY, LABEL, CAPTION, CAPTION_LH};
use super::color::lighten;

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

/// The compact brand action when it is only a glyph: a square button for a row whose text already
/// names the action. The glyph is decorative; `label` is what a reader announces.
pub fn primary_icon<F>(t: &AppTheme, label: impl Into<String>, key: &str, glyph: El, on: F) -> El
where
    F: Fn(&mut State) + 'static,
{
    let brand = crate::theme::brand_gradient(t.dark);
    row()
        .key(key)
        .role("button")
        .label(label.into())
        .focusable(true)
        .size(30.0, 30.0)
        .radius(10.0)
        .center()
        .fill(brand[0])
        .linear_gradient(2.35, [(0.0, brand[0]), (1.0, brand[1])])
        .border(1.0, t.on_brand.alpha(0.16))
        .shadow(5.0, 14.0, t.brand.alpha(if t.dark { 0.30 } else { 0.20 }))
        .hover_brightness(if t.dark { 1.08 } else { 0.96 })
        .press_brightness(0.92)
        .press_scale(0.94)
        .motion(motion::SNAPPY)
        .on_press(on)
        .child(glyph)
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

