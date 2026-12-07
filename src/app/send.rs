use super::{
    drain_all, Arc, Receiver, channel, Duration, TextEdit, Chain, gate, Vault, model,
    Asset, SendFailure, SignPhase, Transfer, Remote, Screen, State, now_ms,
};
use crate::chain::{NATIVE_GAS, TOKEN_GAS};

mod worker;

use worker::run_send;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SendStage {
    Compose,
    Review,
    Signing,
    Sent,
    Failed(SendFailure),
}

pub struct SendForm {
    pub stage: SendStage,
    pub asset: Asset,
    pub to: TextEdit,
    pub amount: TextEdit,
    pub phase: SignPhase,
    pub hash: String,
    /// `None` while the broadcast is waiting for its first receipt; `Some(true)` after a
    /// successful receipt and `Some(false)` when Polygon reverted it.
    pub confirmed: Option<bool>,
    /// The asynchronous system prompt (Android) is open for this send.
    pub prompt_open: bool,
    /// The send needs an asynchronous prompt; `tick` issues it once, from the frame's Tx.
    pub prompt_wanted: bool,
    /// The user has pressed Review at least once for this form. Until then the screen stays
    /// quiet; afterwards `send_hint` reports whatever is wrong so the error tracks the input.
    pub tried: bool,
}

impl Default for SendForm {
    fn default() -> Self {
        Self {
            stage: SendStage::Compose,
            asset: Asset::Pol,
            to: TextEdit::new(""),
            amount: TextEdit::new(""),
            phase: SignPhase::Signing,
            hash: String::new(),
            confirmed: None,
            prompt_open: false,
            prompt_wanted: false,
            tried: false,
        }
    }
}

/// What the signing/broadcast worker reports back to `tick`. The receipt is not part of it:
/// once `Sent(hash)` lands, `State::start_receipt_check` owns the wait, so navigating away
/// from the Sent screen cannot lose the chain's answer.
pub enum SendEvent {
    Phase(SignPhase),
    Sent(String),
    Failed(SendFailure),
}

/// One read-only receipt check in flight for a locally recorded pending transfer. The explorer
/// has no say in it: the chain answers for a hash this device broadcast, which is the only path
/// that resolves a native POL transfer when Blockscout cannot list it.
pub(super) struct ReceiptCheck {
    pub(super) hash: String,
    pub(super) result: Receiver<Option<bool>>,
}

struct SendJob {
    chain: Arc<dyn Chain>,
    /// The platform's user-presence check. A send asks it again before it opens the key.
    gate: Arc<dyn gate::SystemGate>,
    vault: Arc<dyn Vault>,
    remote: Arc<dyn Remote>,
    from: String,
    to: String,
    asset: Asset,
    amount: u128,
    /// Used when `eth_estimateGas` cannot answer; the worker prefers the chain's estimate.
    fallback_gas: u64,
    /// Whether the worker must open the system gate itself. Android's prompt was already shown
    /// by the UI callback path, so it is false there; every blocking platform passes true.
    authorize: bool,
}

impl State {
    /// Zeroizes the typed app password, then resets the send form. Callers that are leaving
    /// the flow also drop send_task; the receipt worker's own screen keeps it.
    pub fn clear_send_form(&mut self) {
        self.scan.stop();
        self.send = SendForm::default();
    }

    pub fn open_send(&mut self) {
        self.forget_backup();
        self.send_task = None;
        self.clear_send_form();
        // The first coin in the saved order is the one the selector opens on, so "USDT first"
        // is true of the selected tab as well as the row order.
        self.send.asset = self.send_settings.order[0];
        self.screen = Screen::Send;
    }

