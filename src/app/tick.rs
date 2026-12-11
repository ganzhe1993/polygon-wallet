use super::{Screen, State, now_ms};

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
        changed |= self.drain_card_balances(clock, tx);
        self.refresh_visible_cards(clock, tx);
        changed |= self.drain_history(clock, tx);
        changed |= self.drain_setup(clock, tx);
        changed |= self.drain_load(clock, tx);
        changed |= self.drain_persist(clock);
        changed |= self.drain_settings(clock, tx);
        changed |= self.drain_send(clock, tx);
        changed |= self.drain_receipts(clock, tx);
        changed |= self.drain_create(clock, tx);
        changed |= self.drain_password(clock, tx);
        changed |= self.drain_backup(clock, tx);
        self.announce_toast(tx);

        changed
    }

    /// Speaks the toast once through the accessibility announcer. `tx.announce` rather than the
    /// toast's own live region is what reaches a reader while a modal is open: the modal prunes
    /// everything outside it from the tree, including this floating layer. Nothing visual
    /// changes, so this never reports a frame.
    fn announce_toast(&mut self, tx: &mut rune::Tx) {
        if self.toast_announced {
            return;
        }
        let Some(key) = self.toast else {
            return;
        };
        tx.announce(crate::i18n::t(key), rune::LiveRegion::Polite);
        self.toast_announced = true;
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
        let now = if self.live() { now_ms() } else { self.now };
        if now - self.now >= 1_000 {
            self.now = now;
            true
        } else {
            false
        }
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
}
