//! The root view: one wallet column — the window on a phone, a fixed 390 points on a tablet and
//! on desktop — the current screen, and the layers that float above it (a toast, the rename
//! dialog and the remove-wallet confirmation).
//!
//! Pure: it reads `State` and the theme, and returns elements. Every handler it attaches only
//! queues a method on `State`; nothing here touches keys, files or the network.

use rune::{Cx, El, col, el, text};

use crate::app::{LockStage, Screen, State};
use crate::t;
use crate::theme::{metrics, theme};
use crate::ui;

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    // The settings choice pins a palette; the default follows the host every frame.
    let t = theme(s.appearance.dark(cx.system_dark()));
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
        Screen::SendSettings => ui::send_settings::send_settings(s, &t),
        Screen::Scan => ui::scan::scan(s, &t),
        Screen::Backup => ui::backup::backup(s, &t),
        Screen::AppSettings => ui::settings::app_settings(s, &t),
        Screen::Password => ui::password::password(s, &t),
        Screen::Guide => ui::guide::guide(s, &t),
        }
    };

    // The wallet column. Its width is decided below: the window on a phone, a fixed 390 points
    // on a tablet and in the desktop window. Its height always follows the window.
    let phone = el().key("phone").fill(t.bg).child(screen);

    // Floating layers are not children of the screen, so their
    // `.absolute(0.0, 0.0).w_full().h_full()` covers whatever they must: the window and its
    // titlebar on desktop, the wallet column on a phone or a tablet. A layer parented to the
    // frame instead would size a tablet's dialog to the tablet, not to the wallet.
    let mut layers: Vec<El> = Vec::new();
    if let Some(message) = s.toast {
        layers.push(toast_layer(&t, message));
    }
    if s.screen == Screen::Home && s.wallet_detail.renaming {
        layers.push(ui::home::rename_dialog(s, &t));
    }
    if s.screen == Screen::Home && s.wallet_detail.removing {
        layers.push(remove_sheet(s, &t));
    }
    if let Some(transfer) = s.tx_detail.as_ref() {
        layers.push(ui::home::tx_detail(
            &t,
            transfer,
            s.wallet().map_or(0, |wallet| wallet.created_at),
            s.network,
        ));
    }

    // A desktop window gets our own titlebar band above the wallet column, and the column below
    // keeps its fixed 390 x 844 layout. The band's height also identifies the desktop shell
    // before the native window exists: `fit_content_height` measures the view while
    // `chrome_insets()` still reports zero, and the desktop window opens at band + phone (see
    // `lib.rs`). Headless runs and platforms that keep their native frame open at the phone's
    // own height.
    if has_titlebar(cx) {
        // The band is a sibling of the column, so a layer parented to the phone would leave it
        // undimmed and clickable while the dialog below is modal. Everything floating is
        // attached to the root, which spans the band and the phone.
        col()
            .key("window")
            .w_full()
            .h(crate::model::PHONE_H + crate::theme::metrics::TITLEBAR_H)
            .items_center()
            .fill(t.bg)
            .child(ui::titlebar(&t))
            .child(phone.w(crate::model::PHONE_W).h(crate::model::PHONE_H))
            .children(layers)
    } else {
        // No desktop band: the window is the screen. Keep content out of the status and
        // navigation bars, and lift it above the soft keyboard so the bottom menu and a focused
        // field stay reachable. A fixed height (not `h_full`) keeps `.fit_content_height()`
        // measuring the phone rather than a fill with no content.
        let [top, right, bottom, left] = cx.safe_area();
        let bottom = bottom.max(cx.keyboard_inset());
        let height = (cx.window_size().1 - top - bottom).max(0.0);
        let frame = col()
            .key("frame")
            .w_full()
            .h_full()
            .fill(t.bg)
            .pt(top)
            .pr(right)
            .pb(bottom)
            .pl(left);
        if is_tablet(cx) {
            // A tablet keeps the wallet column at its phone width and centres it; only the
            // height follows the slab. Stretching the column across 768 points would leave every
            // label and every control far apart.
            frame
                .items_center()
                .child(phone.w(crate::model::PHONE_W).h(height).children(layers))
        } else {
            // A phone, in either orientation: its column is the window.
            frame.child(phone.w_full().h(height)).children(layers)
        }
    }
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

/// Whether this window is a tablet, decided by its shortest side (see
/// [`model::TABLET_MIN_SIDE`](crate::model::TABLET_MIN_SIDE)).
///
/// A phone in landscape is about 932 x 430: its short side is still a phone's, so it keeps
/// stretching. Every iPad and every Android tablet is at or above 600 points on that side in both
/// orientations, and those get the fixed 390-point column.
fn is_tablet(cx: &Cx<State>) -> bool {
    let (w, h) = cx.window_size();
    w.min(h) >= crate::model::TABLET_MIN_SIDE
}

/// The one confirmation that guards a destructive action. Nothing is deleted until it is
/// answered with the wallet password that encrypts the private key; the button stays disabled
/// while the field is empty, and state clears the field on every way out.
fn remove_sheet(s: &State, t: &crate::theme::AppTheme) -> El {
    let name = s.wallet().map(|w| w.name.clone()).unwrap_or_default();
    let k = crate::theme::kit(t.dark);
    let mut content = col()
        .w_full()
        .gap(metrics::PAD)
        .child(ui::labelled(
            &k,
            t!("lock.password_label"),
            ui::input_submit(
                &k,
                "home/remove-password",
                &s.wallet_detail.remove_password,
                |s: &mut State| &mut s.wallet_detail.remove_password,
                t!("lock.password_placeholder"),
                true,
                |s: &mut State, tx: &mut rune::Tx| {
                    // The confirm button is disabled while the field is empty, so Return
                    // must not run ahead of it.
                    if !s.wallet_detail.remove_password.text.is_empty() {
                        s.remove_wallet(tx.clock());
                    }
                },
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
        .pb(metrics::PAD)
        // The layer is an unlabelled wrapper, so Rune leaves it out of the accessibility tree
        // while keeping the toast inside: the status stays readable on screen, and `tick`
        // speaks the same message through `Tx::announce`. Marking the layer `a11y_hidden`
        // would prune the toast too.
        .child(ui::toast(t, crate::i18n::t(message)))
}
