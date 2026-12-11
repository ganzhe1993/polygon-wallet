//! The app's state machine: what screen is showing, what each flow has typed, and the one step a
//! handler takes. No key material, no Rune types beyond `TextEdit`, the platform-neutral
//! `FileHandle` a picker returns, and the `Tx` poll receives.
//!
//! Handlers (`on_press`) call these methods; `view` only reads the result; `poll` moves time
//! forward and drains the results of the chain/vault worker threads.

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::Duration;

use rune::TextEdit;
use zeroize::Zeroizing;

use crate::chain::{self, ActivityCursor, ActivityPage, Chain, ChainError, Fees, Snapshot};
use crate::gate;
use crate::keys::{self, KeyError};
use crate::keystore::{self, Vault, VaultError};
use crate::model::{self, Appearance, Asset, Network, SendFailure, SignPhase, Transfer, Wallet};
use crate::remote::{self, Remote, RemoteError};
use crate::store;

mod backup;
mod create;
mod home;
mod list;
mod load;
mod lock;
mod password;
mod persist;
mod scan;
mod send;
mod send_settings;
mod settings;
mod setup;
mod sync;
mod tick;
mod wallets;

pub use backup::{BackupEvent, BackupForm, BackupStage};
pub use create::{CreateEvent, CreateForm};
pub use home::{HistoryResult, HistoryState, RefreshResult};
pub use lock::{LockStage, LockState};
pub use password::{PasswordEvent, PasswordForm};
pub use send::{SendEvent, SendForm, SendStage};
pub use send_settings::SendSettings;
pub use settings::{LayoutField, UiLayout};
pub use setup::{LoadEvent, SetupEvent, SetupForm, SetupPassword, SetupStep};
pub use wallets::WalletDetail;

use list::wallet_order;
use lock::LockEvent;
use persist::Persist;
use send::ReceiptCheck;
use sync::CardBatch;

/// One app-wide password protects every wallet; create, send, backup and QR all use it.
pub use crate::keys::MIN_PASSWORD;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Screen {
    /// The gate that owns the first launch: set the app password and connect Cloudflare.
    Setup,
    List,
    Create,
    Home,
    History,
    Receive,
    Send,
    /// The send picker's coin order, caps and Max shortcut, opened by the send screen's edit
    /// button. A whole page, not a sheet: reordering has to be dragged and the caps are three
    /// fields, which a dialog over the amount form cannot hold.
    SendSettings,
    /// The camera/image scanner that fills the Send form's recipient.
    Scan,
    Backup,
    AppSettings,
    /// Set or change the app-wide password.
    Password,
    /// How to use the wallet and the cautions that keep the key safe; opened from Settings.
    Guide,
}


/// 底部大菜单的两个一级入口。所有屏幕都归到其中一个之下。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Menu {
    Wallet,
    Settings,
}


impl Menu {
    /// The page this bottom entry opens. Tapping the entry while already there raises that page
    /// to the top instead of rebuilding it.
    pub fn root(self) -> Screen {
        match self {
            Menu::Wallet => Screen::List,
            Menu::Settings => Screen::AppSettings,
        }
    }
}


