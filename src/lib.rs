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
mod seal;
mod store;
mod theme;
mod ui;
mod view;

use app::{BackupStage, LockStage, Screen, SendStage, State};
use model::{Asset, SignPhase};
use rune::{App, AppSpec, TextEdit, WindowOptions};
use zeroize::Zeroizing;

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

// ------------------------------------------------------------------- scenes

/// Every screen and every state a screenshot should cover, with no network and no real vault.
const SCENES: &[(&str, fn(&mut State))] = &[
    ("list", scene_list),
    ("list-empty", scene_list_empty),
    ("list-loading", scene_list_loading),
    ("list-many", scene_list_many),
    ("list-edit", scene_list_edit),
    ("list-many-ru", scene_list_many_ru),
    ("list-many-hi", scene_list_many_hi),
    ("list-search", scene_list_search),
    ("list-search-none", scene_list_search_none),
    ("lock-checking", scene_lock_checking),
    ("lock-setup", scene_lock_setup),
    ("lock-denied", scene_lock_denied),
    ("lock-password", scene_lock_password),
    ("setup-password", scene_setup_password),
    ("setup-existing", scene_setup_existing),
    ("setup-cloud", scene_setup_cloud),
    ("setup-cloud-account", scene_setup_cloud_account),
    ("setup-resume", scene_setup_resume),
    ("create-name", scene_create_name),
    ("create-name-working", scene_create_name_working),
    ("home", scene_home),
    ("home-backup-prompt", scene_home_backup_prompt),
    ("home-backup-prompt-ru", scene_home_backup_prompt_ru),
    ("home-backup-prompt-hi", scene_home_backup_prompt_hi),
    ("home-activity", scene_home_activity),
    ("history", scene_history),
    ("history-empty", scene_history_empty),
    ("history-end", scene_history_end),
    ("history-error", scene_history_error),
    ("tx-detail", scene_tx_detail),
    ("tx-detail-ru", scene_tx_detail_ru),
    ("tx-detail-hi", scene_tx_detail_hi),
    ("receive", scene_receive),
    ("send", scene_send),
    ("send-review", scene_send_review),
    ("send-auth", scene_send_auth),
    ("send-signing", scene_send_signing),
    ("send-sent", scene_send_sent),
    ("send-error", scene_send_error),
    ("scan", scene_scan),
    ("home-rename", scene_home_rename),
    ("home-remove", scene_home_remove),
    ("home-remove-error", scene_home_remove_error),
    ("backup-warning", scene_backup_warning),
    ("backup-options", scene_backup_options),
    ("backup-qr", scene_backup_qr),
    ("backup-qr-gate", scene_backup_qr_gate),
    ("backup-file", scene_backup_file),
    ("backup-saved", scene_backup_saved),
    ("backup-ru", scene_backup_ru),
    ("backup-hi", scene_backup_hi),
    ("settings-app", scene_settings_app),
    ("settings-light", scene_settings_light),
    ("password-change", scene_password_change),
    ("guide", scene_guide),
    ("guide-ru", scene_guide_ru),
    ("guide-hi", scene_guide_hi),
    ("setup-ru", scene_setup_ru),
    ("setup-hi", scene_setup_hi),
    ("setup-hi-password", scene_setup_hi_password),
    ("zh-cn", scene_locale_zh_cn),
    ("ru", scene_locale_ru),
    ("hi", scene_locale_hi),
];

/// A neutral account for headless scenes. It has no key, no balance and no history; it only
/// gives the layout a wallet to draw. Scenes are never saved to the store.
const SCENE_WALLET: &str = "0x0000000000000000000000000000000000000001";
const SCENE_RECIPIENT: &str = "0x0000000000000000000000000000000000000002";
const SCENE_TX_HASH: &str = "0x0000000000000000000000000000000000000000000000000000000000000000";

fn scene_wallets(s: &mut State) {
    s.is_scene = true;
    // Scenes never run the launch lock, the setup gate or the cloud: they draw a fixed wallet.
    s.lock.stage = LockStage::Unlocked;
    s.ready = true;
    s.wallets = vec![model::Wallet {
        address: SCENE_WALLET.into(),
        name: "Wallet".into(),
        created_at: s.now,
        order: 0,
        balances: [0; 3],
        transfers: Vec::new(),
    }];
}

fn scene_list(s: &mut State) {
    scene_wallets(s);
}

fn scene_list_empty(s: &mut State) {
    s.is_scene = true;
    s.lock.stage = LockStage::Unlocked;
    s.ready = true;
    s.wallets.clear();
}

fn scene_list_loading(s: &mut State) {
    scene_list_empty(s);
    s.loading = true;
}

/// Four wallets in a saved order, so the list's drag affordance, the move-to-top shortcut and
/// the count + search + New strip have something real to lay out.
fn scene_list_many(s: &mut State) {
    s.is_scene = true;
    s.lock.stage = LockStage::Unlocked;
    s.ready = true;
    let now = s.now;
    let wallet = |order: i64, name: &str, tail: &str, balances: [u128; 3]| model::Wallet {
        address: format!("0x00000000000000000000000000000000000000{tail}"),
        name: name.into(),
        created_at: now - order * 1_000,
        order,
        balances,
        transfers: Vec::new(),
    };
    s.wallets = vec![
        wallet(0, "Daily", "11", [0, 1_240_000, 500_000]),
        wallet(1, "Ops", "22", [0, 12_000, 0]),
        wallet(2, "Savings", "33", [0, 0, 4_500_000]),
        wallet(3, "Cold storage", "44", [0, 0, 0]),
    ];
}

fn scene_list_edit(s: &mut State) {
    scene_list_many(s);
    s.list_edit = true;
}

fn scene_list_many_ru(s: &mut State) {
    scene_list_many(s);
    let locale = i18n::index_of("ru").unwrap();
    i18n::set_locale(locale);
    s.locale = locale;
}

fn scene_list_many_hi(s: &mut State) {
    scene_list_many(s);
    let locale = i18n::index_of("hi").unwrap();
    i18n::set_locale(locale);
    s.locale = locale;
}

fn scene_list_search(s: &mut State) {
    scene_list_many(s);
    s.search = TextEdit::new("ops");
}

fn scene_list_search_none(s: &mut State) {
    scene_list_many(s);
    s.search = TextEdit::new("zzz");
}

fn scene_lock_checking(s: &mut State) {
    s.is_scene = true;
    s.ready = false;
    s.lock.stage = LockStage::Checking;
}

fn scene_lock_setup(s: &mut State) {
    s.is_scene = true;
    s.ready = false;
    s.lock.stage = LockStage::NeedsSetup;
    s.lock.has_password = true;
}

fn scene_lock_denied(s: &mut State) {
    s.is_scene = true;
    s.ready = false;
    s.lock.stage = LockStage::Denied;
    s.lock.error = Some("lock.denied");
}

fn scene_lock_password(s: &mut State) {
    s.is_scene = true;
    s.ready = false;
    s.lock.stage = LockStage::Unsupported;
    s.lock.has_password = true;
    s.lock.password = TextEdit::new("correct horse battery");
}

fn scene_create_name(s: &mut State) {
    s.is_scene = true;
    s.lock.stage = LockStage::Unlocked;
    s.ready = true;
    s.start_create();
    s.create.name = TextEdit::new("Wallet");
}

/// A fixed value with the same shape as a generated password, so snapshots do not depend on the
/// random source. It is not and never was a real wallet password.
const SCENE_GENERATED_PASSWORD: &str = "K7QF-9XMR-2BVN-4WPD-8HJT-3CLS-6YRA-5GZE";

fn scene_setup_password(s: &mut State) {
    s.is_scene = true;
    s.lock.stage = LockStage::Unlocked;
    s.ready = false;
    s.screen = Screen::Setup;
    s.setup.mode = crate::app::SetupPassword::Generated;
    s.setup.step = crate::app::SetupStep::Password;
    s.setup.password = Zeroizing::new(SCENE_GENERATED_PASSWORD.into());
    s.setup.confirm = TextEdit::new("");
    s.setup.saved = false;
}

fn scene_setup_existing(s: &mut State) {
    scene_setup_password(s);
    s.setup.mode = crate::app::SetupPassword::Existing;
    s.setup.password = Zeroizing::new(String::new());
    s.setup.existing = TextEdit::new("correct horse battery");
}

fn scene_setup_cloud(s: &mut State) {
    scene_setup_password(s);
    s.setup.step = crate::app::SetupStep::Cloud;
    s.setup.saved = true;
    s.setup.confirm = TextEdit::new(SCENE_GENERATED_PASSWORD);
    s.setup.token = TextEdit::new("cf-token-placeholder");
}

/// A setup that stopped after the password reached the vault: only the token is left, and the
/// password step is not drawn at all.
fn scene_setup_resume(s: &mut State) {
    scene_setup_cloud(s);
    s.setup.mode = crate::app::SetupPassword::Saved;
    s.setup.resumed = true;
    s.setup.token = TextEdit::new("");
}

/// The fallback: the token could not name an account, so the id field is open.
fn scene_setup_cloud_account(s: &mut State) {
    scene_setup_cloud(s);
    s.setup.show_account = true;
    s.setup.account = TextEdit::new("023e105f4ecef8ad9ca31a8372d0c353");
    s.setup.error = Some("cloud.err_account");
}

/// The key worker is running: the action reads "Working…" until the detail page opens.
fn scene_create_name_working(s: &mut State) {
    scene_create_name(s);
    s.create.working = true;
}

fn scene_home(s: &mut State) {
    // Scenes are offline and deterministic: select the wallet directly instead of going through
    // `open_wallet`, which starts a live refresh.
    scene_wallets(s);
    s.selected = Some(0);
    s.screen = Screen::Home;
}

/// A wallet this session created, whose key has no backup yet: the prompt sits under the
/// balance card.
fn scene_home_backup_prompt(s: &mut State) {
    scene_home(s);
    s.backup_prompt = Some(s.wallets[0].address.clone());
}

fn scene_home_backup_prompt_ru(s: &mut State) {
    let locale = i18n::index_of("ru").unwrap();
    i18n::set_locale(locale);
    s.locale = locale;
    scene_home_backup_prompt(s);
}

fn scene_home_backup_prompt_hi(s: &mut State) {
    let locale = i18n::index_of("hi").unwrap();
    i18n::set_locale(locale);
    s.locale = locale;
    scene_home_backup_prompt(s);
}

fn scene_history_empty(s: &mut State) {
    scene_wallets(s);
    s.selected = Some(0);
    s.activity_loaded = true;
    s.open_history();
}

fn scene_history_end(s: &mut State) {
    scene_history(s);
    s.history.done = true;
    s.history.cursor = None;
}

fn scene_history_error(s: &mut State) {
    scene_history(s);
    s.history.loading = false;
    s.history.failed = true;
}

fn scene_tx_detail(s: &mut State) {
    scene_history(s);
    if let Some(transfer) = s.wallets[0].transfers.first().cloned() {
        s.open_tx_detail(transfer);
    }
}

fn scene_tx_detail_ru(s: &mut State) {
    let locale = i18n::index_of("ru").unwrap();
    i18n::set_locale(locale);
    s.locale = locale;
    scene_tx_detail(s);
}

fn scene_tx_detail_hi(s: &mut State) {
    let locale = i18n::index_of("hi").unwrap();
    i18n::set_locale(locale);
    s.locale = locale;
    scene_tx_detail(s);
}

fn scene_receive(s: &mut State) {
    scene_home(s);
    s.open_receive();
}

fn scene_transfers(s: &mut State, count: usize) {
    let now = s.now;
    // Older than the wallet, so the relative labels show hours and days rather than all "now".
    s.wallets[0].created_at = now - 30 * 24 * 3_600_000;
    s.wallets[0].transfers = (0..count)
        .map(|i| {
            let asset = match i % 3 {
                0 => Asset::Pol,
                1 => Asset::Usdt,
                _ => Asset::Usdc,
            };
            model::Transfer {
                hash: format!("0x{:064x}", i + 1),
                counterparty: format!("0x{:040x}", 0x1000 + i),
                asset,
                amount: (i as u128 + 1) * 10u128.pow(asset.decimals() as u32),
                at: now - i as i64 * 3_600_000,
                incoming: i % 2 == 0,
                confirmed: Some(true),
            }
        })
        .collect();
}

fn scene_home_activity(s: &mut State) {
    scene_home(s);
    scene_transfers(s, 6);
    s.activity_loaded = true;
    s.activity_cursor = Some(crate::chain::ActivityCursor {
        transactions: Some("scene".into()),
        token_transfers: None,
    });
}

fn scene_history(s: &mut State) {
    scene_wallets(s);
    scene_transfers(s, 12);
    s.selected = Some(0);
    // A scene never touches the network: mark the first page as already read and give it a
    // cursor so the snapshot shows the ordinary "Load more" state.
    s.activity_loaded = true;
    s.activity_cursor = Some(crate::chain::ActivityCursor {
        transactions: Some("scene".into()),
        token_transfers: None,
    });
    s.open_history();
}

fn scene_send(s: &mut State) {
    scene_home(s);
    s.open_send();
    s.send.asset = Asset::Usdc;
    s.send.to = TextEdit::new(SCENE_RECIPIENT);
}

fn scene_send_review(s: &mut State) {
    scene_send(s);
    // 1 250.5 USDC in the active locale's separators, so the ru scene parses it too.
    s.send.amount = TextEdit::new(model::format_amount(1_250_500_000, 6, 2));
    s.send.stage = SendStage::Review;
}

/// The system prompt is up and the worker has not touched the key yet.
fn scene_send_auth(s: &mut State) {
    scene_send_review(s);
    s.send.stage = SendStage::Signing;
    s.send.phase = SignPhase::Authorizing;
}

fn scene_send_signing(s: &mut State) {
    scene_send_review(s);
    s.send.stage = SendStage::Signing;
    s.send.phase = SignPhase::Broadcast;
}

fn scene_send_sent(s: &mut State) {
    scene_send_review(s);
    s.send.stage = SendStage::Sent;
    s.send.hash = SCENE_TX_HASH.to_string();
    // A placeholder hash has no receipt; do not claim a confirmation the chain never sent.
    s.send.confirmed = None;
}

fn scene_send_error(s: &mut State) {
    scene_send_review(s);
    s.send.stage = SendStage::Failed(model::SendFailure::Broadcast);
    s.send.phase = SignPhase::Broadcast;
}

/// The scanner without a real device: the live app turns capture on in `on_ready`, which a
/// headless scene skips, so this shows the image path and the no-camera notice.
fn scene_scan(s: &mut State) {
    scene_send(s);
    s.open_scan();
}

fn scene_home_rename(s: &mut State) {
    scene_home(s);
    s.begin_rename();
}

fn scene_home_remove(s: &mut State) {
    scene_home(s);
    s.open_remove();
}

fn scene_home_remove_error(s: &mut State) {
    scene_home_remove(s);
    s.wallet_detail.remove_password = TextEdit::new("wrong password");
    s.wallet_detail.remove_error = Some("lock.wrong_password");
}

