use super::{
    Arc, Receiver, Sender, channel, Duration, keys, KeyError, Vault, Wallet, Remote,
    RemoteError, State,
};

/// One write handed to the persistence worker.
///
/// Every profile write goes through the same worker in send order, so a chain refresh that lands
/// after a rename cannot put the old name back in the cloud. Sealing happens in the worker: it
/// re-derives the master from the vault and seals the profile, so a plaintext name or balance
/// cache never leaves the process. An action whose toast reports the save waits for the
/// acknowledgement; a cache refresh only queues the write, because `poll` must not wait for
/// Cloudflare.
pub(super) enum Persist {
    Wallet {
        wallet: Wallet,
        ack: Option<Sender<Result<(), KeyError>>>,
    },
    Delete {
        address: String,
        ack: Option<Sender<Result<(), KeyError>>>,
    },
    Prefs(crate::prefs::Prefs),
    /// A barrier: answers once everything queued before it is done.
    Flush(Sender<()>),
}

/// The writer thread: one job at a time, in send order, each a whole cloud round trip.
fn persist_worker(
    vault: Arc<dyn Vault>,
    remote: Arc<dyn Remote>,
    jobs: Receiver<Persist>,
    report: Sender<()>,
) {
    for job in jobs {
        match job {
            Persist::Wallet { wallet, ack } => {
                let result = (|| {
                    let master = keys::master(&*vault, &*remote)?;
                    keys::save_profile(&*remote, &master, &wallet)
                })();
                match ack {
                    Some(ack) => {
                        let _ = ack.send(result);
                    }
                    None => {
                        if result.is_err() {
                            let _ = report.send(());
                        }
                    }
                }
            }
            Persist::Delete { address, ack } => {
                let result = keys::remove_wallet(&*remote, &address);
                match ack {
                    Some(ack) => {
                        let _ = ack.send(result);
                    }
                    None => {
                        if result.is_err() {
                            let _ = report.send(());
                        }
                    }
                }
            }
            Persist::Prefs(prefs) => {
                let _ = crate::prefs::save(&prefs);
            }
            Persist::Flush(ack) => {
                let _ = ack.send(());
            }
        }
    }
}

impl State {
    /// The one writer for wallet profiles and preferences, started on the first write. It needs
    /// both the vault (for the master) and the cloud client.
    pub(super) fn persist_channel(&mut self) -> Option<Sender<Persist>> {
        if self.persist_tx.is_none() {
            let (Some(vault), Some(remote)) = (self.vault.clone(), self.remote.clone()) else {
                return None;
            };
            let (tx, rx) = channel::<Persist>();
            let (report, reports) = channel::<()>();
            std::thread::spawn(move || persist_worker(vault, remote, rx, report));
            self.persist_tx = Some(tx);
            self.persist_report = Some(reports);
        }
        self.persist_tx.clone()
    }

    /// Writes one wallet's profile now and reports the cloud result, for the actions whose toast
    /// says whether the record was saved.
    pub(super) fn save_wallet_now(&mut self, address: &str) -> Result<(), KeyError> {
        if self.is_scene {
            return Ok(());
        }
        let Some(wallet) = self.wallet_named(address) else {
            return Ok(());
        };
        let Some(tx) = self.persist_channel() else {
            return Err(KeyError::Cloud(RemoteError::Network));
        };
        let (ack, receiver) = channel();
        tx.send(Persist::Wallet {
            wallet,
            ack: Some(ack),
        })
        .map_err(|_| KeyError::Cloud(RemoteError::Network))?;
        receiver
            .recv()
            .map_err(|_| KeyError::Cloud(RemoteError::Network))?
    }

    /// Queues one wallet's profile without a frame waiting on Cloudflare. A refresh or a
    /// just-sent transfer lands here, so the next launch shows the last known activity.
    pub(super) fn save_wallet_soon(&mut self, address: &str) {
        if self.is_scene {
            return;
        }
        let Some(wallet) = self.wallet_named(address) else {
            return;
        };
        if let Some(tx) = self.persist_channel() {
            let _ = tx.send(Persist::Wallet { wallet, ack: None });
        }
    }

    pub(super) fn wallet_named(&self, address: &str) -> Option<Wallet> {
        self.wallets
            .iter()
            .find(|wallet| wallet.address.eq_ignore_ascii_case(address))
            .cloned()
    }

    /// Deletes one row in the cloud and reports the result. A failed delete keeps the wallet on
    /// screen, because dropping it would orphan a key the user believes is gone.
    pub(super) fn delete_wallet_now(&mut self, address: &str) -> Result<(), KeyError> {
        if self.is_scene {
            return Ok(());
        }
        let Some(tx) = self.persist_channel() else {
            return Err(KeyError::Cloud(RemoteError::Network));
        };
        let (ack, receiver) = channel();
        tx.send(Persist::Delete {
            address: address.to_string(),
            ack: Some(ack),
        })
        .map_err(|_| KeyError::Cloud(RemoteError::Network))?;
        receiver
            .recv()
            .map_err(|_| KeyError::Cloud(RemoteError::Network))?
    }

    /// Lets the writer finish everything already queued. The window close hook calls this so a
    /// preference change just before quitting is still written.
    pub fn flush_persist(&mut self) {
        let Some(tx) = self.persist_channel() else {
            return;
        };
        let (ack, receiver) = channel();
        if tx.send(Persist::Flush(ack)).is_ok() {
            let _ = receiver.recv_timeout(Duration::from_secs(3));
        }
    }

}

impl State {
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
}
