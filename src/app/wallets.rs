use super::{TextEdit, Zeroizing, keys, Screen, State, HistoryState};
use zeroize::Zeroize;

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

impl State {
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

    pub(super) fn clear_remove_password(&mut self) {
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

}