    /// The reason the compose screen cannot go on, in the active locale's key form.
    pub fn send_problem(&self) -> Option<&'static str> {
        let to = self.send.to.text.trim();
        if to.is_empty() || !model::is_address(to) {
            return Some("send.err_address");
        }
        if let Some(wallet) = self.wallet()
            && wallet.address.eq_ignore_ascii_case(to)
        {
            return Some("send.err_self");
        }
        let Some(raw) = model::parse_amount(&self.send.amount.text, self.send.asset.decimals())
        else {
            return Some("send.err_amount");
        };
        if raw == 0 || raw > self.balance(self.send.asset) {
            return Some("send.err_amount");
        }
        // A saved cap is a hard ceiling for this coin: Max respects it, and typing past it is
        // refused with its own message rather than the balance one.
        if self
            .send_asset_limit(self.send.asset)
            .is_some_and(|limit| raw > limit)
        {
            return Some("send.err_limit");
        }
        if self.send.asset.is_native() {
            // A native transfer pays its fee out of the same POL balance.
            if raw.saturating_add(self.fee()) > self.balance(Asset::Pol) {
                return Some("send.err_fee");
            }
        } else if self.balance(Asset::Pol) < self.fee() {
            return Some("send.err_fee");
        }
        None
    }

    /// What the compose screen shows under the form. The screen never validates as the user
    /// types: nothing is drawn until Review has been pressed once, and from then on the message
    /// follows the fields so a correction clears the error on its own.
    pub fn send_hint(&self) -> Option<&'static str> {
        if self.send.tried {
            self.send_problem()
        } else {
            None
        }
    }

    pub fn gas_limit(&self) -> u64 {
        if self.send.asset.is_native() {
            NATIVE_GAS
        } else {
            TOKEN_GAS
        }
    }

    pub fn fee(&self) -> u128 {
        self.fees.max_fee().saturating_mul(self.gas_limit() as u128)
    }

    /// Fills the amount with the whole balance, less the network fee on the native asset. The
    /// Max control belongs to the form, not the view: the view never does amount arithmetic.
    pub fn set_max_amount(&mut self) {
        let mut raw = self.balance(self.send.asset);
        if self.send.asset.is_native() {
            raw = raw.saturating_sub(self.fee());
        }
        // The cap limits the amount itself, so it applies after the fee is reserved.
        if let Some(limit) = self.send_asset_limit(self.send.asset) {
            raw = raw.min(limit);
        }
        self.send.amount = TextEdit::new(model::format_amount(
            raw,
            self.send.asset.decimals(),
            self.send.asset.decimals() as usize,
        ));
    }

    /// Switches the asset the form spends, clearing the amount typed for the old one.
    pub fn pick_asset(&mut self, asset: Asset) {
        self.send.asset = asset;
        self.send.amount = TextEdit::new("");
    }

    pub fn send_amount_raw(&self) -> u128 {
        model::parse_amount(&self.send.amount.text, self.send.asset.decimals()).unwrap_or(0)
    }

    /// Review is the one place the form is checked: pressing it always evaluates the fields, so
    /// a blocked attempt is what puts the message on screen.
    pub fn review_send(&mut self) {
        self.send.tried = true;
        if self.send_problem().is_none() {
            self.send.stage = SendStage::Review;
        }
    }

    /// The one signing path: ask the system gate who is present, fetch a fresh nonce and fee,
    /// open the key from the vault, sign, then broadcast. The worker owns the key operation for
    /// as short a time as possible and reports progress through `SendEvent`; `tick` applies it.
    /// The launch lock ran once at startup, so this asks the same gate again: it is the action
    /// that spends the funds, and a session left open must not be enough to send.
    ///
    /// Platforms whose prompt is owned by the activity (Android) cannot answer from a worker;
    /// they show it from `drain_send` and start the worker from the answer instead.
    pub fn confirm_send(&mut self, clock: f64) {
        if self.gate.requests_from_ui() {
            if self.send.stage != SendStage::Review
                || self.send.prompt_open
                || self.send.prompt_wanted
            {
                return;
            }
            if self.wallet().is_none() || self.vault.is_none() || self.remote.is_none() {
                self.send.stage = SendStage::Failed(SendFailure::Signing);
                return;
            }
            self.send.stage = SendStage::Signing;
            self.send.phase = SignPhase::Authorizing;
            self.send.confirmed = None;
            self.send.prompt_wanted = true;
            return;
        }
        self.start_send(clock, true);
    }

    /// Starts the signing/broadcast worker. `authorize` tells it whether it must ask the
    /// system gate itself or whether the UI prompt already did.
    fn start_send(&mut self, _clock: f64, authorize: bool) {
        let Some(wallet) = self.wallet() else { return };
        let from = wallet.address.clone();
        let to = self.send.to.text.trim().to_string();
        let amount = self.send_amount_raw();
        let asset = self.send.asset;
        let fallback_gas = self.gas_limit();
        let (Some(vault), Some(remote)) = (self.vault.clone(), self.remote.clone()) else {
            self.send.stage = SendStage::Failed(SendFailure::Signing);
            return;
        };
        let chain = self.chain.clone();
        let job = SendJob {
            chain,
            gate: self.gate.clone(),
            vault,
            remote,
            from,
            to,
            asset,
            amount,
            fallback_gas,
            authorize,
        };
        let (sender, receiver) = channel();
        std::thread::spawn(move || run_send(job, sender));
        self.send_task = Some(receiver);
        self.send.stage = SendStage::Signing;
        // The worker reports Signing once the gate has answered, so this first step can only
        // claim the system prompt it is about to raise.
        self.send.phase = SignPhase::Authorizing;
        self.send.confirmed = None;
    }

    /// Applies the asynchronous prompt's answer. A request that arrives after the form moved on
    /// is ignored, so a cancel during navigation cannot turn a fresh form into a failure.
    pub(super) fn apply_send_presence(&mut self, result: rune::UserPresenceResult, clock: f64) {
        self.send.prompt_open = false;
        if self.send.stage != SendStage::Signing {
            return;
        }
        match result {
            Ok(()) => self.start_send(clock, false),
            Err(_) => self.send.stage = SendStage::Failed(SendFailure::Auth),
        }
    }

    /// Leaves the sent or failed screen for the wallet home and refreshes it. The form is
    /// cleared first, so the next send starts from an empty compose screen.
    pub fn finish_send(&mut self) {
        self.clear_send_form();
        self.screen = Screen::Home;
        self.start_refresh();
    }

    /// Goes back to the review step after a failure that signed nothing.
    pub fn retry_send(&mut self) {
        self.send.stage = SendStage::Review;
    }

    /// Whether a receipt check for the current send is already in flight, so the "Check status"
    /// action can stay quiet while it runs.
    pub fn send_checking(&self) -> bool {
        self.receipt_checks
            .iter()
            .any(|check| check.hash.eq_ignore_ascii_case(&self.send.hash))
    }

    /// Starts one bounded, read-only receipt check for `hash`. It is the chain's own answer, so
    /// it works for a transfer this device broadcast even when the explorer cannot list it (a
    /// native POL transfer has no RPC-log fallback). The check gives up quietly: the hash is
    /// real, so the row stays pending and the next refresh or dialog open asks again.
    pub(super) fn start_receipt_check(&mut self, hash: &str) {
        if hash.is_empty() {
            return;
        }
        if self
            .receipt_checks
            .iter()
            .any(|check| check.hash.eq_ignore_ascii_case(hash))
        {
            return;
        }
        let hash = hash.to_string();
        let polled = hash.clone();
        let chain = self.chain.clone();
        let (sender, result) = channel();
        std::thread::spawn(move || {
            let mut answered = None;
            for _ in 0..20 {
                match chain.receipt(&polled) {
                    Ok(Some(receipt)) => {
                        answered = Some(receipt.success);
                        break;
                    }
                    // Not mined yet, or the endpoint did not answer: a transaction is mined
                    // once, so polling only has to end with an answer or a quiet timeout.
                    _ => std::thread::sleep(Duration::from_secs(3)),
                }
            }
            let _ = sender.send(answered);
        });
        self.receipt_checks.push(ReceiptCheck { hash, result });
    }

    /// Asks the chain for a receipt again after the check's bound gave up. The transaction hash
    /// is real, so this only reads; it never re-signs or re-broadcasts.
    pub fn check_receipt(&mut self) {
        // A scene draws a placeholder hash; it must not reach for the network.
        if !self.live()
            || self.send.stage != SendStage::Sent
            || self.send.confirmed.is_some()
            || self.send.hash.is_empty()
        {
            return;
        }
        let hash = self.send.hash.clone();
        self.start_receipt_check(&hash);
    }

    pub(super) fn apply_send_event(&mut self, event: SendEvent) -> bool {
        match event {
            SendEvent::Phase(phase) => {
                self.send.phase = phase;
                true
            }
            SendEvent::Sent(hash) => {
                self.send.stage = SendStage::Sent;
                self.send.hash = hash.clone();
                self.send.confirmed = None;
                // Record our own broadcast immediately: a node has no address index, so the
                // transaction would not appear in activity until an explorer catches up.
                let to = self.send.to.text.trim().to_string();
                let asset = self.send.asset;
                let amount = self.send_amount_raw();
                if let Some(wallet) = self.wallet_mut() {
                    wallet.transfers.insert(
                        0,
                        Transfer {
                            hash,
                            counterparty: to,
                            asset,
                            amount,
                            at: now_ms(),
                            incoming: false,
                            confirmed: None,
                        },
                    );
                    wallet.transfers.truncate(50);
                }
                // The explorer may not index this transfer for a while; keep our own record.
                let address = self.wallet().map(|wallet| wallet.address.clone());
                if let Some(address) = address {
                    self.save_wallet_soon(&address);
                }
                // The receipt wait belongs to the state, not to the Sent screen: leaving the
                // page must not leave this row pending forever.
                let hash = self.send.hash.clone();
                self.start_receipt_check(&hash);
                true
            }
            SendEvent::Failed(failure) => {
                self.send.stage = SendStage::Failed(failure);
                true
            }
        }
    }

}

