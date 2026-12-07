//! Polygon Wallet — the Rune interface.
//!
//! A 390-point-wide wallet column holding the setup gate, the wallet list, the wallet home, the
//! create wizard, the send flow, the key backup flow and app settings: a fixed 390 × 844 window
//! on desktop, the screen on a phone, and a fixed-width, full-height column on a tablet. A
//! wallet is one single-signature EOA. Every wallet row (sealed key plus sealed profile) lives in
//! a Cloudflare D1 database that this client reads and writes directly, with no worker in
//! between; the two secrets that make it usable — the app-wide encryption password and the
//! Cloudflare API token — live in the operating system's key vault, which is also the app's
//! crypto layer. The backup file is still a standard Ethereum keystore JSON.
//!
//! This build derives real secp256k1 keys, reads balances/nonce/fees from Polygon over JSON-RPC,
//! signs EIP-1559 transfers and broadcasts them. `src/chain.rs` is the network/chain seam,
//! `src/remote.rs` is the cloud store, `src/seal.rs` + `src/keys.rs` own the password
//! envelope, `src/keystore.rs` is the only secret store and `src/store.rs` is the profile
//! codec. The screens live in `src/ui/`; the state machine is `src/app.rs`.

// Deny, not forbid: `android_jni` is the single module allowed to hold the raw JNI pointers
// Android's Keystore-backed credential store needs. Every other module is safe code.
#![deny(unsafe_code)]

#[cfg(target_os = "android")]
#[doc(hidden)]
pub mod android_jni;
mod app;
mod backup;
mod camera;
mod chain;
mod evm;
mod gate;
mod i18n;
mod keys;
mod keystore;
mod list_order;
mod model;
mod pepper;
mod prefs;
mod qr;
mod remote;
mod scan;
mod scenes;
mod seal;
mod send_order;
mod store;
mod theme;
mod ui;
mod view;

use app::State;
use rune::{App, AppSpec, WindowOptions};
use scenes::SCENES;

fn poll(state: &mut State, clock: f64, tx: &mut rune::Tx) -> bool {
    state.tick(clock, tx)
}

/// The app entry point. The desktop binary calls it from `main`; on Android Rune's host calls
/// it from `JNI_OnLoad` (see `android_jni`), so the same state and views run on both.
pub fn start() {
    // The window, taskbar and Dock icon. Rune decodes the PNG and hands it to every window it
    // opens afterwards, so it has to happen before `run`. Mobile targets carry their own
    // launcher/bundle icons, so the bytes are desktop-only.
    #[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
    rune::set_app_icon(include_bytes!("../assets/app-icon-512.png"))
        .expect("the bundled app icon is a valid PNG");

    // A desktop window opens tall enough for the band plus the fixed phone up front. The first
    // content fit runs before the native window reports its chrome insets, and Wayland does not
    // recentre a first fit, so opening at 844 and discovering the 36 pt band afterwards grows the
    // window downwards — enough to push the bottom menu off a screen that only just fits the
    // phone. Headless runs keep the bare phone so every scene stays 390 x 844.
    let size = if rune::is_headless() {
        (model::PHONE_W, model::PHONE_H)
    } else {
        (model::PHONE_W, model::PHONE_H + theme::metrics::TITLEBAR_H)
    };
    let spec = AppSpec::<State> {
        scenes: SCENES,
        poll: Some(poll),
        // A camera frame or image decode answers off-thread; the waker lets `poll` drain it
        // and repaint without an always-on loop.
        setup: Some(|state: &mut State, waker: rune::Waker| state.scan.set_waker(waker)),
        ..AppSpec::new("Polygon Wallet", size, State::default, view::view)
    };
    let app = App::new(spec)
        .centered()
        // This is the desktop window: the 390 x 844 phone plus our own titlebar band above it
        // (`ui::titlebar`), and it never resizes. `.fit_content_height()` keeps the window
        // exactly as tall as that band plus the phone. A phone's screen is the viewport instead
        // and a tablet gets the fixed-width column with the window's height
        // (`view::is_tablet`), so neither reaches this size. `controls(false)` keeps the system
        // from drawing its own buttons over the band: there is no maximize button here, and no
        // native titlebar for a double click to maximize.
        .fit_content_height()
        .titlebar(rune::Titlebar::new(theme::metrics::TITLEBAR_H).controls(false))
        .window_options(WindowOptions {
            // Rune's default minimum content size is 420 x 400, and a non-resizable window still
            // opens at that floor: the 390-point phone came up 420 wide with grey margins beside
            // the column and a bottom menu that stopped short of the window edges. Pin the one
            // size this window has.
            min_size: Some((
                model::PHONE_W,
                model::PHONE_H + theme::metrics::TITLEBAR_H,
            )),
            resizable: false,
            ..Default::default()
        })
        // Queued profile and preference writes are flushed before the process goes away, and
        // a capture thread must not keep the camera past the window's lifetime.
        .on_close(|state, _tx| {
            state.scan.stop();
            state.flush_persist();
        });

    // The first cloud read runs after the window exists. A headless scene run skips
    // `on_ready`, so scenes stay offline; a normal launch shows the list with a loading line
    // instead of blocking frame 1 on Cloudflare.
    let handle = app.handle();
    app.on_ready(move |_window| {
        handle.update(|state: &mut State, tx: &mut rune::Tx| {
            // Only the live window may open a real camera; scenes and Runtime tests stay
            // camera-free and show the image path instead.
            state.camera_allowed = true;
            state.begin_unlock();
            tx.instant();
        });
    })
    .run();
}

#[cfg(test)]
mod tests;