/// A neutral private key for the backup scenes. It is not a vault key: the fixture writes it
/// straight into the screen state, exactly like a sent hash, so a headless run never reads the
/// developer's real vault.
const SCENE_BACKUP_KEY: &str = "0x1111111111111111111111111111111111111111111111111111111111111111";

fn scene_backup_warning(s: &mut State) {
    scene_home(s);
    s.open_backup();
}

fn scene_backup_options(s: &mut State) {
    scene_backup_warning(s);
    s.backup_proceed();
}

fn scene_backup_qr_gate(s: &mut State) {
    scene_backup_options(s);
    s.backup.stage = BackupStage::Qr;
}

fn scene_backup_qr(s: &mut State) {
    scene_backup_qr_gate(s);
    s.backup.secret = Some(Zeroizing::new(SCENE_BACKUP_KEY.to_string()));
}

fn scene_backup_file(s: &mut State) {
    scene_backup_options(s);
    s.backup_open_file();
}

fn scene_backup_saved(s: &mut State) {
    scene_backup_file(s);
    s.backup.saved_path = Some(format!(
        "/home/user/Downloads/polygon-wallet-{}.json",
        SCENE_WALLET
    ));
}

fn scene_backup_ru(s: &mut State) {
    let locale = i18n::index_of("ru").unwrap();
    i18n::set_locale(locale);
    s.locale = locale;
    scene_backup_warning(s);
}

fn scene_backup_hi(s: &mut State) {
    let locale = i18n::index_of("hi").unwrap();
    i18n::set_locale(locale);
    s.locale = locale;
    scene_backup_file(s);
}

fn scene_settings_app(s: &mut State) {
    s.is_scene = true;
    s.lock.stage = LockStage::Unlocked;
    s.ready = true;
    s.cf_account = "023e105f4ecef8ad9ca31a8372d0c353".into();
    s.cf_database = "8d2f7e2a-0000-4000-8000-000000000000".into();
    s.open_app_settings();
}

/// The appearance block's light choice: an explicit palette must redraw the whole window even
/// when the host reports dark, so the snapshot proves the override reaches every screen layer.
fn scene_settings_light(s: &mut State) {
    scene_settings_app(s);
    s.appearance = model::Appearance::Light;
}

fn scene_guide(s: &mut State) {
    scene_settings_app(s);
    s.open_guide();
}

fn scene_guide_ru(s: &mut State) {
    let locale = i18n::index_of("ru").unwrap();
    i18n::set_locale(locale);
    s.locale = locale;
    scene_guide(s);
}

fn scene_guide_hi(s: &mut State) {
    let locale = i18n::index_of("hi").unwrap();
    i18n::set_locale(locale);
    s.locale = locale;
    scene_guide(s);
}

fn scene_password_change(s: &mut State) {
    scene_wallets(s);
    s.open_password_change();
    // `open_password_change` generates a real value; the snapshot uses the fixed shape instead.
    s.password_form.current = TextEdit::new("correct horse battery");
    s.password_form.new = Zeroizing::new(SCENE_GENERATED_PASSWORD.into());
    s.password_form.confirm = TextEdit::new(SCENE_GENERATED_PASSWORD);
    s.password_form.saved = true;
}

fn scene_setup_ru(s: &mut State) {
    let locale = i18n::index_of("ru").unwrap();
    i18n::set_locale(locale);
    s.locale = locale;
    scene_setup_password(s);
}

fn scene_setup_hi(s: &mut State) {
    let locale = i18n::index_of("hi").unwrap();
    i18n::set_locale(locale);
    s.locale = locale;
    scene_setup_cloud(s);
}

fn scene_setup_hi_password(s: &mut State) {
    let locale = i18n::index_of("hi").unwrap();
    i18n::set_locale(locale);
    s.locale = locale;
    scene_setup_password(s);
}

fn scene_locale_zh_cn(s: &mut State) {
    let locale = i18n::index_of("zh-CN").unwrap();
    i18n::set_locale(locale);
    s.locale = locale;
    scene_home(s);
}

fn scene_locale_ru(s: &mut State) {
    let locale = i18n::index_of("ru").unwrap();
    i18n::set_locale(locale);
    s.locale = locale;
    scene_send(s);
}

