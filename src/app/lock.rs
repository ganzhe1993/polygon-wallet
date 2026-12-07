use super::{TryRecvError, channel, TextEdit, gate, keys, State};
use zeroize::Zeroize;

/// The launch lock. The system gate runs before any wallet screen is drawn; when the platform
/// has no callable method, the typed app password takes its place.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LockStage {
    /// The status check and the system prompt are running on a worker thread.
    Checking,
    /// A method is enrolled, but the last prompt was cancelled or failed.
    Denied,
    /// The platform has the capability but nothing is enrolled.
    NeedsSetup,
    /// No platform gate; the lock screen asks for the app password.
    Unsupported,
    /// Passed. The setup/list decision runs next.
    Unlocked,
}

pub struct LockState {
    pub stage: LockStage,
    /// The fallback field. Cleared and overwritten on every route out.
    pub password: TextEdit,
    pub error: Option<&'static str>,
    /// Whether the vault already holds an app password. Read once at launch so the view stays
    /// pure; updated only by the setup path (which unlocks before it runs).
    pub has_password: bool,
    /// The asynchronous UI prompt (Android) has been requested and has not answered yet.
    pub prompt_open: bool,
    /// The lock needs an asynchronous request; tick issues it once, from the frame's Tx.
    pub prompt_wanted: bool,
}

impl Default for LockState {
    fn default() -> Self {
        Self {
            stage: LockStage::Checking,
            password: TextEdit::new(""),
            error: None,
            has_password: false,
            prompt_open: false,
            prompt_wanted: false,
        }
    }
}

/// What the gate worker reports to the tick.
pub(super) enum LockEvent {
    Granted,
    Denied,
    Unavailable,
    NeedsSetup,
    Unsupported,
}

impl State {
    /// Whether the lock is still in front of the wallet. The view draws the lock whenever this is
    /// true, before it looks at `ready`, so no screen can be reached around it.
    pub fn locked(&self) -> bool {
        self.lock.stage != LockStage::Unlocked
    }

    /// The first thing a normal launch does, from `on_ready`: ask the platform gate. A scene and
    /// the test build skip it; the lock screen's Retry uses `retry_unlock`.
    pub fn begin_unlock(&mut self) {
        if !self.live() || !self.locked() {
            return;
        }
        if self.lock_task.is_some() || self.lock.prompt_open || self.lock.prompt_wanted {
            return;
        }
        self.lock.stage = LockStage::Checking;
        self.lock.error = None;
        self.start_gate();
    }

    /// Asks again after a cancel or a failed attempt. Does nothing while a prompt is in flight.
    pub fn retry_unlock(&mut self) {
        if self.lock_task.is_some() || self.lock.prompt_open || self.lock.prompt_wanted {
            return;
        }
        self.lock.stage = LockStage::Checking;
        self.lock.error = None;
        self.start_gate();
    }

    /// Picks the platform's shape: a blocking worker, or an asynchronous UI prompt that
    /// drain_lock requests from the frame's Tx.
    fn start_gate(&mut self) {
        if self.gate.requests_from_ui() {
            self.lock.prompt_wanted = true;
        } else {
            self.spawn_gate();
        }
    }

    /// Applies the asynchronous prompt's answer. Android owns the prompt, so nothing here can
    /// block; the callback runs as an action on a later frame.
    pub fn apply_user_presence(&mut self, result: rune::UserPresenceResult) {
        self.lock.prompt_open = false;
        match result {
            Ok(()) => self.finish_unlock(),
            // The capability exists but this device has no fingerprint or screen lock.
            Err(rune::UserPresenceError::NotEnrolled) => {
                self.lock.stage = LockStage::NeedsSetup;
                self.lock.error = None;
            }
            // Old API level, no hardware, or a host that cannot show the prompt: the app
            // password remains the only route in.
            Err(rune::UserPresenceError::Unavailable) => {
                self.lock.stage = LockStage::Unsupported;
                self.lock.error = None;
            }
            // Cancelled, locked out or the OS refused: stay on the lock and offer Retry.
            Err(_) => {
                self.lock.stage = LockStage::Denied;
                self.lock.error = Some("lock.denied");
            }
        }
    }

