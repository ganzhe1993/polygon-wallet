use super::*;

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

impl State {
    /// No password has been set yet: the setup gate will ask for one. Only reachable on a
    /// platform without a callable system lock, so this never bypasses an available gate.
    pub fn continue_to_setup(&mut self) {
        self.finish_unlock();
    }

    /// Runs after the lock passes: the vault check and the setup decision. No network, so a
    /// headless scene run is unaffected.
    pub(super) fn check_setup(&mut self) {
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
    pub(super) fn resume_setup(&mut self, password: Zeroizing<String>) {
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
    pub(super) fn ensure_generated_password(&mut self) {
        if self.setup.mode == SetupPassword::Generated && self.setup.password.is_empty() {
            self.refresh_generated_password();
        }
    }

    pub(super) fn refresh_generated_password(&mut self) {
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
    pub(super) fn attach_remote(&mut self) -> bool {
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

    pub(super) fn apply_load_event(&mut self, event: LoadEvent) -> bool {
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

    pub(super) fn setup_begin(&mut self) {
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

    pub(super) fn apply_setup_event(&mut self, event: SetupEvent) -> bool {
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
    pub(super) fn clear_setup(&mut self) {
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

}
