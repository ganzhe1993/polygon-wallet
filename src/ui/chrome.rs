use rune::tok::motion;
use rune::{Drag, El, Phase, Transition, col, el, row, text};
use crate::app::{Menu, State};
use crate::theme::{AppTheme, metrics};
use crate::ui::icons;
use super::kit::{HEADING, CAPTION};
use super::kit::lighten;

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
        .pr(metrics::PAD)
        .gap(metrics::PAD)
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
        .on_press(rune::TxHandler::any(move |tx: &mut rune::Tx| action(tx)))
        .child(icon)
}

/// A round icon control with no caption: a 34-point disc that keeps a rest fill and a hairline
/// outline, so the glyph stays legible against the page in both themes. Hover lifts the fill one
/// step instead of introducing the disc on approach.
fn icon_button(
    t: &AppTheme,
    key: &'static str,
    label: impl Into<String>,
    icon: El,
    on: impl Fn(&mut State) + 'static,
) -> El {
    row()
        .key(key)
        .role("button")
        .label(label.into())
        .focusable(true)
        .size(34.0, 34.0)
        .radius(17.0)
        .center()
        .fill(t.surface_2)
        .border(1.0, t.line)
        .hover(lighten(t.surface_2, t.dark))
        .press(t.line_strong)
        .motion(motion::SNAPPY)
        .on_press(on)
        .child(icon)
}

/// The screen's top bar: a back chevron, a title, and at most one trailing control.
pub fn header(t: &AppTheme, title: impl Into<String>, back: bool, trailing: Option<El>) -> El {
    let mut bar = row()
        .key("header")
        .w_full()
        .h(metrics::HEADER_H)
        .center_y()
        .gap(metrics::PAD)
        .px(metrics::PAD);
    if back {
        bar = bar.child(icon_button(
            t,
            "header/back",
            crate::i18n::t("common.back"),
            icons::back(18.0, t.text),
            |s: &mut State| s.back(),
        ));
    } else {
        bar = bar.child(el().w(12.0));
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
        .gap(metrics::PAD)
        .center_y()
        .fill(t.surface)
        .child(menu_button(
            "menu/wallet",
            icons::wallet(
                metrics::MENU_ICON,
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
            "menu/settings",
            icons::settings(
                metrics::MENU_ICON,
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
    // Icon only: the label stays on the control for readers and automation, but the bar
    // shows no caption under the glyph.
    col()
        .key(key)
        .role("tab")
        .label(label.into())
        .checked(active)
        .focusable(true)
        .grow(1.0)
        .min_w(0.0)
        .h(height)
        .center()
        .radius(14.0)
        .offset(0.0, offset)
        .motion(motion::SNAPPY)
        .on_press(on)
        .child(icon)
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

