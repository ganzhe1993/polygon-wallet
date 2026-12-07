use super::{
    drain_all, PathBuf, channel, Zeroizing, gate, keys, KeyError, keystore, Screen, State,
    cloud_failure,
};
use crate::backup;
use crate::backup::BackupError;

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
    /// The stage the system gate is unlocking for. `Some` while that check is in flight.
    pub pending: Option<BackupStage>,
    /// The asynchronous UI prompt (Android) has been requested and has not answered yet.
    pub prompt_open: bool,
    /// The flow needs an asynchronous request; `tick` issues it once, from the frame's Tx.
    pub prompt_wanted: bool,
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
            pending: None,
            prompt_open: false,
            prompt_wanted: false,
        }
    }
}

/// What the backup worker reports back to `tick`.
pub enum BackupEvent {
    /// The system gate answered for the stage in `pending`.
    Authorized(Result<(), gate::GateError>),
    Revealed(Result<Zeroizing<String>, BackupFailure>),
    Saved(Result<PathBuf, BackupFailure>),
}

/// A backup/QR operation can fail while opening the sealed key or while writing the file.
pub enum BackupFailure {
    Key(KeyError),
    Write(BackupError),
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

impl State {
    /// Forgets any exported key or typed app password. Called by every navigation path out
    /// of the backup screen; the QR is never left behind in `State`.
    pub(super) fn forget_backup(&mut self) {
        if self.backup.secret.is_some()
            || self.backup_task.is_some()
            || self.backup.pending.is_some()
            || self.backup.prompt_open
        {
            self.clear_backup_fields();
            self.backup = BackupForm::default();
            self.backup_task = None;
            self.backup.working = false;
        }
    }

    /// Clears the exported key in place, then replaces the buffer.
    pub(super) fn clear_backup_fields(&mut self) {
        self.backup.secret = None;
    }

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
                self.backup.pending = None;
                self.backup.prompt_open = false;
                self.backup.prompt_wanted = false;
                self.backup.stage = BackupStage::Options;
            }
        }
    }

    /// Opens the QR page, once the operating system has confirmed who is present. Both backup
    /// methods leave the vault — this one with the raw key on screen — so an unlocked window
    /// alone is not enough, exactly as it is not enough to sign a transfer.
    pub fn backup_open_qr(&mut self) {
        self.request_backup_access(BackupStage::Qr);
    }

    /// Opens the encrypted-file page, behind the same system check: the file is a portable copy
    /// that any compatible wallet can import, so it is worth the same confirmation as the QR.
    pub fn backup_open_file(&mut self) {
        self.request_backup_access(BackupStage::File);
    }

    /// Asks the platform gate before a key-export page is drawn. A target with no callable
    /// system gate was already gated by the app password at launch and goes straight through;
    /// a scene is a fixture and must never raise a prompt.
    fn request_backup_access(&mut self, target: BackupStage) {
        if self.backup.stage != BackupStage::Options
            || self.backup.pending.is_some()
            || self.backup_task.is_some()
            || self.backup.picking
        {
            return;
        }
        self.backup.error = None;
        if !self.live() {
            self.enter_backup_stage(target);
            return;
        }
        self.backup.pending = Some(target);
        if self.gate.requests_from_ui() {
            // Android's prompt belongs to the activity: drain_backup asks for it with the Tx.
            self.backup.prompt_wanted = true;
            return;
        }
        let gate = self.gate.clone();
        let (sender, receiver) = channel();
        std::thread::spawn(move || {
            // Windows Hello, Touch ID and the Linux prompts block, so they run here rather
            // than in the frame that drew the card.
            let answer = match gate.status() {
                gate::GateStatus::Ready => gate.unlock(),
                // An enrolled method that will not run is not a reason to open the key.
                gate::GateStatus::NeedsSetup => Err(gate::GateError::Unavailable),
                gate::GateStatus::Unsupported => Ok(()),
            };
            let _ = sender.send(BackupEvent::Authorized(answer));
        });
        self.backup_task = Some(receiver);
    }

    /// Draws the page the gate has cleared. The QR reads the key in the same step: the gate
    /// has just confirmed who is present, so a second "unlock" button would only ask again.
    fn enter_backup_stage(&mut self, target: BackupStage) {
        self.backup.pending = None;
        self.backup.prompt_open = false;
        self.backup.prompt_wanted = false;
        self.backup.error = None;
        self.backup.saved_path = None;
        self.backup.working = false;
        self.backup.picking = false;
        self.backup.secret = None;
        match target {
            BackupStage::Qr => {
                self.backup.stage = BackupStage::Qr;
                self.backup_show_qr();
            }
            BackupStage::File => self.backup.stage = BackupStage::File,
            // Only the two key-export pages are gated; the warning and options are not.
            BackupStage::Warning | BackupStage::Options => {}
        }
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

    /// Marks the native Save dialog as open, so a second tap cannot ask for a second dialog.
    pub fn begin_backup_pick(&mut self) {
        self.backup.picking = true;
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
    pub(super) fn start_backup(&mut self, address: String, path: PathBuf) {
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
                        let blob = backup::encrypt(&key, &address, &password);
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

    pub(super) fn apply_backup_event(&mut self, event: BackupEvent) -> bool {
        self.backup_task = None;
        self.backup.working = false;
        match event {
            BackupEvent::Authorized(Ok(())) => {
                if let Some(target) = self.backup.pending.take() {
                    self.enter_backup_stage(target);
                }
            }
            BackupEvent::Authorized(Err(_)) => {
                self.backup.pending = None;
                self.backup.error = Some("backup.gate_denied");
            }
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

    /// Applies the asynchronous prompt's answer (Android). A request whose flow moved on is
    /// ignored, so leaving the screen mid-prompt cannot open a page afterwards.
    pub(super) fn apply_backup_presence(&mut self, result: rune::UserPresenceResult) {
        self.backup.prompt_open = false;
        let Some(target) = self.backup.pending else { return };
        match result {
            Ok(()) => self.enter_backup_stage(target),
            Err(_) => {
                self.backup.pending = None;
                self.backup.error = Some("backup.gate_denied");
            }
        }
    }

}

impl State {
    pub(super) fn drain_backup(&mut self, clock: f64, tx: &mut rune::Tx) -> bool {
        let mut changed = false;

        // The asynchronous prompt (Android) is issued from here: the frame's Tx is the only
        // route to the activity that owns it.
        if self.backup.prompt_wanted && !self.backup.prompt_open {
            self.backup.prompt_wanted = false;
            self.backup.prompt_open = true;
            let reason = crate::i18n::t("backup.presence_reason").to_string();
            tx.request_user_presence(
                rune::UserPresenceOptions::new(reason),
                |state: &mut State, result, _tx| state.apply_backup_presence(result),
            );
            changed = true;
        }

        // Backup worker: one gate check, one reveal or one encrypted file write at a time.
        let (events, connected) = drain_all(&mut self.backup_task);
        let had_event = !events.is_empty();
        if !connected {
            // Drop the dead receiver before the event runs: the gate's answer starts the QR
            // page's key read, which must own the slot afterwards. The sender dropping after
            // its last message is normal; only a channel that closed with no answer at all is
            // a failed worker, and a gate check that died this way must not leave the options
            // page waiting forever.
            self.backup_task = None;
        }
        for event in events {
            changed |= self.apply_backup_event(event);
        }
        if !connected && !had_event {
            self.backup.working = false;
            self.backup.pending = None;
            self.backup.error = Some("backup.failed");
            changed = true;
        }
        if self.backup_task.is_some() {
            tx.wake_at(clock + 0.2);
        }
        changed
    }
}
