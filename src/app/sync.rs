use super::{TryRecvError, channel, State, RefreshResult};

impl State {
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

}

impl State {
    pub(super) fn drain_refresh(&mut self, clock: f64, tx: &mut rune::Tx) -> bool {
        let mut changed = false;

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
            let snapshot_applied = match result.snapshot {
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
            if snapshot_applied || activity_updated {
                // Keep the saved profile current; the write happens off the UI thread.
                self.save_wallet_soon(&result.address);
            }
            changed |= snapshot_applied || activity_updated;
        } else if !refresh_connected {
            self.refresh = None;
            self.syncing = false;
            self.sync_failed = true;
            changed = true;
        }
        if self.refresh.is_some() {
            tx.wake_at(clock + 0.2);
        }
        changed
    }

    pub(super) fn drain_history(&mut self, clock: f64, tx: &mut rune::Tx) -> bool {
        let mut changed = false;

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
        changed
    }
}

impl State {
    pub(super) fn drain_receipts(&mut self, clock: f64, tx: &mut rune::Tx) -> bool {
        let mut changed = false;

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
        changed
    }
}
