use super::*;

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
