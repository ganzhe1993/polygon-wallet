//! The root view: one phone-shaped column, the current screen, and the layers that float above
//! it (a toast, the rename dialog and the remove-wallet confirmation).
//!
//! Pure: it reads `State` and the theme, and returns elements. Every handler it attaches only
//! queues a method on `State`; nothing here touches keys, files or the network.

use rune::{Cx, El, col, el, text};

use crate::app::{LockStage, Screen, State};
use crate::t;
use crate::theme::theme;
use crate::ui;

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let dark = cx.system_dark();
    let t = theme(dark);
    // The launch lock owns the window before anything else: not even the setup gate is drawn
    // until the system (or the app-password fallback) passes. Checked here rather than in every
    // handler so no wallet screen can be reached around it.
    let screen = if s.lock.stage != LockStage::Unlocked {
        ui::lock::lock(s, &t)
    } else if !s.ready {
        ui::setup::setup(s, &t)
    } else {
        match s.screen {
        Screen::Setup => ui::setup::setup(s, &t),
        Screen::List => ui::list::list(s, &t),
        Screen::Create => ui::create::create(s, &t),
        Screen::Home => ui::home::home(s, &t),
        Screen::History => ui::home::history(s, &t),
        Screen::Receive => ui::home::receive(s, &t),
        Screen::Send => ui::home::send(s, &t),
        Screen::Scan => ui::scan::scan(s, &t),
        Screen::Backup => ui::backup::backup(s, &t),
        Screen::AppSettings => ui::settings::app_settings(s, &t),
        Screen::Password => ui::password::password(s, &t),
        Screen::Guide => ui::guide::guide(s, &t),
        }
    };

    let phone = el().key("phone").w_full().fill(t.bg).child(screen);

    // A desktop window gets our own titlebar band above the phone, and the phone below keeps
    // its fixed 390 x 844 layout. The band's height also identifies the desktop shell before
    // the native window exists: `fit_content_height` measures the view while `chrome_insets()`
    // still reports zero, and the desktop window opens at band + phone (see `main`). Headless
    // runs and platforms that keep their native frame open at the phone's own height.
    let mut root = if has_titlebar(cx) {
        // The band is a sibling of the phone, so a layer parented to the phone would leave it
        // undimmed and clickable while the dialog below is modal. Everything floating is
        // attached to `root` instead (see below), which spans the band and the phone.
        col()
            .key("window")
            .w_full()
            .h(crate::model::PHONE_H + crate::theme::metrics::TITLEBAR_H)
            .fill(t.bg)
            .child(ui::titlebar(&t))
            .child(phone.h(crate::model::PHONE_H))
    } else {
        // No desktop band: on a phone the window is the screen. Keep content out of the status
        // and navigation bars, and lift it above the soft keyboard so the bottom menu and a
        // focused field stay reachable. A fixed height (not `h_full`) keeps
        // `.fit_content_height()` measuring the phone rather than a fill with no content.
        let [top, right, bottom, left] = cx.safe_area();
        let bottom = bottom.max(cx.keyboard_inset());
        let height = (cx.window_size().1 - top - bottom).max(0.0);
        col()
            .key("frame")
            .w_full()
            .h_full()
            .fill(t.bg)
            .pt(top)
            .pr(right)
            .pb(bottom)
            .pl(left)
            .child(phone.h(height))
    };

    // Floating layers are siblings of the screen above, not children of the phone: their
    // `.absolute(0.0, 0.0).w_full().h_full()` then covers the whole window, titlebar included.
    if let Some(message) = s.toast {
        root = root.child(toast_layer(&t, message));
    }
    if s.screen == Screen::Home && s.wallet_detail.renaming {
        root = root.child(ui::home::rename_dialog(s, &t));
    }
    if s.screen == Screen::Home && s.wallet_detail.removing {
        root = root.child(remove_sheet(s, &t));
    }
    if let Some(transfer) = s.tx_detail.as_ref() {
        root = root.child(ui::home::tx_detail(
            &t,
            transfer,
            s.wallet().map_or(0, |wallet| wallet.created_at),
            s.network,
        ));
    }
    root
}

/// Whether this window draws the desktop shell's titlebar band above the phone.
///
/// `Cx::chrome_insets` is the authority once the native window exists. Before it does — during
/// `App::fit_content_height`'s opening measurement — the desktop window is already allocated at
/// `PHONE_H + TITLEBAR_H`, so that height is the signal. Treating the band as absent there made
/// the first fit append it below a centred 844 pt window; Wayland does not recentre that fit, so
/// on a screen whose work area only just holds the phone the bottom menu fell off the edge.
#[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
fn has_titlebar(cx: &Cx<State>) -> bool {
    let band = crate::theme::metrics::TITLEBAR_H;
    cx.chrome_insets().height > 0.0
        || (cx.window_size().1 - (crate::model::PHONE_H + band)).abs() <= 0.5
}

/// Mobile windows are the screen: no titlebar band, even on a display whose height happens to
/// equal `PHONE_H + TITLEBAR_H`.
#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
fn has_titlebar(_cx: &Cx<State>) -> bool {
    false
}

/// The one confirmation that guards a destructive action. Nothing is deleted until it is
/// answered with the wallet password that encrypts the private key; the button stays disabled
/// while the field is empty, and state clears the field on every way out.
fn remove_sheet(s: &State, t: &crate::theme::AppTheme) -> El {
    let name = s.wallet().map(|w| w.name.clone()).unwrap_or_default();
    let k = crate::theme::kit(t.dark);
    let mut content = col()
        .w_full()
        .gap(8.0)
        .child(ui::labelled(
            &k,
            t!("lock.password_label"),
            ui::input(
                &k,
                "home/remove-password",
                &s.wallet_detail.remove_password,
                |s: &mut State| &mut s.wallet_detail.remove_password,
                t!("lock.password_placeholder"),
                true,
            ),
        ))
        .child(
            text(t!("home.remove_password_hint"))
                .font(ui::CAPTION_LH)
                .color(t.faint)
                .w_full()
                .wrap(),
        );
    if let Some(error) = s.wallet_detail.remove_error {
        content = content.child(
            text(crate::i18n::t(error))
                .font(ui::CAPTION_LH)
                .color(t.danger)
                .w_full()
                .wrap(),
        );
    }
    ui::sheet(
        t,
        crate::i18n::tf("home.remove_confirm", &[("name", &name)]),
        crate::i18n::t("home.remove_note"),
        Some(content),
        vec![
            ui::danger_tx(
                t,
                crate::i18n::t("home.remove_action"),
                "home/remove-confirm",
                !s.wallet_detail.remove_password.text.is_empty(),
                |s: &mut State, tx: &mut rune::Tx| s.remove_wallet(tx.clock()),
            ),
            ui::secondary(
                t,
                crate::i18n::t("common.cancel"),
                "home/remove-cancel",
                |s: &mut State| s.cancel_remove(),
            ),
        ],
        |s: &mut State| s.cancel_remove(),
    )
}

fn toast_layer(t: &crate::theme::AppTheme, message: &'static str) -> El {
    col()
        .key("toast-layer")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .justify_end()
        .items_center()
        .pb(30.0)
        .a11y_hidden()
        .child(ui::toast(t, crate::i18n::t(message)))
}
