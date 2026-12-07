//! The app's state machine: what screen is showing, what each flow has typed, and the one step a
//! handler takes. No key material, no Rune types beyond `TextEdit`, the platform-neutral
//! `FileHandle` a picker returns, and the `Tx` poll receives.
//!
//! Handlers (`on_press`) call these methods; `view` only reads the result; `poll` moves time
//! forward and drains the results of the chain/vault worker threads.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::Duration;

use rune::TextEdit;
use zeroize::{Zeroize, Zeroizing};

use crate::backup::{self, BackupError};
use crate::chain::{self, ActivityCursor, ActivityPage, Chain, ChainError, Fees, Snapshot};
use crate::gate;
use crate::keys::{self, KeyError};
use crate::keystore::{self, Vault, VaultError};
use crate::model::{self, Appearance, Asset, Network, SendFailure, SignPhase, Transfer, Wallet};
use crate::remote::{self, Remote, RemoteError};
use crate::scan::{self, ScanEvent};
use crate::store;

/// A native POL transfer costs about this much gas.
pub const NATIVE_GAS: u64 = 21_000;
/// One app-wide password protects every wallet; create, send, backup and QR all use it.
pub use crate::keys::MIN_PASSWORD;
/// An ERC-20 transfer costs more: the token contract call plus the balance update.
pub const TOKEN_GAS: u64 = 65_000;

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
    /// The camera/image scanner that fills the Send form's recipient.
    Scan,
    Backup,
    AppSettings,
    /// Set or change the app-wide password.
    Password,
    /// How to use the wallet and the cautions that keep the key safe; opened from Settings.
    Guide,
}

/// The launch lock. The system gate runs before any wallet screen is drawn; when the platform
/// has no callable method, the typed app password takes its place.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LockStage {
    /// The status check and the system prompt are running on a worker thread.
    Checking,
    /// A method is enrolled, but the last prompt was cancelled or failed.
    Denied,
    /// The platform has the capability but nothing is enrolled.
    NeedsSetup,
    /// No platform gate; the lock screen asks for the app password.
    Unsupported,
    /// Passed. The setup/list decision runs next.
    Unlocked,
}

pub struct LockState {
    pub stage: LockStage,
    /// The fallback field. Cleared and overwritten on every route out.
    pub password: TextEdit,
    pub error: Option<&'static str>,
    /// Whether the vault already holds an app password. Read once at launch so the view stays
    /// pure; updated only by the setup path (which unlocks before it runs).
    pub has_password: bool,
}

impl Default for LockState {
    fn default() -> Self {
        Self {
            stage: LockStage::Checking,
            password: TextEdit::new(""),
            error: None,
            has_password: false,
        }
    }
}

/// What the gate worker reports to the tick.
enum LockEvent {
    Granted,
    Denied,
    Unavailable,
    NeedsSetup,
    Unsupported,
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

pub struct CreateForm {
    pub name: TextEdit,
    pub error: Option<&'static str>,
    /// The key worker is generating and sealing the row. The form stays put and shows
    /// "Working…" until it lands; there is no progress page.
    pub working: bool,
}

impl Default for CreateForm {
    fn default() -> Self {
        Self {
            name: TextEdit::new(""),
            error: None,
            working: false,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SendStage {
    Compose,
    Review,
    Signing,
    Sent,
    Failed(SendFailure),
}

pub struct SendForm {
    pub stage: SendStage,
    pub asset: Asset,
    pub to: TextEdit,
    pub amount: TextEdit,
    pub phase: SignPhase,
    pub hash: String,
    /// `None` while the broadcast is waiting for its first receipt; `Some(true)` after a
    /// successful receipt and `Some(false)` when Polygon reverted it.
    pub confirmed: Option<bool>,
}

impl Default for SendForm {
    fn default() -> Self {
        Self {
            stage: SendStage::Compose,
            asset: Asset::Pol,
            to: TextEdit::new(""),
            amount: TextEdit::new(""),
            phase: SignPhase::Signing,
            hash: String::new(),
            confirmed: None,
        }
    }
}

/// 密钥备份页的步骤。警告必须先读，之后才给二维码或 keystore 文件两个出口。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BackupStage {
    Warning,
    Options,
    Qr,
    File,
}

/// 备份页的临时表单。私钥只在二维码这一步以 `Zeroizing` 字符串存在，离开或返回时清空。
pub struct BackupForm {
    pub stage: BackupStage,
    pub error: Option<&'static str>,
    /// The exported key as `0x` + 64 hex, only while the QR is on screen.
    pub secret: Option<Zeroizing<String>>,
    /// The path of the file that was just written, for the success card.
    pub saved_path: Option<String>,
    pub working: bool,
    /// A native Save dialog is open; the file is written only after its answer.
    pub picking: bool,
}

impl Default for BackupForm {
    fn default() -> Self {
        Self {
            stage: BackupStage::Warning,
            error: None,
            secret: None,
            saved_path: None,
            working: false,
            picking: false,
        }
    }
}

/// 修改 app 密码页的临时表单。旧密码必须现场输入，并拿云端主记录验一遍；新密码由 App
/// 生成，只在这里显示一次，复制保存后还要粘贴确认。
pub struct PasswordForm {
    pub current: TextEdit,
    pub new: Zeroizing<String>,
    pub confirm: TextEdit,
    /// 用户确认已经把新密码存到本设备之外。
    pub saved: bool,
    pub error: Option<&'static str>,
    pub working: bool,
}

impl Default for PasswordForm {
    fn default() -> Self {
        Self {
            current: TextEdit::new(""),
            new: Zeroizing::new(String::new()),
            confirm: TextEdit::new(""),
            saved: false,
            error: None,
            working: false,
        }
    }
}

/// 设置页第一步的密码来源。库的三种状态对应三种做法，绝不混用。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SetupPassword {
    /// 这台设备第一次建库：密码由 App 生成，显示一次，复制保存后粘贴确认。
    Generated,
    /// 库里已经有钱包：输入建库时用的那个密码；绝不新建主密钥。
    Existing,
    /// 重连：密码已经在保险柜里，密码页不会再把它画出来。
    Saved,
}

/// 首次启动的两步设置：先定加密密码，再接 Cloudflare。任何一步没完成都不进主界面。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SetupStep {
    Password,
    Cloud,
}

impl SetupStep {
    pub fn number(self) -> usize {
        match self {
            SetupStep::Password => 1,
            SetupStep::Cloud => 2,
        }
    }
}

/// 设置页的临时表单。token 只在提交时离开这一帧，随后进入系统保险柜。
pub struct SetupForm {
    pub step: SetupStep,
    pub mode: SetupPassword,
    /// `Generated`: 这台设备生成的候选密码；`Saved`: 保险柜里的副本（只供提交，不显示）；
    /// `Existing`: 空，提交时改用 `existing`。
    pub password: Zeroizing<String>,
    pub confirm: TextEdit,
    /// 已有数据库模式里输入的建库密码。
    pub existing: TextEdit,
    /// 用户确认已经把生成的密码存到本设备之外。没有这个确认不能往下走。
    pub saved: bool,
    pub token: TextEdit,
    pub account: TextEdit,
    /// 默认只显示 token；只有 token 无法自报账户（Cloudflare 不列出账户）时，
    /// 才把账户 ID 输入框展开作为兜底。
    pub show_account: bool,
    /// 上一次设置停在了 token 这一步：密码已经在保险柜里，只用 token 就能接上。
    /// 重连也走 token 一步，但那是换 token，不是续上一次设置，所以单独标出来。
    pub resumed: bool,
    pub error: Option<&'static str>,
    pub working: bool,
}

impl Default for SetupForm {
    fn default() -> Self {
        Self {
            step: SetupStep::Password,
            mode: SetupPassword::Generated,
            password: Zeroizing::new(String::new()),
            confirm: TextEdit::new(""),
            existing: TextEdit::new(""),
            saved: false,
            token: TextEdit::new(""),
            account: TextEdit::new(""),
            show_account: false,
            resumed: false,
            error: None,
            working: false,
        }
    }
}

/// 钱包详情页自己的临时表单：内联重命名与移除确认。没有独立的钱包设置页。
///
/// 移除确认要求重新输入钱包密码：删除会把密钥行从云端抹掉，一个已经解锁的窗口不该足够。
/// 密码只用来和保险柜里的副本比对，不离开这一帧；离开确认框、验证失败或删除完成时清空。
pub struct WalletDetail {
    pub renaming: bool,
    pub rename: TextEdit,
    pub removing: bool,
    pub remove_password: TextEdit,
    pub remove_error: Option<&'static str>,
}

impl Default for WalletDetail {
    fn default() -> Self {
        Self {
            renaming: false,
            rename: TextEdit::new(""),
            removing: false,
            remove_password: TextEdit::new(""),
            remove_error: None,
        }
    }
}

/// 用户可调的底部导航栏布局。默认值等于当前 metrics，所以不动设置时界面与原来一致。
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct UiLayout {
    pub bottom_h: f32,
    pub bottom_offset: f32,
}

impl Default for UiLayout {
    fn default() -> Self {
        Self {
            bottom_h: crate::theme::metrics::MENU_H,
            bottom_offset: 0.0,
        }
    }
}

/// 两个可调项，供滑块的闭包按值捕获。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LayoutField {
    BottomHeight,
    BottomOffset,
}

impl LayoutField {
    pub fn range(self) -> std::ops::RangeInclusive<f32> {
        match self {
            Self::BottomHeight => 62.0..=110.0,
            Self::BottomOffset => -16.0..=16.0,
        }
    }

    pub fn value(self, l: &UiLayout) -> f32 {
        match self {
            Self::BottomHeight => l.bottom_h,
            Self::BottomOffset => l.bottom_offset,
        }
    }

    /// The value inside this field's range; a corrupt preference cannot escape the slider.
    pub fn clamp(self, value: f32) -> f32 {
        let range = self.range();
        if value.is_finite() {
            value.clamp(*range.start(), *range.end())
        } else {
            *range.start()
        }
    }

    pub fn label_key(self) -> &'static str {
        match self {
            Self::BottomHeight => "ui.bottom_h",
            Self::BottomOffset => "ui.bottom_offset",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::BottomHeight => "ui/bottom-h",
            Self::BottomOffset => "ui/bottom-offset",
        }
    }
}

/// The result of one background refresh: the address it belongs to, then each half separately so
/// a failed activity call can still leave balances updated.
pub struct RefreshResult {
    pub address: String,
    pub snapshot: Result<Snapshot, ChainError>,
    pub activity: Result<ActivityPage, ChainError>,
}

/// One paginated history read for the History screen.
pub struct HistoryResult {
    pub address: String,
    pub page: Result<ActivityPage, ChainError>,
}

/// The History screen's own accumulated list. It is separate from the wallet record so loading
/// older pages never grows the preview the home screen and the saved record keep.
pub struct HistoryState {
    pub transfers: Vec<Transfer>,
    /// Where the next page starts; `None` means the first page has not loaded or history ended.
    pub cursor: Option<ActivityCursor>,
    pub loading: bool,
    pub failed: bool,
    /// No further pages exist for this wallet.
    pub done: bool,
}

impl Default for HistoryState {
    fn default() -> Self {
        Self {
            transfers: Vec::new(),
            cursor: None,
            loading: false,
            failed: false,
            done: false,
        }
    }
}

/// What the signing/broadcast worker reports back to `tick`. The receipt is not part of it:
/// once `Sent(hash)` lands, `State::start_receipt_check` owns the wait, so navigating away
/// from the Sent screen cannot lose the chain's answer.
pub enum SendEvent {
    Phase(SignPhase),
    Sent(String),
    Failed(SendFailure),
}

/// One read-only receipt check in flight for a locally recorded pending transfer. The explorer
/// has no say in it: the chain answers for a hash this device broadcast, which is the only path
/// that resolves a native POL transfer when Blockscout cannot list it.
struct ReceiptCheck {
    hash: String,
    result: Receiver<Option<bool>>,
}