pub struct State {
    pub screen: Screen,
    /// Every wallet in its saved manual order (`Wallet::order`, then address as the tie-break).
    /// Every mutation keeps this vector sorted, so the list view can draw it as-is.
    pub wallets: Vec<Wallet>,
    /// The list's search box. Empty shows every wallet; otherwise the view filters by
    /// `Wallet::matches` and draws plain result cards instead of the draggable list.
    pub search: TextEdit,
    /// The list's drag-reorder machine. Only `ui::list` reads it.
    pub list_order: crate::list_order::ListOrder,
    /// Whether the list is in its reorder mode. It starts off: browsing shows plain, tappable
    /// cards, and the edit button reveals the drag grip and the move-to-top shortcut.
    pub list_edit: bool,
    /// 当前查看哪个钱包。地址、余额、交易记录都是公开数据，选中它不需要密码。
    pub selected: Option<usize>,
    pub network: Network,
    pub locale: usize,
    /// Light, dark, or whatever the host currently uses. Only `view` reads it to pick a palette.
    pub appearance: Appearance,
    /// Wall-clock milliseconds, refreshed by `poll`.
    pub now: i64,
    pub create: CreateForm,
    pub send: SendForm,
    /// The send picker's saved order, caps and Max shortcut, plus its drag state.
    pub send_settings: SendSettings,
    pub send_order: crate::send_order::SendOrder,
    /// The last cloud sync failure for the send settings, drawn only on their own page.
    pub settings_error: Option<&'static str>,
    /// One read/save of the send settings in flight.
    settings_job: Option<send_settings::SettingsJob>,
    /// Local edit count. A cloud answer for an older generation is ignored.
    settings_generation: u64,
    /// A local change has not reached the cloud yet.
    settings_dirty: bool,
    /// When a debounced cap edit should be saved; 0 means nothing is scheduled.
    settings_due: f64,
    /// One camera/image QR scan at a time; the Send form owns the screen.
    pub scan: crate::scan::ScanState,
    /// Real capture is enabled only by the live app's `on_ready`. Headless scenes and
    /// Runtime tests keep this false, so pressing scan never opens a camera device.
    pub camera_allowed: bool,
    pub wallet_detail: WalletDetail,
    pub backup: BackupForm,
    /// The address of a wallet created in this session. Its sealed cloud row is the only copy of
    /// the key until the user exports one, so the detail page keeps the backup prompt up while
    /// this is the open wallet; backing up or dismissing it clears the field.
    pub backup_prompt: Option<String>,
    pub password_form: PasswordForm,
    pub setup: SetupForm,
    /// The launch lock. Checking until the system gate answers.
    pub lock: LockState,
    /// The platform system gate; tests replace it with a fake.
    pub gate: Arc<dyn gate::SystemGate>,
    lock_task: Option<Receiver<LockEvent>>,
    /// Both secrets are in the system vault and the database id is known, so the screens may be
    /// drawn. Until this is true the setup gate owns the window.
    pub ready: bool,
    /// The cloud store, built from the vault token and the saved ids. `None` before setup.
    pub remote: Option<Arc<dyn Remote>>,
    /// The Cloudflare account id (public) and the D1 database id (public). Both are cached in
    /// preferences so a launch does not list the account's databases again.
    pub cf_account: String,
    pub cf_database: String,
    /// The last cloud failure, drawn as a banner with Retry.
    pub cloud_error: Option<&'static str>,
    pub loading: bool,
    pub layout: UiLayout,
    pub language_open: bool,
    pub toast: Option<&'static str>,
    pub toast_until: f64,
    /// Whether the toast on screen has already been spoken through `Tx::announce`.
    toast_announced: bool,
    /// The chain layer and the platform vault. Tests replace both with deterministic doubles.
    pub chain: Arc<dyn Chain>,
    pub vault: Option<Arc<dyn Vault>>,
    /// A refresh in flight, and the fees of the last successful one.
    refresh: Option<Receiver<RefreshResult>>,
    /// The selected wallet's first-page cursor from the last successful refresh. The History
    /// screen starts from it, so opening history never refetches a page the home screen has.
    pub activity_cursor: Option<ActivityCursor>,
    /// Whether a first activity page has landed for the selected wallet. Without it, a `None`
    /// cursor cannot be told apart from "no history read yet".
    pub activity_loaded: bool,
    pub history: HistoryState,
    history_task: Option<Receiver<HistoryResult>>,
    /// The transfer shown in the detail dialog. It is an overlay on whatever screen opened it,
    /// so closing it returns to the same place without rebuilding that screen.
    pub tx_detail: Option<Transfer>,
    pub fees: Fees,
    pub syncing: bool,
    pub sync_failed: bool,
    /// A send worker in flight.
    send_task: Option<Receiver<SendEvent>>,
    /// Read-only receipt checks for locally recorded pending transfers, one per hash.
    receipt_checks: Vec<ReceiptCheck>,
    /// Addresses whose wallet card is on screen, as every card's `on_visible` reports them. Only
    /// these are asked for balances, so a long list costs nothing until it is scrolled to.
    card_visible: BTreeSet<String>,
    /// When each address's card balances were last asked for, on the `tick` clock. Scrolling
    /// back to a card inside the window does not ask again.
    card_fresh: HashMap<String, f64>,
    /// Balance batches in flight for the visible cards, at most `CARD_TASKS`.
    card_tasks: Vec<CardBatch>,
    /// Batches waiting for an in-flight slot, so a scroll never spawns a thread per card.
    card_queue: VecDeque<Vec<String>>,
    /// A card has reported a new on-screen address since the last pass, so `tick` has something
    /// to look at. Without it every frame of a scroll would rebuild the rendered-address set.
    card_dirty: bool,
    /// The clock time the last on-screen report asked for a read. A fling keeps pushing it, so
    /// only the screen the scroll comes to rest on is read.
    card_rest: f64,
    /// The next once-a-minute read of the cards on screen. It is the only wake the list asks
    /// for while it sits idle, and it survives a visit to another screen.
    card_wake: f64,
    /// A create worker (key generation + sealing) in flight.
    create_task: Option<Receiver<CreateEvent>>,
    /// A key reveal or file write in flight.
    backup_task: Option<Receiver<BackupEvent>>,
    /// A password change worker in flight.
    password_task: Option<Receiver<PasswordEvent>>,
    /// The setup gate's one worker.
    setup_task: Option<Receiver<SetupEvent>>,
    /// The first cloud read (or a retry) in flight.
    load_task: Option<Receiver<LoadEvent>>,
    /// The lazily started writer for wallet profiles and preferences.
    persist_tx: Option<Sender<Persist>>,
    /// A background profile write that failed. Drained by `tick` into a toast.
    persist_report: Option<Receiver<()>>,
    /// Set by every scene fixture. A scene draws a neutral placeholder, so it must never write
    /// that placeholder over the user's real records (`--scene` runs beside the live app).
    pub is_scene: bool,
    /// A maximize request is being undone: wait for the window to report restored before
    /// asking again, so a repeated poll cannot toggle it back and forth.
    pub restoring_maximize: bool,
}

