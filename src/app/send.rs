use super::*;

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
}

fn run_send(job: SendJob, sender: std::sync::mpsc::Sender<SendEvent>) {
    // The launch lock can be hours old and the vault stays open for the session, so a transfer
    // asks the operating system again before it touches the key. The prompt blocks this worker
    // (Windows Hello and Touch ID both do); the screen shows `Authorizing` until it answers.
    // A target with no callable system gate was already gated by the app password at launch, so
    // it proceeds here rather than inventing a prompt it cannot show.
    match job.gate.status() {
        gate::GateStatus::Ready => {
            if job.gate.unlock().is_err() {
                let _ = sender.send(SendEvent::Failed(SendFailure::Auth));
                return;
            }
        }
        // An enrolled method that will not run (removed mid-session, device busy beyond a retry)
        // is not a reason to sign without it: fail closed and let the user retry.
        gate::GateStatus::NeedsSetup => {
            let _ = sender.send(SendEvent::Failed(SendFailure::Auth));
            return;
        }
        gate::GateStatus::Unsupported => {}
    }
    let _ = sender.send(SendEvent::Phase(SignPhase::Signing));

    // Fail before touching the network when the vault cannot open the master. The master is a
    // key-encryption key; the wallet key itself is opened only at signing below.
    let master = match keys::master(&*job.vault, &*job.remote) {
        Ok(master) => master,
        Err(KeyError::WrongPassword | KeyError::NoPassword | KeyError::NoMaster) => {
            let _ = sender.send(SendEvent::Failed(SendFailure::Locked));
            return;
        }
        Err(_) => {
            let _ = sender.send(SendEvent::Failed(SendFailure::Signing));
            return;
        }
    };
    let snapshot = match job.chain.snapshot(&job.from) {
        Ok(snapshot) => snapshot,
        Err(_) => {
            let _ = sender.send(SendEvent::Failed(SendFailure::Broadcast));
            return;
        }
    };
    // Estimate against the current state, with a little headroom; a node that refuses the call
    // falls back to the caller's conservative constant. The estimate is used for both the
    // balance check and the signed transaction, so a token with a different cost cannot make
    // the app reserve the wrong amount.
    let gas_limit = job
        .chain
        .estimate_gas(&job.from, &job.to, job.asset, job.amount)
        .map(|gas| gas.saturating_add(gas / 10).max(NATIVE_GAS))
        .unwrap_or(job.fallback_gas);
    let fee = snapshot.fees.max_fee().saturating_mul(gas_limit as u128);
    let pol_balance = snapshot.balances[Asset::Pol.index()];
    let enough = if job.asset.is_native() {
        job.amount.saturating_add(fee) <= pol_balance
    } else {
        job.amount <= snapshot.balances[job.asset.index()] && pol_balance >= fee
    };
    if !enough {
        let _ = sender.send(SendEvent::Failed(SendFailure::Balance));
        return;
    }
    let transaction = match chain::build_transfer(
        &job.from,
        &job.to,
        job.asset,
        job.amount,
        snapshot.nonce,
        snapshot.fees,
        gas_limit,
    ) {
        Ok(transaction) => transaction,
        Err(_) => {
            let _ = sender.send(SendEvent::Failed(SendFailure::Broadcast));
            return;
        }
    };
    let digest = transaction.signing_hash();
    let key = match keys::wallet_key(&*job.remote, &master, &job.from) {
        Ok(key) => key,
        Err(_) => {
            let _ = sender.send(SendEvent::Failed(SendFailure::Signing));
            return;
        }
    };
    // The master is no longer needed once the wallet key is open; the private key lives only
    // for this one signature and is zeroized when it drops.
    drop(master);
    let signature = match crate::evm::sign_digest(&key, &digest) {
        Ok(signature) => signature,
        Err(_) => {
            let _ = sender.send(SendEvent::Failed(SendFailure::Signing));
            return;
        }
    };
    drop(key);
    let _ = sender.send(SendEvent::Phase(SignPhase::Broadcast));
    let raw = transaction.encode_signed(&signature);
    let hash = match job.chain.broadcast(&raw) {
        Ok(hash) => hash,
        Err(_) => {
            let _ = sender.send(SendEvent::Failed(SendFailure::Broadcast));
            return;
        }
    };
    let _ = sender.send(SendEvent::Sent(hash));
    // The receipt wait is `State::start_receipt_check`, started when `Sent` lands: it outlives
    // this worker and this screen, so navigating away cannot lose the chain's answer.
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
        match model::parse_amount(&self.send.amount.text, self.send.asset.decimals()) {
            None | Some(0) => Some("send.err_amount"),
            Some(raw) if raw > self.balance(self.send.asset) => Some("send.err_amount"),
            Some(raw) if self.send.asset.is_native() => {
                // A native transfer pays its fee out of the same POL balance.
                if raw.saturating_add(self.fee()) > self.balance(Asset::Pol) {
                    Some("send.err_fee")
                } else {
                    None
                }
            }
            Some(_) => {
                if self.balance(Asset::Pol) < self.fee() {
                    Some("send.err_fee")
                } else {
                    None
                }
            }
        }
    }

    /// What the compose screen shows under the form. Nothing until one field has input, so the
    /// screen does not open in red; `send_problem` still gates Review either way.
    pub fn send_hint(&self) -> Option<&'static str> {
        if self.send.to.text.trim().is_empty() && self.send.amount.text.trim().is_empty() {
            None
        } else {
            self.send_problem()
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

    pub fn send_amount_raw(&self) -> u128 {
        model::parse_amount(&self.send.amount.text, self.send.asset.decimals()).unwrap_or(0)
    }

    pub fn review_send(&mut self) {
        if self.send_problem().is_none() {
            self.send.stage = SendStage::Review;
        }
    }

    /// The one signing path: ask the system gate who is present, fetch a fresh nonce and fee,
    /// open the key from the vault, sign, then broadcast. The worker owns the key operation for
    /// as short a time as possible and reports progress through `SendEvent`; `tick` applies it.
    /// The launch lock ran once at startup, so `run_send` asks the same gate again: this is the
    /// action that spends the funds, and a session left open must not be enough to send.
    pub fn confirm_send(&mut self, _clock: f64) {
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
        };
        let (sender, receiver) = channel();
        std::thread::spawn(move || run_send(job, sender));
        self.send_task = Some(receiver);
        self.send.stage = SendStage::Signing;
        // The worker reports `Signing` once the gate has answered, so this first step can only
        // claim the system prompt it is about to raise.
        self.send.phase = SignPhase::Authorizing;
        self.send.confirmed = None;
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
        if self.is_scene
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
        if let Some(detail) = self.tx_detail.as_mut() {
            if detail.hash.eq_ignore_ascii_case(hash) && detail.confirmed != Some(success) {
                detail.confirmed = Some(success);
                changed = true;
            }
        }
        let mut settled = false;
        if let Some(wallet) = self.wallet_mut() {
            if success {
                if let Some(transfer) = wallet
                    .transfers
                    .iter_mut()
                    .find(|transfer| transfer.hash.eq_ignore_ascii_case(hash))
                {
                    if transfer.confirmed != Some(true) {
                        transfer.confirmed = Some(true);
                        settled = true;
                    }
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
