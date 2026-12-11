use rune::tok::motion;
use rune::{El, el, row, text};
use rune_kit::{Field, Kit, TextInput};
use crate::app::{State};
use crate::theme::{metrics, AppTheme};
use crate::ui::icons;
use super::typography::{BODY, BUTTON, LABEL, CAPTION, CAPTION_LH};
use super::color::lighten;

/// The look a [`button`] wears: its height, radius, font, ink and fill, so a call site never
/// restates 52/46 points or a text weight.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Look {
    /// The screen's one main action: brand fill, 52 points tall.
    Primary,
    /// A quieter outlined action, 46 points tall.
    Secondary,
    /// The action a confirmation exists to guard, in the danger colour.
    Danger,
}

/// The one button body: `look` supplies the geometry and paint, `enabled` supplies the press.
///
/// The public wrappers below differ only in the handler signature they accept, so they share this
/// body. Copying it instead is how the disabled state drifted apart between `primary` and
/// `danger_tx`: one took itself out of the tab order and the other also said it was disabled.
fn button(
    t: &AppTheme,
    look: Look,
    label: String,
    key: &str,
    enabled: bool,
    on: impl Fn(&mut State, &mut rune::Tx) + 'static,
) -> El {
    let (height, radius, font) = match look {
        Look::Primary => (52.0, 16.0, BUTTON),
        Look::Secondary | Look::Danger => (46.0, 14.0, LABEL),
    };
    let ink = if !enabled {
        t.faint
    } else {
        match look {
            Look::Primary => t.on_brand,
            Look::Secondary => t.text,
            Look::Danger => t.danger,
        }
    };
    let base = row()
        .key(key)
        .role("button")
        .label(label.clone())
        .focusable(enabled)
        // `focusable(false)` only takes the control out of the tab order; without this a reader
        // would still announce an available button.
        .disabled(!enabled)
        .w_full()
        .h(height)
        .radius(radius)
        .center()
        .motion(motion::SNAPPY)
        // A one-line control is never allowed to paint past its own box: in a row of peers a
        // long locale ellipsizes inside the button instead of running into its neighbour.
        .child(text(label).font(font).color(ink).truncate());
    if !enabled {
        return base.fill(t.surface_2).border(1.0, t.line);
    }
    let live = match look {
        Look::Primary => base
            .fill(t.brand)
            .hover(lighten(t.brand, t.dark))
            .press(lighten(lighten(t.brand, t.dark), t.dark))
            .press_scale(0.985),
        Look::Secondary => base
            .fill(t.surface)
            .border(1.0, t.line_strong)
            .hover(t.surface_2)
            .press(t.line),
        Look::Danger => base
            .fill(t.danger_soft)
            .hover(t.danger.alpha(0.22))
            .press(t.danger_soft),
    };
    live.on_press(on)
}

/// The screen's one main action. `enabled` keeps its place and its label while it cannot be taken.
pub fn primary<F>(t: &AppTheme, label: impl Into<String>, key: &str, enabled: bool, on: F) -> El
where
    F: Fn(&mut State) + 'static,
{
    button(t, Look::Primary, label.into(), key, enabled, move |s: &mut State, _: &mut rune::Tx| {
        on(s)
    })
}

/// [`primary`] for an action that needs the runtime clock or the clipboard.
pub fn primary_tx<F>(t: &AppTheme, label: impl Into<String>, key: &str, enabled: bool, on: F) -> El
where
    F: Fn(&mut State, &mut rune::Tx) + 'static,
{
    button(t, Look::Primary, label.into(), key, enabled, on)
}

/// A quieter action: outlined, 46 points tall.
pub fn secondary<F>(t: &AppTheme, label: impl Into<String>, key: &str, on: F) -> El
where
    F: Fn(&mut State) + 'static,
{
    button(t, Look::Secondary, label.into(), key, true, move |s: &mut State, _: &mut rune::Tx| {
        on(s)
    })
}

/// [`secondary`] for an action that needs the runtime (a file dialog or clipboard read).
pub fn secondary_tx<F>(t: &AppTheme, label: impl Into<String>, key: &str, on: F) -> El
where
    F: Fn(&mut State, &mut rune::Tx) + 'static,
{
    button(t, Look::Secondary, label.into(), key, true, on)
}