impl State {
    /// Applies the chain's answer for one hash. The send form only hears about it while it still
    /// shows that transfer; the stored row and an open detail dialog always do.
    pub(crate) fn apply_receipt(&mut self, hash: &str, success: bool) -> bool {
        let mut changed = false;
        if self.send.stage == SendStage::Sent && self.send.hash.eq_ignore_ascii_case(hash) {
            self.send.confirmed = Some(success);
            if !success {
                // Polygon kept the fee but moved no value. The reverted screen is the answer;
                // the optimistic row is removed below.
                self.send.stage = SendStage::Failed(SendFailure::Reverted);
            }
            changed = true;
        }
        if let Some(detail) = self.tx_detail.as_mut()
            && detail.hash.eq_ignore_ascii_case(hash)
            && detail.confirmed != Some(success)
        {
            detail.confirmed = Some(success);
            changed = true;
        }
        let mut settled = false;
        if let Some(wallet) = self.wallet_mut() {
            if success {
                if let Some(transfer) = wallet
                    .transfers
                    .iter_mut()
                    .find(|transfer| transfer.hash.eq_ignore_ascii_case(hash))
                    && transfer.confirmed != Some(true)
                {
                    transfer.confirmed = Some(true);
                    settled = true;
                }
            } else {
                // A reverted transfer moved nothing, so it is not activity.
                let before = wallet.transfers.len();
                wallet
                    .transfers
                    .retain(|transfer| !transfer.hash.eq_ignore_ascii_case(hash));
                settled = wallet.transfers.len() != before;
            }
        }
        if settled {
            let address = self.wallet().map(|wallet| wallet.address.clone());
            if let Some(address) = address {
                self.save_wallet_soon(&address);
            }
            changed = true;
        }
        changed
    }
}

impl State {
    pub(super) fn drain_send(&mut self, clock: f64, tx: &mut rune::Tx) -> bool {
        let mut changed = false;

        // The asynchronous prompt (Android) is issued from here: the frame's Tx is the only
        // route to the activity that owns it.
        if self.send.prompt_wanted && !self.send.prompt_open {
            self.send.prompt_wanted = false;
            self.send.prompt_open = true;
            let reason = crate::i18n::t("send.presence_reason").to_string();
            tx.request_user_presence(
                rune::UserPresenceOptions::new(reason),
                |state: &mut State, result, tx| state.apply_send_presence(result, tx.clock()),
            );
            changed = true;
        }

        // Send worker: drain every queued event, then keep waking while it is still signing.
        let (events, connected) = drain_all(&mut self.send_task);
        for event in events {
            changed |= self.apply_send_event(event);
        }
        if !connected {
            self.send_task = None;
        }
        if self.send_task.is_some() && self.send.stage == SendStage::Signing {
            tx.wake_at(clock + 0.25);
        }
        changed
    }

}