    /// Runs `status` + `unlock` off the UI thread; `tick` applies the answer.
    pub(super) fn spawn_gate(&mut self) {
        let gate = self.gate.clone();
        let (sender, receiver) = channel();
        std::thread::spawn(move || {
            let event = match gate.status() {
                gate::GateStatus::Ready => match gate.unlock() {
                    Ok(()) => LockEvent::Granted,
                    Err(gate::GateError::Denied) => LockEvent::Denied,
                    Err(gate::GateError::Unavailable) => LockEvent::Unavailable,
                },
                gate::GateStatus::NeedsSetup => LockEvent::NeedsSetup,
                gate::GateStatus::Unsupported => LockEvent::Unsupported,
            };
            let _ = sender.send(event);
        });
        self.lock_task = Some(receiver);
    }

    pub(super) fn apply_lock_event(&mut self, event: LockEvent) {
        self.lock_task = None;
        match event {
            LockEvent::Granted => self.finish_unlock(),
            LockEvent::Denied => {
                self.lock.stage = LockStage::Denied;
                self.lock.error = Some("lock.denied");
            }
            LockEvent::Unavailable => {
                self.lock.stage = LockStage::Denied;
                self.lock.error = Some("lock.unavailable");
            }
            LockEvent::NeedsSetup => {
                self.lock.stage = LockStage::NeedsSetup;
                self.lock.error = None;
            }
            LockEvent::Unsupported => {
                self.lock.stage = LockStage::Unsupported;
                self.lock.error = None;
            }
        }
    }

    /// The only route out of the lock: mark it passed, then decide setup vs. list and start the
    /// first cloud read if this device is configured.
    pub(super) fn finish_unlock(&mut self) {
        self.lock.stage = LockStage::Unlocked;
        self.lock.error = None;
        self.clear_lock_password();
        self.check_setup();
        self.after_ready();
    }

    /// Opens the OS page where the method is enrolled, when the platform has one.
    pub fn open_gate_settings(&mut self) {
        let _ = self.gate.open_setup();
    }

    /// Verifies the typed app password against the vault copy. The system gate stays the only
    /// path when one is available; this exists for platforms that report Unsupported.
    pub fn unlock_with_password(&mut self) {
        if !self.lock.has_password {
            self.finish_unlock();
            return;
        }
        let typed = self.lock.password.text.clone();
        if typed.is_empty() {
            self.lock.error = Some("lock.password_empty");
            return;
        }
        let Some(vault) = self.vault.clone() else {
            self.lock.error = Some("lock.wrong_password");
            return;
        };
        match keys::saved_password(&*vault) {
            Ok(saved) if saved.as_str() == typed => self.finish_unlock(),
            _ => {
                self.clear_lock_password();
                self.lock.error = Some("lock.wrong_password");
            }
        }
    }

    pub(super) fn clear_lock_password(&mut self) {
        self.lock.password.text.zeroize();
        self.lock.password = TextEdit::new("");
    }

}

impl State {
    pub(super) fn drain_lock(&mut self, clock: f64, tx: &mut rune::Tx) -> bool {
        let mut changed = false;

        // The asynchronous prompt (Android) is issued from here because the frame's Tx is the
        // only way to reach the activity that owns it.
        if self.lock.prompt_wanted && !self.lock.prompt_open {
            self.lock.prompt_wanted = false;
            self.lock.prompt_open = true;
            let reason = crate::i18n::t("lock.hello_prompt").to_string();
            tx.request_user_presence(
                rune::UserPresenceOptions::new(reason),
                |state: &mut State, result, _tx| state.apply_user_presence(result),
            );
            changed = true;
        }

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
}