/// Wall-clock milliseconds, shared with the model so a profile and a key record use one clock.
pub use crate::model::now_ms;


impl Default for State {
    fn default() -> Self {
        // The window opens on the lock screen. The system gate runs from on_ready (skipped by
        // headless scene runs), and only its success runs the setup/list decision. The vault is
        // read once here to know whether the password fallback is usable, never in the view.
        #[cfg(test)]
        let mut state = Self::with_test_layers(Vec::new());
        #[cfg(not(test))]
        let state = {
            let mut state = Self::with_wallets(Vec::new());
            state.apply_prefs(&crate::prefs::load());
            state.lock.has_password = state
                .vault
                .as_deref()
                .is_some_and(|vault| keys::saved_password(vault).is_ok());
            state
        };
        #[cfg(test)]
        state.set_locale(crate::i18n::detect_locale());
        state
    }
}


/// The worker half of a send: fresh nonce/fees, vault signature, broadcast, then a bounded
/// receipt poll. Nothing here touches `State`; every step is reported as an event.
/// Drains every message a worker has queued into its channel.
///
/// Answers the messages and whether the sender is still connected. A one-shot worker that sent
/// its last answer and then exited reports `false` here too; the caller decides whether that
/// means failure (nothing arrived) or simply that the job is done.
pub(super) fn drain_all<T>(slot: &mut Option<Receiver<T>>) -> (Vec<T>, bool) {
    let mut messages = Vec::new();
    let Some(receiver) = slot else {
        return (messages, true);
    };
    loop {
        match receiver.try_recv() {
            Ok(message) => messages.push(message),
            Err(TryRecvError::Empty) => return (messages, true),
            Err(TryRecvError::Disconnected) => return (messages, false),
        }
    }
}

