use rune::{Color, El, col, el, row, text};
use crate::app::{State};
use crate::theme::{metrics, AppTheme};
use super::typography::{HEADING, BODY_LH};

/// A confirmation sheet: a titled panel over a scrim, with an optional body of its own and
/// the peer actions in one row along the bottom (equal shares: a destructive confirm beside the
/// way out, rather than two stacked bars). The panel is the modal surface, so Rune keeps focus
/// inside it, prunes the page underneath from the accessibility tree, and dismisses on Escape
/// or an outside press; `on_dismiss` is the one way out.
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
    let title = title.into();
    let dismiss = on_dismiss.clone();
    let mut panel = col()
        .key("sheet/panel")
        .role("dialog")
        .label(title.clone())
        .w_frac(0.9)
        .gap(metrics::PAD)
        .padding(metrics::PAD)
        .pb(metrics::PAD)
        .radius(24.0)
        .fill(t.surface)
        .border(1.0, t.line)
        .shadow(0.0, 40.0, t.shadow)
        .modal(true, on_dismiss)
        // A press inside the panel is the dialog's, not a dismissal. Without this a tap on the
        // body text, or on a control that is disabled, walks up to the scrim's on_dismiss.
        .on_press(|_: &mut State| {})
        .child(
            text(title)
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
        .child(
            panel.child(el().h(12.0)).child(
                // The actions are peers: one row of equal shares, not a stack. `grow` sets
                // flex-basis to 0, so the halves stay equal whatever their labels.
                row()
                    .key("sheet/actions")
                    .w_full()
                    .gap(metrics::PAD)
                    .children(actions.into_iter().map(|action| {
                        col().grow(1.0).min_w(0.0).child(action)
                    })),
            ),
        )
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
                .gap(metrics::PAD)
                .padding(metrics::PAD)
                .pb(metrics::PAD)
                .radius(24.0)
                .fill(t.surface)
                .border(1.0, t.line)
                .shadow(0.0, 40.0, t.shadow)
                .modal(true, on_dismiss)
                .children(children),
        )
}

