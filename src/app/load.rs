use super::{
    Arc, channel, keys, KeyError, Wallet, remote, Remote, store, State, LoadEvent,
    cloud_failure,
};

impl State {
    /// Builds the cloud client from the token in the vault. Returns false when either half is
    /// missing, which keeps the setup gate closed.
    pub(super) fn attach_remote(&mut self) -> bool {
        let Some(vault) = self.vault.clone() else {
            return false;
        };
        let Ok(token) = keys::saved_token(&*vault) else {
            return false;
        };
        let client = remote::open(token, &self.cf_account, &self.cf_database);
        self.remote = Some(Arc::new(client) as Arc<dyn Remote>);
        true
    }

    /// The first cloud read, from `on_ready` (headless runs skip it) or from Retry.
    pub fn load_wallets(&mut self) {
        let (Some(vault), Some(remote)) = (self.vault.clone(), self.remote.clone()) else {
            self.cloud_error = Some("cloud.not_configured");
            return;
        };
        self.loading = true;
        self.cloud_error = None;
        let (sender, receiver) = channel();
        std::thread::spawn(move || {
            let result = (|| {
                let master = keys::master(&*vault, &*remote)?;
                let mut wallets = Vec::new();
                for row in remote.wallets()? {
                    let profile = keys::open_profile(&master, &row.address, &row.profile)?;
                    if let Some(wallet) = store::decode(&row.address, &profile) {
                        wallets.push(wallet);
                    }
                }
                Ok::<Vec<Wallet>, KeyError>(wallets)
            })();
            let event = match result {
                Ok(wallets) => LoadEvent::Loaded(wallets),
                Err(error) => LoadEvent::Failed(cloud_failure(error)),
            };
            let _ = sender.send(event);
        });
        self.load_task = Some(receiver);
    }

    pub(super) fn apply_load_event(&mut self, event: LoadEvent) -> bool {
        self.load_task = None;
        self.loading = false;
        match event {
            LoadEvent::Loaded(wallets) => {
                self.wallets = wallets;
                self.sort_wallets();
                self.selected = None;
                self.cloud_error = None;
            }
            LoadEvent::Failed(key) => {
                self.cloud_error = Some(key);
            }
        }
        true
    }

    /// Starts the first read on the frame after launch. A scene never reaches this: headless
    /// runs skip `on_ready`, and every scene sets its own wallet list.
    pub fn after_ready(&mut self) {
        if self.ready && self.live() {
            self.load_wallets();
            // The send settings are read once per launch. They are deliberately not part of
            // `load_wallets`: a wallet refresh is periodic, and a settings record does not need
            // to travel with it.
            self.refresh_send_settings();
        }
    }
}