/// One mapping from a key-layer failure to the sentence a screen shows.
fn cloud_failure(error: KeyError) -> &'static str {
    match error {
        KeyError::Cloud(error) => error.into(),
        KeyError::NoPassword => "cloud.err_vault",
        KeyError::NoMaster => "cloud.err_no_master",
        KeyError::WrongPassword => "cloud.err_wrong_password",
        KeyError::Vault(VaultError::Unavailable) => "cloud.err_vault",
        KeyError::Vault(_) => "cloud.err_vault",
        KeyError::Record | KeyError::Key => "cloud.err_data",
    }
}


impl State {
    /// A neutral address for the test doubles, never a real account.
    #[cfg(test)]
    pub const TEST_WALLET_ADDRESS: &'static str = "0x0000000000000000000000000000000000000001";
    /// A neutral recipient for the send tests, never a real account.
    #[cfg(test)]
    pub const TEST_RECIPIENT: &'static str = "0x0000000000000000000000000000000000000002";

    #[cfg(test)]
    pub fn with_fixtures() -> State {
        let wallet = Wallet {
            address: Self::TEST_WALLET_ADDRESS.into(),
            name: "Test".into(),
            created_at: now_ms(),
            order: 0,
            balances: [0; 3],
            transfers: Vec::new(),
        };
        Self::with_test_layers(vec![wallet])
    }

    #[cfg(test)]
    fn with_test_layers(wallets: Vec<Wallet>) -> State {
        let mut state = Self::with_wallets(wallets);
        state.chain = Arc::new(chain::FakeChain::default());
        state.vault = Some(keystore::memory());
        // Tests get a cloud store with no master yet; a test that signs installs one with
        // `test_cloud` (see the helpers in `lib.rs`).
        state.remote = Some(crate::remote::memory());
        state.cf_account = "test-account".into();
        state.cf_database = "test-database".into();
        state.ready = true;
        state.lock.stage = LockStage::Unlocked;
        state.gate = Arc::new(gate::FakeGate::new(gate::GateStatus::Ready, true));
        state
    }

    pub(super) fn with_wallets(wallets: Vec<Wallet>) -> State {
        let now = now_ms();
        let mut wallets = wallets;
        wallets.sort_by(wallet_order);
        State {
            screen: Screen::List,
            wallets,
            search: TextEdit::new(""),
            list_order: crate::list_order::ListOrder::default(),
            list_edit: false,
            selected: None,
            network: Network::Mainnet,
            locale: crate::i18n::locale(),
            appearance: Appearance::System,
            now,
            create: CreateForm::default(),
            send: SendForm::default(),
            send_settings: SendSettings::default(),
            send_order: crate::send_order::SendOrder::default(),
            settings_error: None,
            settings_job: None,
            settings_generation: 0,
            settings_dirty: false,
            settings_due: 0.0,
            scan: crate::scan::ScanState::default(),
            camera_allowed: false,
            wallet_detail: WalletDetail::default(),
            backup: BackupForm::default(),
            backup_prompt: None,
            password_form: PasswordForm::default(),
            setup: SetupForm::default(),
            lock: LockState::default(),
            gate: gate::platform(),
            lock_task: None,
            ready: false,
            remote: None,
            cf_account: String::new(),
            cf_database: String::new(),
            cloud_error: None,
            loading: false,
            layout: UiLayout::default(),
            language_open: false,
            toast: None,
            toast_until: 0.0,
            toast_announced: false,
            chain: Arc::new(chain::LiveChain::new()),
            vault: keystore::platform(),
            refresh: None,
            activity_cursor: None,
            activity_loaded: false,
            history: HistoryState::default(),
            history_task: None,
            tx_detail: None,
            fees: Fees::default(),
            syncing: false,
            sync_failed: false,
            send_task: None,
            receipt_checks: Vec::new(),
            card_visible: BTreeSet::new(),
            card_fresh: HashMap::new(),
            card_tasks: Vec::new(),
            card_queue: VecDeque::new(),
            card_dirty: false,
            card_rest: 0.0,
            card_wake: 0.0,
            create_task: None,
            backup_task: None,
            password_task: None,
            setup_task: None,
            load_task: None,
            persist_tx: None,
            persist_report: None,
            is_scene: false,
            restoring_maximize: false,
        }
    }

