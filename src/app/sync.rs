use std::collections::BTreeSet;
use std::sync::mpsc::Receiver;

use rune::Tx;

use super::{Asset, RefreshResult, Screen, State, TryRecvError, channel};

/// How many cards one balance request covers. A card needs two `eth_call`s, so a batch of four
/// is eight calls: small enough that a refused batch costs four rows, large enough that a whole
/// screen is two or three requests instead of one per card.
const CARD_CHUNK: usize = 4;
/// How many batches may be in flight at once. A screen is two or three chunks, which the
/// endpoint rotation spreads over different nodes; three also keeps a fast scroll from opening
/// a thread per card.
const CARD_TASKS: usize = 3;
/// How long a card's balance counts as fresh. Scrolling back within it does not ask again.
const CARD_TTL: f64 = 20.0;
/// How long the scroll has to rest before a report becomes a request. A fling crosses dozens
/// of cards in a second; reading each one as it passes spends a request per card for numbers
/// nobody ever sees.
const CARD_REST: f64 = 0.2;
/// How often a card that stays on screen is read again. The list is the one live surface in the
/// app: without this, a number the user keeps looking at would never move. One wake a minute,
/// and a wake that changes nothing draws nothing.
const CARD_AGAIN: f64 = 60.0;

/// One balance batch in flight: the addresses it covers, in order, and the worker's answer,
/// one entry per address.
pub(super) struct CardBatch {
    addresses: Vec<String>,
    result: Receiver<Vec<Option<[u128; 2]>>>,
}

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
    /// One card's on-screen report, from `El::on_visible`. Balances are read for the cards the
    /// user can see, so a long list costs nothing until it is scrolled to.
    pub fn card_visible(&mut self, address: &str, on: bool, tx: &mut Tx) {
        if !on {
            self.card_visible.remove(address);
            return;
        }
        self.card_visible.insert(address.to_string());
        // Every report is worth a pass, even for an address the set already holds: a card that
        // was filtered away leaves its address behind, so coming back must ask again rather
        // than trust the entry it left.
        self.card_dirty = true;
        self.card_rest = tx.clock() + CARD_REST;
        // Which cards are on screen is not drawn: nothing needs a new frame, only the poll
        // that turns the report into requests.
        tx.live_only();
        tx.request_poll();
    }

    /// Forgets which cards were on screen, so the next visit starts from the reports the view
    /// makes then instead of the ones the last visit left behind.
    ///
    /// The freshness stamps stay: looking at Settings and coming straight back is not a reason
    /// to re-read numbers that are seconds old, and the window lets go on its own. The periodic
    /// deadline stays for the same reason: an overdue one reads the screen on the way back.
    pub(super) fn forget_visible_cards(&mut self) {
        self.card_visible.clear();
        self.card_dirty = false;
        self.card_rest = 0.0;
    }

    /// Starts the balance read for every card on screen, in batches of [`CARD_CHUNK`]. Called
    /// from `tick`, because the report above only records an address; deciding what it means
    /// (a chunk to request, a card that is already fresh) belongs here.
    pub(super) fn refresh_visible_cards(&mut self, clock: f64, tx: &mut Tx) {
        // Off the list the cards are unloaded, and an unmounted element never reports `false`.
        // Starting clean keeps the next visit honest: a wallet that was on screen before is
        // asked for again instead of keeping a number nobody has re-read.
        if self.screen != Screen::List {
            self.forget_visible_cards();
            return;
        }
        if !self.live() || self.card_visible.is_empty() {
            return;
        }
        // A new on-screen report is the usual reason to look; the once-a-minute deadline is
        // the other, so a card the user keeps looking at is not stale forever. The deadline is
        // armed once and stays in Rune's wake list until it fires, so this pass can skip it.
        if !self.card_dirty && clock < self.card_wake {
            return;
        }
        // Wait for the scroll to rest: a fling reports card after card, and only the screen
        // the user stopped on is worth a request.
        if clock < self.card_rest {
            // Keep the report pending: the wake below re-runs `tick` once the scroll has rested.
            tx.wake_at(self.card_rest);
            return;
        }
        self.card_dirty = false;
        // A card a search or an edit unmounted also never reports `false`, so cut the report
        // down to what the view draws this frame before asking for anything. With no query the
        // view draws every wallet, so there is nothing to cut and nothing to walk per frame.
        let query = self.search.text.trim().to_string();
        if !query.is_empty() {
            let rendered: BTreeSet<&str> = self
                .wallets
                .iter()
                .filter(|wallet| wallet.matches(&query))
                .map(|wallet| wallet.address.as_str())
                .collect();
            self.card_visible.retain(|address| rendered.contains(address.as_str()));
        }
        if self.card_visible.is_empty() {
            return;
        }
        // The saved order, so the rows near the top of the list are the ones that land first.
        let wanted: Vec<String> = self
            .wallets
            .iter()
            .filter(|wallet| self.card_visible.contains(&wallet.address))
            .filter(|wallet| !self.card_busy(&wallet.address))
            .filter(|wallet| {
                let asked = self
                    .card_fresh
                    .get(&wallet.address)
                    .copied()
                    .unwrap_or(f64::NEG_INFINITY);
                clock - asked >= CARD_TTL
            })
            .map(|wallet| wallet.address.clone())
            .collect();
        for chunk in wanted.chunks(CARD_CHUNK) {
            let chunk = chunk.to_vec();
            if self.card_tasks.len() < CARD_TASKS {
                self.start_card_batch(chunk, clock);
            } else {
                self.card_queue.push_back(chunk);
            }
        }
        // The next periodic look, whether or not this pass had anything to ask for: the list
        // never keeps a frame alive, a wake is all it costs.
        self.card_wake = clock + CARD_AGAIN;
        tx.wake_at(self.card_wake);
        if !self.card_tasks.is_empty() {
            // The answer arrives on a worker thread: poll for it instead of blocking a frame.
            tx.wake_at(clock + 0.2);
        }
    }

    /// Whether this address already has a read in flight or waiting for a slot.
    fn card_busy(&self, address: &str) -> bool {
        self.card_tasks.iter().any(|batch| {
            batch
                .addresses
                .iter()
                .any(|known| known.eq_ignore_ascii_case(address))
        }) || self
            .card_queue
            .iter()
            .any(|chunk| chunk.iter().any(|known| known.eq_ignore_ascii_case(address)))
    }

    /// Hands one batch to a worker thread. The clock is recorded here rather than when the
    /// answer lands, so a request that never comes back still ages out of the freshness window
    /// instead of being retried on every frame.
    fn start_card_batch(&mut self, addresses: Vec<String>, clock: f64) {
        for address in &addresses {
            self.card_fresh.insert(address.clone(), clock);
        }
        let chain = self.chain.clone();
        let batch = addresses.clone();
        let (sender, result) = channel();
        std::thread::spawn(move || {
            let _ = sender.send(chain.token_balances(&batch));
        });
        self.card_tasks.push(CardBatch { addresses, result });
    }

    pub(super) fn drain_card_balances(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let mut changed = false;
        let mut answers = Vec::new();
        self.card_tasks.retain_mut(|batch| match batch.result.try_recv() {
            Ok(values) => {
                answers.push((batch.addresses.clone(), values));
                false
            }
            Err(TryRecvError::Empty) => true,
            Err(TryRecvError::Disconnected) => false,
        });
        for (addresses, values) in answers {
            for (address, value) in addresses.iter().zip(values) {
                // A failed read keeps the number already on screen, which is what a syncing
                // list should show: the last answer, not a zero pretending to be a balance.
                let Some([usdt, usdc]) = value else { continue };
                let usdt_at = Asset::Usdt.index();
                let usdc_at = Asset::Usdc.index();
                let wallet = self
                    .wallets
                    .iter_mut()
                    .find(|wallet| wallet.address.eq_ignore_ascii_case(address));
                if let Some(wallet) = wallet
                    && (wallet.balances[usdt_at] != usdt || wallet.balances[usdc_at] != usdc)
                {
                    wallet.balances[usdt_at] = usdt;
                    wallet.balances[usdc_at] = usdc;
                    changed = true;
                }
            }
        }
        while self.card_tasks.len() < CARD_TASKS {
            let Some(mut chunk) = self.card_queue.pop_front() else {
                break;
            };
            // A card that scrolled away while its batch waited is no longer worth a request.
            chunk.retain(|address| self.card_visible.contains(address));
            if chunk.is_empty() {
                continue;
            }
            self.start_card_batch(chunk, clock);
        }
        if !self.card_tasks.is_empty() || !self.card_queue.is_empty() {
            tx.wake_at(clock + 0.2);
        }
        changed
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
