use crate::app::{SendEvent, SendFailure, SignPhase};
use crate::chain::NATIVE_GAS;
use crate::chain;
use crate::gate;
use crate::keys::{self, KeyError};
use crate::model::Asset;

use super::SendJob;

pub(super) fn run_send(job: SendJob, sender: std::sync::mpsc::Sender<SendEvent>) {
    // The launch lock can be hours old and the vault stays open for the session, so a transfer
    // asks the operating system again before it touches the key. The prompt blocks this worker
    // (Windows Hello and Touch ID both do); the screen shows Authorizing until it answers.
    // Android's prompt is owned by the activity, so the UI already showed it and the job arrives
    // with authorize = false. A target with no callable system gate was gated by the app
    // password at launch and proceeds here rather than inventing a prompt it cannot show.
    if job.authorize {
        match job.gate.status() {
            gate::GateStatus::Ready => {
                if job.gate.unlock().is_err() {
                    let _ = sender.send(SendEvent::Failed(SendFailure::Auth));
                    return;
                }
            }
            // An enrolled method that will not run (removed mid-session, device busy beyond a
            // retry) is not a reason to sign without it: fail closed and let the user retry.
            gate::GateStatus::NeedsSetup => {
                let _ = sender.send(SendEvent::Failed(SendFailure::Auth));
                return;
            }
            gate::GateStatus::Unsupported => {}
        }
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