    /// Whether this state belongs to a live window rather than a headless scene fixture. A scene
    /// draws placeholders, so it must never write a profile, the cloud or the clock.
    pub(super) fn live(&self) -> bool {
        !self.is_scene
    }

    /// Whether a card balance read is still in flight or waiting for a slot. Tests wait on it;
    /// no screen reads it, because the cards keep their last known numbers while it runs.
    #[cfg(test)]
    pub fn cards_pending(&self) -> bool {
        !self.card_tasks.is_empty() || !self.card_queue.is_empty()
    }

    pub fn wallet(&self) -> Option<&Wallet> {
        self.selected.and_then(|i| self.wallets.get(i))
    }

    pub fn wallet_mut(&mut self) -> Option<&mut Wallet> {
        self.selected.and_then(|i| self.wallets.get_mut(i))
    }

    /// 当前查看的钱包余额，单位为最小单位。
    pub fn balance(&self, asset: Asset) -> u128 {
        self.wallet().map(|w| w.balance(asset)).unwrap_or(0)
    }

    /// 当前屏幕属于哪个底部菜单。
    pub fn menu(&self) -> Menu {
        match self.screen {
            Screen::AppSettings | Screen::Guide => Menu::Settings,
            _ => Menu::Wallet,
        }
    }

    /// 底部大菜单的入口：在该菜单自己的首页再点一次就置顶，否则回到该菜单的默认页。
    pub fn press_menu(&mut self, menu: Menu, tx: &mut rune::Tx) {
        // A signature/broadcast already in flight cannot be cancelled by navigating away.
        if self.screen == Screen::Send && self.send.stage == SendStage::Signing {
            return;
        }
        if self.screen == menu.root() {
            tx.scroll_to("body", 0.0, 0.0);
        } else {
            self.show_menu(menu);
        }
    }

    /// 底部大菜单的入口：总回到该菜单的默认页。
    pub fn show_menu(&mut self, menu: Menu) {
        // Leaving the transfer settings page by the bottom menu must still flush a pending
        // debounce, just as its back button does.
        if self.screen == Screen::SendSettings {
            self.commit_send_settings();
        }
        match menu {
            Menu::Wallet => self.show_wallet_list(),
            Menu::Settings => self.open_app_settings(),
        }
    }

    /// One step back, per screen.
    pub fn back(&mut self) {
        // A dialog is the topmost thing on screen: back closes it before the page underneath.
        if self.tx_detail.take().is_some() {
            return;
        }
        match self.screen {
            Screen::List => {}
            // The gate has no exit: without both secrets there is nothing to show.
            Screen::Setup => {}
            Screen::Create => {
                // The key worker is still running; leaving now would orphan its record.
                if !self.create.working {
                    self.reset_create();
                    self.screen = Screen::List;
                }
            }
            Screen::Home => {
                self.selected = None;
                self.screen = Screen::List;
                self.forget_visible_cards();
            }
            Screen::History => {
                self.history_task = None;
                self.history = HistoryState::default();
                self.screen = Screen::Home;
            }
            Screen::Receive => {
                self.screen = Screen::Home;
                self.start_refresh();
            }
            Screen::Send => {
                // A signature/broadcast already in flight cannot be cancelled; keep the screen
                // until the worker reports so the user cannot leave a transaction half-seen.
                if self.send.stage == SendStage::Signing {
                    return;
                }
                self.send_task = None;
                self.clear_send_form();
                self.screen = Screen::Home;
                self.start_refresh();
            }
            Screen::SendSettings => {
                self.commit_send_settings();
                self.screen = Screen::Send;
            }
            Screen::Scan => {
                self.scan.stop();
                self.screen = Screen::Send;
            }
            Screen::Backup => self.backup_back(),
            Screen::AppSettings => self.screen = Screen::List,
            Screen::Password => {
                if self.password_form.working {
                    return;
                }
                self.reset_password_form();
                self.screen = Screen::AppSettings;
            }
            Screen::Guide => self.screen = Screen::AppSettings,
        }
    }
}

#[cfg(test)]
mod tests;