/// What the setup gate's worker reports: the database id it found or created.
pub enum SetupEvent {
    Done { account: String, database: String },
    Failed(&'static str),
}

/// What the first cloud read (or Retry) reports.
pub enum LoadEvent {
    Loaded(Vec<Wallet>),
    Failed(&'static str),
}
/// What the create worker reports back to `tick`.
pub enum CreateEvent {
    Created {
        name: String,
        address: String,
        /// The rank sealed into the new wallet's profile.
        order: i64,
    },
    Failed(&'static str),
}

/// What the backup worker reports back to `tick`.
pub enum BackupEvent {
    Revealed(Result<Zeroizing<String>, BackupFailure>),
    Saved(Result<PathBuf, BackupFailure>),
}

/// The setup/change-password worker.
pub enum PasswordEvent {
    Done,
    Failed(&'static str),
}

/// A backup/QR operation can fail while opening the sealed key or while writing the file.
pub enum BackupFailure {
    Key(KeyError),
    Write(BackupError),
}

struct SendJob {
    chain: Arc<dyn Chain>,
    /// The platform's user-presence check. A send asks it again before it opens the key.
    gate: Arc<dyn gate::SystemGate>,
    vault: Arc<dyn Vault>,
    remote: Arc<dyn Remote>,
    from: String,
    to: String,
    asset: Asset,
    amount: u128,
    /// Used when `eth_estimateGas` cannot answer; the worker prefers the chain's estimate.
    fallback_gas: u64,
}

/// One write handed to the persistence worker.
///
/// Every profile write goes through the same worker in send order, so a chain refresh that lands
/// after a rename cannot put the old name back in the cloud. Sealing happens in the worker: it
/// re-derives the master from the vault and seals the profile, so a plaintext name or balance
/// cache never leaves the process. An action whose toast reports the save waits for the
/// acknowledgement; a cache refresh only queues the write, because `poll` must not wait for
/// Cloudflare.
enum Persist {
    Wallet {
        wallet: Wallet,
        ack: Option<Sender<Result<(), KeyError>>>,
    },
    Delete {
        address: String,
        ack: Option<Sender<Result<(), KeyError>>>,
    },
    Prefs(crate::prefs::Prefs),
    /// A barrier: answers once everything queued before it is done.
    Flush(Sender<()>),
}

/// The writer thread: one job at a time, in send order, each a whole cloud round trip.
fn persist_worker(
    vault: Arc<dyn Vault>,
    remote: Arc<dyn Remote>,
    jobs: Receiver<Persist>,
    report: Sender<()>,
) {
    for job in jobs {
        match job {
            Persist::Wallet { wallet, ack } => {
                let result = (|| {
                    let master = keys::master(&*vault, &*remote)?;
                    keys::save_profile(&*remote, &master, &wallet)
                })();
                match ack {
                    Some(ack) => {
                        let _ = ack.send(result);
                    }
                    None => {
                        if result.is_err() {
                            let _ = report.send(());
                        }
                    }
                }
            }
            Persist::Delete { address, ack } => {
                let result = keys::remove_wallet(&*remote, &address);
                match ack {
                    Some(ack) => {
                        let _ = ack.send(result);
                    }
                    None => {
                        if result.is_err() {
                            let _ = report.send(());
                        }
                    }
                }
            }
            Persist::Prefs(prefs) => {
                let _ = crate::prefs::save(&prefs);
            }
            Persist::Flush(ack) => {
                let _ = ack.send(());
            }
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
    /// One camera/image QR scan at a time; the Send form owns the screen.
    pub scan: scan::ScanState,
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

/// The list's one ordering: the saved manual rank, then the address so equal ranks still have
/// a stable order (a row written before ranks existed decodes with rank `0`).
fn wallet_order(a: &Wallet, b: &Wallet) -> std::cmp::Ordering {
    a.order.cmp(&b.order).then_with(|| a.address.cmp(&b.address))
}

impl State {
    /// The neutral account tests start from. Tests that need funds or history set them on the
    /// wallet or the chain double explicitly; nothing here resembles a real user's data.
    #[cfg(test)]
    pub const TEST_WALLET_ADDRESS: &'static str = "0x0000000000000000000000000000000000000001";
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

    fn with_wallets(wallets: Vec<Wallet>) -> State {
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
            scan: scan::ScanState::default(),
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

    // -------------------------------------------------------------- navigation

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
        match menu {
            Menu::Wallet => self.show_wallet_list(),
            Menu::Settings => self.open_app_settings(),
        }
    }

    /// Forgets any exported key or typed app password. Called by every navigation path out
    /// of the backup screen; the QR is never left behind in `State`.
    fn forget_backup(&mut self) {
        if self.backup.secret.is_some() || self.backup_task.is_some() {
            self.clear_backup_fields();
            self.backup = BackupForm::default();
            self.backup_task = None;
            self.backup.working = false;
        }
    }

    /// Clears the exported key in place, then replaces the buffer.
    fn clear_backup_fields(&mut self) {
        self.backup.secret = None;
    }

    /// 底部菜单「钱包」的入口：回到钱包列表首页。列表回到浏览状态，排序只在编辑时显示。
    pub fn show_wallet_list(&mut self) {
        self.scan.stop();
        self.forget_backup();
        self.list_edit = false;
        self.screen = Screen::List;
    }

    /// The edit button: browsing and reordering are two modes. Only the reorder mode draws the
    /// drag grip and the move-to-top shortcut, and only it makes a card draggable.
    pub fn toggle_list_edit(&mut self) {
        self.list_edit = !self.list_edit;
    }

    /// 点钱包卡片：公开数据直接可见。切到别的钱包时清掉上一个的临时表单。
    pub fn open_wallet(&mut self, index: usize) {
        if index >= self.wallets.len() {
            return;
        }
        self.selected = Some(index);
        self.list_edit = false;
        self.wallet_detail = WalletDetail::default();
        self.clear_backup_fields();
        self.backup = BackupForm::default();
        self.backup_task = None;
        self.activity_cursor = None;
        self.activity_loaded = false;
        self.history = HistoryState::default();
        self.history_task = None;
        self.screen = Screen::Home;
        self.start_refresh();
    }

    /// Sorts the wallets into their saved manual order and keeps the open wallet selected by
    /// address, so a reorder can never change which wallet the detail screen is showing.
    fn sort_wallets(&mut self) {
        let selected = self
            .selected
            .and_then(|index| self.wallets.get(index))
            .map(|wallet| wallet.address.clone());
        self.wallets.sort_by(wallet_order);
        if let Some(address) = selected {
            self.selected = self
                .wallets
                .iter()
                .position(|wallet| wallet.address.eq_ignore_ascii_case(&address));
        }
    }

    /// Opens the wallet with `address` wherever the current order puts it.
    pub fn open_wallet_by_address(&mut self, address: &str) {
        if let Some(index) = self.wallet_index(address) {
            self.open_wallet(index);
        }
    }

    fn wallet_index(&self, address: &str) -> Option<usize> {
        self.wallets
            .iter()
            .position(|wallet| wallet.address.eq_ignore_ascii_case(address))
    }

    /// The rank a new wallet takes so it appears at the top of the list immediately, like the
    /// old `insert(0)` did; the next drag or shortcut rewrites its rank with everyone else's.
    fn front_order(&self) -> i64 {
        self.wallets
            .iter()
            .map(|wallet| wallet.order)
            .min()
            .unwrap_or(0)
            - 1
    }

    /// Applies a committed drag: remove the card at `from` and insert it at `to`. Both are
    /// display indices into `wallets`. The ranks of the shifted rows are rewritten and their
    /// profiles queued for the cloud; no frame waits for the round trip.
    pub fn move_wallet(&mut self, from: usize, to: usize) {
        if from >= self.wallets.len() || to >= self.wallets.len() || from == to {
            return;
        }
        let before: Vec<(String, i64)> = self
            .wallets
            .iter()
            .map(|wallet| (wallet.address.clone(), wallet.order))
            .collect();
        let wallet = self.wallets.remove(from);
        self.wallets.insert(to, wallet);
        for (index, wallet) in self.wallets.iter_mut().enumerate() {
            wallet.order = index as i64;
        }
        self.request_order_saves(&before);
    }

    /// The row's move-to-top shortcut: the same change a drag into the first slot makes. It is a
    /// convenience, not a pin: there is no pinned flag and no pin time, only a list position.
    pub fn move_wallet_to_top(&mut self, address: &str) {
        if let Some(index) = self.wallet_index(address) {
            self.move_wallet(index, 0);
        }
    }

    fn request_order_saves(&mut self, before: &[(String, i64)]) {
        for (address, order) in before {
            let changed = self
                .wallets
                .iter()
                .find(|wallet| wallet.address.eq_ignore_ascii_case(address))
                .is_some_and(|wallet| wallet.order != *order);
            if changed {
                self.save_wallet_soon(address);
            }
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

    pub fn start_create(&mut self) {
        self.forget_backup();
        self.reset_create();
        self.list_edit = false;
        self.screen = Screen::Create;
    }

    pub fn reset_create(&mut self) {
        self.create = CreateForm::default();
        self.create_task = None;
    }

    pub fn open_receive(&mut self) {
        self.screen = Screen::Receive;
    }

    // --------------------------------------------------------------- backup flow

    /// Opens the backup flow from the wallet detail page. A stale key or path from a previous
    /// visit is dropped before the warning is drawn, and the new-wallet prompt has done its job.
    pub fn open_backup(&mut self) {
        self.clear_backup_fields();
        self.backup = BackupForm::default();
        self.backup_task = None;
        self.backup_prompt = None;
        self.screen = Screen::Backup;
    }

    /// Quietens the prompt a create left on the detail page. It is a one-time nudge, not a gate:
    /// the Backup section below it stays the way back to the key.
    pub fn dismiss_backup_prompt(&mut self) {
        self.backup_prompt = None;
    }

    /// The warning is the only thing between the user and the key; it cannot be skipped by
    /// tapping a method first.
    pub fn backup_proceed(&mut self) {
        if self.backup.stage == BackupStage::Warning {
            self.backup.stage = BackupStage::Options;
        }
    }

    /// One step back inside the backup flow. The key never survives leaving the QR.
    pub fn backup_back(&mut self) {
        match self.backup.stage {
            BackupStage::Warning | BackupStage::Options => {
                self.clear_backup_fields();
                self.backup = BackupForm::default();
                self.backup_task = None;
                self.screen = Screen::Home;
            }
            BackupStage::Qr | BackupStage::File => {
                self.clear_backup_fields();
                self.backup.error = None;
                self.backup.saved_path = None;
                self.backup_task = None;
                self.backup.working = false;
                self.backup.picking = false;
                self.backup.stage = BackupStage::Options;
            }
        }
    }

    /// Opens the password form. Nothing is exported until Unlock is pressed.
    pub fn backup_open_file(&mut self) {
        self.backup.stage = BackupStage::File;
        self.backup.error = None;
        self.backup.saved_path = None;
        self.backup.working = false;
        self.backup.picking = false;
        self.backup.secret = None;
    }

    /// Reads and unlocks the key only when the QR is actually requested, then hands the worker
    /// a zeroizing buffer. The UI stays responsive while Argon2id and the cloud read run.
    pub fn backup_show_qr(&mut self) {
        let Some(wallet) = self.wallet() else { return };
        let address = wallet.address.clone();
        let (Some(vault), Some(remote)) = (self.vault.clone(), self.remote.clone()) else {
            self.backup.stage = BackupStage::Qr;
            self.backup.error = Some("backup.vault_unavailable");
            return;
        };
        self.backup.secret = None;
        self.backup.saved_path = None;
        self.backup.error = None;
        self.backup.working = true;
        self.backup.stage = BackupStage::Qr;
        let (sender, receiver) = channel();
        std::thread::spawn(move || {
            let result = (|| {
                let master = keys::master(&*vault, &*remote)?;
                let key = keys::wallet_key(&*remote, &master, &address)?;
                Ok(Zeroizing::new(crate::evm::hex_encode(&key[..])))
            })()
            .map_err(BackupFailure::Key);
            let _ = sender.send(BackupEvent::Revealed(result));
        });
        self.backup_task = Some(receiver);
    }

    /// The address whose key the save dialog is about. The password is read from the vault by
    /// the worker, so nothing secret is captured while the dialog is up.
    pub fn backup_begin_save(&mut self) -> Option<String> {
        if self.screen != Screen::Backup || self.backup.stage != BackupStage::File {
            return None;
        }
        let address = self.wallet()?.address.clone();
        if self.vault.is_none() || self.remote.is_none() {
            self.backup.error = Some("backup.vault_unavailable");
            return None;
        }
        Some(address)
    }

    /// Saves into the app's own backup folder. Desktop asks with the view's native Save dialog
    /// and calls Self::backup_save_to; a mobile target has no browsable folder to pick.
    pub fn backup_save(&mut self) {
        let Some(address) = self.backup_begin_save() else {
            return;
        };
        let Some(path) = backup::destination(&address) else {
            self.backup.error = Some("backup.no_folder");
            return;
        };
        self.start_backup(address, path);
    }

    /// Writes the backup to the path the Save dialog returned. The address fences an answer that
    /// lands after the user left the flow or selected another wallet.
    pub fn backup_save_to(&mut self, address: &str, path: PathBuf) {
        if self.screen != Screen::Backup || self.backup.stage != BackupStage::File {
            return;
        }
        let Some(wallet) = self.wallet() else { return };
        if wallet.address != address {
            return;
        }
        self.start_backup(address.to_string(), path);
    }

    /// The Save dialog was dismissed: nothing is written.
    pub fn backup_save_cancelled(&mut self) {
        self.backup.picking = false;
    }

    /// The window could not show a Save dialog (an unsupported desktop, or one already open).
    pub fn backup_save_failed(&mut self) {
        self.backup.picking = false;
        self.backup.error = Some("backup.dialog_failed");
    }

    /// Unlocks, encrypts and writes on a worker thread. Argon2id and the keystore KDF are
    /// deliberately slow, so neither may run in the frame that drew the button.
    fn start_backup(&mut self, address: String, path: PathBuf) {
        let (Some(vault), Some(remote)) = (self.vault.clone(), self.remote.clone()) else {
            self.backup.error = Some("backup.vault_unavailable");
            return;
        };
        self.backup.picking = false;
        self.backup.error = None;
        self.backup.saved_path = None;
        self.backup.working = true;
        let (sender, receiver) = channel();
        std::thread::spawn(move || {
            // The keystore file is encrypted with the app password itself, so the vault is
            // read here rather than asking for it again.
            let result = match (keys::saved_password(&*vault), keys::master(&*vault, &*remote)) {
                (Ok(password), Ok(master)) => match keys::wallet_key(&*remote, &master, &address) {
                    Ok(key) => {
                        let blob = backup::encrypt(&*key, &address, &password);
                        drop(key);
                        blob.and_then(|blob| backup::save(&path, &blob).map(|_| path.clone()))
                            .map_err(BackupFailure::Write)
                    }
                    Err(error) => Err(BackupFailure::Key(error)),
                },
                (Err(error), _) | (_, Err(error)) => Err(BackupFailure::Key(error)),
            };
            let _ = sender.send(BackupEvent::Saved(result));
        });
        self.backup_task = Some(receiver);
    }

    /// Leaves the file form after a successful save, forgetting the password fields at once.
    pub fn backup_done(&mut self) {
        self.clear_backup_fields();
        self.backup.saved_path = None;
        self.backup.error = None;
        self.backup.working = false;
        self.backup.picking = false;
        self.backup.stage = BackupStage::Options;
    }

    fn apply_backup_event(&mut self, event: BackupEvent) -> bool {
        self.backup_task = None;
        self.backup.working = false;
        match event {
            BackupEvent::Revealed(Ok(secret)) => {
                self.backup.secret = Some(secret);
                self.backup.error = None;
                self.backup.stage = BackupStage::Qr;
            }
            BackupEvent::Revealed(Err(error)) => {
                self.backup.secret = None;
                self.backup.stage = BackupStage::Qr;
                self.backup.error = Some(backup_failure_key(error));
            }
            BackupEvent::Saved(Ok(path)) => {
                self.backup.saved_path = Some(path.display().to_string());
                self.clear_backup_fields();
            }
            BackupEvent::Saved(Err(error)) => {
                self.backup.stage = BackupStage::File;
                self.backup.error = Some(match error {
                    BackupFailure::Write(BackupError::Io | BackupError::Format) => {
                        "backup.save_failed"
                    }
                    other => backup_failure_key(other),
                });
            }
        }
        true
    }

    // ------------------------------------------------------------- password flow

    /// Opens the change form with a fresh generated password. The current password must still be
    /// typed again: the vault holds it, but an unlocked window must not be enough to replace it.
    pub fn open_password_change(&mut self) {
        self.password_form = PasswordForm::default();
        if !self.refresh_new_password() {
            self.password_form.error = Some("password.failed");
        }
        self.password_task = None;
        self.screen = Screen::Password;
    }

    /// Replaces the generated candidate and clears the confirmation built on it.
    fn refresh_new_password(&mut self) -> bool {
        match keys::generate_password() {
            Ok(password) => {
                self.password_form.new = password;
                self.password_form.confirm = TextEdit::new("");
                self.password_form.saved = false;
                true
            }
            Err(_) => {
                self.password_form.new = Zeroizing::new(String::new());
                false
            }
        }
    }

    /// The acknowledgement that the regenerated password was saved outside this device.
    pub fn toggle_password_saved(&mut self) {
        self.password_form.saved = !self.password_form.saved;
        if self.password_form.saved {
            self.password_form.error = None;
        }
    }

    pub fn reset_password_form(&mut self) {
        self.password_form.current.text.zeroize();
        self.password_form.new.zeroize();
        self.password_form.confirm.text.zeroize();
        self.password_form = PasswordForm::default();
        self.password_task = None;
    }

    /// Validates the typed fields, then re-seals the master and updates the vault on a worker.
    pub fn password_begin(&mut self) {
        let old = self.password_form.current.text.clone();
        let new = self.password_form.new.to_string();
        if old.is_empty() {
            self.password_form.error = Some("password.old_required");
            return;
        }
        if new.chars().count() < MIN_PASSWORD {
            self.password_form.error = Some("password.failed");
            return;
        }
        if new.as_str() != self.password_form.confirm.text.as_str() {
            self.password_form.error = Some("password.mismatch");
            return;
        }
        if !self.password_form.saved {
            self.password_form.error = Some("setup.err_ack");
            return;
        }
        let (Some(vault), Some(remote)) = (self.vault.clone(), self.remote.clone()) else {
            self.password_form.error = Some("create.vault_unavailable");
            return;
        };
        let old = Zeroizing::new(old);
        let new = Zeroizing::new(new);
        self.password_form.current.text.zeroize();
        self.password_form.new.zeroize();
        self.password_form.confirm.text.zeroize();
        self.password_form = PasswordForm::default();
        self.password_form.working = true;
        let (sender, receiver) = channel();
        std::thread::spawn(move || {
            let event = match keys::change_password(&*vault, &*remote, &old, &new) {
                Ok(()) => PasswordEvent::Done,
                Err(error) => PasswordEvent::Failed(password_failure(error)),
            };
            let _ = sender.send(event);
        });
        self.password_task = Some(receiver);
    }

    fn apply_password_event(&mut self, event: PasswordEvent, clock: f64) -> bool {
        self.password_task = None;
        self.password_form.working = false;
        match event {
            PasswordEvent::Done => {
                self.show_toast("toast.password_changed", clock);
                self.reset_password_form();
                self.screen = Screen::AppSettings;
            }
            PasswordEvent::Failed(key) => {
                // The worker dropped the candidate with the old form; the screen needs a fresh
                // one so the user can try again without an empty field.
                self.password_form = PasswordForm::default();
                let _ = self.refresh_new_password();
                self.password_form.error = Some(key);
            }
        }
        true
    }

    // ---------------------------------------------------------------- launch lock

    /// Whether the lock is still in front of the wallet. The view draws the lock whenever this is
    /// true, before it looks at `ready`, so no screen can be reached around it.
    pub fn locked(&self) -> bool {
        self.lock.stage != LockStage::Unlocked
    }

    /// The first thing a normal launch does, from `on_ready`: ask the platform gate. A scene and
    /// the test build skip it; the lock screen's Retry uses `retry_unlock`.
    pub fn begin_unlock(&mut self) {
        if self.is_scene || !self.locked() {
            return;
        }
        self.lock.stage = LockStage::Checking;
        self.lock.error = None;
        self.spawn_gate();
    }

    /// Asks again after a cancel or a failed attempt. Does nothing while a prompt is in flight.
    pub fn retry_unlock(&mut self) {
        if self.lock_task.is_some() {
            return;
        }
        self.lock.stage = LockStage::Checking;
        self.lock.error = None;
        self.spawn_gate();
    }

    /// Runs `status` + `unlock` off the UI thread; `tick` applies the answer.
    fn spawn_gate(&mut self) {
        let gate = self.gate.clone();
        let (sender, receiver) = channel();
        std::thread::spawn(move || {
            let event = match gate.status() {
                gate::GateStatus::Ready => match gate.unlock() {
                    Ok(()) => LockEvent::Granted,
                    Err(gate::GateError::Denied) => LockEvent::Denied,
                    Err(gate::GateError::Unavailable) => LockEvent::Unavailable,
                },
                gate::GateStatus::NeedsSetup => LockEvent::NeedsSetup,
                gate::GateStatus::Unsupported => LockEvent::Unsupported,
            };
            let _ = sender.send(event);
        });
        self.lock_task = Some(receiver);
    }

    fn apply_lock_event(&mut self, event: LockEvent) {
        self.lock_task = None;
        match event {
            LockEvent::Granted => self.finish_unlock(),
            LockEvent::Denied => {
                self.lock.stage = LockStage::Denied;
                self.lock.error = Some("lock.denied");
            }
            LockEvent::Unavailable => {
                self.lock.stage = LockStage::Denied;
                self.lock.error = Some("lock.unavailable");
            }
            LockEvent::NeedsSetup => {
                self.lock.stage = LockStage::NeedsSetup;
                self.lock.error = None;
            }
            LockEvent::Unsupported => {
                self.lock.stage = LockStage::Unsupported;
                self.lock.error = None;
            }
        }
    }

    /// The only route out of the lock: mark it passed, then decide setup vs. list and start the
    /// first cloud read if this device is configured.
    fn finish_unlock(&mut self) {
        self.lock.stage = LockStage::Unlocked;
        self.lock.error = None;
        self.clear_lock_password();
        self.check_setup();
        self.after_ready();
    }

    /// Opens the OS page where the method is enrolled, when the platform has one.
    pub fn open_gate_settings(&mut self) {
        let _ = self.gate.open_setup();
    }

    /// No password has been set yet: the setup gate will ask for one. Only reachable on a
    /// platform without a callable system lock, so this never bypasses an available gate.
    pub fn continue_to_setup(&mut self) {
        self.finish_unlock();
    }

    /// Verifies the typed app password against the vault copy. The system gate stays the only
    /// path when one is available; this exists for platforms that report Unsupported.
    pub fn unlock_with_password(&mut self) {
        if !self.lock.has_password {
            self.finish_unlock();
            return;
        }
        let typed = self.lock.password.text.clone();
        if typed.is_empty() {
            self.lock.error = Some("lock.password_empty");
            return;
        }
        let Some(vault) = self.vault.clone() else {
            self.lock.error = Some("lock.wrong_password");
            return;
        };
        match keys::saved_password(&*vault) {
            Ok(saved) if saved.as_str() == typed => self.finish_unlock(),
            _ => {
                self.clear_lock_password();
                self.lock.error = Some("lock.wrong_password");
            }
        }
    }

    fn clear_lock_password(&mut self) {
        self.lock.password.text.zeroize();
        self.lock.password = TextEdit::new("");
    }

    // ---------------------------------------------------------------- local gate

    /// Runs after the lock passes: the vault check and the setup decision. No network, so a
    /// headless scene run is unaffected.
    fn check_setup(&mut self) {
        self.ready = false;
        self.screen = Screen::Setup;
        let Some(vault) = self.vault.clone() else {
            self.ensure_generated_password();
            return;
        };
        let configured = keys::is_configured(&*vault);
        let ids_known = !self.cf_account.is_empty() && !self.cf_database.is_empty();
        // A launch can follow a setup that stopped halfway: the password reached the vault but
        // the token or the saved ids did not. Finish that token step with the stored password.
        // A freshly generated one would seal a master this device can never open again, and the
        // value the user was told to write down would be the wrong one.
        if let Some(password) = keys::saved_password(&*vault).ok()
            && (!configured || !ids_known)
        {
            self.resume_setup(password);
            return;
        }
        if !configured || !ids_known {
            self.ensure_generated_password();
            return;
        }
        self.ready = self.attach_remote();
        if self.ready {
            self.screen = Screen::List;
        } else {
            // The vault said it was configured but the client could not be built; the gate is
            // still drawn, so it needs a value like any other unconfigured launch.
            self.ensure_generated_password();
        }
    }

    /// Reopens the token step of a setup that stopped after the password reached the vault. The
    /// stored password is handed to the worker and never drawn; the user only pastes the token
    /// again, which is the one thing that was missing.
    fn resume_setup(&mut self, password: Zeroizing<String>) {
        self.setup = SetupForm::default();
        self.setup.mode = SetupPassword::Saved;
        self.setup.step = SetupStep::Cloud;
        self.setup.password = password;
        self.setup.resumed = true;
        self.setup.account = TextEdit::new(self.cf_account.clone());
        self.setup.show_account = !self.cf_account.is_empty();
    }

    /// Prepares the generated password the setup gate draws. It runs only when the gate is really
    /// about to be shown, and only once: regenerating later would invalidate a value the user has
    /// already copied.
    fn ensure_generated_password(&mut self) {
        if self.setup.mode == SetupPassword::Generated && self.setup.password.is_empty() {
            self.refresh_generated_password();
        }
    }

    fn refresh_generated_password(&mut self) {
        match keys::generate_password() {
            Ok(password) => {
                self.setup.password = password;
                self.setup.confirm = TextEdit::new("");
                self.setup.saved = false;
            }
            Err(_) => {
                self.setup.password = Zeroizing::new(String::new());
                self.setup.error = Some("setup.err_generate");
            }
        }
    }

    /// Builds the cloud client from the token in the vault. Returns false when either half is
    /// missing, which keeps the setup gate closed.
    fn attach_remote(&mut self) -> bool {
        let Some(vault) = self.vault.clone() else {
            return false;
        };
        let Ok(token) = keys::saved_token(&*vault) else {
            return false;
        };
        let client = remote::open(token, &self.cf_account, &self.cf_database);
        self.remote = Some(Arc::new(client) as Arc<dyn Remote>);
        true
    }

    /// The first cloud read, from `on_ready` (headless runs skip it) or from Retry.
    pub fn load_wallets(&mut self) {
        let (Some(vault), Some(remote)) = (self.vault.clone(), self.remote.clone()) else {
            self.cloud_error = Some("cloud.not_configured");
            return;
        };
        self.loading = true;
        self.cloud_error = None;
        let (sender, receiver) = channel();
        std::thread::spawn(move || {
            let result = (|| {
                let master = keys::master(&*vault, &*remote)?;
                let mut wallets = Vec::new();
                for row in remote.wallets()? {
                    let profile = keys::open_profile(&master, &row.address, &row.profile)?;
                    if let Some(wallet) = store::decode(&row.address, &profile) {
                        wallets.push(wallet);
                    }
                }
                Ok::<Vec<Wallet>, KeyError>(wallets)
            })();
            let event = match result {
                Ok(wallets) => LoadEvent::Loaded(wallets),
                Err(error) => LoadEvent::Failed(cloud_failure(error)),
            };
            let _ = sender.send(event);
        });
        self.load_task = Some(receiver);
    }

    fn apply_load_event(&mut self, event: LoadEvent) -> bool {
        self.load_task = None;
        self.loading = false;
        match event {
            LoadEvent::Loaded(wallets) => {
                self.wallets = wallets;
                self.sort_wallets();
                self.selected = None;
                self.cloud_error = None;
            }
            LoadEvent::Failed(key) => {
                self.cloud_error = Some(key);
            }
        }
        true
    }

    /// Starts the first read on the frame after launch. A scene never reaches this: headless
    /// runs skip `on_ready`, and every scene sets its own wallet list.
    pub fn after_ready(&mut self) {
        if self.ready && !self.is_scene {
            self.load_wallets();
        }
    }

    // -------------------------------------------------------------------- setup

    /// Back to the password step: either the user is re-reading it, or the database said the
    /// password does not open the master it already holds.
    pub fn setup_back(&mut self) {
        if self.setup.working || self.setup.mode == SetupPassword::Saved {
            // A reconnect has no password step to return to: the vault copy is never drawn.
            return;
        }
        self.setup.step = SetupStep::Password;
        self.setup.error = None;
    }

    /// Chooses what the password step is for. A new database gets a generated password; an
    /// existing one asks for the password already protecting its wallets. Switching modes drops
    /// the candidate that belonged to the other mode.
    pub fn set_setup_mode(&mut self, picked: usize) {
        let mode = match picked {
            1 => SetupPassword::Existing,
            _ => SetupPassword::Generated,
        };
        if self.setup.mode == mode {
            return;
        }
        self.setup.mode = mode;
        self.setup.error = None;
        self.setup.confirm = TextEdit::new("");
        self.setup.existing = TextEdit::new("");
        self.setup.saved = false;
        match mode {
            SetupPassword::Generated => self.refresh_generated_password(),
            SetupPassword::Existing => self.setup.password.zeroize(),
            SetupPassword::Saved => {}
        }
    }

    /// The acknowledgement that the password has been written down. Required before the cloud
    /// step, because this is the one secret the app cannot reset.
    pub fn toggle_saved(&mut self) {
        self.setup.saved = !self.setup.saved;
        if self.setup.saved {
            self.setup.error = None;
        }
    }

    /// Step 1 validates locally. Step 2 hands both secrets to the worker, which proves the
    /// password against the database's master before the vault is written.
    pub fn setup_next(&mut self) {
        match self.setup.step {
            SetupStep::Password => {
                match self.setup.mode {
                    SetupPassword::Generated => {
                        if self.setup.password.chars().count() < MIN_PASSWORD {
                            self.setup.error = Some("setup.err_generate");
                            return;
                        }
                        if self.setup.password.as_str() != self.setup.confirm.text.as_str() {
                            self.setup.error = Some("password.mismatch");
                            return;
                        }
                        if !self.setup.saved {
                            self.setup.error = Some("setup.err_ack");
                            return;
                        }
                    }
                    SetupPassword::Existing => {
                        if self.setup.existing.text.chars().count() < MIN_PASSWORD {
                            self.setup.error = Some("password.short");
                            return;
                        }
                    }
                    SetupPassword::Saved => {}
                }
                self.setup.error = None;
                self.setup.step = SetupStep::Cloud;
                if self.setup.account.text.is_empty() && !self.cf_account.is_empty() {
                    self.setup.account = TextEdit::new(self.cf_account.clone());
                }
            }
            SetupStep::Cloud => self.setup_begin(),
        }
    }

    fn setup_begin(&mut self) {
        if self.setup.working {
            return;
        }
        let token = self.setup.token.text.trim().to_string();
        let account = self.setup.account.text.trim().to_string();
        if token.is_empty() {
            self.setup.error = Some("setup.err_credentials");
            return;
        }
        // The account field is open but empty: do not send a request that must fail.
        if self.setup.show_account && account.is_empty() {
            self.setup.error = Some("cloud.err_account");
            return;
        }
        let Some(vault) = self.vault.clone() else {
            self.setup.error = Some("create.vault_unavailable");
            return;
        };
        let create_master = self.setup.mode != SetupPassword::Existing;
        let entered = match self.setup.mode {
            SetupPassword::Existing => self.setup.existing.text.clone(),
            _ => self.setup.password.to_string(),
        };
        if entered.chars().count() < MIN_PASSWORD {
            self.setup.error = Some("password.short");
            return;
        }
        let password = Zeroizing::new(entered);
        let token = Zeroizing::new(token);
        let database = self.cf_database.clone();
        // The token stays in the field: if the password turns out not to open this database, the
        // user goes back a step and must not have to fetch the token again.
        self.setup.error = None;
        self.setup.working = true;
        let (sender, receiver) = channel();
        std::thread::spawn(move || {
            let hint = (!database.is_empty()).then_some(database.as_str());
            let event = match keys::establish(
                &*vault,
                token,
                &account,
                hint,
                &password,
                create_master,
            ) {
                Ok((_, account, database)) => SetupEvent::Done { account, database },
                Err(error) => SetupEvent::Failed(cloud_failure(error)),
            };
            let _ = sender.send(event);
        });
        self.setup_task = Some(receiver);
    }

    fn apply_setup_event(&mut self, event: SetupEvent) -> bool {
        self.setup_task = None;
        self.setup.working = false;
        match event {
            SetupEvent::Done { account, database } => {
                self.cf_account = account;
                self.cf_database = database;
                self.ready = self.attach_remote();
                self.clear_setup();
                self.screen = Screen::List;
                self.persist_prefs();
                self.load_wallets();
            }
            SetupEvent::Failed(key) => {
                if key == "cloud.err_account" {
                    // This token cannot name its account: open the id field as the fallback.
                    self.setup.show_account = true;
                }
                if key == "cloud.err_wrong_password" {
                    // The database already holds wallets from another device. The generated
                    // candidate is not the password they were sealed with; drop it and ask for
                    // the real one instead of leaving a value the user might save by mistake.
                    self.setup.mode = SetupPassword::Existing;
                    self.setup.step = SetupStep::Password;
                    self.setup.password.zeroize();
                    self.setup.confirm = TextEdit::new("");
                    self.setup.existing = TextEdit::new("");
                    self.setup.saved = false;
                    self.setup.error = Some("setup.err_existing");
                    return true;
                }
                self.setup.error = Some(key);
            }
        }
        true
    }

    /// Clears the setup fields in place. `TextEdit` drops its `String` without wiping it, so
    /// each buffer is zeroized first; the token is the second-most valuable secret after the
    /// password.
    fn clear_setup(&mut self) {
        self.setup.password.zeroize();
        self.setup.confirm.text.zeroize();
        self.setup.existing.text.zeroize();
        self.setup.token.text.zeroize();
        self.setup.account.text.zeroize();
        self.setup = SetupForm::default();
        self.setup_task = None;
    }

    /// Retry on the list banner. A transport failure just re-reads; a rejected token or a
    /// vanished database reopens the gate's cloud step, because retrying with the same stored
    /// token would fail forever and the app needs a way to accept a new one.
    pub fn retry_cloud(&mut self) {
        if !self.ready {
            self.screen = Screen::Setup;
            self.ensure_generated_password();
            return;
        }
        if matches!(
            self.cloud_error,
            Some("cloud.err_auth") | Some("cloud.err_missing")
        ) && let Some(password) = self
            .vault
            .as_ref()
            .and_then(|vault| crate::keys::saved_password(&**vault).ok())
        {
            self.setup = SetupForm::default();
            // The vault already holds this password: the token step is the only thing to ask
            // for, and the value is never drawn again.
            self.setup.mode = SetupPassword::Saved;
            self.setup.password = password;
            self.setup.step = SetupStep::Cloud;
            // A reconnect shows the known account id: the replacement token may belong to
            // another Cloudflare account, and this is the only place to change it.
            self.setup.account = TextEdit::new(self.cf_account.clone());
            self.setup.show_account = true;
            self.screen = Screen::Setup;
            return;
        }
        self.load_wallets();
    }

    /// Opens the transaction detail dialog. It is an overlay, not a screen: the row can be on
    /// the home preview or in the paginated history and the page underneath stays where it was.
    pub fn open_tx_detail(&mut self, transfer: Transfer) {
        // The dialog is a snapshot, so a pending row has to ask the chain when it is opened.
        // Otherwise the status could only change on some later refresh, long after the funds
        // actually moved.
        if transfer.confirmed.is_none() && !self.is_scene {
            self.start_receipt_check(&transfer.hash);
        }
        self.tx_detail = Some(transfer);
    }

    pub fn close_tx_detail(&mut self) {
        self.tx_detail = None;
    }

    /// Opens the paginated history for the selected wallet. The first page the home screen
    /// already fetched is the seed; if no read has landed yet, this fetches the first page so
    /// there is a cursor to continue from.
    pub fn open_history(&mut self) {
        let Some(wallet) = self.wallet() else { return };
        let seeded = wallet.transfers.clone();
        let done = self.activity_loaded && self.activity_cursor.is_none();
        self.history = HistoryState {
            transfers: seeded,
            cursor: self.activity_cursor.clone(),
            loading: false,
            failed: false,
            done,
        };
        self.history_task = None;
        self.screen = Screen::History;
        if !self.activity_loaded {
            self.load_history_page();
        }
    }

    /// Loads the next page, or the first page when history has not been read yet. A failure
    /// keeps the cursor, so Retry asks for the same page.
    pub fn load_history_page(&mut self) {
        if self.history.loading || self.history.done {
            return;
        }
        let Some(wallet) = self.wallet() else { return };
        let address = wallet.address.clone();
        let cursor = self.history.cursor.clone();
        let chain = self.chain.clone();
        let (sender, receiver) = channel();
        std::thread::spawn(move || {
            let page = chain.activity(&address, cursor.as_ref());
            let _ = sender.send(HistoryResult { address, page });
        });
        self.history_task = Some(receiver);
        self.history.loading = true;
        self.history.failed = false;
    }

    /// Zeroizes the typed app password, then resets the send form. Callers that are leaving
    /// the flow also drop send_task; the receipt worker's own screen keeps it.
    pub fn clear_send_form(&mut self) {
        self.scan.stop();
        self.send = SendForm::default();
    }

    pub fn open_send(&mut self) {
        self.forget_backup();
        self.send_task = None;
        self.clear_send_form();
        self.screen = Screen::Send;
    }

    // ------------------------------------------------------------- scan flow

    /// Enter the scanner from the Send form. The form stays in Compose, so backing out keeps
    /// whatever was already typed. Opening the camera is a handler action, never view work.
    pub fn open_scan(&mut self) {
        if self.send.stage != SendStage::Compose {
            return;
        }
        self.scan.reset();
        self.screen = Screen::Scan;
        self.scan.begin(self.camera_allowed);
    }

    /// Retry the camera after a busy/unplugged/frame failure, from the scan screen.
    pub fn retry_scan(&mut self) {
        if self.screen != Screen::Scan {
            return;
        }
        self.scan.begin(self.camera_allowed);
    }

    /// Decode one image chosen through the native picker, off the UI thread.
    pub fn request_scan_image(&mut self, handle: rune::FileHandle) {
        if self.screen == Screen::Scan {
            self.scan.request_image_file(handle);
        }
    }

    /// Decode an image taken from the clipboard, off the UI thread.
    pub fn request_scan_image_bytes(&mut self, bytes: Vec<u8>) {
        if self.screen == Screen::Scan {
            self.scan.request_image_bytes(bytes);
        }
    }

    /// The picker failed to open; keep the scan screen and show the reason.
    pub fn scan_dialog_failed(&mut self) {
        if self.screen == Screen::Scan {
            self.scan.fail("scan.dialog_failed");
        }
    }

    /// A clipboard or picker failure that already has a specific key.
    pub fn scan_fail(&mut self, key: &'static str) {
        if self.screen == Screen::Scan {
            self.scan.fail(key);
        }
    }

    /// Fill the recipient from one decoded payload. The QR text is untrusted: only a plain
    /// address or an Ethereum payment URI's target passes `model::scan_address`, and a
    /// failure stays on the scanner instead of filling a partial address.
    pub fn apply_scan_text(&mut self, text: &str, clock: f64) -> bool {
        let Some(address) = model::scan_address(text) else {
            self.scan.fail("scan.err_address");
            return true;
        };
        self.scan.stop();
        self.send.to = rune::TextEdit::new(address);
        self.send.stage = SendStage::Compose;
        self.screen = Screen::Send;
        self.show_toast("scan.address_filled", clock);
        true
    }

    pub fn open_app_settings(&mut self) {
        self.scan.stop();
        self.forget_backup();
        self.language_open = false;
        self.list_edit = false;
        self.screen = Screen::AppSettings;
    }

    /// The wallet guide lives under About; it is read-only and has no keys or network work.
    pub fn open_guide(&mut self) {
        self.screen = Screen::Guide;
    }

    // ----------------------------------------------------------- layout settings

    /// Sets the adjustable bottom-bar value, clamped to its slider's range. The caller decides
    /// when to persist: a slider drag calls this on every step and `persist_prefs` on release.
    pub fn set_layout(&mut self, field: LayoutField, value: f32) {
        let value = field.clamp(value);
        match field {
            LayoutField::BottomHeight => self.layout.bottom_h = value,
            LayoutField::BottomOffset => self.layout.bottom_offset = value,
        }
    }

    /// Applies the stored language and bar layout at launch. An empty or unknown language tag
    /// falls back to the system locale; the values are clamped so a hand-edited file cannot
    /// push the bottom menu off the wallet column.
    pub(crate) fn apply_prefs(&mut self, prefs: &crate::prefs::Prefs) {
        let locale =
            crate::i18n::index_of(&prefs.locale).unwrap_or_else(crate::i18n::detect_locale);
        self.locale = locale;
        crate::i18n::set_locale(locale);
        self.appearance = Appearance::from_index(prefs.appearance as usize);
        self.layout.bottom_h = LayoutField::BottomHeight.clamp(prefs.bottom_h);
        self.layout.bottom_offset = LayoutField::BottomOffset.clamp(prefs.bottom_offset);
        self.cf_account = prefs.cf_account.clone();
        self.cf_database = prefs.cf_database.clone();
    }

    /// Remembers the current language and bar layout. Tiny and user-initiated, so it rides the
    /// same ordered writer as the public records instead of touching the disk in a frame.
    pub fn persist_prefs(&mut self) {
        if self.is_scene {
            return;
        }
        let prefs = crate::prefs::Prefs {
            locale: crate::i18n::LOCALES[self.locale].0.to_string(),
            appearance: self.appearance.index() as u8,
            bottom_h: self.layout.bottom_h,
            bottom_offset: self.layout.bottom_offset,
            cf_account: self.cf_account.clone(),
            cf_database: self.cf_database.clone(),
        };
        if let Some(tx) = self.persist_channel() {
            let _ = tx.send(Persist::Prefs(prefs));
        }
    }

    // ------------------------------------------------------------------ toasts

    /// Shows `key` for a couple of seconds. `poll` schedules the wake that clears it.
    pub fn show_toast(&mut self, key: &'static str, clock: f64) {
        self.toast = Some(key);
        self.toast_until = clock + 2.6;
    }

    pub fn set_locale(&mut self, index: usize) {
        self.locale = index.min(crate::i18n::NATIVE_NAMES.len() - 1);
        crate::i18n::set_locale(self.locale);
        self.persist_prefs();
    }

    /// Pins the palette, or hands it back to the host. The settings screen passes the segment
    /// index, which is also the stored preference value.
    pub fn set_appearance(&mut self, index: usize) {
        self.appearance = Appearance::from_index(index);
        self.persist_prefs();
    }

    // ------------------------------------------------------------ create flow

    /// The form's one action: validate the name, then let the worker create the key.
    pub fn create_wallet(&mut self) {
        if self.create.working {
            return;
        }
        if self.create.name.text.trim().is_empty() {
            self.create.error = Some("create.name_required");
            return;
        }
        self.create.error = None;
        let name = self.create.name.text.trim().to_string();
        let (Some(vault), Some(remote)) = (self.vault.clone(), self.remote.clone()) else {
            self.create.error = Some("create.cloud_unavailable");
            return;
        };
        self.create.working = true;
        let order = self.front_order();
        let (sender, receiver) = channel();
        std::thread::spawn(move || {
            let result = (|| {
                let master = keys::master(&*vault, &*remote).map_err(create_failure)?;
                keys::create_wallet(&*remote, &master, &name, order).map_err(create_failure)
            })();
            let event = match result {
                Ok(address) => CreateEvent::Created {
                    name,
                    address,
                    order,
                },
                Err(key) => CreateEvent::Failed(key),
            };
            let _ = sender.send(event);
        });
        self.create_task = Some(receiver);
    }

    fn apply_create_event(&mut self, event: CreateEvent) -> bool {
        self.create_task = None;
        match event {
            CreateEvent::Created {
                name,
                address,
                order,
            } => {
                let wallet = Wallet {
                    address: address.clone(),
                    name,
                    created_at: now_ms(),
                    order,
                    balances: [0; 3],
                    transfers: Vec::new(),
                };
                // The wallet exists now, so there is no page to advance and no "ready" page to
                // dismiss: the new account opens on its detail page immediately. If the user
                // left the form while the worker ran, keep their screen and let the row appear
                // first in the list instead of pulling them into the detail page.
                self.wallets.push(wallet);
                self.sort_wallets();
                let index = self.wallet_index(&address);
                let still_creating = self.screen == Screen::Create;
                // The sealed cloud row is the key's only copy until the user exports one, so the
                // detail page opens with the backup prompt.
                if index.is_some() {
                    self.backup_prompt = Some(address);
                }
                self.reset_create();
                if still_creating && let Some(index) = index {
                    self.open_wallet(index);
                }
            }
            CreateEvent::Failed(key) => {
                self.create.working = false;
                self.create.error = Some(key);
            }
        }
        true
    }

    // -------------------------------------------------------------- send flow

    /// The reason the compose screen cannot go on, in the active locale's key form.
    pub fn send_problem(&self) -> Option<&'static str> {
        let to = self.send.to.text.trim();
        if to.is_empty() || !model::is_address(to) {
            return Some("send.err_address");
        }
        if let Some(wallet) = self.wallet()
            && wallet.address.eq_ignore_ascii_case(to)
        {
            return Some("send.err_self");
        }
        match model::parse_amount(&self.send.amount.text, self.send.asset.decimals()) {
            None | Some(0) => Some("send.err_amount"),
            Some(raw) if raw > self.balance(self.send.asset) => Some("send.err_amount"),
            Some(raw) if self.send.asset.is_native() => {
                // A native transfer pays its fee out of the same POL balance.
                if raw.saturating_add(self.fee()) > self.balance(Asset::Pol) {
                    Some("send.err_fee")
                } else {
                    None
                }
            }
            Some(_) => {
                if self.balance(Asset::Pol) < self.fee() {
                    Some("send.err_fee")
                } else {
                    None
                }
            }
        }
    }

    /// What the compose screen shows under the form. Nothing until one field has input, so the
    /// screen does not open in red; `send_problem` still gates Review either way.
    pub fn send_hint(&self) -> Option<&'static str> {
        if self.send.to.text.trim().is_empty() && self.send.amount.text.trim().is_empty() {
            None
        } else {
            self.send_problem()
        }
    }

    pub fn gas_limit(&self) -> u64 {
        if self.send.asset.is_native() {
            NATIVE_GAS
        } else {
            TOKEN_GAS
        }
    }

    pub fn fee(&self) -> u128 {
        self.fees.max_fee().saturating_mul(self.gas_limit() as u128)
    }

    pub fn send_amount_raw(&self) -> u128 {
        model::parse_amount(&self.send.amount.text, self.send.asset.decimals()).unwrap_or(0)
    }

    pub fn review_send(&mut self) {
        if self.send_problem().is_none() {
            self.send.stage = SendStage::Review;
        }
    }

    /// The one signing path: ask the system gate who is present, fetch a fresh nonce and fee,
    /// open the key from the vault, sign, then broadcast. The worker owns the key operation for
    /// as short a time as possible and reports progress through `SendEvent`; `tick` applies it.
    /// The launch lock ran once at startup, so `run_send` asks the same gate again: this is the
    /// action that spends the funds, and a session left open must not be enough to send.
    pub fn confirm_send(&mut self, _clock: f64) {
        let Some(wallet) = self.wallet() else { return };
        let from = wallet.address.clone();
        let to = self.send.to.text.trim().to_string();
        let amount = self.send_amount_raw();
        let asset = self.send.asset;
        let fallback_gas = self.gas_limit();
        let (Some(vault), Some(remote)) = (self.vault.clone(), self.remote.clone()) else {
            self.send.stage = SendStage::Failed(SendFailure::Signing);
            return;
        };
        let chain = self.chain.clone();
        let job = SendJob {
            chain,
            gate: self.gate.clone(),
            vault,
            remote,
            from,
            to,
            asset,
            amount,
            fallback_gas,
        };
        let (sender, receiver) = channel();
        std::thread::spawn(move || run_send(job, sender));
        self.send_task = Some(receiver);
        self.send.stage = SendStage::Signing;
        // The worker reports `Signing` once the gate has answered, so this first step can only
        // claim the system prompt it is about to raise.
        self.send.phase = SignPhase::Authorizing;
        self.send.confirmed = None;
    }

    /// Whether a receipt check for the current send is already in flight, so the "Check status"
    /// action can stay quiet while it runs.
    pub fn send_checking(&self) -> bool {
        self.receipt_checks
            .iter()
            .any(|check| check.hash.eq_ignore_ascii_case(&self.send.hash))
    }

    /// Starts one bounded, read-only receipt check for `hash`. It is the chain's own answer, so
    /// it works for a transfer this device broadcast even when the explorer cannot list it (a
    /// native POL transfer has no RPC-log fallback). The check gives up quietly: the hash is
    /// real, so the row stays pending and the next refresh or dialog open asks again.
    fn start_receipt_check(&mut self, hash: &str) {
        if hash.is_empty() {
            return;
        }
        if self
            .receipt_checks
            .iter()
            .any(|check| check.hash.eq_ignore_ascii_case(hash))
        {
            return;
        }
        let hash = hash.to_string();
        let polled = hash.clone();
        let chain = self.chain.clone();
        let (sender, result) = channel();
        std::thread::spawn(move || {
            let mut answered = None;
            for _ in 0..20 {
                match chain.receipt(&polled) {
                    Ok(Some(receipt)) => {
                        answered = Some(receipt.success);
                        break;
                    }
                    // Not mined yet, or the endpoint did not answer: a transaction is mined
                    // once, so polling only has to end with an answer or a quiet timeout.
                    _ => std::thread::sleep(Duration::from_secs(3)),
                }
            }
            let _ = sender.send(answered);
        });
        self.receipt_checks.push(ReceiptCheck { hash, result });
    }

    /// Asks the chain for a receipt again after the check's bound gave up. The transaction hash
    /// is real, so this only reads; it never re-signs or re-broadcasts.
    pub fn check_receipt(&mut self) {
        // A scene draws a placeholder hash; it must not reach for the network.
        if self.is_scene
            || self.send.stage != SendStage::Sent
            || self.send.confirmed.is_some()
            || self.send.hash.is_empty()
        {
            return;
        }
        let hash = self.send.hash.clone();
        self.start_receipt_check(&hash);
    }

    fn apply_send_event(&mut self, event: SendEvent) -> bool {
        match event {
            SendEvent::Phase(phase) => {
                self.send.phase = phase;
                true
            }
            SendEvent::Sent(hash) => {
                self.send.stage = SendStage::Sent;
                self.send.hash = hash.clone();
                self.send.confirmed = None;
                // Record our own broadcast immediately: a node has no address index, so the
                // transaction would not appear in activity until an explorer catches up.
                let to = self.send.to.text.trim().to_string();
                let asset = self.send.asset;
                let amount = self.send_amount_raw();
                if let Some(wallet) = self.wallet_mut() {
                    wallet.transfers.insert(
                        0,
                        Transfer {
                            hash,
                            counterparty: to,
                            asset,
                            amount,
                            at: now_ms(),
                            incoming: false,
                            confirmed: None,
                        },
                    );
                    wallet.transfers.truncate(50);
                }
                // The explorer may not index this transfer for a while; keep our own record.
                let address = self.wallet().map(|wallet| wallet.address.clone());
                if let Some(address) = address {
                    self.save_wallet_soon(&address);
                }
                // The receipt wait belongs to the state, not to the Sent screen: leaving the
                // page must not leave this row pending forever.
                let hash = self.send.hash.clone();
                self.start_receipt_check(&hash);
                true
            }
            SendEvent::Failed(failure) => {
                self.send.stage = SendStage::Failed(failure);
                true
            }
        }
    }

    /// Applies the chain's answer for one hash. The send form only hears about it while it still
    /// shows that transfer; the stored row and an open detail dialog always do.
    pub(crate) fn apply_receipt(&mut self, hash: &str, success: bool) -> bool {
        let mut changed = false;
        if self.send.stage == SendStage::Sent && self.send.hash.eq_ignore_ascii_case(hash) {
            self.send.confirmed = Some(success);
            if !success {
                // Polygon kept the fee but moved no value. The reverted screen is the answer;
                // the optimistic row is removed below.
                self.send.stage = SendStage::Failed(SendFailure::Reverted);
            }
            changed = true;
        }
        if let Some(detail) = self.tx_detail.as_mut() {
            if detail.hash.eq_ignore_ascii_case(hash) && detail.confirmed != Some(success) {
                detail.confirmed = Some(success);
                changed = true;
            }
        }
        let mut settled = false;
        if let Some(wallet) = self.wallet_mut() {
            if success {
                if let Some(transfer) = wallet
                    .transfers
                    .iter_mut()
                    .find(|transfer| transfer.hash.eq_ignore_ascii_case(hash))
                {
                    if transfer.confirmed != Some(true) {
                        transfer.confirmed = Some(true);
                        settled = true;
                    }
                }
            } else {
                // A reverted transfer moved nothing, so it is not activity.
                let before = wallet.transfers.len();
                wallet
                    .transfers
                    .retain(|transfer| !transfer.hash.eq_ignore_ascii_case(hash));
                settled = wallet.transfers.len() != before;
            }
        }
        if settled {
            let address = self.wallet().map(|wallet| wallet.address.clone());
            if let Some(address) = address {
                self.save_wallet_soon(&address);
            }
            changed = true;
        }
        changed
    }

    // ---------------------------------------------------------- wallet details

    pub fn begin_rename(&mut self) {
        if let Some(wallet) = self.wallet() {
            self.wallet_detail.rename = TextEdit::new(wallet.name.clone());
            self.wallet_detail.renaming = true;
        }
    }

    pub fn cancel_rename(&mut self) {
        self.wallet_detail.renaming = false;
    }

    pub fn commit_rename(&mut self, clock: f64) {
        let name = self.wallet_detail.rename.text.trim().to_string();
        self.wallet_detail.renaming = false;
        if name.is_empty() {
            return;
        }
        let Some(address) = self.wallet_mut().map(|wallet| {
            wallet.name = name;
            wallet.address.clone()
        }) else {
            return;
        };
        let saved = self.save_wallet_now(&address).is_ok();
        self.show_toast(if saved { "toast.renamed" } else { "toast.save_failed" }, clock);
    }

    /// Opens the remove confirmation for the selected wallet and clears any password typed the
    /// last time it was open. A sheet with a stale value would be one press away from deleting.
    pub fn open_remove(&mut self) {
        if self.wallet().is_none() {
            return;
        }
        self.wallet_detail.removing = true;
        self.wallet_detail.remove_error = None;
        self.clear_remove_password();
    }

    /// Closes the remove confirmation and forgets the typed password.
    pub fn cancel_remove(&mut self) {
        self.wallet_detail.removing = false;
        self.wallet_detail.remove_error = None;
        self.clear_remove_password();
    }

    fn clear_remove_password(&mut self) {
        self.wallet_detail.remove_password.text.zeroize();
        self.wallet_detail.remove_password = TextEdit::new("");
    }

    /// Removes the wallet from the cloud. The typed password must match the vault copy first: the
    /// password is the one that opens every wallet key, so knowing it (not merely sitting at an
    /// unlocked window) is what confirms the deletion. The row is deleted second; a failed
    /// deletion keeps the wallet, because dropping it on screen would orphan a key the user
    /// believes is gone.
    pub fn remove_wallet(&mut self, clock: f64) {
        let Some(index) = self.selected else { return };
        let Some(address) = self.wallets.get(index).map(|wallet| wallet.address.clone()) else {
            return;
        };
        let typed = Zeroizing::new(self.wallet_detail.remove_password.text.clone());
        if typed.is_empty() {
            self.wallet_detail.remove_error = Some("lock.password_empty");
            return;
        }
        let matches = self
            .vault
            .as_deref()
            .and_then(|vault| keys::saved_password(vault).ok())
            .is_some_and(|saved| saved.as_str() == typed.as_str());
        if !matches {
            self.clear_remove_password();
            self.wallet_detail.remove_error = Some(if self.vault.is_some() {
                "lock.wrong_password"
            } else {
                "create.vault_unavailable"
            });
            return;
        }
        if self.delete_wallet_now(&address).is_err() {
            self.cancel_remove();
            self.show_toast("toast.remove_failed", clock);
            return;
        }
        self.wallets.remove(index);
        self.selected = None;
        self.cancel_remove();
        self.wallet_detail = WalletDetail::default();
        self.activity_cursor = None;
        self.activity_loaded = false;
        self.history = HistoryState::default();
        self.history_task = None;
        self.screen = Screen::List;
        self.show_toast("toast.removed", clock);
    }

    // --------------------------------------------------------------- persistence

    /// The one writer for wallet profiles and preferences, started on the first write. It needs
    /// both the vault (for the master) and the cloud client.
    fn persist_channel(&mut self) -> Option<Sender<Persist>> {
        if self.persist_tx.is_none() {
            let (Some(vault), Some(remote)) = (self.vault.clone(), self.remote.clone()) else {
                return None;
            };
            let (tx, rx) = channel::<Persist>();
            let (report, reports) = channel::<()>();
            std::thread::spawn(move || persist_worker(vault, remote, rx, report));
            self.persist_tx = Some(tx);
            self.persist_report = Some(reports);
        }
        self.persist_tx.clone()
    }

    /// Writes one wallet's profile now and reports the cloud result, for the actions whose toast
    /// says whether the record was saved.
    fn save_wallet_now(&mut self, address: &str) -> Result<(), KeyError> {
        if self.is_scene {
            return Ok(());
        }
        let Some(wallet) = self.wallet_named(address) else {
            return Ok(());
        };
        let Some(tx) = self.persist_channel() else {
            return Err(KeyError::Cloud(RemoteError::Network));
        };
        let (ack, receiver) = channel();
        tx.send(Persist::Wallet {
            wallet,
            ack: Some(ack),
        })
        .map_err(|_| KeyError::Cloud(RemoteError::Network))?;
        receiver
            .recv()
            .map_err(|_| KeyError::Cloud(RemoteError::Network))?
    }

    /// Queues one wallet's profile without a frame waiting on Cloudflare. A refresh or a
    /// just-sent transfer lands here, so the next launch shows the last known activity.
    fn save_wallet_soon(&mut self, address: &str) {
        if self.is_scene {
            return;
        }
        let Some(wallet) = self.wallet_named(address) else {
            return;
        };
        if let Some(tx) = self.persist_channel() {
            let _ = tx.send(Persist::Wallet { wallet, ack: None });
        }
    }

    fn wallet_named(&self, address: &str) -> Option<Wallet> {
        self.wallets
            .iter()
            .find(|wallet| wallet.address.eq_ignore_ascii_case(address))
            .cloned()
    }

    /// Deletes one row in the cloud and reports the result. A failed delete keeps the wallet on
    /// screen, because dropping it would orphan a key the user believes is gone.
    fn delete_wallet_now(&mut self, address: &str) -> Result<(), KeyError> {
        if self.is_scene {
            return Ok(());
        }
        let Some(tx) = self.persist_channel() else {
            return Err(KeyError::Cloud(RemoteError::Network));
        };
        let (ack, receiver) = channel();
        tx.send(Persist::Delete {
            address: address.to_string(),
            ack: Some(ack),
        })
        .map_err(|_| KeyError::Cloud(RemoteError::Network))?;
        receiver
            .recv()
            .map_err(|_| KeyError::Cloud(RemoteError::Network))?
    }

    /// Lets the writer finish everything already queued. The window close hook calls this so a
    /// preference change just before quitting is still written.
    pub fn flush_persist(&mut self) {
        let Some(tx) = self.persist_channel() else {
            return;
        };
        let (ack, receiver) = channel();
        if tx.send(Persist::Flush(ack)).is_ok() {
            let _ = receiver.recv_timeout(Duration::from_secs(3));
        }
    }

    // -------------------------------------------------------------- background

    /// Starts a balance/activity read for the selected wallet. Replacing a receiver drops the
    /// previous answer rather than letting a stale one overwrite a newer one.
    pub fn start_refresh(&mut self) {
        let Some(wallet) = self.wallet() else { return };
        let address = wallet.address.clone();
        let chain = self.chain.clone();
        // Rows this device broadcast may still be pending. The explorer is not the only way to
        // settle them: ask the chain for their receipts as well. A handful is enough here; the
        // detail dialog checks whichever row the user actually opens.
        let pending: Vec<String> = wallet
            .transfers
            .iter()
            .filter(|transfer| transfer.confirmed.is_none())
            .take(4)
            .map(|transfer| transfer.hash.clone())
            .collect();
        for hash in pending {
            self.start_receipt_check(&hash);
        }
        let (sender, receiver) = channel();
        std::thread::spawn(move || {
            let snapshot = chain.snapshot(&address);
            let activity = chain.activity(&address, None);
            let _ = sender.send(RefreshResult {
                address,
                snapshot,
                activity,
            });
        });
        self.refresh = Some(receiver);
        self.syncing = true;
        self.sync_failed = false;
    }

    // -------------------------------------------------------------------- poll

    /// Moves time forward: relative labels, the toast, the refresh and send workers. Returns true
    /// only when something visible changed, and asks for a wake only while work is pending, so
    /// an idle window draws nothing.
    pub fn tick(&mut self, clock: f64, tx: &mut rune::Tx) -> bool {
        let mut changed = false;

        // The phone frame is fixed: nothing may leave it maximized. The titlebar has no
        // maximize control, and this also undoes a titlebar double click the compositor honours.
        if tx.window_maximized() {
            if !self.restoring_maximize {
                self.restoring_maximize = true;
                tx.toggle_maximized();
            }
        } else {
            self.restoring_maximize = false;
        }

        // A scene is a fixture: it starts from a fixed instant and must not age while it is
        // drawn, or the same snapshot would print a different relative time (and tx detail
        // date) on every run. Live windows keep following the wall clock.
        let now = if self.is_scene { self.now } else { now_ms() };
        if now - self.now >= 1_000 {
            self.now = now;
            changed = true;
        }

        // The launch lock: one answer from the gate worker. While it runs, poll keeps waking so
        // the answer lands even when nothing else is animating.
        let mut lock_event = None;
        let mut lock_connected = true;
        if let Some(receiver) = &self.lock_task {
            match receiver.try_recv() {
                Ok(event) => lock_event = Some(event),
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => lock_connected = false,
            }
        }
        if let Some(event) = lock_event {
            self.apply_lock_event(event);
            changed = true;
        } else if !lock_connected {
            self.lock_task = None;
            self.lock.stage = LockStage::Denied;
            self.lock.error = Some("lock.denied");
            changed = true;
        }
        if self.lock_task.is_some() {
            tx.wake_at(clock + 0.1);
        }

        if matches!(self.screen, Screen::List | Screen::Home | Screen::History) {
            // "3 minutes ago" ages on its own; one wake a minute keeps it honest without a loop.
            tx.wake_at(clock + 60.0);
        }

        if self.toast.is_some() {
            if clock >= self.toast_until {
                self.toast = None;
                changed = true;
            } else {
                tx.wake_at(self.toast_until);
            }
        }

        // Scanner: camera frames repaint through `Pixels`; a decoded payload or a camera
        // failure lands through `Latest` and is drained here, on the UI thread.
        if self.screen == Screen::Scan {
            let (visible, event) = self.scan.poll();
            changed |= visible;
            match event {
                Some(ScanEvent::Text(text)) => {
                    changed |= self.apply_scan_text(&text, clock);
                }
                Some(ScanEvent::Error(key)) => {
                    self.scan.fail(key);
                    changed = true;
                }
                None => {}
            }
            if self.screen == Screen::Scan && self.scan.phase == scan::ScanPhase::Starting {
                tx.wake_at(clock + 0.1);
            }
        }

        // Refresh: one answer at a time; partial data is still useful.
        let mut refresh_done = None;
        let mut refresh_connected = true;
        if let Some(receiver) = &self.refresh {
            match receiver.try_recv() {
                Ok(result) => refresh_done = Some(result),
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => refresh_connected = false,
            }
        }
        if let Some(result) = refresh_done {
            self.refresh = None;
            self.syncing = false;
            let visible = match result.snapshot {
                Ok(snapshot) => {
                    if let Some(wallet) = self
                        .wallets
                        .iter_mut()
                        .find(|wallet| wallet.address.eq_ignore_ascii_case(&result.address))
                    {
                        wallet.balances = snapshot.balances;
                    }
                    self.fees = snapshot.fees;
                    true
                }
                Err(_) => {
                    self.sync_failed = true;
                    true
                }
            };
            let is_current = self
                .wallet()
                .is_some_and(|wallet| wallet.address.eq_ignore_ascii_case(&result.address));
            let activity_updated = if let Ok(page) = result.activity {
                let next = page.next.clone();
                let updated = if let Some(wallet) = self
                    .wallets
                    .iter_mut()
                    .find(|wallet| wallet.address.eq_ignore_ascii_case(&result.address))
                {
                    // Keep local records (a just-broadcast transfer, or one the RPC log fallback
                    // cannot see) while replacing the rest with the fresh read.
                    let mut merged = page.transfers;
                    for transfer in wallet.transfers.drain(..) {
                        if !merged.iter().any(|known| {
                            known.hash.eq_ignore_ascii_case(&transfer.hash)
                                && known.asset == transfer.asset
                                && known.incoming == transfer.incoming
                        }) {
                            merged.push(transfer);
                        }
                    }
                    merged.sort_by_key(|transfer| std::cmp::Reverse(transfer.at));
                    merged.truncate(50);
                    wallet.transfers = merged;
                    true
                } else {
                    false
                };
                if is_current {
                    // The History screen keeps its own cursor and pages; this only seeds the
                    // preview and the next visit to History.
                    self.activity_cursor = next;
                    self.activity_loaded = true;
                }
                updated
            } else {
                false
            };
            if visible || activity_updated {
                // Keep the saved profile current; the write happens off the UI thread.
                self.save_wallet_soon(&result.address);
            }
            changed |= visible || activity_updated;
        } else if !refresh_connected {
            self.refresh = None;
            self.syncing = false;
            self.sync_failed = true;
            changed = true;
        }
        if self.refresh.is_some() {
            tx.wake_at(clock + 0.2);
        }

        // History: paginated reads for the History screen, separate from the home preview.
        let mut history_done = None;
        let mut history_connected = true;
        if let Some(receiver) = &self.history_task {
            match receiver.try_recv() {
                Ok(result) => history_done = Some(result),
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => history_connected = false,
            }
        }
        if let Some(result) = history_done {
            self.history_task = None;
            self.history.loading = false;
            if self
                .wallet()
                .is_some_and(|wallet| wallet.address.eq_ignore_ascii_case(&result.address))
            {
                match result.page {
                    Ok(page) => {
                        self.history.cursor = page.next.clone();
                        self.history.done = page.next.is_none();
                        for transfer in page.transfers {
                            if !self.history.transfers.iter().any(|known| {
                                known.hash.eq_ignore_ascii_case(&transfer.hash)
                                    && known.asset == transfer.asset
                                    && known.incoming == transfer.incoming
                            }) {
                                self.history.transfers.push(transfer);
                            }
                        }
                        self.history
                            .transfers
                            .sort_by_key(|transfer| std::cmp::Reverse(transfer.at));
                    }
                    Err(_) => self.history.failed = true,
                }
                changed = true;
            }
        } else if !history_connected {
            self.history_task = None;
            self.history.loading = false;
            self.history.failed = true;
            changed = true;
        }
        if self.history_task.is_some() {
            tx.wake_at(clock + 0.2);
        }

        // The setup gate's one worker.
        if let Some(receiver) = self.setup_task.take() {
            match receiver.try_recv() {
                Ok(event) => changed |= self.apply_setup_event(event),
                Err(TryRecvError::Empty) => {
                    self.setup_task = Some(receiver);
                    tx.wake_at(clock + 0.2);
                }
                Err(TryRecvError::Disconnected) => {
                    self.setup.working = false;
                    self.setup.error = Some("cloud.err_network");
                    changed = true;
                }
            }
        }

        // The first cloud read, or a retry after a failure.
        if let Some(receiver) = self.load_task.take() {
            match receiver.try_recv() {
                Ok(event) => changed |= self.apply_load_event(event),
                Err(TryRecvError::Empty) => {
                    self.load_task = Some(receiver);
                    tx.wake_at(clock + 0.2);
                }
                Err(TryRecvError::Disconnected) => {
                    self.loading = false;
                    self.cloud_error = Some("cloud.err_network");
                    changed = true;
                }
            }
        }

        // Background profile writes report only their failures.
        let persist_failed = self
            .persist_report
            .as_ref()
            .is_some_and(|reports| reports.try_iter().count() > 0);
        if persist_failed {
            self.show_toast("toast.cloud_failed", clock);
            changed = true;
        }
        // Send worker: drain every queued event, then keep waking while it is still signing.
        let mut events = Vec::new();
        let mut send_connected = true;
        if let Some(receiver) = &self.send_task {
            loop {
                match receiver.try_recv() {
                    Ok(event) => events.push(event),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        send_connected = false;
                        break;
                    }
                }
            }
        }
        for event in events {
            changed |= self.apply_send_event(event);
        }
        if !send_connected {
            self.send_task = None;
        }
        if self.send_task.is_some() && self.send.stage == SendStage::Signing {
            tx.wake_at(clock + 0.25);
        }

        // Receipt checks: the chain's own answer for a row this device broadcast. This is what
        // resolves a native POL transfer when the explorer cannot list it, so a mined transfer
        // cannot stay "pending" just because its hash never came back from Blockscout.
        let mut receipts = Vec::new();
        let mut still_checking = Vec::new();
        for check in self.receipt_checks.drain(..) {
            match check.result.try_recv() {
                Ok(result) => receipts.push((check.hash, result)),
                Err(TryRecvError::Empty) => still_checking.push(check),
                Err(TryRecvError::Disconnected) => receipts.push((check.hash, None)),
            }
        }
        self.receipt_checks = still_checking;
        for (hash, result) in receipts {
            if let Some(success) = result {
                changed |= self.apply_receipt(&hash, success);
            }
        }
        if !self.receipt_checks.is_empty() {
            tx.wake_at(clock + 0.25);
        }

        // Create worker: one key generation + sealing at a time.
        if let Some(receiver) = self.create_task.take() {
            match receiver.try_recv() {
                Ok(event) => changed |= self.apply_create_event(event),
                Err(TryRecvError::Empty) => {
                    self.create_task = Some(receiver);
                    tx.wake_at(clock + 0.2);
                }
                Err(TryRecvError::Disconnected) => {
                    self.create.working = false;
                    self.create.error = Some("create.vault_failed");
                    changed = true;
                }
            }
        }

        // Password worker: one setup/change at a time.
        if let Some(receiver) = self.password_task.take() {
            match receiver.try_recv() {
                Ok(event) => changed |= self.apply_password_event(event, clock),
                Err(TryRecvError::Empty) => {
                    self.password_task = Some(receiver);
                    tx.wake_at(clock + 0.2);
                }
                Err(TryRecvError::Disconnected) => {
                    self.password_form.working = false;
                    self.password_form.error = Some("password.failed");
                    changed = true;
                }
            }
        }

        // Backup worker: one reveal or one encrypted file write at a time.
        let mut backup_events = Vec::new();
        let mut backup_connected = true;
        if let Some(receiver) = &self.backup_task {
            loop {
                match receiver.try_recv() {
                    Ok(event) => backup_events.push(event),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        backup_connected = false;
                        break;
                    }
                }
            }
        }
        let had_event = !backup_events.is_empty();
        for event in backup_events {
            changed |= self.apply_backup_event(event);
        }
        if !backup_connected {
            // The sender dropping after its last message is normal; only a channel that closed
            // with no answer at all is a failed worker.
            self.backup_task = None;
            if !had_event {
                self.backup.working = false;
                self.backup.error = Some("backup.failed");
                changed = true;
            }
        }
        if self.backup_task.is_some() {
            tx.wake_at(clock + 0.2);
        }

        changed
    }
}

/// The worker half of a send: fresh nonce/fees, vault signature, broadcast, then a bounded
/// receipt poll. Nothing here touches `State`; every step is reported as an event.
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

fn create_failure(error: KeyError) -> &'static str {
    match error {
        KeyError::Vault(VaultError::Unavailable) => "create.vault_unavailable",
        KeyError::Vault(_) => "cloud.err_vault",
        KeyError::Record | KeyError::Key => "create.vault_failed",
        other => cloud_failure(other),
    }
}

fn password_failure(error: KeyError) -> &'static str {
    match error {
        KeyError::Vault(VaultError::Unavailable) => "create.vault_unavailable",
        KeyError::Vault(_) | KeyError::Record | KeyError::Key => "password.failed",
        // The typed current password is checked against the cloud master, not the vault.
        KeyError::WrongPassword => "password.wrong",
        other => cloud_failure(other),
    }
}

fn backup_failure_key(error: BackupFailure) -> &'static str {
    match error {
        BackupFailure::Key(KeyError::WrongPassword) => "cloud.err_wrong_password",
        BackupFailure::Key(KeyError::NoPassword) => "cloud.err_vault",
        BackupFailure::Key(KeyError::NoMaster) => "cloud.err_no_master",
        BackupFailure::Key(KeyError::Vault(keystore::VaultError::Denied)) => "backup.vault_denied",
        BackupFailure::Key(KeyError::Vault(_)) => "backup.vault_unavailable",
        BackupFailure::Key(KeyError::Record | KeyError::Key) => "backup.failed",
        BackupFailure::Key(error @ KeyError::Cloud(_)) => cloud_failure(error),
        BackupFailure::Write(BackupError::Io | BackupError::Format) => "backup.save_failed",
        BackupFailure::Write(_) => "backup.failed",
    }
}

fn run_send(job: SendJob, sender: std::sync::mpsc::Sender<SendEvent>) {
    // The launch lock can be hours old and the vault stays open for the session, so a transfer
    // asks the operating system again before it touches the key. The prompt blocks this worker
    // (Windows Hello and Touch ID both do); the screen shows `Authorizing` until it answers.
    // A target with no callable system gate was already gated by the app password at launch, so
    // it proceeds here rather than inventing a prompt it cannot show.
    match job.gate.status() {
        gate::GateStatus::Ready => {
            if job.gate.unlock().is_err() {
                let _ = sender.send(SendEvent::Failed(SendFailure::Auth));
                return;
            }
        }
        // An enrolled method that will not run (removed mid-session, device busy beyond a retry)
        // is not a reason to sign without it: fail closed and let the user retry.
        gate::GateStatus::NeedsSetup => {
            let _ = sender.send(SendEvent::Failed(SendFailure::Auth));
            return;
        }
        gate::GateStatus::Unsupported => {}
    }
    let _ = sender.send(SendEvent::Phase(SignPhase::Signing));

    // Fail before touching the network when the vault cannot open the master. The master is a
    // key-encryption key; the wallet key itself is opened only at signing below.
    let master = match keys::master(&*job.vault, &*job.remote) {
        Ok(master) => master,
        Err(KeyError::WrongPassword | KeyError::NoPassword | KeyError::NoMaster) => {
            let _ = sender.send(SendEvent::Failed(SendFailure::Locked));
            return;
        }
        Err(_) => {
            let _ = sender.send(SendEvent::Failed(SendFailure::Signing));
            return;
        }
    };
    let snapshot = match job.chain.snapshot(&job.from) {
        Ok(snapshot) => snapshot,
        Err(_) => {
            let _ = sender.send(SendEvent::Failed(SendFailure::Broadcast));
            return;
        }
    };
    // Estimate against the current state, with a little headroom; a node that refuses the call
    // falls back to the caller's conservative constant. The estimate is used for both the
    // balance check and the signed transaction, so a token with a different cost cannot make
    // the app reserve the wrong amount.
    let gas_limit = job
        .chain
        .estimate_gas(&job.from, &job.to, job.asset, job.amount)
        .map(|gas| gas.saturating_add(gas / 10).max(NATIVE_GAS))
        .unwrap_or(job.fallback_gas);
    let fee = snapshot.fees.max_fee().saturating_mul(gas_limit as u128);
    let pol_balance = snapshot.balances[Asset::Pol.index()];
    let enough = if job.asset.is_native() {
        job.amount.saturating_add(fee) <= pol_balance
    } else {
        job.amount <= snapshot.balances[job.asset.index()] && pol_balance >= fee
    };
    if !enough {
        let _ = sender.send(SendEvent::Failed(SendFailure::Balance));
        return;
    }
    let transaction = match chain::build_transfer(
        &job.from,
        &job.to,
        job.asset,
        job.amount,
        snapshot.nonce,
        snapshot.fees,
        gas_limit,
    ) {
        Ok(transaction) => transaction,
        Err(_) => {
            let _ = sender.send(SendEvent::Failed(SendFailure::Broadcast));
            return;
        }
    };
    let digest = transaction.signing_hash();
    let key = match keys::wallet_key(&*job.remote, &master, &job.from) {
        Ok(key) => key,
        Err(_) => {
            let _ = sender.send(SendEvent::Failed(SendFailure::Signing));
            return;
        }
    };
    // The master is no longer needed once the wallet key is open; the private key lives only
    // for this one signature and is zeroized when it drops.
    drop(master);
    let signature = match crate::evm::sign_digest(&key, &digest) {
        Ok(signature) => signature,
        Err(_) => {
            let _ = sender.send(SendEvent::Failed(SendFailure::Signing));
            return;
        }
    };
    drop(key);
    let _ = sender.send(SendEvent::Phase(SignPhase::Broadcast));
    let raw = transaction.encode_signed(&signature);
    let hash = match job.chain.broadcast(&raw) {
        Ok(hash) => hash,
        Err(_) => {
            let _ = sender.send(SendEvent::Failed(SendFailure::Broadcast));
            return;
        }
    };
    let _ = sender.send(SendEvent::Sent(hash));
    // The receipt wait is `State::start_receipt_check`, started when `Sent` lands: it outlives
    // this worker and this screen, so navigating away cannot lose the chain's answer.
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Keys returned as data rather than written with the `t!` macro are invisible to
    /// `scripts/check-keys.py`; this proves each one resolves in the active catalog.
    #[test]
    fn every_dynamic_key_resolves() {
        let _guard = crate::i18n::test_guard();
        for key in [
            "create.name_required",
            "create.vault_failed",
            "create.vault_unavailable",
            "send.err_address",
            "send.err_amount",
            "send.err_fee",
            "send.err_self",
            "send.err_password_title",
            "send.err_password_body",
            "send.err_locked_title",
            "send.err_locked_body",
            "password.short",
            "password.mismatch",
            "password.wrong",
            "password.failed",
            "password.not_set",
            "password.old_required",
            "lock.password_empty",
            "lock.wrong_password",
            "setup.err_ack",
            "setup.err_credentials",
            "toast.password_changed",
            "toast.remove_failed",
            "toast.save_failed",
            "toast.cloud_failed",
            "cloud.err_account",
            "cloud.err_auth",
            "cloud.err_conflict",
            "cloud.err_missing",
            "cloud.err_network",

            "cloud.err_vault",
            "cloud.err_no_master",
            "cloud.err_wrong_password",
            "cloud.not_configured",
            "list.cloud_failed",
            "list.loading",
        ] {
            assert_ne!(crate::i18n::t(key), key, "`{key}` is not in en.json");
        }
    }

    #[test]
    fn a_token_that_cannot_name_an_account_opens_the_fallback_field() {
        let mut state = unlocked_state();
        state.setup.step = SetupStep::Cloud;
        assert!(
            !state.setup.show_account,
            "the first attempt asks for the token only"
        );

        state.apply_setup_event(SetupEvent::Failed("cloud.err_account"));
        assert!(
            state.setup.show_account,
            "the account id field is the fallback, not a guess"
        );
        assert_eq!(state.setup.error, Some("cloud.err_account"));
        assert_eq!(state.setup.step, SetupStep::Cloud, "still on the cloud step");
    }

    #[test]
    fn a_password_change_needs_the_current_password_typed_first() {
        let mut state = unlocked_state();
        state.open_password_change();
        state.password_form.confirm = TextEdit::new(state.password_form.new.to_string());
        state.password_form.saved = true;

        state.password_begin();
        assert_eq!(state.password_form.error, Some("password.old_required"));
        assert!(
            state.password_task.is_none(),
            "nothing is sent without the current password"
        );
    }

    #[test]
    fn a_password_change_uses_the_generated_value_and_its_acknowledgement() {
        let mut state = unlocked_state();
        state.open_password_change();
        let generated = state.password_form.new.to_string();
        assert!(
            generated.chars().filter(|c| *c != '-').count() >= 32,
            "the change form starts from a generated password"
        );

        state.password_form.current = TextEdit::new("correct horse battery");
        state.password_form.confirm = TextEdit::new("not the generated one");
        state.password_form.saved = true;
        state.password_begin();
        assert_eq!(state.password_form.error, Some("password.mismatch"));
        assert!(state.password_task.is_none());

        state.password_form.confirm = TextEdit::new(generated);
        state.password_form.saved = false;
        state.password_begin();
        assert_eq!(state.password_form.error, Some("setup.err_ack"));
        assert!(state.password_task.is_none(), "saving it comes first");
    }

    #[test]
    fn a_rejected_generated_password_switches_to_the_existing_database_mode() {
        let mut state = unlocked_state();
        state.setup.step = SetupStep::Cloud;
        state.setup.mode = SetupPassword::Generated;
        state.setup.password =
            Zeroizing::new("K7QF-9XMR-2BVN-4WPD-8HJT-3CLS-6YRA-5GZE".into());

        state.apply_setup_event(SetupEvent::Failed("cloud.err_wrong_password"));
        assert_eq!(state.setup.mode, SetupPassword::Existing);
        assert_eq!(state.setup.step, SetupStep::Password);
        assert!(
            state.setup.password.is_empty(),
            "the generated candidate is dropped, never shown as if it opened this database"
        );
        assert_eq!(state.setup.error, Some("setup.err_existing"));

        state.set_setup_mode(0);
        assert_eq!(state.setup.mode, SetupPassword::Generated);
        assert!(
            !state.setup.password.is_empty(),
            "switching back generates a fresh candidate"
        );
    }

    /// Both test doubles, with the app password bound to a fresh master, so an operation that
    /// needs the vault has one.
    fn unlocked_state() -> State {
        let state = State::with_fixtures();
        let vault = state.vault.clone().expect("test vault");
        let cloud = state.remote.clone().expect("test cloud");
        keys::bind(&*vault, &*cloud, "correct horse battery").expect("a fresh master");
        state
    }

    #[test]
    fn a_created_wallet_gets_a_real_address_from_the_cloud() {
        let mut state = unlocked_state();
        state.start_create();
        state.create.name = TextEdit::new("Ops");
        state.create_wallet();
        assert!(state.create.working, "the form reports the worker");

        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while state.create.working && std::time::Instant::now() < deadline {
            let Some(receiver) = state.create_task.take() else {
                break;
            };
            match receiver.try_recv() {
                Ok(event) => {
                    state.apply_create_event(event);
                    break;
                }
                Err(TryRecvError::Empty) => {
                    state.create_task = Some(receiver);
                    std::thread::yield_now();
                }
                Err(TryRecvError::Disconnected) => break,
            }
        }
        assert_eq!(state.screen, Screen::Home, "the new wallet opens on its detail page");

        let wallet = &state.wallets[0];
        assert_eq!(wallet.name, "Ops");
        assert!(model::is_address(&wallet.address));
        assert!(wallet.balances.iter().all(|b| *b == 0));
        assert!(wallet.transfers.is_empty());

        let vault = state.vault.as_ref().unwrap();
        let cloud = state.remote.as_ref().unwrap();
        let master =
            keys::master(&**vault, &**cloud).expect("the app password opened the master");
        assert!(
            keys::wallet_key(&**cloud, &master, &wallet.address).is_ok(),
            "the cloud row holds a sealed key for the address it returned"
        );
        assert_eq!(cloud.wallets().unwrap().len(), 1, "one row per wallet");
    }

    #[test]
    fn a_send_without_a_key_in_the_vault_stops_before_broadcast() {
        let mut state = State::with_fixtures();
        state.open_wallet(0);
        state.open_send();
        state.send.to = TextEdit::new(State::TEST_RECIPIENT);
        state.send.amount = TextEdit::new("1");
        state.review_send();
        state.confirm_send(0.0);
        assert_eq!(state.send.stage, SendStage::Signing);
        assert_eq!(state.send.phase, SignPhase::Authorizing);
    }
}
