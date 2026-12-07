//! The deterministic chain a test installs: configurable snapshot, broadcast, receipt and
//! paged activity. Compiled only for tests; the app itself always uses `LiveChain`.

use crate::model::{Asset, Transfer};

use super::{ActivityCursor, ActivityPage, Chain, ChainError, Fees, Receipt, Snapshot};

/// A deterministic chain for unit tests: configurable snapshot, broadcast and receipt.
#[cfg(test)]
pub struct FakeChain {
    pub snapshot: Snapshot,
    pub broadcast_ok: bool,
    pub receipt: Option<bool>,
    pub activity: Vec<Transfer>,
    /// When set, `activity` serves `activity` in pages of this size with a resume cursor.
    pub activity_page_size: Option<usize>,
    /// Overrides the estimate; `None` answers with the operation's fixed gas constant.
    pub gas_estimate: Option<u64>,
    /// Makes the estimate call fail, so the caller's fallback is exercised.
    pub estimate_fails: bool,
    /// What `token_balances` answers for every address, as USDT and USDC. `None` is a failed
    /// read: every card keeps the number it already shows. The default is a failure so a test
    /// that never configures it cannot have its fixture balances overwritten.
    pub token_balances: Option<[u128; 2]>,
    /// Every batch `token_balances` was asked for, in order: a test reads how many requests the
    /// list made and which addresses each one covered.
    pub token_balances_batches: std::sync::Mutex<Vec<Vec<String>>>,
}

#[cfg(test)]
impl Default for FakeChain {
    fn default() -> Self {
        Self {
            snapshot: Snapshot {
                balances: [0; 3],
                nonce: 3,
                fees: Fees {
                    base_fee: 30_000_000_000,
                    priority_fee: 30_000_000_000,
                    gas_price: 30_000_000_000,
                },
            },
            broadcast_ok: true,
            receipt: Some(true),
            activity: Vec::new(),
            activity_page_size: None,
            gas_estimate: None,
            estimate_fails: false,
            token_balances: None,
            token_balances_batches: std::sync::Mutex::new(Vec::new()),
        }
    }
}

#[cfg(test)]
impl Chain for FakeChain {
    fn snapshot(&self, _address: &str) -> Result<Snapshot, ChainError> {
        Ok(self.snapshot.clone())
    }

    fn token_balances(&self, addresses: &[String]) -> Vec<Option<[u128; 2]>> {
        self.token_balances_batches
            .lock()
            .expect("the test double's batch log")
            .push(addresses.to_vec());
        vec![self.token_balances; addresses.len()]
    }

    fn activity(
        &self,
        _address: &str,
        cursor: Option<&ActivityCursor>,
    ) -> Result<ActivityPage, ChainError> {
        let len = self.activity.len();
        let start = cursor
            .and_then(|cursor| cursor.transactions.as_deref())
            .and_then(|offset| offset.parse::<usize>().ok())
            .unwrap_or(0)
            .min(len);
        let size = self.activity_page_size.unwrap_or(len.max(1));
        let end = start.saturating_add(size).min(len);
        let next = (end < len).then(|| ActivityCursor {
            transactions: Some(end.to_string()),
            token_transfers: None,
        });
        Ok(ActivityPage {
            transfers: self.activity[start..end].to_vec(),
            next,
        })
    }

    fn estimate_gas(
        &self,
        _from: &str,
        _to: &str,
        asset: Asset,
        _amount: u128,
    ) -> Result<u64, ChainError> {
        if self.estimate_fails {
            return Err(ChainError::new("gas estimate refused"));
        }
        Ok(self.gas_estimate.unwrap_or(if asset.is_native() {
            super::NATIVE_GAS
        } else {
            super::TOKEN_GAS
        }))
    }

    fn broadcast(&self, _raw: &[u8]) -> Result<String, ChainError> {
        if self.broadcast_ok {
            Ok("0x1111111111111111111111111111111111111111111111111111111111111111".to_string())
        } else {
            Err(ChainError::new("fake broadcast failed"))
        }
    }

    fn receipt(&self, _hash: &str) -> Result<Option<Receipt>, ChainError> {
        Ok(self.receipt.map(|success| Receipt { success }))
    }
}