/// [`secondary`] in the danger colour, for the action a confirmation exists to guard.
/// `enabled` is how a confirmation that needs an answer says so: a disabled button keeps its
/// place and its label, takes no press and reads faint, rather than disappearing mid-dialog.
pub fn danger_tx<F>(t: &AppTheme, label: impl Into<String>, key: &str, enabled: bool, on: F) -> El
where
    F: Fn(&mut State, &mut rune::Tx) + 'static,
{
    button(t, Look::Danger, label.into(), key, enabled, on)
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
    let mut right = row().gap(metrics::PAD).center_y();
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
        .gap(metrics::PAD)
        .center_y()
        .radius(10.0)
        .px(metrics::PAD)
        .hover(t.surface_2)
        .press(t.line)
        .motion(motion::SNAPPY)
        .on_press(on)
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
///
/// A focused field owns Return, so `submit` runs when the user presses it, the way the
/// screen's primary action does; a form that only draws a button would otherwise leave the
/// key doing nothing. Keep it the same action the button calls, with the same guard (working,
/// invalid, empty) so Return cannot outrun the button's disabled state.
pub fn input_submit<S, F>(
    k: &Kit,
    key: &str,
    edit: &rune::TextEdit,
    field: F,
    placeholder: &str,
    secure: bool,
    submit: impl Fn(&mut S, &mut rune::Tx) + 'static,
) -> El
where
    S: 'static,
    F: for<'a> Fn(&'a mut S) -> &'a mut rune::TextEdit + Clone + 'static,
{
    input_builder(
        edit,
        field,
        InputSpec {
            placeholder,
            secure,
            mode: rune::InputMode::Text,
            trailing: None,
        },
    )
    .on_submit(submit)
    .build(k)
    .key(key)
}

/// A trailing-slot field's own choices: its platform keyboard hint and the accessory inside
/// the box's edge.
pub struct InputTrailing {
    /// `Decimal` asks for a number pad instead of the full text keyboard; it changes no
    /// pixels and no keys, only what the OS shows on a phone.
    pub mode: rune::InputMode,
    pub trailing: Option<El>,
}

/// [`input_submit`] with one accessory inside the box's trailing edge, such as the recipient
/// scanner in the Send form. The accessory is part of the field, not a second control beside
/// it, so it shares the border, focus ring and hit area.
pub fn input_trailing<S, F>(
    k: &Kit,
    key: &str,
    edit: &rune::TextEdit,
    field: F,
    placeholder: &str,
    look: InputTrailing,
    submit: impl Fn(&mut S, &mut rune::Tx) + 'static,
) -> El
where
    S: 'static,
    F: for<'a> Fn(&'a mut S) -> &'a mut rune::TextEdit + Clone + 'static,
{
    input_builder(
        edit,
        field,
        InputSpec {
            placeholder,
            secure: false,
            mode: look.mode,
            trailing: look.trailing,
        },
    )
    .on_submit(submit)
    .build(k)
    .key(key)
}

/// What the public input wrappers set differently. Grouped so the shared body takes one spec
/// instead of every field property as its own argument.
struct InputSpec<'a> {
    placeholder: &'a str,
    secure: bool,
    mode: rune::InputMode,
    trailing: Option<El>,
}

/// The TextInput every public wrapper starts from. Return stays with the caller: only a form
/// field gets on_submit, and it must be the same action as the screen's primary button.
fn input_builder<S, F>(edit: &rune::TextEdit, field: F, spec: InputSpec<'_>) -> TextInput
where
    S: 'static,
    F: for<'a> Fn(&'a mut S) -> &'a mut rune::TextEdit + Clone + 'static,
{
    let mut input = TextInput::new(edit)
        .placeholder(spec.placeholder)
        .width(None)
        .height(44.0)
        .input_mode(spec.mode)
        .on_edit(field);
    if spec.secure {
        input = input.secure();
    }
    if let Some(trailing) = spec.trailing {
        input = input.trailing(trailing);
    }
    input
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
        .gap(metrics::PAD)
        // The box is 20 pt and a caption line box is 17 pt, so starting both at the same edge
        // leaves the text's optical centre 1.5 pt above the box's — a single-line row looks
        // cropped along the top. Centring the cross axis puts the box on the first line's
        // centre; a wrapped label centres against the block, which still reads as one row.
        .items_center()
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

