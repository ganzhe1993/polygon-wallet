use super::{
    TryRecvError, channel, TextEdit, Zeroizing, keys, KeyError, VaultError, MIN_PASSWORD,
    Screen, State, cloud_failure,
};
use zeroize::Zeroize;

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

/// The setup/change-password worker.
pub enum PasswordEvent {
    Done,
    Failed(&'static str),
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

impl State {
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
    pub(super) fn refresh_new_password(&mut self) -> bool {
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

    pub(super) fn apply_password_event(&mut self, event: PasswordEvent, clock: f64) -> bool {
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

}

impl State {
    pub(super) fn drain_password(&mut self, clock: f64, tx: &mut rune::Tx) -> bool {
        let mut changed = false;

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
        changed
    }
}
