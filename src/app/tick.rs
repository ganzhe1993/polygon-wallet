use super::*;
use crate::scan::{self, ScanEvent};

impl State {
    /// Moves time forward: relative labels, the toast, the refresh and send workers. Returns true
    /// only when something visible changed, and asks for a wake only while work is pending, so
    /// an idle window draws nothing.
    pub fn tick(&mut self, clock: f64, tx: &mut rune::Tx) -> bool {
        let mut changed = false;

        self.restore_window(tx);
        changed |= self.age_clock();
        changed |= self.drain_lock(clock, tx);
        self.wake_relative_times(clock, tx);
        changed |= self.drain_toast(clock, tx);
        changed |= self.drain_scan(clock, tx);
        changed |= self.drain_refresh(clock, tx);
        changed |= self.drain_history(clock, tx);
        changed |= self.drain_setup(clock, tx);
        changed |= self.drain_load(clock, tx);
        changed |= self.drain_persist(clock);
        changed |= self.drain_send(clock, tx);
        changed |= self.drain_receipts(clock, tx);
        changed |= self.drain_create(clock, tx);
        changed |= self.drain_password(clock, tx);
        changed |= self.drain_backup(clock, tx);

        changed
    }

    pub(super) fn restore_window(&mut self, tx: &mut rune::Tx) {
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
    }

    pub(super) fn age_clock(&mut self) -> bool {
        // A scene is a fixture: it starts from a fixed instant and must not age while it is
        // drawn, or the same snapshot would print a different relative time (and tx detail
        // date) on every run. Live windows keep following the wall clock.
        let now = if self.is_scene { self.now } else { now_ms() };
        if now - self.now >= 1_000 {
            self.now = now;
            true
        } else {
            false
        }
    }

    pub(super) fn drain_lock(&mut self, clock: f64, tx: &mut rune::Tx) -> bool {
        let mut changed = false;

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
        changed
    }

    pub(super) fn wake_relative_times(&self, clock: f64, tx: &mut rune::Tx) {
        if matches!(self.screen, Screen::List | Screen::Home | Screen::History) {
            // "3 minutes ago" ages on its own; one wake a minute keeps it honest without a loop.
            tx.wake_at(clock + 60.0);
        }
    }

    pub(super) fn drain_toast(&mut self, clock: f64, tx: &mut rune::Tx) -> bool {
        let mut changed = false;

        if self.toast.is_some() {
            if clock >= self.toast_until {
                self.toast = None;
                changed = true;
            } else {
                tx.wake_at(self.toast_until);
            }
        }
        changed
    }

    pub(super) fn drain_scan(&mut self, clock: f64, tx: &mut rune::Tx) -> bool {
        let mut changed = false;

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
        changed
    }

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

    pub(super) fn drain_setup(&mut self, clock: f64, tx: &mut rune::Tx) -> bool {
        let mut changed = false;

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
        changed
    }

    pub(super) fn drain_load(&mut self, clock: f64, tx: &mut rune::Tx) -> bool {
        let mut changed = false;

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
        changed
    }

    pub(super) fn drain_persist(&mut self, clock: f64) -> bool {
        let mut changed = false;

        // Background profile writes report only their failures.
        let persist_failed = self
            .persist_report
            .as_ref()
            .is_some_and(|reports| reports.try_iter().count() > 0);
        if persist_failed {
            self.show_toast("toast.cloud_failed", clock);
            changed = true;
        }
        changed
    }

    pub(super) fn drain_send(&mut self, clock: f64, tx: &mut rune::Tx) -> bool {
        let mut changed = false;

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
        changed
    }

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

    pub(super) fn drain_create(&mut self, clock: f64, tx: &mut rune::Tx) -> bool {
        let mut changed = false;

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
        changed
    }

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

    pub(super) fn drain_backup(&mut self, clock: f64, tx: &mut rune::Tx) -> bool {
        let mut changed = false;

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
