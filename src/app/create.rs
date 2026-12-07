use super::{
    TryRecvError, channel, TextEdit, keys, KeyError, VaultError, Wallet, Screen, State, now_ms,
    cloud_failure,
};

pub struct CreateForm {
    pub name: TextEdit,
    pub error: Option<&'static str>,
    /// The key worker is generating and sealing the row. The form stays put and shows
    /// "Working…" until it lands; there is no progress page.
    pub working: bool,
}

impl Default for CreateForm {
    fn default() -> Self {
        Self {
            name: TextEdit::new(""),
            error: None,
            working: false,
        }
    }
}

/// What the create worker reports back to `tick`.
pub enum CreateEvent {
    Created {
        name: String,
        address: String,
        /// The rank sealed into the new wallet's profile.
        order: i64,
    },
    Failed(&'static str),
}

fn create_failure(error: KeyError) -> &'static str {
    match error {
        KeyError::Vault(VaultError::Unavailable) => "create.vault_unavailable",
        KeyError::Vault(_) => "cloud.err_vault",
        KeyError::Record | KeyError::Key => "create.vault_failed",
        other => cloud_failure(other),
    }
}

impl State {
    pub fn start_create(&mut self) {
        self.forget_backup();
        self.reset_create();
        self.list_edit = false;
        self.screen = Screen::Create;
    }

    pub fn reset_create(&mut self) {
        self.create = CreateForm::default();
        self.create_task = None;
    }

    /// The form's one action: validate the name, then let the worker create the key.
    pub fn create_wallet(&mut self) {
        if self.create.working {
            return;
        }
        if self.create.name.text.trim().is_empty() {
            self.create.error = Some("create.name_required");
            return;
        }
        self.create.error = None;
        let name = self.create.name.text.trim().to_string();
        let (Some(vault), Some(remote)) = (self.vault.clone(), self.remote.clone()) else {
            self.create.error = Some("create.cloud_unavailable");
            return;
        };
        self.create.working = true;
        let order = self.front_order();
        let (sender, receiver) = channel();
        std::thread::spawn(move || {
            let result = (|| {
                let master = keys::master(&*vault, &*remote).map_err(create_failure)?;
                keys::create_wallet(&*remote, &master, &name, order).map_err(create_failure)
            })();
            let event = match result {
                Ok(address) => CreateEvent::Created {
                    name,
                    address,
                    order,
                },
                Err(key) => CreateEvent::Failed(key),
            };
            let _ = sender.send(event);
        });
        self.create_task = Some(receiver);
    }

    pub(super) fn apply_create_event(&mut self, event: CreateEvent) -> bool {
        self.create_task = None;
        match event {
            CreateEvent::Created {
                name,
                address,
                order,
            } => {
                let wallet = Wallet {
                    address: address.clone(),
                    name,
                    created_at: now_ms(),
                    order,
                    balances: [0; 3],
                    transfers: Vec::new(),
                };
                // The wallet exists now, so there is no page to advance and no "ready" page to
                // dismiss: the new account opens on its detail page immediately. If the user
                // left the form while the worker ran, keep their screen and let the row appear
                // first in the list instead of pulling them into the detail page.
                self.wallets.push(wallet);
                self.sort_wallets();
                let index = self.wallet_index(&address);
                let still_creating = self.screen == Screen::Create;
                // The sealed cloud row is the key's only copy until the user exports one, so the
                // detail page opens with the backup prompt.
                if index.is_some() {
                    self.backup_prompt = Some(address);
                }
                self.reset_create();
                if still_creating && let Some(index) = index {
                    self.open_wallet(index);
                }
            }
            CreateEvent::Failed(key) => {
                self.create.working = false;
                self.create.error = Some(key);
            }
        }
        true
    }

}

impl State {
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
}
