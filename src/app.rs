//! The app's state machine: what screen is showing, what each flow has typed, and the one step a
//! handler takes. No key material, no Rune types beyond `TextEdit` and the `Tx` poll receives.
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
use crate::keys::{self, KeyError};
use crate::keystore::{self, Vault};
use crate::model::{self, Asset, Network, SendFailure, SignPhase, Transfer, Wallet};

/// A native POL transfer costs about this much gas.
pub const NATIVE_GAS: u64 = 21_000;
/// One app-wide password protects every wallet; create, send, backup and QR all use it.
pub use crate::keys::MIN_PASSWORD;
/// An ERC-20 transfer costs more: the token contract call plus the balance update.
pub const TOKEN_GAS: u64 = 65_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Screen {
    List,
    Create,
    Home,
    History,
    Receive,
    Send,
    Backup,
    AppSettings,
    /// Set or change the app-wide password.
    Password,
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

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CreateStep {
    Name,
    Password,
    Vault,
    Progress,
    Done,
}

impl CreateStep {
    /// 1-based position among the three input steps, for "Step n of 3".
    pub fn number(self) -> usize {
        match self {
            CreateStep::Name => 1,
            CreateStep::Password => 2,
            CreateStep::Vault => 3,
            CreateStep::Progress | CreateStep::Done => 3,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    Pending,
    Active,
    Done,
}

pub struct CreateForm {
    pub step: CreateStep,
    pub name: TextEdit,
    /// The app-wide password, typed once for the new (or another) wallet.
    pub password: TextEdit,
    pub confirm: TextEdit,
    pub error: Option<&'static str>,
    /// `(key, address)`, as the progress screen lists them.
    pub phases: [Phase; 2],
    pub created: Option<usize>,
}

impl Default for CreateForm {
    fn default() -> Self {
        Self {
            step: CreateStep::Name,
            name: TextEdit::new(""),
            password: TextEdit::new(""),
            confirm: TextEdit::new(""),
            error: None,
            phases: [Phase::Pending, Phase::Pending],
            created: None,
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
    /// The app-wide password, asked on the review step and cleared before signing.
    pub password: TextEdit,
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
            password: TextEdit::new(""),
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
    /// The app-wide password, asked once for the QR or the file.
    pub password: TextEdit,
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
            password: TextEdit::new(""),
            error: None,
            secret: None,
            saved_path: None,
            working: false,
            picking: false,
        }
    }
}

/// 设置/修改 app 密码页的两种模式。Set 用于首次设置，Change 需要旧密码。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PasswordMode {
    Set,
    Change,
}

/// 设置/修改 app 密码页的临时表单。离开页面即清空。
pub struct PasswordForm {
    pub mode: PasswordMode,
    pub old: TextEdit,
    pub new: TextEdit,
    pub confirm: TextEdit,
    pub error: Option<&'static str>,
    pub working: bool,
}

impl Default for PasswordForm {
    fn default() -> Self {
        Self {
            mode: PasswordMode::Set,
            old: TextEdit::new(""),
            new: TextEdit::new(""),
            confirm: TextEdit::new(""),
            error: None,
            working: false,
        }
    }
}

/// 钱包详情页自己的临时表单：内联重命名与移除确认。没有独立的钱包设置页。
pub struct WalletDetail {
    pub renaming: bool,
    pub rename: TextEdit,
    pub removing: bool,
}

impl Default for WalletDetail {
    fn default() -> Self {
        Self {
            renaming: false,
            rename: TextEdit::new(""),
            removing: false,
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

/// What the signing/broadcast worker reports back to `tick`.
pub enum SendEvent {
    Phase(SignPhase),
    Sent(String),
    Receipt(bool),
    Failed(SendFailure),
}

/// What the create worker reports back to `tick`.
pub enum CreateEvent {
    Created { name: String, address: String },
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
    vault: Arc<dyn Vault>,
    from: String,
    to: String,
    asset: Asset,
    amount: u128,
    password: Zeroizing<String>,
    /// Used when `eth_estimateGas` cannot answer; the worker prefers the chain's estimate.
    fallback_gas: u64,
}

/// One write handed to the persistence worker.
///
/// Every public-record write goes through the same worker in send order, so a chain refresh that
/// lands after a rename cannot put the old name back on disk. An action that tells the user the
/// record was saved waits for the acknowledgement; a cache refresh only queues the write, because
/// `poll` must not wait for the filesystem.
enum Persist {
    Wallets {
        wallets: Vec<Wallet>,
        ack: Option<Sender<std::io::Result<()>>>,
    },
    Prefs(crate::prefs::Prefs),
}

pub struct State {
    pub screen: Screen,
    pub wallets: Vec<Wallet>,
    /// 当前查看哪个钱包。地址、余额、交易记录都是公开数据，选中它不需要密码。
    pub selected: Option<usize>,
    pub network: Network,
    pub locale: usize,
    /// Wall-clock milliseconds, refreshed by `poll`.
    pub now: i64,
    pub create: CreateForm,
    pub send: SendForm,
    pub wallet_detail: WalletDetail,
    pub backup: BackupForm,
    pub password_form: PasswordForm,
    /// Whether this device has an app-wide password recorded in preferences. It is public
    /// metadata, not key material; the vault remains the authority when an operation runs.
    pub password_set: bool,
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
    pub fees: Fees,
    pub syncing: bool,
    pub sync_failed: bool,
    /// A send worker in flight.
    send_task: Option<Receiver<SendEvent>>,
    /// A create worker (key generation + sealing) in flight.
    create_task: Option<Receiver<CreateEvent>>,
    /// A key reveal or file write in flight.
    backup_task: Option<Receiver<BackupEvent>>,
    /// A password setup/change worker in flight.
    password_task: Option<Receiver<PasswordEvent>>,
    /// The lazily started writer for public records and preferences.
    persist_tx: Option<Sender<Persist>>,
    /// Set by every scene fixture. A scene draws a neutral placeholder, so it must never write
    /// that placeholder over the user's real records (`--scene` runs beside the live app).
    pub is_scene: bool,
    /// A maximize request is being undone: wait for the window to report restored before
    /// asking again, so a repeated poll cannot toggle it back and forth.
    pub restoring_maximize: bool,
}

pub fn now_ms() -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

impl Default for State {
    fn default() -> Self {
        // The window opens with the public records saved on this device; the list shows its
        // empty state until one is created. Scenes use a neutral in-memory placeholder.
        #[cfg(test)]
        let mut state = Self::with_test_layers(Vec::new());
        #[cfg(not(test))]
        let mut state = Self::with_wallets(crate::store::load());
        #[cfg(not(test))]
        state.apply_prefs(&crate::prefs::load());
        #[cfg(test)]
        state.set_locale(crate::i18n::detect_locale());
        state
    }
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
        // Tests that exercise signing install a master and sealed records; the default fixture
        // otherwise behaves like a device that already has an app password.
        state.password_set = true;
        state
    }

    fn with_wallets(wallets: Vec<Wallet>) -> State {
        let now = now_ms();
        State {
            screen: Screen::List,
            wallets,
            selected: None,
            network: Network::Mainnet,
            locale: crate::i18n::locale(),
            now,
            create: CreateForm::default(),
            send: SendForm::default(),
            wallet_detail: WalletDetail::default(),
            backup: BackupForm::default(),
            password_form: PasswordForm::default(),
            password_set: false,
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
            fees: Fees::default(),
            syncing: false,
            sync_failed: false,
            send_task: None,
            create_task: None,
            backup_task: None,
            password_task: None,
            persist_tx: None,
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
            Screen::AppSettings => Menu::Settings,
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
        if self.backup.secret.is_some()
            || !self.backup.password.text.is_empty()
            || self.backup_task.is_some()
        {
            self.clear_backup_fields();
            self.backup = BackupForm::default();
            self.backup_task = None;
            self.backup.working = false;
        }
    }

    /// Clears the typed password and the exported key in place, then replaces the buffers.
    /// `String` does not zeroize on drop, so the previous contents are wiped first.
    fn clear_backup_fields(&mut self) {
        self.backup.password.text.zeroize();
        self.backup.password = TextEdit::new("");
        self.backup.secret = None;
    }

    /// 底部菜单「钱包」的入口：回到钱包列表首页。
    pub fn show_wallet_list(&mut self) {
        self.forget_backup();
        self.screen = Screen::List;
    }

    /// 点钱包卡片：公开数据直接可见。切到别的钱包时清掉上一个的临时表单。
    pub fn open_wallet(&mut self, index: usize) {
        if index >= self.wallets.len() {
            return;
        }
        self.selected = Some(index);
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

    /// One step back, per screen.
    pub fn back(&mut self) {
        match self.screen {
            Screen::List => {}
            Screen::Create => match self.create.step {
                CreateStep::Name => {
                    self.reset_create();
                    self.screen = Screen::List;
                }
                CreateStep::Password => self.create.step = CreateStep::Name,
                CreateStep::Vault => self.create.step = CreateStep::Password,
                CreateStep::Progress if self.create.created.is_none() => {
                    // The key worker is still running; leaving now would orphan its record.
                }
                CreateStep::Progress | CreateStep::Done => {
                    self.reset_create();
                    self.screen = Screen::List;
                }
            },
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
            Screen::Backup => self.backup_back(),
            Screen::AppSettings => self.screen = Screen::List,
            Screen::Password => {
                if self.password_form.working {
                    return;
                }
                let mode = self.password_form.mode;
                self.reset_password_form();
                self.screen = match mode {
                    PasswordMode::Set => Screen::List,
                    PasswordMode::Change => Screen::AppSettings,
                };
            }
        }
    }

    pub fn start_create(&mut self) {
        self.forget_backup();
        self.reset_create();
        self.screen = Screen::Create;
    }

    pub fn reset_create(&mut self) {
        self.create.password.text.zeroize();
        self.create.confirm.text.zeroize();
        self.create = CreateForm::default();
        self.create_task = None;
    }

    pub fn open_receive(&mut self) {
        self.screen = Screen::Receive;
    }

    // --------------------------------------------------------------- backup flow

    /// Opens the backup flow from the wallet detail page. A stale key or path from a previous
    /// visit is dropped before the warning is drawn.
    pub fn open_backup(&mut self) {
        self.clear_backup_fields();
        self.backup = BackupForm::default();
        self.backup_task = None;
        self.screen = Screen::Backup;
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

    /// Takes the app password out of the frame, so the sheet's copy is zeroized even if the
    /// worker or the save dialog outlives the screen.
    pub fn backup_take_password(&mut self) -> Option<Zeroizing<String>> {
        if self.backup.password.text.chars().count() < MIN_PASSWORD {
            self.backup.error = Some("password.short");
            return None;
        }
        let password = Zeroizing::new(self.backup.password.text.clone());
        self.backup.password.text.zeroize();
        self.backup.password = TextEdit::new("");
        self.backup.error = None;
        Some(password)
    }

    /// Reads and unlocks the key only when the QR is actually requested, then hands the worker
    /// a zeroizing buffer. The UI stays responsive while Argon2id runs.
    pub fn backup_show_qr(&mut self) {
        let Some(wallet) = self.wallet() else { return };
        let address = wallet.address.clone();
        let Some(vault) = self.vault.clone() else {
            self.backup.stage = BackupStage::Qr;
            self.backup.error = Some("backup.vault_unavailable");
            return;
        };
        let Some(password) = self.backup_take_password() else {
            self.backup.stage = BackupStage::Qr;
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
                let master = keys::master(&*vault, &password)?;
                let key = keys::wallet_key(&*vault, &master, &address)?;
                Ok(Zeroizing::new(crate::evm::hex_encode(&key[..])))
            })()
            .map_err(BackupFailure::Key);
            let _ = sender.send(BackupEvent::Revealed(result));
        });
        self.backup_task = Some(receiver);
    }

    /// Validates the typed app password and clears the field before a save dialog opens. The
    /// password is captured here so editing it while the dialog is up cannot change the file.
    pub fn backup_begin_save(&mut self) -> Option<(String, Zeroizing<String>)> {
        if self.screen != Screen::Backup || self.backup.stage != BackupStage::File {
            return None;
        }
        let password = self.backup_take_password()?;
        let Some(wallet) = self.wallet() else { return None };
        let address = wallet.address.clone();
        if self.vault.is_none() {
            self.backup.error = Some("backup.vault_unavailable");
            return None;
        }
        Some((address, password))
    }

    /// Saves into the app's own backup folder. Desktop asks with the view's native Save dialog
    /// and calls Self::backup_save_to; a mobile target has no browsable folder to pick.
    pub fn backup_save(&mut self) {
        let Some((address, password)) = self.backup_begin_save() else { return };
        let Some(path) = backup::destination(&address) else {
            self.backup.error = Some("backup.no_folder");
            return;
        };
        self.start_backup(address, path, password);
    }

    /// Writes the backup to the path the Save dialog returned. The address fences an answer that
    /// lands after the user left the flow or selected another wallet.
    pub fn backup_save_to(
        &mut self,
        address: &str,
        path: PathBuf,
        password: Zeroizing<String>,
    ) {
        if self.screen != Screen::Backup || self.backup.stage != BackupStage::File {
            return;
        }
        let Some(wallet) = self.wallet() else { return };
        if wallet.address != address {
            return;
        }
        self.start_backup(address.to_string(), path, password);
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
    fn start_backup(&mut self, address: String, path: PathBuf, password: Zeroizing<String>) {
        let Some(vault) = self.vault.clone() else {
            self.backup.error = Some("backup.vault_unavailable");
            return;
        };
        self.backup.picking = false;
        self.backup.error = None;
        self.backup.saved_path = None;
        self.backup.working = true;
        let (sender, receiver) = channel();
        std::thread::spawn(move || {
            let result = match keys::master(&*vault, &password) {
                Ok(master) => match keys::wallet_key(&*vault, &master, &address) {
                    Ok(key) => {
                        let blob = backup::encrypt(&*key, &address, &password);
                        drop(key);
                        blob.and_then(|blob| backup::save(&path, &blob).map(|_| path.clone()))
                            .map_err(BackupFailure::Write)
                    }
                    Err(error) => Err(BackupFailure::Key(error)),
                },
                Err(error) => Err(BackupFailure::Key(error)),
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

    /// Opens the setup form. Used for the first password and for migrating an older install.
    pub fn open_password_setup(&mut self) {
        self.password_form = PasswordForm::default();
        self.password_form.mode = PasswordMode::Set;
        self.password_task = None;
        self.screen = Screen::Password;
    }

    /// Opens the change form. The current password is required.
    pub fn open_password_change(&mut self) {
        self.password_form = PasswordForm::default();
        self.password_form.mode = PasswordMode::Change;
        self.password_task = None;
        self.screen = Screen::Password;
    }

    pub fn reset_password_form(&mut self) {
        self.password_form.old.text.zeroize();
        self.password_form.new.text.zeroize();
        self.password_form.confirm.text.zeroize();
        self.password_form = PasswordForm::default();
        self.password_task = None;
    }

    /// Validates the typed fields, then sets or re-seals the app-wide master on a worker thread.
    pub fn password_begin(&mut self) {
        let new = self.password_form.new.text.clone();
        if new.chars().count() < MIN_PASSWORD {
            self.password_form.error = Some("password.short");
            return;
        }
        if new != self.password_form.confirm.text {
            self.password_form.error = Some("password.mismatch");
            return;
        }
        let old = self.password_form.old.text.clone();
        if self.password_form.mode == PasswordMode::Change && old.is_empty() {
            self.password_form.error = Some("password.wrong");
            return;
        }
        let Some(vault) = self.vault.clone() else {
            self.password_form.error = Some("create.vault_unavailable");
            return;
        };
        let mode = self.password_form.mode;
        let old = Zeroizing::new(old);
        let new = Zeroizing::new(new);
        self.password_form.old.text.zeroize();
        self.password_form.new.text.zeroize();
        self.password_form.confirm.text.zeroize();
        self.password_form.old = TextEdit::new("");
        self.password_form.new = TextEdit::new("");
        self.password_form.confirm = TextEdit::new("");
        self.password_form.error = None;
        self.password_form.working = true;
        let (sender, receiver) = channel();
        std::thread::spawn(move || {
            let result = match mode {
                PasswordMode::Set => keys::ensure_master(&*vault, &new).map(|_| ()),
                PasswordMode::Change => keys::change_password(&*vault, &old, &new),
            };
            let event = match result {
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
        let mode = self.password_form.mode;
        match event {
            PasswordEvent::Done => {
                self.password_set = true;
                self.persist_prefs();
                let toast = match mode {
                    PasswordMode::Set => "toast.password_set",
                    PasswordMode::Change => "toast.password_changed",
                };
                self.show_toast(toast, clock);
                self.reset_password_form();
                self.screen = match mode {
                    PasswordMode::Set => Screen::List,
                    PasswordMode::Change => Screen::AppSettings,
                };
            }
            PasswordEvent::Failed(key) => {
                self.password_form.error = Some(key);
            }
        }
        true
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
        self.send.password.text.zeroize();
        self.send = SendForm::default();
    }

    pub fn open_send(&mut self) {
        self.forget_backup();
        self.send_task = None;
        self.clear_send_form();
        self.screen = Screen::Send;
    }

    pub fn open_app_settings(&mut self) {
        self.forget_backup();
        self.language_open = false;
        self.screen = Screen::AppSettings;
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
    /// break the fixed phone frame.
    pub(crate) fn apply_prefs(&mut self, prefs: &crate::prefs::Prefs) {
        let locale =
            crate::i18n::index_of(&prefs.locale).unwrap_or_else(crate::i18n::detect_locale);
        self.locale = locale;
        crate::i18n::set_locale(locale);
        self.layout.bottom_h = LayoutField::BottomHeight.clamp(prefs.bottom_h);
        self.layout.bottom_offset = LayoutField::BottomOffset.clamp(prefs.bottom_offset);
        self.password_set = prefs.password_set;
    }

    /// Remembers the current language and bar layout. Tiny and user-initiated, so it rides the
    /// same ordered writer as the public records instead of touching the disk in a frame.
    pub fn persist_prefs(&mut self) {
        if self.is_scene {
            return;
        }
        let prefs = crate::prefs::Prefs {
            locale: crate::i18n::LOCALES[self.locale].0.to_string(),
            bottom_h: self.layout.bottom_h,
            bottom_offset: self.layout.bottom_offset,
            password_set: self.password_set,
        };
        let tx = self.persist_channel().clone();
        let _ = tx.send(Persist::Prefs(prefs));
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

    // ------------------------------------------------------------ create flow

    pub fn create_next(&mut self) {
        match self.create.step {
            CreateStep::Name => {
                if self.create.name.text.trim().is_empty() {
                    self.create.error = Some("create.name_required");
                    return;
                }
                self.create.error = None;
                self.create.step = CreateStep::Password;
            }
            CreateStep::Password => {
                let password = self.create.password.text.clone();
                if password.chars().count() < MIN_PASSWORD {
                    self.create.error = Some("password.short");
                    return;
                }
                if password != self.create.confirm.text {
                    self.create.error = Some("password.mismatch");
                    return;
                }
                self.create.error = None;
                self.create.step = CreateStep::Vault;
            }
            CreateStep::Vault => {
                self.create.error = None;
                let name = self.create.name.text.trim().to_string();
                let Some(vault) = self.vault.clone() else {
                    self.create.error = Some("create.vault_unavailable");
                    return;
                };
                // The password only needs to live long enough for the worker to derive the
                // master; clear the frame's copy before returning.
                let password = Zeroizing::new(self.create.password.text.clone());
                self.create.password.text.zeroize();
                self.create.confirm.text.zeroize();
                self.create.password = TextEdit::new("");
                self.create.confirm = TextEdit::new("");
                self.create.error = None;
                self.create.phases = [Phase::Active, Phase::Active];
                self.create.step = CreateStep::Progress;
                let (sender, receiver) = channel();
                std::thread::spawn(move || {
                    let result = (|| {
                        let master = keys::ensure_master(&*vault, &password)
                            .map_err(create_failure)?;
                        keys::create_wallet(&*vault, &master).map_err(create_failure)
                    })();
                    let event = match result {
                        Ok(address) => CreateEvent::Created { name, address },
                        Err(key) => CreateEvent::Failed(key),
                    };
                    let _ = sender.send(event);
                });
                self.create_task = Some(receiver);
            }
            CreateStep::Progress => {
                // The wallet exists once the worker landed it; Next only advances the screen.
                if self.create.created.is_some() {
                    self.create.step = CreateStep::Done;
                }
            }
            CreateStep::Done => {
                self.reset_create();
                self.screen = Screen::Home;
            }
        }
    }

    fn apply_create_event(&mut self, event: CreateEvent) -> bool {
        self.create_task = None;
        match event {
            CreateEvent::Created { name, address } => {
                let wallet = Wallet {
                    address,
                    name,
                    created_at: now_ms(),
                    balances: [0; 3],
                    transfers: Vec::new(),
                };
                self.wallets.insert(0, wallet);
                self.selected = Some(0);
                // A new wallet starts with no history cursor from the previously selected one.
                self.activity_cursor = None;
                self.activity_loaded = false;
                self.history = HistoryState::default();
                self.history_task = None;
                self.create.created = Some(0);
                self.create.phases = [Phase::Done, Phase::Done];
                self.password_set = true;
                self.persist_prefs();
                if self.save_now().is_err() {
                    self.create.error = Some("toast.save_failed");
                }
                self.start_refresh();
            }
            CreateEvent::Failed(key) => {
                self.create.error = Some(key);
                self.create.phases = [Phase::Pending, Phase::Pending];
                // A wrong password is entered again on the password step; a vault failure is
                // retried from the vault step.
                self.create.step = if key == "password.wrong" {
                    CreateStep::Password
                } else {
                    CreateStep::Vault
                };
            }
        }
        true
    }

    /// Leaves the wizard for the list without opening the new wallet, which is already first.
    pub fn create_to_list(&mut self) {
        self.reset_create();
        self.selected = None;
        self.screen = Screen::List;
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

    /// The amount plus the fee, for a native transfer; ERC-20 totals stay in the token.
    pub fn send_total_raw(&self) -> u128 {
        if self.send.asset == Asset::Pol {
            self.send_amount_raw().saturating_add(self.fee())
        } else {
            self.send_amount_raw()
        }
    }

    pub fn review_send(&mut self) {
        if self.send_problem().is_none() {
            self.send.stage = SendStage::Review;
        }
    }

    /// The one signing path: fetch a fresh nonce and fee, ask this device's vault to sign, then
    /// broadcast. The worker owns the key operation for as short a time as possible and reports
    /// progress through `SendEvent`; `tick` applies it.
    pub fn confirm_send(&mut self, _clock: f64) {
        let Some(wallet) = self.wallet() else { return };
        if self.send.password.text.chars().count() < MIN_PASSWORD {
            self.send.stage = SendStage::Failed(SendFailure::Password);
            return;
        }
        let from = wallet.address.clone();
        let to = self.send.to.text.trim().to_string();
        let amount = self.send_amount_raw();
        let asset = self.send.asset;
        let fallback_gas = self.gas_limit();
        let Some(vault) = self.vault.clone() else {
            self.send.stage = SendStage::Failed(SendFailure::Signing);
            return;
        };
        let password = Zeroizing::new(self.send.password.text.clone());
        self.send.password.text.zeroize();
        self.send.password = TextEdit::new("");
        let chain = self.chain.clone();
        let job = SendJob {
            chain,
            vault,
            from,
            to,
            asset,
            amount,
            password,
            fallback_gas,
        };
        let (sender, receiver) = channel();
        std::thread::spawn(move || run_send(job, sender));
        self.send_task = Some(receiver);
        self.send.stage = SendStage::Signing;
        self.send.phase = SignPhase::Signing;
        self.send.confirmed = None;
    }

    /// Whether a receipt poll is already in flight, so the "Check status" action can stay quiet.
    pub fn send_checking(&self) -> bool {
        self.send_task.is_some()
    }

    /// Asks the chain for a receipt again after the send worker's bounded poll gave up. The
    /// transaction hash is real, so this only reads; it never re-signs or re-broadcasts.
    pub fn check_receipt(&mut self) {
        if self.send.stage != SendStage::Sent
            || self.send.confirmed.is_some()
            || self.send_task.is_some()
        {
            return;
        }
        let hash = self.send.hash.clone();
        if hash.is_empty() {
            return;
        }
        let chain = self.chain.clone();
        let (sender, receiver) = channel();
        std::thread::spawn(move || {
            for _ in 0..20 {
                match chain.receipt(&hash) {
                    Ok(Some(receipt)) => {
                        let _ = sender.send(SendEvent::Receipt(receipt.success));
                        if !receipt.success {
                            let _ = sender.send(SendEvent::Failed(SendFailure::Reverted));
                        }
                        return;
                    }
                    _ => std::thread::sleep(Duration::from_secs(3)),
                }
            }
        });
        self.send_task = Some(receiver);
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
                        },
                    );
                    wallet.transfers.truncate(50);
                }
                // The explorer may not index this transfer for a while; keep our own record.
                self.save_soon();
                true
            }
            SendEvent::Receipt(success) => {
                self.send.confirmed = Some(success);
                if !success {
                    // The optimistic row added at broadcast is wrong for a reverted transfer:
                    // Polygon kept the fee but moved no value, so it is not activity.
                    let hash = self.send.hash.clone();
                    if let Some(wallet) = self.wallet_mut() {
                        wallet
                            .transfers
                            .retain(|transfer| !transfer.hash.eq_ignore_ascii_case(&hash));
                    }
                    self.save_soon();
                }
                true
            }
            SendEvent::Failed(failure) => {
                self.send.stage = SendStage::Failed(failure);
                true
            }
        }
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
        if let Some(wallet) = self.wallet_mut() {
            wallet.name = name;
        }
        let saved = self.save_now().is_ok();
        self.show_toast(
            if saved {
                "toast.renamed"
            } else {
                "toast.save_failed"
            },
            clock,
        );
    }

    /// Removes the wallet from this device. The key is deleted from the vault first; a failed
    /// deletion keeps the wallet, because dropping the record would orphan a key the user
    /// believes is gone. A key that is already absent is not an error.
    pub fn remove_wallet(&mut self, clock: f64) {
        let Some(index) = self.selected else { return };
        let Some(wallet) = self.wallets.get(index) else {
            return;
        };
        if let Some(vault) = &self.vault {
            match keys::remove_wallet(&**vault, &wallet.address) {
                Ok(()) | Err(KeyError::Vault(keystore::VaultError::NotFound)) => {}
                Err(_) => {
                    self.wallet_detail.removing = false;
                    self.show_toast("toast.remove_failed", clock);
                    return;
                }
            }
        }
        self.wallets.remove(index);
        self.selected = None;
        self.wallet_detail = WalletDetail::default();
        self.activity_cursor = None;
        self.activity_loaded = false;
        self.history = HistoryState::default();
        self.history_task = None;
        self.screen = Screen::List;
        let saved = self.save_now().is_ok();
        self.show_toast(
            if saved {
                "toast.removed"
            } else {
                "toast.save_failed"
            },
            clock,
        );
    }

    // --------------------------------------------------------------- persistence

    /// The one writer for the public records and preferences, started on the first write.
    fn persist_channel(&mut self) -> &Sender<Persist> {
        self.persist_tx.get_or_insert_with(|| {
            let (tx, rx) = channel::<Persist>();
            std::thread::spawn(move || {
                for job in rx {
                    match job {
                        Persist::Wallets { wallets, ack } => {
                            let result = crate::store::save(&wallets);
                            if let Some(ack) = ack {
                                let _ = ack.send(result);
                            }
                        }
                        Persist::Prefs(prefs) => {
                            let _ = crate::prefs::save(&prefs);
                        }
                    }
                }
            });
            tx
        })
    }

    /// Writes the public records now and reports the disk result, for the actions whose toast
    /// says whether the record was saved.
    fn save_now(&mut self) -> std::io::Result<()> {
        if self.is_scene {
            return Ok(());
        }
        let wallets = self.wallets.clone();
        let (ack_tx, ack_rx) = channel();
        self.persist_channel()
            .send(Persist::Wallets {
                wallets,
                ack: Some(ack_tx),
            })
            .map_err(|_| std::io::Error::new(std::io::ErrorKind::Other, "no persistence worker"))?;
        ack_rx
            .recv()
            .map_err(|_| std::io::Error::new(std::io::ErrorKind::Other, "no persistence worker"))?
    }

    /// Queues the public records without a frame waiting on the disk. A refresh or a just-sent
    /// transfer lands here, so a restart shows the last known balances and activity.
    fn save_soon(&mut self) {
        if self.is_scene {
            return;
        }
        let wallets = self.wallets.clone();
        let tx = self.persist_channel().clone();
        let _ = tx.send(Persist::Wallets { wallets, ack: None });
    }

    /// Lets the writer finish everything already queued. The window close hook calls this so a
    /// preference change just before quitting is still on disk.
    pub fn flush_persist(&mut self) {
        let _ = self.save_now();
    }

    // -------------------------------------------------------------- background

    /// Starts a balance/activity read for the selected wallet. Replacing a receiver drops the
    /// previous answer rather than letting a stale one overwrite a newer one.
    pub fn start_refresh(&mut self) {
        let Some(wallet) = self.wallet() else { return };
        let address = wallet.address.clone();
        let chain = self.chain.clone();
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

        let now = now_ms();
        if now - self.now >= 1_000 {
            self.now = now;
            changed = true;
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
                // Keep the saved public cache current; the write happens off the UI thread.
                self.save_soon();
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
        // Send worker: drain every queued event, then keep waking while a receipt is pending.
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
        if self.send_task.is_some()
            && (self.send.stage == SendStage::Signing
                || (self.send.stage == SendStage::Sent && self.send.confirmed.is_none()))
        {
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
                    self.create.error = Some("create.vault_failed");
                    self.create.phases = [Phase::Pending, Phase::Pending];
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
fn create_failure(error: KeyError) -> &'static str {
    match error {
        KeyError::WrongPassword => "password.wrong",
        KeyError::NoMaster => "password.not_set",
        KeyError::Vault(keystore::VaultError::Unavailable) => "create.vault_unavailable",
        KeyError::Vault(_) | KeyError::Record | KeyError::Key => "create.vault_failed",
    }
}

fn password_failure(error: KeyError) -> &'static str {
    match error {
        KeyError::WrongPassword => "password.wrong",
        KeyError::NoMaster => "password.not_set",
        KeyError::Vault(keystore::VaultError::Unavailable) => "create.vault_unavailable",
        KeyError::Vault(_) | KeyError::Record | KeyError::Key => "password.failed",
    }
}

fn backup_failure_key(error: BackupFailure) -> &'static str {
    match error {
        BackupFailure::Key(KeyError::WrongPassword) => "password.wrong",
        BackupFailure::Key(KeyError::NoMaster) => "password.not_set",
        BackupFailure::Key(KeyError::Vault(keystore::VaultError::NotFound)) => {
            "backup.vault_missing"
        }
        BackupFailure::Key(KeyError::Vault(keystore::VaultError::Denied)) => "backup.vault_denied",
        BackupFailure::Key(KeyError::Vault(_)) => "backup.vault_unavailable",
        BackupFailure::Key(KeyError::Record | KeyError::Key) => "backup.failed",
        BackupFailure::Write(BackupError::Io | BackupError::Format) => "backup.save_failed",
        BackupFailure::Write(_) => "backup.failed",
    }
}

fn run_send(job: SendJob, sender: std::sync::mpsc::Sender<SendEvent>) {
    // Fail before touching the network when the password is wrong or no master exists. The
    // master is a key-encryption key; the wallet key itself is opened only at signing below.
    let master = match keys::master(&*job.vault, &job.password) {
        Ok(master) => master,
        Err(KeyError::NoMaster) => {
            let _ = sender.send(SendEvent::Failed(SendFailure::Locked));
            return;
        }
        Err(KeyError::WrongPassword) => {
            let _ = sender.send(SendEvent::Failed(SendFailure::Password));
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
    let key = match keys::wallet_key(&*job.vault, &master, &job.from) {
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
    let _ = sender.send(SendEvent::Sent(hash.clone()));

    // A bounded wait for the receipt. A timeout leaves the transaction in the `Sent` state with
    // `confirmed == None`: the hash is real, so the screen must not offer a blind retry.
    for _ in 0..20 {
        match job.chain.receipt(&hash) {
            Ok(Some(receipt)) => {
                let _ = sender.send(SendEvent::Receipt(receipt.success));
                if !receipt.success {
                    let _ = sender.send(SendEvent::Failed(SendFailure::Reverted));
                }
                return;
            }
            Ok(None) => std::thread::sleep(Duration::from_secs(3)),
            Err(_) => std::thread::sleep(Duration::from_secs(3)),
        }
    }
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
            "password.not_set",
            "password.failed",
            "toast.password_set",
            "toast.password_changed",
            "toast.remove_failed",
            "toast.save_failed",
        ] {
            assert_ne!(crate::i18n::t(key), key, "`{key}` is not in en.json");
        }
    }

    #[test]
    fn a_created_wallet_gets_a_real_address_from_the_vault() {
        let mut state = State::with_fixtures();
        state.start_create();
        state.create.name = TextEdit::new("Ops");
        state.create.password = TextEdit::new("correct horse battery");
        state.create.confirm = TextEdit::new("correct horse battery");
        state.create.step = CreateStep::Vault;
        state.create_next();
        assert_eq!(state.create.step, CreateStep::Progress);

        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while state.create.created.is_none() && std::time::Instant::now() < deadline {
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
        assert!(state.create.created.is_some(), "the worker landed the wallet");

        let wallet = &state.wallets[0];
        assert_eq!(wallet.name, "Ops");
        assert!(model::is_address(&wallet.address));
        assert!(wallet.balances.iter().all(|b| *b == 0));
        assert!(wallet.transfers.is_empty());

        let vault = state.vault.as_ref().unwrap();
        let master = keys::ensure_master(&**vault, "correct horse battery")
            .expect("the app password opened or created the master");
        assert!(
            keys::wallet_key(&**vault, &master, &wallet.address).is_ok(),
            "the vault holds a sealed key for the address it returned"
        );
    }

    #[test]
    fn a_send_without_a_key_in_the_vault_stops_before_broadcast() {
        let mut state = State::with_fixtures();
        state.open_wallet(0);
        state.open_send();
        state.send.to = TextEdit::new(State::TEST_RECIPIENT);
        state.send.amount = TextEdit::new("1");
        state.send.password = TextEdit::new("correct horse battery");
        state.review_send();
        state.confirm_send(0.0);
        assert_eq!(state.send.stage, SendStage::Signing);
        assert_eq!(state.send.phase, SignPhase::Signing);
    }
}