fn scene_locale_hi(s: &mut State) {
    let locale = i18n::index_of("hi").unwrap();
    i18n::set_locale(locale);
    s.locale = locale;
    scene_home(s);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{Screen, SetupStep};
    use crate::remote::Remote as _;
    use rune::{Env, Runtime};

    const TEST_APP_PASSWORD: &str = "correct horse battery";

    /// Binds TEST_APP_PASSWORD to the state's existing doubles, without adding a wallet row.
    fn bind_password(state: &mut State) {
        let vault = state.vault.as_ref().expect("test vault");
        let cloud = state.remote.as_ref().expect("test cloud");
        crate::keys::bind(&**vault, &**cloud, TEST_APP_PASSWORD).unwrap();
    }

    /// Replaces the state's vault and cloud with fresh doubles, binds TEST_APP_PASSWORD to a new
    /// master, and writes one sealed wallet row for `address`. The password a test used to type
    /// now comes from the vault, so it is installed here once.
    fn install_key(state: &mut State, address: &str, key: [u8; 32]) {
        let vault = crate::keystore::memory();
        let cloud = crate::remote::memory();
        crate::keys::bind(&*vault, &*cloud, TEST_APP_PASSWORD).unwrap();
        let master = crate::keys::master(&*vault, &*cloud).unwrap();
        let record =
            crate::seal::seal_wallet(&master, address, crate::seal::SLOT_KEY, &key).unwrap();
        let profile = crate::seal::seal_wallet(
            &master,
            address,
            crate::seal::SLOT_PROFILE,
            br#"{"name":"Test","created_at":0,"balances":["0","0","0"],"transfers":[]}"#,
        )
        .unwrap();
        cloud.put_wallet(address, Some(&record), &profile).unwrap();
        state.vault = Some(vault);
        state.remote = Some(cloud);
    }

    /// Steps frames until the send worker leaves the signing stage and any receipt check it
    /// started has answered (Argon2id is slow in a debug build, so a fixed number of frames is
    /// not enough).
    fn wait_send(rt: &mut Runtime<State>) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while std::time::Instant::now() < deadline {
            if rt.state.send.stage != SendStage::Signing && !rt.state.send_checking() {
                break;
            }
            rt.frame(1.0 / 60.0);
        }
        rt.settle_all();
    }

    /// Steps frames until the create worker lands the wallet and opens its detail page.
    fn wait_create(rt: &mut Runtime<State>) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while rt.state.create.working && std::time::Instant::now() < deadline {
            rt.frame(1.0 / 60.0);
        }
        rt.settle_all();
    }

    fn rt(state: State) -> Runtime<State> {
        let env = Env {
            system_dark: true,
            scale: 2.0,
        };
        let mut rt = Runtime::new(state, view::view, (model::PHONE_W, model::PHONE_H), env);
        // The headless runtime does not know about `AppSpec::poll`; attach it so timers and the
        // signing sequence run exactly as they do in the window.
        rt.poll = Some(poll);
        rt.frame(0.0);
        rt.settle_all();
        rt
    }

    /// Redraws after a direct `rt.state` change: the runtime only repaints when it is told to.
    fn settle(rt: &mut Runtime<State>) {
        rt.invalidate();
        rt.frame(0.0);
        rt.settle_all();
    }

    /// Runs the clock forward, for transitions that are timed rather than sprung.
    fn advance(rt: &mut Runtime<State>, seconds: f64) {
        let steps = (seconds * 60.0).round() as usize;
        for _ in 0..steps {
            rt.frame(1.0 / 60.0);
        }
        rt.settle_all();
    }

    /// Focuses the field named `key` and types `text` into it. `paste` queues the edit, so the
    /// text only reaches the `TextEdit` on the next frame.
    fn type_into(rt: &mut Runtime<State>, key: &str, text: &str) {
        tap(rt, key);
        rt.paste(text);
        rt.frame(1.0 / 60.0);
        rt.settle_all();
    }

    /// Presses and releases at `key`'s centre. Motion is settled first, so the layout position
    /// `find` returns is also where the element is drawn and picked.
    fn tap(rt: &mut Runtime<State>, key: &str) {
        rt.settle_all();
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element {key}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        rt.settle_all();
    }

    /// Drags the primary pointer (mouse or finger) between two phone points, in steps so the
    /// runtime sees travel rather than a teleport.
    fn swipe(rt: &mut Runtime<State>, from: (f32, f32), to: (f32, f32)) {
        rt.pointer_move(from.0, from.1);
        rt.pointer_down(from.0, from.1);
        rt.pointer_move((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0);
        rt.frame(1.0 / 60.0);
        rt.pointer_move(to.0, to.1);
        rt.frame(1.0 / 60.0);
        rt.pointer_up(to.0, to.1);
        rt.frame(1.0 / 60.0);
        rt.settle_all();
    }

    /// The same gesture with a finger, which meets touch slop instead of pointer capture.
    fn swipe_touch(rt: &mut Runtime<State>, from: (f32, f32), to: (f32, f32)) {
        rt.touch(1, rune::TouchPhase::Started, from.0, from.1, 0.0);
        rt.touch(
            1,
            rune::TouchPhase::Moved,
            (from.0 + to.0) / 2.0,
            (from.1 + to.1) / 2.0,
            0.01,
        );
        rt.frame(1.0 / 60.0);
        rt.touch(1, rune::TouchPhase::Moved, to.0, to.1, 0.02);
        rt.frame(1.0 / 60.0);
        rt.touch(1, rune::TouchPhase::Ended, to.0, to.1, 0.03);
        rt.frame(1.0 / 60.0);
        rt.settle_all();
    }

    #[test]
    fn every_wallet_card_stays_within_the_phone() {
        let _locale = i18n::test_guard();
        let rt = rt(State::with_fixtures());
        assert_eq!(
            rt.state.wallets.len(),
            1,
            "the fixture is one neutral account"
        );
        for (index, wallet) in rt.state.wallets.iter().enumerate() {
            let rect = rt
                .presented(&format!("wallet/{}", wallet.address))
                .expect("a wallet card")
                .0;
            assert!(rect[2] > 200.0, "card {} is {} wide", index, rect[2]);
            assert!(rect[0] >= 0.0 && rect[0] + rect[2] <= model::PHONE_W + 0.5);
        }
        assert!(
            rt.presented("badge/testnet").is_none(),
            "no testnet badge in a mainnet-only build"
        );
        assert!(
            rt.presented("list/restore").is_none(),
            "there is no backup package to restore"
        );
    }

    #[test]
    fn a_fresh_app_starts_with_an_empty_wallet_list() {
        let _locale = i18n::test_guard();
        let rt = rt(State::default());
        assert!(
            rt.state.wallets.is_empty(),
            "a fresh app ships with no wallets"
        );
        assert!(
            rt.presented("list/count").is_none(),
            "there is no wallet count note"
        );
        assert!(
            rt.presented("list/new").is_some(),
            "the empty list still offers New"
        );
        assert!(
            rt.presented("list/search").is_some(),
            "the search box keeps its place on an empty list"
        );
    }

    #[test]
    fn the_desktop_titlebar_sits_above_the_fixed_phone_frame() {
        let _locale = i18n::test_guard();
        let mut rt = rt(State::with_fixtures());
        let band = theme::metrics::TITLEBAR_H;
        rt.set_viewport((model::PHONE_W, model::PHONE_H + band), 2.0);
        settle(&mut rt);

        // The opening content fit runs before the native window reports chrome insets. The
        // window height alone must already reserve the band, or the fit adds it below the
        // centred phone and the bottom menu can leave the screen.
        let bar = rt
            .presented("window/titlebar")
            .expect("the titlebar band before insets")
            .0;
        assert_eq!(bar[3], band, "the band is one titlebar tall");
        assert_eq!(bar[1], 0.0, "the band starts at the window top: {bar:?}");
        let phone = rt.presented("phone").expect("the phone frame").0;
        assert_eq!(phone[1], band, "the phone starts below the band: {phone:?}");
        assert_eq!(phone[3], model::PHONE_H, "the phone keeps its fixed height");

        // Once the controls report their insets the layout is unchanged.
        let mut insets = rune::ChromeInsets::default();
        insets.height = band;
        rt.set_chrome_insets(insets);
        settle(&mut rt);
        assert_eq!(
            rt.presented("phone").expect("the phone frame").0,
            phone,
            "insets keep the frame"
        );

        assert!(rt.presented("window/minimize").is_some(), "minimize stays");
        assert!(rt.presented("window/close").is_some(), "close stays");
        assert!(
            rt.presented("window/maximize").is_none(),
            "a fixed phone has no maximize button"
        );
    }

    /// A phone's column is the window in either orientation; a tablet gets the fixed 390-point
    /// wallet column, centred, with only the height following the slab.
    #[test]
    fn a_phone_stretches_and_a_tablet_keeps_the_fixed_width_column() {
        let _locale = i18n::test_guard();
        let mut rt = rt(State::with_fixtures());

        // Landscape phone: its short side keeps it a phone, so the column stretches.
        rt.set_viewport((844.0, 390.0), 2.0);
        settle(&mut rt);
        let phone = rt.presented("phone").expect("the wallet column").0;
        assert_eq!(phone, [0.0, 0.0, 844.0, 390.0], "a phone fills the window");

        // Portrait tablet: 390 points wide, centred, as tall as the window.
        rt.set_viewport((768.0, 1024.0), 2.0);
        settle(&mut rt);
        let phone = rt.presented("phone").expect("the wallet column").0;
        assert_eq!(
            phone[2],
            model::PHONE_W,
            "a tablet fixes the width: {phone:?}"
        );
        assert_eq!(
            phone[0],
            (768.0 - model::PHONE_W) / 2.0,
            "the column is centred: {phone:?}"
        );
        assert_eq!(phone[3], 1024.0, "the height follows the tablet: {phone:?}");

        // Safe-area insets are taken out before the height and the centring, and the keyboard is
        // a bottom inset like the navigation bar.
        rt.set_safe_area([24.0, 24.0, 20.0, 24.0]);
        rt.set_keyboard_inset(200.0);
        settle(&mut rt);
        let phone = rt.presented("phone").expect("the wallet column").0;
        assert_eq!(
            phone[1], 24.0,
            "the column starts below the status bar: {phone:?}"
        );
        assert_eq!(
            phone[3],
            1024.0 - 24.0 - 200.0,
            "the keyboard lifts the column: {phone:?}"
        );
        assert_eq!(
            phone[0],
            24.0 + (768.0 - 24.0 - 24.0 - model::PHONE_W) / 2.0,
            "the column is centred inside the safe area: {phone:?}"
        );
    }

    /// A tablet dialog dims the wallet column, not the empty margins beside it, and its panel
    /// keeps the phone's 90%-width size instead of stretching to the slab.
    #[test]
    fn a_tablet_dialog_covers_the_column_not_the_slab() {
        let _locale = i18n::test_guard();
        let mut rt = rt(State::with_fixtures());
        scene_tx_detail(&mut rt.state);
        rt.set_viewport((768.0, 1024.0), 2.0);
        settle(&mut rt);

        let column = rt.presented("phone").expect("the wallet column").0;
        let scrim = rt.presented("tx-detail").expect("the detail scrim").0;
        assert_eq!(scrim, column, "the scrim covers the wallet column");

        let panel = rt.presented("tx-detail/panel").expect("the detail panel").0;
        assert!(
            (panel[2] - model::PHONE_W * 0.9).abs() < 0.5,
            "panel width {}",
            panel[2]
        );
        assert!(
            (panel[0] - (column[0] + (column[2] - panel[2]) / 2.0)).abs() < 0.5,
            "the panel is centred in the column: {panel:?}"
        );
    }

    #[test]
    fn a_dialog_scrim_covers_the_desktop_titlebar() {
        let _locale = i18n::test_guard();
        let mut rt = rt(State::with_fixtures());
        scene_tx_detail(&mut rt.state);
        let band = theme::metrics::TITLEBAR_H;
        rt.set_viewport((model::PHONE_W, model::PHONE_H + band), 2.0);
        settle(&mut rt);

        // The scrim is a sibling of the band, not a child of the phone, so it dims the whole
        // window. Parenting it to the phone left the band bright and live above a modal.
        let scrim = rt.presented("tx-detail").expect("the detail scrim").0;
        assert_eq!(scrim[1], 0.0, "the scrim starts at the window top: {scrim:?}");
        assert_eq!(
            scrim[3],
            model::PHONE_H + band,
            "the scrim covers the band and the phone: {scrim:?}"
        );
        let panel = rt.presented("tx-detail/panel").expect("the detail panel").0;
        assert!(
            panel[1] >= band,
            "the dialog is centred below the band, not on it: {panel:?}"
        );
    }

    #[test]
    fn the_entry_strip_starts_with_new_and_gives_the_rest_to_search() {
        let _locale = i18n::test_guard();
        let rt = rt(State::with_fixtures());
        let actions = rt.presented("list/actions").expect("actions row").0;
        let new = rt.presented("list/new").expect("new wallet button").0;
        let search = rt.presented("list/search").expect("search box").0;

        assert!(
            rt.presented("list/count").is_none(),
            "the wallet count note is gone"
        );
        assert!(
            new[2] < 120.0,
            "the action hugs its label, not half the phone: {new:?}"
        );
        assert!(
            (new[0] - actions[0]).abs() < 1.0,
            "New sits at the row's left edge: {new:?} vs {actions:?}"
        );
        assert!(
            search[0] >= new[0] + new[2] - 0.5,
            "the search box follows New: {search:?} vs {new:?}"
        );
        let edit = rt.presented("list/edit").expect("edit button").0;
        assert!(
            search[0] + search[2] <= edit[0] + 0.5,
            "the edit button follows the search box: {search:?} vs {edit:?}"
        );
        assert!(
            (edit[0] + edit[2] - (actions[0] + actions[2])).abs() < 1.0,
            "the edit button ends at the row's right edge: {edit:?} vs {actions:?}"
        );
        assert!(
            (search[1] + search[3] / 2.0 - (new[1] + new[3] / 2.0)).abs() < 2.0,
            "search and New share one line: {search:?} vs {new:?}"
        );
    }

    #[test]
    fn the_empty_list_keeps_the_same_entry_strip() {
        let _locale = i18n::test_guard();
        let mut rt = rt(State::with_fixtures());
        scene_list_empty(&mut rt.state);
        settle(&mut rt);
        assert!(
            rt.presented("list/count").is_none(),
            "no wallets, no count note"
        );
        let actions = rt.presented("list/actions").expect("actions row").0;
        let new = rt.presented("list/new").expect("new wallet button").0;
        let search = rt.presented("list/search").expect("search box").0;
        assert!(
            (new[0] - actions[0]).abs() < 1.0,
            "the empty list still starts with New on the left: {new:?} vs {actions:?}"
        );
        let edit = rt.presented("list/edit").expect("edit button").0;
        assert!(
            search[0] + search[2] <= edit[0] + 0.5,
            "the empty list keeps the edit button after the search box: {search:?} vs {edit:?}"
        );
        assert!(
            (edit[0] + edit[2] - (actions[0] + actions[2])).abs() < 1.0,
            "the edit button still ends at the right edge: {edit:?} vs {actions:?}"
        );
    }

    #[test]
    fn the_edit_mode_list_scrolls_with_the_wheel() {
        let _locale = i18n::test_guard();
        let mut rt = rt(State::with_fixtures());
        scene_list_many(&mut rt.state);
        // Enough rows to overflow the phone's list viewport.
        let template = rt.state.wallets[0].clone();
        for index in 4..14 {
            let mut wallet = template.clone();
            wallet.address = format!("0x{index:040x}");
            wallet.name = format!("Wallet {index}");
            wallet.order = index as i64;
            rt.state.wallets.push(wallet);
        }
        settle(&mut rt);
        tap(&mut rt, "list/edit");
        settle(&mut rt);

        let probe = rt.state.wallets[6].address.clone();
        let key = format!("wallet/{probe}");
        let before = rt.presented(&key).expect("a row in view").0[1];
        rt.wheel(model::PHONE_W / 2.0, 420.0, -240.0);
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        rt.settle_all();
        rt.frame(0.0);
        let after = rt.presented(&key).expect("the row stays in view").0[1];
        assert!(
            after < before - 40.0,
            "the edit-mode list must scroll like the browsing list: {before} -> {after}"
        );
    }

    #[test]
    fn the_wallet_list_scrolls_up_to_the_bottom_menu() {
        let _locale = i18n::test_guard();
        let mut rt = rt(State::with_fixtures());
        scene_list_many(&mut rt.state);
        // Enough rows to overflow the phone's list viewport.
        let template = rt.state.wallets[0].clone();
        for index in 4..14 {
            let mut wallet = template.clone();
            wallet.address = format!("0x{index:040x}");
            wallet.name = format!("Wallet {index}");
            wallet.order = index as i64;
            rt.state.wallets.push(wallet);
        }
        settle(&mut rt);

        let menu = rt.presented("menu").expect("the bottom menu").0;
        let last = format!("wallet/{}", rt.state.wallets.last().unwrap().address);

        // The scrolling viewport reaches the menu: a row that scrolls past its edge is clipped
        // by the menu itself, not by an empty strip of background above it.
        rt.wheel(model::PHONE_W / 2.0, 420.0, -4000.0);
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        rt.settle_all();
        rt.frame(0.0);
        let results = rt.presented("list/results").expect("the browsing list").0;
        assert!(
            (results[1] + results[3] - menu[1]).abs() < 0.5,
            "the browsing list ends at the menu: {results:?} vs {menu:?}"
        );
        // Its trailing inset lives inside the scrolled content, so the last row stops above the
        // menu instead of running under it.
        let card = rt.presented(&last).expect("the last card").0;
        assert!(
            card[1] + card[3] <= menu[1] - 20.0,
            "the last card keeps its bottom inset above the menu: {card:?} vs {menu:?}"
        );

        // Reorder mode scrolls the same viewport, not a list-owned one that would stop short.
        tap(&mut rt, "list/edit");
        settle(&mut rt);
        rt.wheel(model::PHONE_W / 2.0, 420.0, -4000.0);
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        rt.settle_all();
        rt.frame(0.0);
        let scroll = rt.presented("list/scroll").expect("the reorder viewport").0;
        assert!(
            (scroll[1] + scroll[3] - menu[1]).abs() < 0.5,
            "the reorder list ends at the menu: {scroll:?} vs {menu:?}"
        );
        let card = rt.presented(&last).expect("the last card").0;
        assert!(
            card[1] + card[3] <= menu[1] - 20.0,
            "the last reorder row keeps its bottom inset above the menu: {card:?} vs {menu:?}"
        );
    }

    #[test]
    fn the_reorder_controls_stay_hidden_until_the_edit_button() {
        let _locale = i18n::test_guard();
        let mut rt = rt(State::with_fixtures());
        scene_list_many(&mut rt.state);
        settle(&mut rt);
        let address = rt.state.wallets[0].address.clone();
        let card = format!("wallet/{address}");
        let top = format!("wallet/{address}/top");

        assert!(
            rt.presented(&top).is_none(),
            "browsing draws no move-to-top shortcut"
        );

        tap(&mut rt, "list/edit");
        settle(&mut rt);
        assert!(
            rt.presented(&top).is_some(),
            "edit mode draws the reorder controls"
        );
        tap(&mut rt, &card);
        assert_eq!(
            rt.state.screen,
            Screen::List,
            "a card does not open its wallet while reordering"
        );

        tap(&mut rt, "list/edit");
        settle(&mut rt);
        assert!(
            rt.presented(&top).is_none(),
            "leaving edit mode takes the controls away"
        );
        tap(&mut rt, &card);
        assert_eq!(rt.state.screen, Screen::Home, "browsing opens the wallet again");
    }

    #[test]
    fn the_move_to_top_button_takes_a_wallet_to_the_first_slot() {
        let _locale = i18n::test_guard();
        let mut rt = rt(State::with_fixtures());
        scene_list_many(&mut rt.state);
        settle(&mut rt);

        let address = rt.state.wallets[2].address.clone();
        assert_eq!(rt.state.wallets[2].name, "Savings");
        assert!(
            rt.presented(&format!("wallet/{address}/top")).is_none(),
            "the shortcut is not drawn while browsing"
        );
        tap(&mut rt, "list/edit");
        settle(&mut rt);
        tap(&mut rt, &format!("wallet/{address}/top"));

        assert_eq!(rt.state.screen, Screen::List, "the shortcut does not open it");
        assert_eq!(
            rt.state.wallets[0].address, address,
            "Savings is the first card"
        );
        assert_eq!(rt.state.wallets.len(), 4, "nothing is dropped");
        assert_eq!(
            rt.state
                .wallets
                .iter()
                .map(|wallet| wallet.order)
                .collect::<Vec<_>>(),
            vec![0, 1, 2, 3],
            "the positions are rewritten as plain ranks, with no pin flag"
        );
        let actions = rt.presented("list/actions").expect("actions row").0;
        let first = rt
            .presented(&format!("wallet/{address}"))
            .expect("the moved card")
            .0;
        assert!(
            first[1] >= actions[1] + actions[3],
            "the moved card is the first one under the strip: {first:?} vs {actions:?}"
        );
    }

    #[test]
    fn the_search_filters_the_list_by_name_or_address() {
        let _locale = i18n::test_guard();
        let mut rt = rt(State::with_fixtures());
        scene_list_many(&mut rt.state);
        settle(&mut rt);

        let daily = rt.state.wallets[0].address.clone();
        let ops = rt.state.wallets[1].address.clone();
        let savings = rt.state.wallets[2].address.clone();
        type_into(&mut rt, "list/search", "ops");
        assert!(
            rt.presented(&format!("wallet/{ops}")).is_some(),
            "the matching name is drawn"
        );
        assert!(
            rt.presented(&format!("wallet/{daily}")).is_none(),
            "non-matching names are filtered out"
        );
        assert!(
            rt.presented("list/search-empty").is_none(),
            "a hit is not the empty result"
        );

        rt.state.search = TextEdit::new("0033");
        settle(&mut rt);
        assert!(
            rt.presented(&format!("wallet/{savings}")).is_some(),
            "an address fragment finds its wallet"
        );
        assert!(
            rt.presented(&format!("wallet/{ops}")).is_none(),
            "the previous query is gone"
        );

        rt.state.search = TextEdit::new("zzz");
        settle(&mut rt);
        assert!(
            rt.presented("list/search-empty").is_some(),
            "no hit draws the empty result"
        );
        assert!(
            rt.presented("list/empty").is_none(),
            "an empty search result is not an empty wallet list"
        );
    }

    #[test]
    fn dragging_a_card_rewrites_the_saved_order() {
        let _locale = i18n::test_guard();
        let mut rt = rt(State::with_fixtures());
        scene_list_many(&mut rt.state);
        settle(&mut rt);

        tap(&mut rt, "list/edit");
        settle(&mut rt);
        let first = rt.state.wallets[0].address.clone();
        let second = rt.state.wallets[1].address.clone();
        let first_rect = rt
            .presented(&format!("wallet/{first}"))
            .expect("first card")
            .0;
        let second_rect = rt
            .presented(&format!("wallet/{second}"))
            .expect("second card")
            .0;
        // Start on the name (away from the move-to-top button), travel past the second card's
        // midpoint, and release: the card lands after it.
        let x = first_rect[0] + 44.0;
        swipe(
            &mut rt,
            (x, first_rect[1] + first_rect[3] / 2.0),
            (x, second_rect[1] + second_rect[3] * 0.8),
        );

        let ids: Vec<&str> = rt
            .state
            .wallets
            .iter()
            .map(|wallet| wallet.address.as_str())
            .collect();
        assert_eq!(
            ids,
            vec![second.as_str(), first.as_str(), rt.state.wallets[2].address.as_str(), rt.state.wallets[3].address.as_str()],
            "the dragged card moved one slot down"
        );
        assert_eq!(
            rt.state
                .wallets
                .iter()
                .map(|wallet| wallet.order)
                .collect::<Vec<_>>(),
            vec![0, 1, 2, 3],
            "the ranks are contiguous after a drop"
        );
    }

    #[test]
    fn a_reorder_is_written_to_the_cloud_rows() {
        let _locale = i18n::test_guard();
        let mut state = State::with_fixtures();
        let vault = crate::keystore::memory();
        let cloud = crate::remote::memory();
        crate::keys::bind(&*vault, &*cloud, TEST_APP_PASSWORD).unwrap();
        let master = crate::keys::master(&*vault, &*cloud).unwrap();
        let first = crate::keys::create_wallet(&*cloud, &master, "First", 0).unwrap();
        let second = crate::keys::create_wallet(&*cloud, &master, "Second", 1).unwrap();
        state.vault = Some(vault);
        state.remote = Some(cloud.clone());
        state.wallets = vec![
            model::Wallet {
                address: first,
                name: "First".into(),
                created_at: 0,
                order: 0,
                balances: [0; 3],
                transfers: Vec::new(),
            },
            model::Wallet {
                address: second,
                name: "Second".into(),
                created_at: 0,
                order: 1,
                balances: [0; 3],
                transfers: Vec::new(),
            },
        ];

        state.move_wallet(0, 1);
        state.flush_persist();

        let mut saved = cloud
            .wallets()
            .unwrap()
            .into_iter()
            .map(|row| {
                let profile =
                    crate::keys::open_profile(&master, &row.address, &row.profile).unwrap();
                crate::store::decode(&row.address, &profile).unwrap()
            })
            .collect::<Vec<_>>();
        saved.sort_by_key(|wallet| wallet.order);
        assert_eq!(
            saved.iter().map(|wallet| wallet.name.as_str()).collect::<Vec<_>>(),
            vec!["Second", "First"],
            "the swapped ranks are in the sealed profiles, not only on screen"
        );
    }

    #[test]
    fn the_empty_list_waits_for_the_cloud_read_to_answer() {
        let _locale = i18n::test_guard();
        let mut rt = rt(State::with_fixtures());
        scene_list_empty(&mut rt.state);
        rt.state.loading = true;
        settle(&mut rt);
        assert!(
            rt.presented("list/loading").is_some(),
            "the read in flight is the status line"
        );
        assert!(
            rt.presented("list/loading-mark").is_some(),
            "the in-flight read draws the app mark, not an empty list"
        );
        assert!(
            rt.presented("list/empty").is_none(),
            "no conclusion is drawn while the read is in flight"
        );

        rt.state.loading = false;
        rt.state.cloud_error = Some("cloud.err_network");
        settle(&mut rt);
        assert!(
            rt.presented("list/cloud").is_some(),
            "a failed read is what the screen shows"
        );
        assert!(
            rt.presented("list/empty").is_none(),
            "a failed read is not an empty list"
        );

        rt.state.cloud_error = None;
        settle(&mut rt);
        assert!(
            rt.presented("list/empty").is_some(),
            "an answered empty read is the empty state"
        );
        assert!(
            rt.presented("list/loading").is_none(),
            "the status line goes away once the answer is in"
        );
        assert!(
            rt.presented("list/loading-mark").is_none(),
            "the mark leaves with it"
        );
    }

    #[test]
    fn the_entry_action_sits_above_the_wallet_cards() {
        let _locale = i18n::test_guard();
        let rt = rt(State::with_fixtures());
        let actions = rt.presented("list/actions").expect("actions row").0;
        let first = rt
            .presented(&format!("wallet/{}", rt.state.wallets[0].address))
            .expect("first wallet card")
            .0;
        assert!(
            actions[1] + actions[3] <= first[1] + 0.5,
            "new must be the first row: {actions:?} vs {first:?}"
        );
    }

    #[test]
    fn tapping_the_active_menu_entry_raises_that_page_to_the_top() {
        let _locale = i18n::test_guard();
        let mut rt = rt(State::with_fixtures());
        scene_settings_app(&mut rt.state);
        // The settings page is short on a full phone; a shorter viewport makes the same page
        // scroll, which is the state this test needs.
        rt.set_viewport((model::PHONE_W, 500.0), 2.0);
        settle(&mut rt);
        let about_top = rt.presented("as/about").expect("about card").0[1];

        // Scroll the settings page down, then tap its own bottom entry.
        for _ in 0..12 {
            rt.wheel(model::PHONE_W / 2.0, 400.0, -200.0);
            rt.frame(1.0 / 60.0);
        }
        for _ in 0..30 {
            if !rt.frame(1.0 / 60.0) {
                break;
            }
        }
        rt.settle_all();
        rt.frame(0.0);
        let scrolled = rt.presented("as/about").expect("about card").0[1];
        assert!(
            scrolled < about_top - 20.0,
            "the settings page really scrolled: {scrolled} vs {about_top}"
        );

        tap(&mut rt, "menu/settings");
        for _ in 0..60 {
            rt.frame(1.0 / 60.0);
        }
        rt.settle_all();
        rt.frame(0.0);

        assert_eq!(
            rt.state.screen,
            Screen::AppSettings,
            "the active menu keeps its page"
        );
        let again = rt.presented("as/about").expect("about card").0[1];
        assert!(
            (again - about_top).abs() < 2.0,
            "tapping the active entry raises the page: {again} vs {about_top}"
        );
    }

    #[test]
    fn tapping_a_card_opens_that_wallet_without_asking_for_anything() {
        let _locale = i18n::test_guard();
        let mut rt = rt(State::with_fixtures());
        let address = rt.state.wallets[0].address.clone();
        tap(&mut rt, &format!("wallet/{address}"));
        assert_eq!(rt.state.screen, Screen::Home);
        assert_eq!(rt.state.selected, Some(0));
        assert_eq!(rt.state.wallet().map(|w| w.name.as_str()), Some("Test"));
        assert!(
            rt.presented("unlock/submit").is_none(),
            "no password gate exists on the way in"
        );
    }

    #[test]
    fn the_wallet_entries_return_to_the_wallet_list() {
        let _locale = i18n::test_guard();
        let mut rt = rt(State::with_fixtures());
        scene_home(&mut rt.state);
        settle(&mut rt);

        assert!(rt.find("subnav").is_none(), "顶部导航已删除");

        tap(&mut rt, "menu/wallet");
        assert_eq!(
            rt.state.screen,
            Screen::List,
            "底部「钱包」回到钱包列表首页"
        );
        assert_eq!(rt.state.selected, Some(0), "保留当前钱包");
    }

    #[test]
    fn the_wallet_detail_lists_the_three_balances_in_one_card() {
        let _locale = i18n::test_guard();
        let mut rt = rt(State::with_fixtures());
        tap(&mut rt, "menu/settings");
        settle(&mut rt);
        assert!(rt.find("subnav").is_none(), "顶部导航已删除");
        tap(&mut rt, "menu/wallet");

        let address = rt.state.wallets[0].address.clone();
        tap(&mut rt, &format!("wallet/{address}"));
        settle(&mut rt);
        assert_eq!(rt.state.screen, Screen::Home);
        assert!(rt.find("home/balance").is_some(), "余额卡是详情页的第一张卡");
        let pol = rt.presented("home/pol").expect("POL row").0;
        let usdt = rt.presented("home/usdt").expect("USDT row").0;
        let usdc = rt.presented("home/usdc").expect("USDC row").0;
        assert!(
            pol[1] < usdt[1] && usdt[1] < usdc[1],
            "three balance rows top to bottom: {pol:?} {usdt:?} {usdc:?}"
        );
        for gone in ["home/address", "home/copy", "home/refresh"] {
            assert!(rt.find(gone).is_none(), "{gone} is gone from the card");
        }
        tap(&mut rt, "home/receive");
        settle(&mut rt);
        assert_eq!(rt.state.screen, Screen::Receive);
        assert!(rt.find("receive/address/text").is_some());
        assert!(
            rt.find("home/keys").is_none(),
            "there is no owner list or threshold to show"
        );
        assert!(
            rt.presented("home/backup-cloud").is_none(),
            "there is no cloud backup action"
        );
    }

    #[test]
    fn a_dust_token_balance_is_shown_instead_of_zero() {
        let _locale = i18n::test_guard();
        let mut rt = rt(State::with_fixtures());
        scene_home(&mut rt.state);
        // 100 base units is 0.0001 USDC: the amount the balance chip used to round down to "0".
        rt.state.wallet_mut().unwrap().balances[Asset::Usdc.index()] = 100;
        settle(&mut rt);
        let shown = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("home/usdc"))
            .and_then(|e| e.text.or(e.label))
            .unwrap_or_default();
        assert_eq!(shown, "0.0001");
    }

    #[test]
    fn the_send_page_has_a_back_button_instead_of_a_tab() {
        let _locale = i18n::test_guard();
        let mut rt = rt(State::with_fixtures());
        scene_send(&mut rt.state);
        settle(&mut rt);
        assert!(rt.find("subnav").is_none(), "顶部导航已删除");
        assert!(rt.presented("header/back").is_some(), "转账页有返回按钮");

        tap(&mut rt, "header/back");
        assert_eq!(rt.state.screen, Screen::Home, "返回到钱包主页");
        assert!(rt.state.send.to.text.is_empty(), "返回时转账表单已重置");
    }

    #[test]
    fn viewing_the_wallet_and_receive_needs_no_confirmation() {
        let _locale = i18n::test_guard();
        let mut rt = rt(State::with_fixtures());
        let address = rt.state.wallets[0].address.clone();
        tap(&mut rt, &format!("wallet/{address}"));
        assert_eq!(rt.state.screen, Screen::Home);
        tap(&mut rt, "home/receive");
        assert_eq!(rt.state.screen, Screen::Receive);
        assert!(
            rt.presented("receive/sheet").is_none(),
            "收款是页面，不是弹框"
        );
        tap(&mut rt, "header/back");
        assert_eq!(rt.state.screen, Screen::Home);
    }

    #[test]
    fn naming_the_wallet_creates_it_and_opens_it() {
        let _locale = i18n::test_guard();
        let mut state = State::with_fixtures();
        bind_password(&mut state);
        let mut rt = rt(state);
        tap(&mut rt, "list/new");
        assert_eq!(rt.state.screen, Screen::Create);

        // An empty name does not create anything.
        tap(&mut rt, "create/submit");
        assert_eq!(rt.state.create.error, Some("create.name_required"));
        assert!(!rt.state.create.working);

        type_into(&mut rt, "create/name", "Ops");
        tap(&mut rt, "create/submit");
        wait_create(&mut rt);
        // Creating lands on the new wallet's detail page: no key explainer, no success page.
        assert_eq!(rt.state.screen, Screen::Home);
        assert_eq!(rt.state.wallets[0].name, "Ops");
    }

    #[test]
    fn a_new_wallet_asks_for_a_backup_and_can_be_left_for_later() {
        let _locale = i18n::test_guard();
        let mut state = State::with_fixtures();
        bind_password(&mut state);
        let mut rt = rt(state);
        rt.state.start_create();
        rt.state.create.name = TextEdit::new("Ops");
        settle(&mut rt);
        tap(&mut rt, "create/submit");
        wait_create(&mut rt);
        assert_eq!(rt.state.screen, Screen::Home);
        assert_eq!(
            rt.state.backup_prompt.as_deref(),
            Some(rt.state.wallets[0].address.as_str()),
            "the wallet that was just created owns the prompt"
        );
        let (rect, opacity) = rt
            .presented("home/backup-prompt")
            .expect("the detail page asks for a backup");
        assert!(opacity > 0.0, "the prompt is drawn: {rect:?}");

        tap(&mut rt, "home/backup-prompt-later");
        assert!(rt.state.backup_prompt.is_none(), "Later clears the flag");
        // Removing a subtree fades it out, so the frame right after the press still draws it.
        advance(&mut rt, 0.5);
        let leaving = rt.presented("home/backup-prompt");
        assert!(leaving.is_none(), "the prompt is gone: {leaving:?}");
        assert!(
            rt.presented("home/backup").is_some(),
            "the Backup section is still the way to the key"
        );
    }

    #[test]
    fn backing_up_from_the_prompt_clears_it() {
        let _locale = i18n::test_guard();
        let mut rt = rt(State::with_fixtures());
        scene_home_backup_prompt(&mut rt.state);
        settle(&mut rt);

        tap(&mut rt, "home/backup-prompt-open");
        assert_eq!(rt.state.screen, Screen::Backup);
        assert!(rt.state.backup_prompt.is_none(), "the prompt was acted on");

        tap(&mut rt, "header/back");
        assert_eq!(rt.state.screen, Screen::Home);
        assert!(
            rt.presented("home/backup-prompt").is_none(),
            "leaving the backup flow does not resurrect it"
        );
    }

    #[test]
    fn a_created_wallet_lands_first_and_opens() {
        let _locale = i18n::test_guard();
        let mut state = State::with_fixtures();
        bind_password(&mut state);
        let mut rt = rt(state);
        rt.state.start_create();
        rt.state.create.name = TextEdit::new("Ops");
        rt.frame(0.0);
        tap(&mut rt, "create/submit");
        wait_create(&mut rt);
        assert_eq!(rt.state.screen, Screen::Home);
        assert_eq!(rt.state.wallets[0].name, "Ops");
        assert_eq!(rt.state.wallet().map(|w| w.name.as_str()), Some("Ops"));
    }

    #[test]
    fn the_send_flow_needs_a_valid_address_and_a_balance() {
        let _locale = i18n::test_guard();
        let mut rt = rt(State::with_fixtures());
        scene_send(&mut rt.state);
        rt.state.send.to = TextEdit::new("0xnot-an-address");
        settle(&mut rt);
        assert_eq!(rt.state.send_problem(), Some("send.err_address"));
        let review = rt
            .presented("send/review")
            .expect("the review button is mounted");
        assert!(review.1 > 0.0);
        tap(&mut rt, "send/review");
        assert_eq!(rt.state.send.stage, SendStage::Compose);

        rt.state.wallet_mut().unwrap().balances =
            [100_000_000_000_000_000_000, 45_000_000_000, 21_300_500_000];
        rt.state.send.to = TextEdit::new(State::TEST_RECIPIENT);
        rt.state.send.amount = TextEdit::new("999999");
        settle(&mut rt);
        assert_eq!(rt.state.send_problem(), Some("send.err_amount"));

        rt.state.send.amount = TextEdit::new("1250.50");
        settle(&mut rt);
        assert_eq!(rt.state.send_problem(), None);
        tap(&mut rt, "send/review");
        assert_eq!(rt.state.send.stage, SendStage::Review);
    }

    #[test]
    fn the_max_button_is_a_trailing_accessory_of_the_amount_field() {
        let _locale = i18n::test_guard();
        let mut rt = rt(State::with_fixtures());
        scene_send(&mut rt.state);
        rt.state.wallet_mut().unwrap().balances[Asset::Usdc.index()] = 100_000_000;
        rt.state.send.asset = Asset::Usdc;
        settle(&mut rt);

        let ([fx, fy, fw, fh], _) = rt.presented("send/amount").expect("金额输入框");
        let ([mx, my, mw, mh], _) = rt.presented("send/max").expect("最大按钮");
        // The max pill lives inside the amount box's right end, on the same row as the value.
        assert!(mx > fx + fw / 2.0, "最大按钮在金额输入框的右半边");
        assert!(mx + mw <= fx + fw, "最大按钮没有伸出输入框");
        assert!(my >= fy && my + mh <= fy + fh, "最大按钮与输入框同高");

        tap(&mut rt, "send/max");
        assert_eq!(rt.state.send.amount.text, "100");
    }

    #[test]
    fn the_send_screen_opens_the_scanner_and_a_scanned_address_fills_the_recipient() {
        let _locale = i18n::test_guard();
        let mut rt = rt(State::with_fixtures());
        scene_send(&mut rt.state);
        settle(&mut rt);
        tap(&mut rt, "send/scan");
        assert_eq!(rt.state.screen, Screen::Scan);
        assert!(
            rt.presented("scan/from-image").is_some(),
            "the image path stays available even with no camera"
        );
        assert!(
            rt.presented("scan/preview").is_some(),
            "the scanner draws its preview panel"
        );

        // The headless state never permits capture, so it reports the no-camera reason
        // instead of opening a device.
        assert_eq!(
            rt.state.scan.phase.error_key(),
            Some("scan.no_camera"),
            "a scene or test must not reach a real camera"
        );

        rt.state.apply_scan_text(
            &format!("ethereum:{}@137", State::TEST_RECIPIENT),
            0.0,
        );
        settle(&mut rt);
        assert_eq!(rt.state.screen, Screen::Send);
        assert_eq!(rt.state.send.to.text, State::TEST_RECIPIENT);
        assert_eq!(rt.state.send.stage, SendStage::Compose);

        // A payload that is not an address stays on the scanner and changes nothing.
        rt.state.open_send();
        rt.state.open_scan();
        rt.state.apply_scan_text("hello", 0.0);
        assert_eq!(rt.state.screen, Screen::Scan);
        assert_eq!(rt.state.scan.phase.error_key(), Some("scan.err_address"));
    }

    /// A crisp QR PNG for the image path, built from the same encoder the receive screen uses.
    fn qr_png(text: &str) -> Vec<u8> {
        use qrcodegen::{QrCode, QrCodeEcc};

        let code = QrCode::encode_text(text, QrCodeEcc::Low).expect("small test payload");
        let modules = code.size() as u32;
        let scale = 8u32;
        let margin = 4u32;
        let side = (modules + margin * 2) * scale;
        let mut rgba = vec![255u8; (side * side * 4) as usize];
        for y in 0..modules {
            for x in 0..modules {
                if !code.get_module(x as i32, y as i32) {
                    continue;
                }
                let px0 = (x + margin) * scale;
                let py0 = (y + margin) * scale;
                for py in py0..py0 + scale {
                    for px in px0..px0 + scale {
                        let at = ((py * side + px) * 4) as usize;
                        rgba[at..at + 3].fill(0);
                    }
                }
            }
        }
        let image = image::RgbaImage::from_raw(side, side, rgba).unwrap();
        let mut png = Vec::new();
        image
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        png
    }

    #[test]
    fn an_image_with_an_address_qr_fills_the_recipient() {
        let _locale = i18n::test_guard();
        let mut state = State::with_fixtures();
        state.open_send();
        state.open_scan();
        let png = qr_png(&format!("ethereum:{}@137", State::TEST_RECIPIENT));
        state.request_scan_image(rune::FileHandle::from_bytes("address.png", png));
        let mut rt = rt(state);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while rt.state.screen == Screen::Scan && std::time::Instant::now() < deadline {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(rt.state.screen, Screen::Send);
        assert_eq!(rt.state.send.to.text, State::TEST_RECIPIENT);
    }

    #[test]
    fn a_send_without_a_key_stops_before_broadcast() {
        let _locale = i18n::test_guard();
        let mut state = State::with_fixtures();
        state.chain = std::sync::Arc::new(crate::chain::FakeChain {
            snapshot: crate::chain::Snapshot {
                balances: [1_000_000_000_000_000_000, 0, 2_000_000_000],
                ..Default::default()
            },
            ..Default::default()
        });
        let mut rt = rt(state);
        scene_send_review(&mut rt.state);
        rt.frame(0.0);
        tap(&mut rt, "send/sign");
        assert_eq!(rt.state.send.stage, SendStage::Signing);

        // The fixture has no app password (no master) in the test vault, so signing cannot
        // start and nothing is ever broadcast.
        wait_send(&mut rt);
        assert_eq!(
            rt.state.send.stage,
            SendStage::Failed(model::SendFailure::Locked)
        );
        assert!(
            rt.presented("send/sign").is_none(),
            "no button pretends the transfer is ready"
        );
    }

    /// A review-stage send with an installed key and a funded chain double, so the only thing
    /// left to decide is the system gate.
    fn funded_review(key_byte: u8) -> State {
        let mut state = State::with_fixtures();
        state.open_wallet(0);
        let address = state.wallet().unwrap().address.clone();
        install_key(&mut state, &address, {
            let mut key = [0u8; 32];
            key[31] = key_byte;
            key
        });
        state.chain = std::sync::Arc::new(crate::chain::FakeChain {
            snapshot: crate::chain::Snapshot {
                balances: [1_000_000_000_000_000_000, 0, 2_000_000_000],
                nonce: 3,
                fees: crate::chain::Fees {
                    base_fee: 30_000_000_000,
                    priority_fee: 30_000_000_000,
                    gas_price: 30_000_000_000,
                },
            },
            ..Default::default()
        });
        scene_send_review(&mut state);
        state
    }

    #[test]
    fn a_send_asks_the_system_gate_before_it_signs() {
        let _locale = i18n::test_guard();
        let mut state = funded_review(13);
        state.gate = std::sync::Arc::new(crate::gate::FakeGate::new(
            crate::gate::GateStatus::Ready,
            false,
        ));
        let mut rt = rt(state);
        rt.state.confirm_send(0.0);
        assert_eq!(rt.state.send.stage, SendStage::Signing);
        assert_eq!(
            rt.state.send.phase,
            SignPhase::Authorizing,
            "the first step is the system prompt, not signing"
        );
        wait_send(&mut rt);
        assert_eq!(
            rt.state.send.stage,
            SendStage::Failed(model::SendFailure::Auth)
        );
        assert!(rt.state.send.hash.is_empty(), "nothing was broadcast");
        assert!(
            rt.state.wallet().unwrap().transfers.is_empty(),
            "a refused unlock leaves no activity"
        );
        settle(&mut rt);
        assert!(
            rt.presented("send/retry").is_some(),
            "the refusal is a retryable failure, not a stuck screen"
        );
    }

    #[test]
    fn a_target_without_a_system_gate_still_signs() {
        let _locale = i18n::test_guard();
        let mut state = funded_review(17);
        // `grant: false` proves the fallback never calls `unlock`: the launch password already
        // gated this target, and a send must not fail for a prompt it cannot show.
        state.gate = std::sync::Arc::new(crate::gate::FakeGate::new(
            crate::gate::GateStatus::Unsupported,
            false,
        ));
        let mut rt = rt(state);
        tap(&mut rt, "send/sign");
        wait_send(&mut rt);
        assert_eq!(rt.state.send.stage, SendStage::Sent);
        assert!(!rt.state.send.hash.is_empty());
    }

    #[test]
    fn the_review_shows_the_recipient_in_full_and_names_the_sender() {
        let _locale = i18n::test_guard();
        let mut state = State::with_fixtures();
        scene_send_review(&mut state);
        let name = state.wallet().unwrap().name.clone();
        let rt = rt(state);
        let elements = rt.elements();
        let texts: Vec<&str> = elements
            .iter()
            .filter_map(|element| element.text.as_deref())
            .collect();
        assert!(
            texts.iter().any(|text| *text == State::TEST_RECIPIENT),
            "the recipient is shown whole: {texts:?}"
        );
        assert!(
            texts.iter().any(|text| *text == name),
            "the sender is the wallet's name, not its address: {texts:?}"
        );
        assert!(
            !texts
                .iter()
                .any(|text| *text == model::short_address(State::TEST_RECIPIENT)),
            "no shortened recipient on the review page"
        );
        assert!(
            !texts
                .iter()
                .any(|text| *text == State::TEST_WALLET_ADDRESS),
            "the app's own address is not repeated on the review page"
        );
    }

    #[test]
    fn a_signed_send_reaches_sent_with_a_fake_chain() {
        let _locale = i18n::test_guard();
        let mut state = State::with_fixtures();
        state.open_wallet(0);
        let address = state.wallet().unwrap().address.clone();
        install_key(&mut state, &address, {
            let mut key = [0u8; 32];
            key[31] = 7;
            key
        });
        // A funded test double: the fixture wallet itself stays at zero.
        state.chain = std::sync::Arc::new(crate::chain::FakeChain {
            snapshot: crate::chain::Snapshot {
                balances: [1_000_000_000_000_000_000, 0, 2_000_000_000],
                nonce: 3,
                fees: crate::chain::Fees {
                    base_fee: 30_000_000_000,
                    priority_fee: 30_000_000_000,
                    gas_price: 30_000_000_000,
                },
            },
            ..Default::default()
        });
        scene_send_review(&mut state);
        let mut rt = rt(state);
        tap(&mut rt, "send/sign");
        assert_eq!(rt.state.send.stage, SendStage::Signing);
        wait_send(&mut rt);
        assert_eq!(rt.state.send.stage, SendStage::Sent);
        assert!(rt.state.send.hash.starts_with("0x"));
        assert_eq!(rt.state.send.confirmed, Some(true));
        assert!(rt.presented("send/explorer").is_some());
        assert!(
            rt.state
                .wallet()
                .unwrap()
                .transfers
                .iter()
                .any(|transfer| transfer.hash == rt.state.send.hash),
            "a confirmed transfer stays in the local preview"
        );
    }

    #[test]
    fn an_untouched_send_form_does_not_open_with_an_error() {
        let _locale = i18n::test_guard();
        let mut state = State::with_fixtures();
        state.open_send();
        assert_eq!(
            state.send_hint(),
            None,
            "the empty compose form stays quiet"
        );
        // Review is still gated, and the hint appears once the form has input.
        assert_eq!(state.send_problem(), Some("send.err_address"));
        state.send.to = TextEdit::new(State::TEST_RECIPIENT);
        assert_eq!(state.send_hint(), Some("send.err_amount"));
    }

    #[test]
    fn a_reverted_transfer_is_not_kept_as_activity() {
        let _locale = i18n::test_guard();
        let mut state = State::with_fixtures();
        let address = state.wallets[0].address.clone();
        install_key(&mut state, &address, {
            let mut key = [0u8; 32];
            key[31] = 11;
            key
        });
        state.chain = std::sync::Arc::new(crate::chain::FakeChain {
            snapshot: crate::chain::Snapshot {
                // 2 POL, so 1 POL plus the fee fits and the revert is not a balance failure.
                balances: [2_000_000_000_000_000_000, 0, 0],
                nonce: 0,
                fees: crate::chain::Fees {
                    base_fee: 30_000_000_000,
                    priority_fee: 30_000_000_000,
                    gas_price: 30_000_000_000,
                },
            },
            receipt: Some(false),
            ..Default::default()
        });
        state.open_wallet(0);
        state.open_send();
        state.send.to = TextEdit::new(State::TEST_RECIPIENT);
        state.send.amount = TextEdit::new("1");
        state.send.stage = SendStage::Review;
        let mut rt = rt(state);
        tap(&mut rt, "send/sign");
        wait_send(&mut rt);
        assert_eq!(
            rt.state.send.stage,
            SendStage::Failed(model::SendFailure::Reverted)
        );
        assert!(
            rt.state.wallet().unwrap().transfers.is_empty(),
            "a reverted transfer moved no funds and must not appear as activity"
        );
    }

    #[test]
    fn a_sent_transfer_can_be_rechecked_for_its_receipt() {
        let _locale = i18n::test_guard();
        let mut state = State::with_fixtures();
        state.selected = Some(0);
        state.screen = Screen::Send;
        state.send.stage = SendStage::Sent;
        state.send.hash =
            "0x2222222222222222222222222222222222222222222222222222222222222222".into();
        // The fake chain answers with a successful receipt; the bounded send worker has already
        // given up, so only the read-only recheck can land it.
        let mut rt = rt(state);
        settle(&mut rt);
        assert!(
            rt.presented("send/check").is_some(),
            "a pending send offers a recheck"
        );
        tap(&mut rt, "send/check");
        advance(&mut rt, 1.0);
        assert_eq!(rt.state.send.confirmed, Some(true));
        settle(&mut rt);
        assert!(
            rt.presented("send/check").is_none(),
            "a confirmed send hides the recheck"
        );
    }

    /// A locally recorded pending transfer is settled by the chain, not by the explorer: opening
    /// its detail dialog asks for the receipt and updates both the stored row and the open dialog.
    #[test]
    fn opening_a_pending_transfer_checks_its_receipt() {
        let _locale = i18n::test_guard();
        let mut state = State::with_fixtures();
        state.selected = Some(0);
        let hash = "0x4444444444444444444444444444444444444444444444444444444444444444";
        state.wallet_mut().unwrap().transfers.push(model::Transfer {
            hash: hash.into(),
            counterparty: State::TEST_RECIPIENT.into(),
            asset: Asset::Pol,
            amount: 1,
            at: model::now_ms(),
            incoming: false,
            confirmed: None,
        });
        let mut rt = rt(state);
        let transfer = rt.state.wallet().unwrap().transfers[0].clone();
        rt.state.open_tx_detail(transfer);
        settle(&mut rt);
        advance(&mut rt, 0.5);
        assert_eq!(
            rt.state.tx_detail.as_ref().map(|transfer| transfer.confirmed),
            Some(Some(true)),
            "the open dialog takes the chain's answer"
        );
        assert_eq!(
            rt.state.wallet().unwrap().transfers[0].confirmed,
            Some(true),
            "the stored row is settled too"
        );
    }

    /// The receipt is applied by hash even after the send form is gone, which is the state a
    /// "Back home" or a relaunch leaves behind.
    #[test]
    fn a_receipt_marks_the_row_without_the_send_form() {
        let _locale = i18n::test_guard();
        let mut state = State::with_fixtures();
        state.selected = Some(0);
        // The row is the only thing left of that send; no receipt write should be attempted.
        state.is_scene = true;
        let hash = "0x5555555555555555555555555555555555555555555555555555555555555555";
        state.wallet_mut().unwrap().transfers.push(model::Transfer {
            hash: hash.into(),
            counterparty: State::TEST_RECIPIENT.into(),
            asset: Asset::Pol,
            amount: 1,
            at: model::now_ms(),
            incoming: false,
            confirmed: None,
        });
        assert_eq!(state.send.stage, SendStage::Compose);
        assert!(state.apply_receipt(hash, true));
        assert_eq!(state.wallet().unwrap().transfers[0].confirmed, Some(true));
    }

    /// A review-stage token send whose POL balance covers the estimated gas but not the fixed
    /// fallback, so the test proves which number the worker reserved.
    fn tight_gas_send(gas_estimate: Option<u64>, estimate_fails: bool) -> State {
        let mut state = State::with_fixtures();
        let address = state.wallets[0].address.clone();
        install_key(&mut state, &address, {
            let mut key = [0u8; 32];
            key[31] = 9;
            key
        });
        state.chain = std::sync::Arc::new(crate::chain::FakeChain {
            snapshot: crate::chain::Snapshot {
                // 0.003 POL: enough for the 30,000 estimate, not for the 65,000 fallback.
                balances: [3_000_000_000_000_000, 0, 1_000_000],
                nonce: 0,
                fees: crate::chain::Fees {
                    base_fee: 30_000_000_000,
                    priority_fee: 30_000_000_000,
                    gas_price: 30_000_000_000,
                },
            },
            gas_estimate,
            estimate_fails,
            ..Default::default()
        });
        state.open_wallet(0);
        state.open_send();
        state.send.asset = Asset::Usdc;
        state.send.to = TextEdit::new(State::TEST_RECIPIENT);
        state.send.amount = TextEdit::new("1");
        state.send.stage = SendStage::Review;
        state
    }

    #[test]
    fn a_send_reserves_the_chain_gas_estimate() {
        let _locale = i18n::test_guard();
        let mut rt = rt(tight_gas_send(Some(30_000), false));
        tap(&mut rt, "send/sign");
        wait_send(&mut rt);
        assert_eq!(rt.state.send.stage, SendStage::Sent);
        assert_eq!(rt.state.send.confirmed, Some(true));
    }

    #[test]
    fn a_send_falls_back_when_the_gas_estimate_fails() {
        let _locale = i18n::test_guard();
        let mut rt = rt(tight_gas_send(None, true));
        tap(&mut rt, "send/sign");
        wait_send(&mut rt);
        assert_eq!(
            rt.state.send.stage,
            SendStage::Failed(model::SendFailure::Balance),
            "the 65,000 fallback no longer fits the POL balance"
        );
    }

    #[test]
    fn the_language_picker_is_a_three_column_grid() {
        let _locale = i18n::test_guard();
        let mut rt = rt(State::with_fixtures());
        rt.state.set_locale(0);
        scene_settings_app(&mut rt.state);
        settle(&mut rt);
        let count = crate::i18n::NATIVE_NAMES.len();
        assert_eq!(count, 9, "nine catalogs fill three rows of three");
        let rects: Vec<[f32; 4]> = (0..count)
            .map(|index| {
                rt.presented(&format!("as/lang/{index}"))
                    .unwrap_or_else(|| panic!("no cell for language {index}"))
                    .0
            })
            .collect();
        for (index, rect) in rects.iter().enumerate() {
            assert!(
                rect[0] >= 0.0 && rect[0] + rect[2] <= model::PHONE_W + 0.5,
                "cell {index} fits: {rect:?}"
            );
            assert!(
                rect[1] >= 0.0 && rect[1] + rect[3] <= model::PHONE_H + 0.5,
                "cell {index} fits: {rect:?}"
            );
        }
        for row in rects.chunks(3) {
            assert!(
                row.iter().all(|rect| (rect[1] - row[0][1]).abs() < 0.5),
                "three cells share one row: {row:?}"
            );
            assert!(
                row.iter().all(|rect| (rect[2] - row[0][2]).abs() < 0.5),
                "cells in one row are equal width: {row:?}"
            );
            assert!(
                row.windows(2)
                    .all(|pair| pair[0][0] + pair[0][2] < pair[1][0]),
                "cells in one row do not overlap: {row:?}"
            );
        }
        for line in 1..3 {
            let above = &rects[(line - 1) * 3];
            assert!(
                rects[line * 3][1] > above[1] + above[3],
                "row {line} sits below row {}: {rects:?}",
                line - 1
            );
        }
        tap(&mut rt, "as/lang/2");
        assert_eq!(rt.state.locale, 2);
        assert_eq!(crate::i18n::LOCALES[2].0, "zh-TW");
        rt.state.set_locale(0);
    }

    #[test]
    fn switching_language_redraws_the_same_screen() {
        let _locale = i18n::test_guard();
        let mut rt = rt(State::with_fixtures());
        scene_home(&mut rt.state);
        rt.frame(0.0);
        rt.state.set_locale(i18n::index_of("zh-CN").unwrap());
        settle(&mut rt);
        assert_eq!(rt.state.screen, Screen::Home);
        let labels: Vec<String> = rt
            .elements()
            .into_iter()
            .filter_map(|e| e.label.filter(|l| l == "转账"))
            .collect();
        assert!(!labels.is_empty(), "the send action is labelled 转账");
        rt.state.set_locale(0);
    }

    #[test]
    fn removing_a_wallet_leaves_the_others() {
        let _locale = i18n::test_guard();
        let mut rt = rt(State::with_fixtures());
        bind_password(&mut rt.state);
        scene_home(&mut rt.state);
        settle(&mut rt);
        rt.state.open_remove();
        rt.state.wallet_detail.remove_password = TextEdit::new(TEST_APP_PASSWORD);
        let before = rt.state.wallets.len();
        rt.state.remove_wallet(0.0);
        settle(&mut rt);
        assert_eq!(rt.state.wallets.len(), before - 1);
        assert_eq!(rt.state.screen, Screen::List);
        assert!(rt.state.selected.is_none());
        assert!(rt.presented("toast").is_some());
    }

    /// Deleting a cloud row asks for the password that opens the wallet keys. An empty field
    /// presses nothing, a wrong password keeps the sheet open with an error, and only the right
    /// one removes the wallet.
    #[test]
    fn removing_a_wallet_needs_the_wallet_password() {
        let _locale = i18n::test_guard();
        let mut rt = rt(State::with_fixtures());
        bind_password(&mut rt.state);
        scene_home(&mut rt.state);
        settle(&mut rt);
        rt.state.open_remove();
        settle(&mut rt);
        assert!(
            rt.presented("home/remove-password").is_some(),
            "the confirmation holds the password field"
        );
        let before = rt.state.wallets.len();

        tap(&mut rt, "home/remove-confirm");
        assert_eq!(rt.state.wallets.len(), before, "an empty field deletes nothing");
        assert!(rt.state.wallet_detail.removing, "the sheet stays open");

        type_into(&mut rt, "home/remove-password", "not the password");
        tap(&mut rt, "home/remove-confirm");
        assert_eq!(rt.state.wallets.len(), before, "a wrong password deletes nothing");
        assert_eq!(
            rt.state.wallet_detail.remove_error,
            Some("lock.wrong_password")
        );
        assert!(rt.state.wallet_detail.removing, "the sheet stays open");
        assert!(
            rt.state.wallet_detail.remove_password.text.is_empty(),
            "the rejected password is cleared"
        );

        type_into(&mut rt, "home/remove-password", TEST_APP_PASSWORD);
        tap(&mut rt, "home/remove-confirm");
        assert_eq!(rt.state.wallets.len(), before - 1);
        assert_eq!(rt.state.screen, Screen::List);
        assert!(
            rt.state.wallet_detail.remove_password.text.is_empty(),
            "the password does not outlive the sheet"
        );
    }

    #[test]
    fn the_remove_confirmation_is_a_sheet_and_nothing_is_deleted_before_it() {
        let _locale = i18n::test_guard();
        let mut rt = rt(State::with_fixtures());
        scene_home(&mut rt.state);
        settle(&mut rt);
        // The danger zone sits below the fold, so the button is reached through state here.
        assert!(
            rt.find("home/remove").is_some(),
            "the remove button is mounted"
        );
        rt.state.open_remove();
        settle(&mut rt);
        assert!(rt.presented("sheet").is_some(), "the sheet is on screen");
        let ([x, y, w, h], _) = rt.presented("sheet/panel").expect("the dialog panel");
        assert!((w - model::PHONE_W * 0.9).abs() < 0.5, "panel width {w}");
        assert!(
            (x - (model::PHONE_W - w) / 2.0).abs() < 0.5,
            "panel is horizontally centred, x {x}"
        );
        assert!(
            (y + h / 2.0 - model::PHONE_H / 2.0).abs() < 0.5,
            "panel is vertically centred, y {y}, h {h}"
        );
        let before = rt.state.wallets.len();

        tap(&mut rt, "home/remove-cancel");
        assert!(!rt.state.wallet_detail.removing);
        assert_eq!(rt.state.wallets.len(), before, "cancelling deletes nothing");
        // Exiting elements keep a keyed rect for the length of their transition; the opacity is
        // what says whether it is still on screen.
        advance(&mut rt, 0.4);
        let opacity = rt.presented("sheet").map_or(0.0, |(_, opacity)| opacity);
        assert!(opacity < 0.05, "the sheet is fading out, opacity {opacity}");
    }

    #[test]
    fn the_receive_page_shows_the_whole_address_as_one_line() {
        let _locale = i18n::test_guard();
        let mut rt = rt(State::with_fixtures());
        scene_home(&mut rt.state);
        settle(&mut rt);
        let address = rt
            .state
            .wallet()
            .map(|w| w.address.clone())
            .expect("a wallet");
        tap(&mut rt, "home/receive");
        assert_eq!(rt.state.screen, Screen::Receive);
        assert!(rt.find("receive/qr").is_some(), "二维码在收款页上");
        let shown = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("receive/address/text"))
            .and_then(|e| e.text.or(e.label))
            .unwrap_or_default();
        assert_eq!(
            shown, address,
            "the address is one unbroken string, wrapped by layout only when it has to be"
        );
    }

    #[test]
    fn a_rightward_swipe_is_the_back_button_on_receive_and_send() {
        let _locale = i18n::test_guard();
        let mut rt = rt(State::with_fixtures());
        scene_receive(&mut rt.state);
        settle(&mut rt);
        assert_eq!(rt.state.screen, Screen::Receive);

        swipe(&mut rt, (24.0, 360.0), (200.0, 364.0));
        assert_eq!(rt.state.screen, Screen::Home, "收款页鼠标右拖回到钱包详情");

        rt.state.open_receive();
        settle(&mut rt);
        swipe_touch(&mut rt, (24.0, 360.0), (200.0, 364.0));
        assert_eq!(rt.state.screen, Screen::Home, "收款页手指右滑回到钱包详情");

        rt.state.open_send();
        settle(&mut rt);
        assert_eq!(rt.state.screen, Screen::Send);
        swipe(&mut rt, (24.0, 80.0), (200.0, 84.0));
        assert_eq!(rt.state.screen, Screen::Home, "转账页鼠标右拖回到钱包详情");

        rt.state.open_send();
        settle(&mut rt);
        swipe_touch(&mut rt, (24.0, 80.0), (200.0, 84.0));
        assert_eq!(rt.state.screen, Screen::Home, "转账页手指右滑回到钱包详情");
    }

    #[test]
    fn the_receive_qr_encodes_the_account_address() {
        let _locale = i18n::test_guard();
        let mut rt = rt(State::with_fixtures());
        scene_receive(&mut rt.state);
        settle(&mut rt);
        let address = rt
            .state
            .wallet()
            .map(|w| w.address.clone())
            .expect("a wallet");
        let cells = crate::ui::qr_cells(&address);
        assert!(cells.side >= 21, "二维码至少是 version 1：{}", cells.side);
        assert!(
            cells.dark.len() > 100,
            "地址数据填进了矩阵：{} 个深色模块",
            cells.dark.len()
        );
        // The top-left finder pattern must be intact, or a scanner will never lock on.
        for y in 0..7 {
            for x in 0..7 {
                let expected = x == 0
                    || x == 6
                    || y == 0
                    || y == 6
                    || (2..=4).contains(&x) && (2..=4).contains(&y);
                assert_eq!(cells.dark.contains(&(x, y)), expected, "定位角 ({x},{y})");
            }
        }
    }

    fn backup_state(key: [u8; 32]) -> State {
        let mut state = State::with_fixtures();
        let address = crate::evm::address_from_key(&key).expect("a valid key");
        install_key(&mut state, &address, key);
        state.wallets[0].address = address;
        state.selected = Some(0);
        state.screen = Screen::Home;
        state.open_backup();
        state
    }

    #[test]
    fn the_backup_warning_gates_both_methods() {
        let _locale = i18n::test_guard();
        let mut rt = rt(State::with_fixtures());
        scene_home(&mut rt.state);
        settle(&mut rt);
        // The backup row is the last card before the danger zone; bring it into the viewport
        // before pressing it, exactly as a person would.
        for _ in 0..12 {
            rt.wheel(model::PHONE_W / 2.0, 600.0, -200.0);
            rt.frame(1.0 / 60.0);
        }
        rt.settle_all();
        tap(&mut rt, "home/backup");
        assert_eq!(rt.state.screen, Screen::Backup);
        assert_eq!(rt.state.backup.stage, BackupStage::Warning);
        assert!(
            rt.presented("backup/method-qr").is_none(),
            "no method is reachable before the warning is acknowledged"
        );
        assert!(rt.presented("backup/acknowledge").is_some());

        tap(&mut rt, "backup/acknowledge");
        assert_eq!(rt.state.backup.stage, BackupStage::Options);
        assert!(rt.presented("backup/method-qr").is_some());
        assert!(rt.presented("backup/method-file").is_some());
    }

    #[test]
    fn the_backup_qr_shows_the_vault_key_and_forgets_it_on_exit() {
        let _locale = i18n::test_guard();
        let key = [0x11u8; 32];
        let hex = crate::evm::hex_encode(&key);
        let mut state = backup_state(key);
        state.backup_proceed();
        let mut rt = rt(state);
        tap(&mut rt, "backup/method-qr");
        assert!(
            rt.presented("backup/qr").is_none(),
            "the QR appears only after the vault answers"
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while rt.state.backup.secret.is_none() && std::time::Instant::now() < deadline {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(
            rt.state.backup.secret.as_deref().map(String::as_str),
            Some(hex.as_str()),
            "the QR is built from the key the vault returned"
        );
        rt.settle_all();
        assert!(rt.presented("backup/qr").is_some(), "the QR is on screen");
        assert!(
            crate::ui::qr_cells(&hex).dark.len() > 100,
            "the key fills a scannable matrix"
        );

        tap(&mut rt, "backup/qr-done");
        assert!(
            rt.state.backup.secret.is_none(),
            "leaving the QR drops the key from State"
        );
        assert_eq!(rt.state.backup.stage, BackupStage::Options);
    }

    #[test]
    fn the_test_build_has_no_backup_destination() {
        let _locale = i18n::test_guard();
        let mut state = backup_state([0x22u8; 32]);
        state.backup_proceed();
        state.backup_open_file();
        // The test build has no destination on purpose: this proves a unit test can never
        // overwrite the developer's file.
        state.backup_save();
        assert_eq!(state.backup.error, Some("backup.no_folder"));
        assert!(state.backup.saved_path.is_none());
    }

    #[test]
    fn the_save_dialog_chooses_where_the_encrypted_file_goes() {
        let _locale = i18n::test_guard();
        let key = [0x44u8; 32];
        let address = crate::evm::address_from_key(&key).expect("a valid key");
        let mut state = backup_state(key);
        state.backup_proceed();
        state.backup_open_file();
        let mut rt = rt(state);
        tap(&mut rt, "backup/save");

        let (kind, options) = rt.file_dialog().expect("Save asks for a destination");
        assert_eq!(kind, rune::FileDialogKind::Save);
        let suggested = format!("polygon-wallet-{address}.json");
        assert_eq!(options.file_name.as_deref(), Some(suggested.as_str()));
        assert!(rt.state.backup.picking, "the form waits for the dialog");

        let dir = std::env::temp_dir().join(format!("polygon-wallet-save-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("chosen-name.json");
        rt.resolve_file_dialog(Some(path.clone()))
            .expect("the dialog answer");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while rt.state.backup.saved_path.is_none() && std::time::Instant::now() < deadline {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(
            rt.state.backup.saved_path.as_deref(),
            Some(path.to_string_lossy().as_ref()),
            "the success card names the chosen path"
        );
        let blob = std::fs::read(&path).expect("the file is at the chosen path");
        let secret = crate::backup::decrypt(&blob, TEST_APP_PASSWORD)
            .expect("the app password opens the standard keystore");
        assert!(secret.address.eq_ignore_ascii_case(&address));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_password_screen_changes_the_app_password() {
        let _locale = i18n::test_guard();
        let mut state = State::with_fixtures();
        let address = state.wallets[0].address.clone();
        install_key(&mut state, &address, [0x33u8; 32]);
        state.open_password_change();
        let mut rt = rt(state);
        let new_password = rt.state.password_form.new.to_string();
        assert!(
            new_password.chars().filter(|c| *c != '-').count() >= 32,
            "the change screen starts from a generated password"
        );
        rt.state.password_form.current = TextEdit::new(TEST_APP_PASSWORD);
        rt.state.password_form.confirm = TextEdit::new(new_password.clone());
        rt.state.password_form.saved = true;
        settle(&mut rt);
        assert!(
            rt.presented("password/current").is_some(),
            "the current password is asked for"
        );
        tap(&mut rt, "password/submit");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while rt.state.password_form.working && std::time::Instant::now() < deadline {
            rt.frame(1.0 / 60.0);
        }
        rt.settle_all();
        assert_eq!(rt.state.screen, Screen::AppSettings);
        let vault = rt.state.vault.as_ref().expect("a test vault");
        let cloud = rt.state.remote.as_ref().expect("a test cloud");
        assert_eq!(
            &*crate::keys::saved_password(&**vault).unwrap(),
            new_password.as_str(),
            "the vault holds the generated new password"
        );
        assert!(
            crate::keys::master(&**vault, &**cloud).is_ok(),
            "the re-sealed master still opens"
        );
        assert!(
            crate::keys::wallet_key(&**cloud, &crate::keys::master(&**vault, &**cloud).unwrap(), &address).is_ok(),
            "the wallet row survived the password change"
        );
    }

    #[test]
    fn cancelling_the_save_dialog_writes_nothing_and_keeps_the_form() {
        let _locale = i18n::test_guard();
        let mut state = backup_state([0x55u8; 32]);
        state.backup_proceed();
        state.backup_open_file();
        let mut rt = rt(state);
        tap(&mut rt, "backup/save");
        assert!(rt.file_dialog().is_some(), "a dialog is waiting");

        rt.resolve_file_dialog(None).expect("cancel the dialog");
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        assert!(!rt.state.backup.picking);
        assert!(rt.state.backup.saved_path.is_none());
        assert_eq!(rt.state.backup.error, None);
        assert!(rt.presented("backup/save").is_some());
    }

    #[test]
    fn the_settings_block_moves_the_bottom_bar() {
        let _locale = i18n::test_guard();
        use crate::app::LayoutField;
        let mut rt = rt(State::with_fixtures());
        scene_settings_app(&mut rt.state);
        settle(&mut rt);

        // The bottom-bar block lives in app settings; the top navigation is gone entirely.
        assert!(rt.find("subnav").is_none(), "顶部导航已删除");
        assert_eq!(crate::theme::metrics::MENU_H, 70.0, "底部栏默认高度为 70px");
        assert_eq!(rt.state.layout.bottom_h, crate::theme::metrics::MENU_H);
        assert_eq!(rt.state.layout.bottom_offset, 0.0);
        // Only a phone draws the interface block; the desktop window's frame fixes the bar.
        for field in [LayoutField::BottomHeight, LayoutField::BottomOffset] {
            let key = format!("{}/slider", field.key());
            assert_eq!(
                rt.find(&key).is_some(),
                crate::ui::PHONE,
                "the {field:?} slider is drawn on a phone only"
            );
        }

        // The minus and plus buttons step the value and stay inside the slider's range.
        if crate::ui::PHONE {
            tap(&mut rt, "ui/bottom-h/minus");
            assert_eq!(
                rt.state.layout.bottom_h,
                crate::theme::metrics::MENU_H - 1.0
            );
            tap(&mut rt, "ui/bottom-h/plus");
            assert_eq!(rt.state.layout.bottom_h, crate::theme::metrics::MENU_H);
        }

        // A layout change reaches the bar the next frame; an out-of-range offset is clamped.
        rt.state.set_layout(LayoutField::BottomHeight, 90.0);
        rt.state.set_layout(LayoutField::BottomOffset, 999.0);
        settle(&mut rt);
        assert_eq!(rt.state.layout.bottom_offset, 16.0);
        assert_eq!(rt.presented("menu").expect("menu").0[3], 90.0);

        // The buttons fill the bar height at that offset too.
        let bar = rt.presented("menu").expect("menu").0;
        for key in ["menu/wallet", "menu/settings"] {
            let button = rt.presented(key).expect(key).0;
            assert!(
                (button[3] - bar[3]).abs() < 0.5,
                "{key} does not fill the bar height: {button:?} vs {bar:?}"
            );
            assert!(
                button[1] >= bar[1] - 0.5,
                "{key} starts above the bar: {button:?} vs {bar:?}"
            );
        }
    }

    #[test]
    fn stored_settings_apply_at_launch_and_are_clamped() {
        let _locale = i18n::test_guard();
        use crate::app::LayoutField;
        let mut state = State::with_fixtures();
        state.apply_prefs(&crate::prefs::Prefs {
            locale: "ru".into(),
            appearance: 2,
            bottom_h: 999.0,
            bottom_offset: -999.0,
            cf_account: "account".into(),
            cf_database: "database".into(),
        });
        assert_eq!(state.locale, i18n::index_of("ru").expect("ru catalog"));
        assert_eq!(state.appearance, model::Appearance::Dark);
        assert_eq!(
            state.layout.bottom_h,
            *LayoutField::BottomHeight.range().end()
        );
        assert_eq!(
            state.layout.bottom_offset,
            *LayoutField::BottomOffset.range().start()
        );
        // A hand-edited value outside the three choices is the system default, not a panic.
        state.apply_prefs(&crate::prefs::Prefs {
            appearance: 9,
            ..crate::prefs::Prefs::default()
        });
        assert_eq!(state.appearance, model::Appearance::System);
        state.set_locale(0);
    }

    #[test]
    fn the_detail_page_keeps_remove_reachable_after_scrolling() {
        let _locale = i18n::test_guard();
        let mut rt = rt(State::with_fixtures());
        scene_home(&mut rt.state);
        settle(&mut rt);
        for _ in 0..16 {
            rt.wheel(model::PHONE_W / 2.0, 400.0, -200.0);
            rt.frame(1.0 / 60.0);
        }
        for _ in 0..30 {
            if !rt.frame(1.0 / 60.0) {
                break;
            }
        }
        rt.settle_all();

        let remove = rt
            .presented("home/remove")
            .expect("remove row is mounted")
            .0;
        let menu = rt.presented("menu").expect("menu").0;
        let gap = menu[1] - (remove[1] + remove[3]);
        assert!(
            gap >= crate::theme::metrics::PAD,
            "remove row hugs the menu: gap {gap:.1}pt"
        );
    }

    #[test]
    fn the_last_card_keeps_a_gap_above_the_bottom_menu_when_scrolled_down() {
        let _locale = i18n::test_guard();
        let mut rt = rt(State::with_fixtures());
        scene_settings_app(&mut rt.state);
        // The about card is the last thing in the scroll column.
        settle(&mut rt);

        // Scroll the body all the way down, the way a finger would.
        for _ in 0..12 {
            rt.wheel(model::PHONE_W / 2.0, 400.0, -200.0);
            rt.frame(1.0 / 60.0);
        }
        for _ in 0..30 {
            if !rt.frame(1.0 / 60.0) {
                break;
            }
        }
        rt.settle_all();

        let card = rt
            .presented("as/about")
            .expect("the about card is mounted")
            .0;
        let menu = rt.presented("menu").expect("menu").0;
        let gap = menu[1] - (card[1] + card[3]);
        assert!(
            gap >= crate::theme::metrics::PAD + 4.0,
            "the about card hugs the menu after scrolling: gap {gap:.1}pt, card {card:?}, menu {menu:?}"
        );
    }

    #[test]
    fn the_home_activity_see_all_opens_history() {
        let _locale = i18n::test_guard();
        let mut state = State::with_fixtures();
        let now = state.now;
        state.wallets[0].transfers = vec![model::Transfer {
            hash: format!("0x{:064x}", 1),
            counterparty: State::TEST_RECIPIENT.into(),
            asset: Asset::Pol,
            amount: 1_000_000_000_000_000,
            at: now - 60_000,
            incoming: true,
            confirmed: Some(true),
        }];
        state.selected = Some(0);
        state.screen = Screen::Home;
        // Pretend the home refresh already landed, so opening history does not spawn a read.
        state.activity_loaded = true;
        state.activity_cursor = Some(crate::chain::ActivityCursor {
            transactions: Some("page-2".into()),
            token_transfers: None,
        });

        let mut rt = rt(state);
        rt.frame(0.0);
        tap(&mut rt, "home/activity-all");
        assert_eq!(rt.state.screen, Screen::History);
        assert!(rt.presented("header/back").is_some());
        assert!(rt.presented("history/load-more").is_some());
    }

    /// A transfer row is a button: it opens the same detail dialog from the home preview and the
    /// history list, and the panel is centred at 90% of the phone's width (the app's `90vw`).
    #[test]
    fn tapping_a_transfer_opens_the_detail_dialog_centred_at_ninety_percent_width() {
        let _locale = i18n::test_guard();
        let mut rt = rt(State::with_fixtures());
        scene_home_activity(&mut rt.state);
        settle(&mut rt);
        let key = rt
            .elements()
            .into_iter()
            .filter_map(|element| element.key)
            .find(|key| key.starts_with("home/tx/"))
            .expect("a home transfer row");
        tap(&mut rt, &key);
        assert!(
            rt.state.tx_detail.is_some(),
            "the row opens the detail dialog"
        );

        let ([x, y, w, h], _) = rt.presented("tx-detail/panel").expect("the detail panel");
        assert!((w - model::PHONE_W * 0.9).abs() < 0.5, "panel width {w}");
        assert!(
            (x - (model::PHONE_W - w) / 2.0).abs() < 0.5,
            "panel is horizontally centred, x {x}"
        );
        assert!(
            (y + h / 2.0 - model::PHONE_H / 2.0).abs() < 0.5,
            "panel is vertically centred, y {y}, h {h}"
        );
        assert!(rt.presented("tx/address/copy").is_some());
        assert!(rt.presented("tx/hash/copy").is_some());
        assert!(rt.presented("tx/explorer").is_some());

        // A press inside the panel is not an outside press: copying keeps it open.
        tap(&mut rt, "tx/address/copy");
        assert!(
            rt.state.tx_detail.is_some(),
            "copying the address does not dismiss the dialog"
        );
        assert!(rt.presented("toast").is_some(), "the copy reports itself");

        tap(&mut rt, "tx/close");
        assert!(rt.state.tx_detail.is_none(), "Close dismisses the dialog");
    }

    /// The name row's edit button opens the rename dialog in the same panel as the transfer
    /// detail (90% wide, centred), and Save writes the name through the one commit path.
    #[test]
    fn the_edit_button_opens_the_rename_dialog_in_the_transfer_detail_panel() {
        let _locale = i18n::test_guard();
        let mut rt = rt(State::with_fixtures());
        scene_home(&mut rt.state);
        settle(&mut rt);
        assert!(
            rt.presented("rename-dialog").is_none(),
            "the dialog is closed until the edit button is pressed"
        );

        tap(&mut rt, "home/rename");
        assert!(
            rt.state.wallet_detail.renaming,
            "the edit button opens the dialog"
        );
        let ([x, y, w, h], _) = rt
            .presented("rename-dialog/panel")
            .expect("the rename panel");
        assert!((w - model::PHONE_W * 0.9).abs() < 0.5, "panel width {w}");
        assert!(
            (x - (model::PHONE_W - w) / 2.0).abs() < 0.5,
            "panel is horizontally centred, x {x}"
        );
        assert!(
            (y + h / 2.0 - model::PHONE_H / 2.0).abs() < 0.5,
            "panel is vertically centred, y {y}, h {h}"
        );
        assert!(rt.presented("home/rename-input").is_some());

        rt.state.wallet_detail.rename = TextEdit::new("Daily");
        settle(&mut rt);
        tap(&mut rt, "home/rename-save");
        assert!(
            !rt.state.wallet_detail.renaming,
            "Save dismisses the dialog"
        );
        assert_eq!(rt.state.wallet().map(|wallet| wallet.name.as_str()), Some("Daily"));
    }

    #[test]
    fn history_loads_older_pages_until_the_cursor_is_exhausted() {
        let _locale = i18n::test_guard();
        let mut state = State::with_fixtures();
        let now = state.now;
        let transfers: Vec<_> = (0..5)
            .map(|i| model::Transfer {
                hash: format!("0x{:064x}", 100 + i),
                counterparty: format!("0x{:040x}", i),
                asset: Asset::Pol,
                amount: 1_000,
                at: now - i as i64 * 60_000,
                incoming: i % 2 == 0,
                confirmed: Some(true),
            })
            .collect();
        state.chain = std::sync::Arc::new(crate::chain::FakeChain {
            activity: transfers,
            activity_page_size: Some(2),
            ..Default::default()
        });
        state.selected = Some(0);
        state.screen = Screen::Home;
        state.open_history();
        let mut rt = rt(state);

        // The first page was requested when history opened.
        advance(&mut rt, 1.0);
        assert_eq!(rt.state.history.transfers.len(), 2);
        assert!(!rt.state.history.done);

        tap(&mut rt, "history/load-more");
        advance(&mut rt, 1.0);
        assert_eq!(rt.state.history.transfers.len(), 4);
        assert!(!rt.state.history.done);

        tap(&mut rt, "history/load-more");
        advance(&mut rt, 1.0);
        assert_eq!(rt.state.history.transfers.len(), 5);
        assert!(rt.state.history.done, "the last page ends the cursor");
        assert!(
            rt.presented("history/load-more").is_none(),
            "no button offers a page that does not exist"
        );
        assert!(
            rt.state
                .history
                .transfers
                .windows(2)
                .all(|pair| pair[0].at >= pair[1].at),
            "the accumulated history stays newest first"
        );
    }
    #[test]
    fn every_screen_has_a_scene_that_renders() {
        let _locale = i18n::test_guard();
        for (name, scene) in SCENES {
            let mut state = State::with_fixtures();
            scene(&mut state);
            assert!(
                state.is_scene,
                "scene {name} must never persist its placeholder over real records"
            );
            let mut rt = rt(state);
            rt.frame(0.0);
            assert!(
                !rt.elements().is_empty(),
                "scene {name} rendered no elements"
            );
        }
        i18n::set_locale(0);
    }

    #[test]
    fn a_rejected_token_reopens_the_cloud_step_instead_of_retrying_forever() {
        let _locale = i18n::test_guard();
        let mut state = State::with_fixtures();
        let address = state.wallets[0].address.clone();
        install_key(&mut state, &address, [0x44u8; 32]);
        state.cloud_error = Some("cloud.err_auth");
        let mut rt = rt(state);
        settle(&mut rt);
        tap(&mut rt, "list/cloud-retry");
        assert_eq!(rt.state.screen, Screen::Setup);
        assert_eq!(rt.state.setup.step, SetupStep::Cloud);
        assert!(rt.presented("setup/token").is_some(), "a token can be entered");
        assert!(
            rt.presented("setup/account").is_some(),
            "a reconnect shows the stored account id, so a token from another account can be used"
        );
        assert_eq!(
            rt.state.setup.account.text, rt.state.cf_account,
            "the account id is carried over, not retyped"
        );
        assert_eq!(
            rt.state.setup.password.as_str(),
            TEST_APP_PASSWORD,
            "the vault password carries over, so the gate does not ask for it again"
        );
        assert_eq!(
            rt.state.setup.mode,
            crate::app::SetupPassword::Saved,
            "the carried password is never drawn again"
        );
        assert!(
            rt.presented("setup/back").is_none(),
            "a reconnect has no password step to go back to"
        );
    }

    #[test]
    fn a_setup_that_stopped_after_the_password_resumes_at_the_token_step() {
        let _locale = i18n::test_guard();
        let mut state = State::with_fixtures();
        // What a killed setup leaves behind: the password reached the vault, the token did not.
        let vault = crate::keystore::memory();
        crate::keys::save_password(&*vault, TEST_APP_PASSWORD).unwrap();
        state.vault = Some(vault);
        state.remote = None;
        state.ready = false;
        state.cf_account = String::new();
        state.cf_database = String::new();

        state.continue_to_setup();

        assert_eq!(state.screen, Screen::Setup);
        assert_eq!(state.setup.mode, crate::app::SetupPassword::Saved);
        assert_eq!(state.setup.step, SetupStep::Cloud);
        assert!(state.setup.resumed, "the screen says why it starts at the token");
        assert_eq!(
            state.setup.password.as_str(),
            TEST_APP_PASSWORD,
            "the stored password is reused, never replaced by a freshly generated one"
        );

        let mut rt = rt(state);
        settle(&mut rt);
        assert!(
            rt.presented("setup/token").is_some(),
            "the token is the only thing missing"
        );
        assert!(
            rt.presented("setup/password-confirm").is_none(),
            "the password ritual is not repeated"
        );
        assert!(
            rt.presented("setup/back").is_none(),
            "there is no password step behind a resume"
        );
    }

    #[test]
    fn a_launch_that_lost_the_database_ids_keeps_the_password_it_has() {
        let _locale = i18n::test_guard();
        let mut state = State::with_fixtures();
        let vault = crate::keystore::memory();
        crate::keys::save_password(&*vault, TEST_APP_PASSWORD).unwrap();
        let token = crate::pepper::seal(crate::keystore::TOKEN_ACCOUNT, b"cf-token").unwrap();
        crate::keystore::Vault::store(&*vault, crate::keystore::TOKEN_ACCOUNT, &token).unwrap();
        state.vault = Some(vault);
        state.remote = None;
        state.ready = false;
        // Preferences are gone, so neither id is known; the vault still holds both secrets.
        state.cf_account = String::new();
        state.cf_database = String::new();

        state.continue_to_setup();

        assert_eq!(state.screen, Screen::Setup);
        assert_eq!(
            state.setup.mode,
            crate::app::SetupPassword::Saved,
            "a known password is never replaced just because the ids were lost"
        );
        assert_eq!(state.setup.password.as_str(), TEST_APP_PASSWORD);
        assert_eq!(state.setup.step, SetupStep::Cloud);
    }

    #[test]
    fn the_setup_gate_owns_a_device_without_both_secrets() {
        let _locale = i18n::test_guard();
        let mut state = State::with_fixtures();
        state.ready = false;
        state.remote = None;
        // The state still says List; the gate must win, or a wallet list would be drawn before
        // there is any way to decrypt it.
        assert_eq!(state.screen, Screen::List);
        let rt = rt(state);
        assert!(rt.presented("setup/next").is_some(), "the gate is drawn");
        assert!(
            rt.presented("list/new").is_none(),
            "no wallet list behind the gate"
        );
        assert!(
            rt.presented("menu").is_none(),
            "the tabs would only lead back to the gate"
        );
    }

    #[test]
    fn the_account_field_only_appears_when_the_token_cannot_name_one() {
        let _locale = i18n::test_guard();
        let mut state = State::with_fixtures();
        state.ready = false;
        state.setup.step = SetupStep::Cloud;
        let mut rt = rt(state);
        settle(&mut rt);
        assert!(rt.presented("setup/token").is_some(), "the token is always asked");
        assert!(
            rt.presented("setup/account").is_none(),
            "the account id is not a second thing to type by default"
        );

        rt.state.setup.show_account = true;
        settle(&mut rt);
        assert!(
            rt.presented("setup/account").is_some(),
            "the fallback field is drawn when discovery failed"
        );
    }

    #[test]
    fn the_setup_gate_requires_the_password_to_be_written_down() {
        let _locale = i18n::test_guard();
        let mut state = State::with_fixtures();
        state.ready = false;
        state.screen = Screen::Setup;
        let mut rt = rt(state);
        rt.state.setup.password = Zeroizing::new(TEST_APP_PASSWORD.into());
        rt.state.setup.confirm = TextEdit::new(TEST_APP_PASSWORD);
        settle(&mut rt);
        assert!(
            rt.presented("setup/password/copy").is_some(),
            "the generated value can be copied without a password field"
        );
        assert!(
            rt.presented("setup/password-confirm").is_some(),
            "the value must be pasted back before the next step"
        );

        tap(&mut rt, "setup/next");
        assert_eq!(rt.state.setup.step, SetupStep::Password);
        assert_eq!(rt.state.setup.error, Some("setup.err_ack"));

        tap(&mut rt, "setup/saved");
        settle(&mut rt);
        tap(&mut rt, "setup/next");
        assert_eq!(
            rt.state.setup.step,
            SetupStep::Cloud,
            "the acknowledgement is the only way forward"
        );
        assert!(rt.presented("setup/connect").is_some());
    }

    #[test]
    fn a_cloud_failure_offers_a_retry_instead_of_an_empty_list() {
        let _locale = i18n::test_guard();
        let mut rt = rt(State::with_fixtures());
        rt.state.wallets.clear();
        rt.state.cloud_error = Some("cloud.err_network");
        settle(&mut rt);
        assert!(rt.presented("list/cloud").is_some(), "the banner is drawn");
        assert!(
            rt.presented("list/cloud-retry").is_some(),
            "the banner offers a retry"
        );
    }

    #[test]
    fn a_text_field_takes_typing_and_the_button_follows() {
        let _locale = i18n::test_guard();
        let mut rt = rt(State::with_fixtures());
        tap(&mut rt, "list/new");
        settle(&mut rt);
        type_into(&mut rt, "create/name", "Daily");
        assert_eq!(rt.state.create.name.text, "Daily");
        assert!(
            rt.presented("create/submit").is_some(),
            "the single create action is drawn"
        );
    }

    #[test]
    fn settings_keep_language_interface_and_about_only() {
        let _locale = i18n::test_guard();
        let mut rt = rt(State::with_fixtures());
        tap(&mut rt, "menu/settings");
        settle(&mut rt);
        assert_eq!(rt.state.screen, Screen::AppSettings);
        assert!(rt.find("as/api-token").is_none(), "no old R2 token field");
        assert!(rt.find("as/bucket").is_none(), "no bucket field");
        assert!(rt.find("as/cloud").is_some(), "the cloud block is here");
        assert!(
            rt.find("as/cloud-retry").is_none(),
            "reconnecting lives on the list banner, not in settings"
        );
        assert!(
            rt.find("as/reveal-password").is_none(),
            "the saved password is never shown from settings"
        );
        assert!(rt.find("as/hide-password").is_none());
        assert!(rt.find("as/password-card").is_none());
        assert!(rt.find("as/about").is_some());
        assert!(rt.find("as/guide").is_some(), "About opens the wallet guide");
        assert!(rt.find("as/lang/0").is_some());
        assert_eq!(
            rt.find("ui/bottom-h/slider").is_some(),
            crate::ui::PHONE,
            "the interface block is a phone setting"
        );
        assert!(rt.find("as/appearance").is_some(), "the theme block is here");
    }

    #[test]
    fn the_appearance_block_pins_a_palette_or_follows_the_host() {
        let _locale = i18n::test_guard();
        let mut rt = rt(State::with_fixtures());
        scene_settings_app(&mut rt.state);
        settle(&mut rt);
        // The runtime's host is dark, and following it is the default.
        assert_eq!(rt.state.appearance, model::Appearance::System);
        assert!(rt.state.appearance.dark(true));
        assert!(!rt.state.appearance.dark(false));

        let rects: Vec<[f32; 4]> = (0..3)
            .map(|index| {
                rt.presented(&format!("segment{index}"))
                    .unwrap_or_else(|| panic!("no appearance segment {index}"))
                    .0
            })
            .collect();
        assert!(
            rects
                .windows(2)
                .all(|pair| pair[0][0] + pair[0][2] <= pair[1][0] + 0.5),
            "the three choices sit side by side: {rects:?}"
        );
        assert!(
            rects.iter().all(|rect| rect[1] + rect[3] <= model::PHONE_H),
            "the block is laid out on screen: {rects:?}"
        );

        tap(&mut rt, "segment1");
        assert_eq!(
            rt.state.appearance,
            model::Appearance::Light,
            "the light segment pins a light palette"
        );
        assert!(
            !rt.state.appearance.dark(true),
            "an explicit choice beats a dark host"
        );
        tap(&mut rt, "segment2");
        assert_eq!(rt.state.appearance, model::Appearance::Dark);
        assert!(
            rt.state.appearance.dark(false),
            "dark stays dark on a light host"
        );
        tap(&mut rt, "segment0");
        assert_eq!(rt.state.appearance, model::Appearance::System);
    }

    #[test]
    fn the_about_card_opens_the_wallet_guide() {
        let _locale = i18n::test_guard();
        let mut rt = rt(State::with_fixtures());
        tap(&mut rt, "menu/settings");
        settle(&mut rt);
        // Let the screen transition finish before input, so the wheel reaches the new body.
        advance(&mut rt, 0.5);
        // The About card is the last block; wheel it into the viewport before tapping.
        for _ in 0..20 {
            rt.wheel(195.0, 420.0, -400.0);
            rt.frame(1.0 / 60.0);
        }
        rt.settle_all();
        let (rect, _) = rt
            .presented("as/guide")
            .expect("the guide action is drawn");
        assert!(
            rect[1] + rect[3] <= model::PHONE_H,
            "the About action is on screen: {rect:?}"
        );

        tap(&mut rt, "as/guide");
        assert_eq!(rt.state.screen, Screen::Guide);
        assert!(rt.presented("guide/rules").is_some(), "the guide is drawn");
        assert!(
            rt.state.menu() == crate::app::Menu::Settings,
            "the guide belongs to the Settings tab"
        );

        tap(&mut rt, "header/back");
        assert_eq!(rt.state.screen, Screen::AppSettings);
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "touches the live desktop keyring"]
    fn a_wallet_created_end_to_end_lands_in_the_vault_and_the_cloud() {
        // The cloud double keeps this from writing to a real database; the vault is the real
        // desktop keyring, so it is ignored unless someone asks for it explicitly.
        let mut state = State::with_fixtures();
        state.vault = crate::keystore::platform();
        state.remote = Some(crate::remote::memory());
        // A real vault may already hold the user's password, so bind the test password against
        // a cloud double whose master is unknown: the ignored run is a smoke test, not a unit
        // test of the password.
        let mut rt = rt(state);
        rt.state.start_create();
        rt.state.create.name = TextEdit::new("E2E");
        settle(&mut rt);
        tap(&mut rt, "create/submit");
        wait_create(&mut rt);

        let vault = rt.state.vault.as_ref().expect("a platform vault");
        let cloud = rt.state.remote.as_ref().expect("a test cloud");
        if rt.state.screen == Screen::Home {
            let address = rt.state.wallets[0].address.clone();
            assert!(crate::model::is_address(&address), "a real address");
            let master = crate::keys::master(&**vault, &**cloud)
                .expect("the app password opened the master");
            assert!(
                crate::keys::wallet_key(&**cloud, &master, &address).is_ok(),
                "the cloud row holds the sealed key"
            );
            assert_eq!(cloud.wallets().unwrap().len(), 1, "one row per wallet");

            rt.state.selected = Some(0);
            rt.state.remove_wallet(0.0);
            assert!(!rt.state.wallets.iter().any(|w| w.address == address));
            assert!(
                cloud.wallets().unwrap().is_empty(),
                "removal deletes the row"
            );
        }
    }

    #[test]
    fn the_keystore_is_the_only_key_store() {
        // Desktop targets use the operating system's vault. A target without one reports None,
        // and then the create flow refuses instead of writing a file.
        #[cfg(any(
            target_os = "linux",
            target_os = "macos",
            target_os = "windows",
            target_os = "android",
            target_os = "ios"
        ))]
        assert!(
            crate::keystore::platform().is_some(),
            "every wired target has a platform vault"
        );
        #[cfg(not(any(
            target_os = "linux",
            target_os = "macos",
            target_os = "windows",
            target_os = "android",
            target_os = "ios"
        )))]
        assert!(crate::keystore::platform().is_none());

        // A wallet record is public data: address, name, balances and activity.
        let wallet = State::with_fixtures().wallets.remove(0);
        assert!(model::is_address(&wallet.address));
        assert!(wallet.name.len() > 0);
    }

    #[test]
    fn a_launch_waits_for_the_system_gate() {
        let _locale = i18n::test_guard();
        let mut state = State::with_fixtures();
        state.lock.stage = LockStage::Checking;
        state.ready = false;
        state.screen = Screen::List;
        state.gate = std::sync::Arc::new(crate::gate::FakeGate::new(
            crate::gate::GateStatus::Ready,
            false,
        ));
        state.begin_unlock();
        let mut rt = rt(state);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while rt.state.lock.stage == LockStage::Checking && std::time::Instant::now() < deadline {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(rt.state.lock.stage, LockStage::Denied);
        assert!(
            rt.presented("lock/retry").is_some(),
            "a denied attempt stays on the lock screen"
        );

        rt.state.gate = std::sync::Arc::new(crate::gate::FakeGate::new(
            crate::gate::GateStatus::Ready,
            true,
        ));
        tap(&mut rt, "lock/retry");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while rt.state.lock.stage == LockStage::Checking && std::time::Instant::now() < deadline {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(rt.state.lock.stage, LockStage::Unlocked);
        assert!(rt.find("screen/lock").is_none(), "the lock leaves the window");
    }

    #[test]
    fn an_unsupported_gate_falls_back_to_the_app_password() {
        let _locale = i18n::test_guard();
        let mut state = State::with_fixtures();
        let vault = state.vault.clone().unwrap();
        crate::keys::save_password(&*vault, "correct horse battery").unwrap();
        state.lock.stage = LockStage::Unsupported;
        state.lock.has_password = true;
        state.ready = false;
        state.screen = Screen::List;
        state.gate = std::sync::Arc::new(crate::gate::FakeGate::new(
            crate::gate::GateStatus::Unsupported,
            false,
        ));
        let mut rt = rt(state);
        assert!(rt.find("lock/password").is_some());

        type_into(&mut rt, "lock/password", "wrong password");
        tap(&mut rt, "lock/password-action");
        assert_eq!(rt.state.lock.stage, LockStage::Unsupported);
        assert_eq!(rt.state.lock.error, Some("lock.wrong_password"));

        type_into(&mut rt, "lock/password", "correct horse battery");
        tap(&mut rt, "lock/password-action");
        assert_eq!(rt.state.lock.stage, LockStage::Unlocked);
    }
}
