use super::{Wallet, Screen, State, BackupForm, HistoryState, WalletDetail};

/// The list's one ordering: the saved manual rank, then the address so equal ranks still have
/// a stable order (a row written before ranks existed decodes with rank `0`).
pub(super) fn wallet_order(a: &Wallet, b: &Wallet) -> std::cmp::Ordering {
    a.order.cmp(&b.order).then_with(|| a.address.cmp(&b.address))
}

impl State {
    /// 底部菜单「钱包」的入口：回到钱包列表首页。列表回到浏览状态，排序只在编辑时显示。
    pub fn show_wallet_list(&mut self) {
        self.scan.stop();
        self.forget_backup();
        self.list_edit = false;
        self.screen = Screen::List;
        self.forget_visible_cards();
    }

    /// The edit button: browsing and reordering are two modes. Only the reorder mode draws the
    /// drag grip and the move-to-top shortcut, and only it makes a card draggable.
    pub fn toggle_list_edit(&mut self) {
        self.list_edit = !self.list_edit;
    }

    /// The search box's clear button: back to every wallet, with the caret left where it was so
    /// the user can start another query without tapping the field again. `TextEdit::clear` keeps
    /// focus and drops the history, which is what a cleared field should offer.
    pub fn clear_search(&mut self) {
        self.search.clear();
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
    pub(super) fn sort_wallets(&mut self) {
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

    pub(super) fn wallet_index(&self, address: &str) -> Option<usize> {
        self.wallets
            .iter()
            .position(|wallet| wallet.address.eq_ignore_ascii_case(address))
    }

    /// The rank a new wallet takes so it appears at the top of the list immediately, like the
    /// old `insert(0)` did; the next drag or shortcut rewrites its rank with everyone else's.
    pub(super) fn front_order(&self) -> i64 {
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

    pub(super) fn request_order_saves(&mut self, before: &[(String, i64)]) {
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

}
