use super::{
    channel, ActivityCursor, ActivityPage, ChainError, Snapshot, Transfer, Screen, State,
};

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

impl State {
    pub fn open_receive(&mut self) {
        self.screen = Screen::Receive;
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

}
