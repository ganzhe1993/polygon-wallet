//! The cloud store: Cloudflare D1, spoken to directly from this client over its REST API.
//!
//! There is no worker between the app and the database, and that shapes this file:
//!
//! * The API token is admin power over the one database, so it is the most valuable secret the
//!   app holds. It lives in the system key vault ([`crate::keystore`]) and never in a file, a
//!   preference, a scene or a log.
//! * A client cannot be trusted by a server, so every row carries a revision and the upsert
//!   guards on it (`WHERE excluded.rev > wallet.rev`). An older write loses instead of
//!   overwriting a newer one. A token holder can still read, rewrite or delete everything: what
//!   keeps the keys unreadable is the envelope in [`crate::seal`], not the database.
//! * The D1 HTTP API runs one statement per request and has no cross-request transaction, so
//!   every write is a single self-contained statement. One wallet is exactly one row for that
//!   reason: a rename and a balance-cache update can never tear a row apart.
//!
//! Sealed records are hex text, because the REST `params` array carries JSON scalars and a
//! `BLOB` would need an encoding the endpoint does not document. Hex also makes a row legible
//! in the dashboard, which is useful when debugging a sync by hand.
//!
//! The send preferences are one `meta` row (`send_settings`) sealed under the same master as a
//! wallet profile. Unlike a wallet row they are read only at launch and after a save, never by
//! the periodic wallet refresh: a cap typed on one device should not keep polling Cloudflare.


mod d1;
#[cfg(test)]
mod memory;

pub use d1::{account_for, discover, open};
#[cfg(test)]
pub use memory::memory;

pub use crate::model::DATABASE_NAME;

/// Why a cloud operation did not happen. Deliberately coarse: the screens need to know whether
/// the token, the network or the database is at fault, not the HTTP status.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoteError {
    /// The token was rejected (401/403), or it lacks D1 access on the account.
    Auth,
    /// The database or the table is gone.
    NotFound,
    /// The request never reached Cloudflare, or the answer was not the documented JSON.
    Network,
    /// Cloudflare answered with an error, or a stored record is not hex.
    Api,
    /// The token cannot name a single account, so every D1 route (which carries the account
    /// id) stays out of reach until the user supplies it.
    Account,
    /// A guarded write lost to a newer revision from another device.
    Conflict,
}

impl From<RemoteError> for &'static str {
    fn from(error: RemoteError) -> Self {
        match error {
            RemoteError::Auth => "cloud.err_auth",
            RemoteError::NotFound => "cloud.err_missing",
            RemoteError::Network => "cloud.err_network",
            RemoteError::Api => "cloud.err_data",
            RemoteError::Account => "cloud.err_account",
            RemoteError::Conflict => "cloud.err_conflict",
        }
    }
}

/// One wallet row, decoded. `key` and `profile` are still sealed; only [`crate::keys`] opens
/// them.
pub struct Row {
    pub address: String,
    pub key: Vec<u8>,
    pub profile: Vec<u8>,
}

/// The cloud store the app talks to. Every method is a whole round trip; callers run them on a
/// worker thread, never in a frame.
pub trait Remote: Send + Sync {
    /// Creates the two tables when they are absent. Idempotent, so it doubles as a health check.
    fn ensure(&self) -> Result<(), RemoteError>;

    /// The sealed master-key record, or `None` in a database that has never been set up.
    fn master(&self) -> Result<Option<Vec<u8>>, RemoteError>;

    /// Stores the sealed master-key record. A newer revision replaces the old one.
    fn put_master(&self, record: &[u8]) -> Result<(), RemoteError>;

    /// The sealed app-wide send preferences, or `None` before the first save. It is a single
    /// `meta` row, separate from every wallet row, and it is read only at launch and after a
    /// save, never by the wallet refresh path.
    fn send_settings(&self) -> Result<Option<Vec<u8>>, RemoteError>;

    /// Stores the sealed send preferences. A newer revision replaces the old one.
    fn put_send_settings(&self, record: &[u8]) -> Result<(), RemoteError>;

    /// Every wallet row, in address order.
    fn wallets(&self) -> Result<Vec<Row>, RemoteError>;

    /// Writes one wallet row. `key` is `None` for a profile-only update (rename, cached
    /// balances), which leaves the stored key untouched.
    fn put_wallet(
        &self,
        address: &str,
        key: Option<&[u8]>,
        profile: &[u8],
    ) -> Result<(), RemoteError>;

    /// Deletes one wallet row. The revision guard does not apply: a delete is a decision.
    fn delete_wallet(&self, address: &str) -> Result<(), RemoteError>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::d1::one_account;

    #[test]
    fn a_wallet_row_round_trips_through_the_memory_store() {
        let store = memory();
        store
            .put_wallet("0xabc", Some(b"sealed key"), b"sealed profile")
            .unwrap();
        let rows = store.wallets().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].address, "0xabc");
        assert_eq!(rows[0].key, b"sealed key");
        assert_eq!(rows[0].profile, b"sealed profile");

        // A profile-only write keeps the key.
        store.put_wallet("0xABC", None, b"new profile").unwrap();
        let rows = store.wallets().unwrap();
        assert_eq!(rows[0].key, b"sealed key");
        assert_eq!(rows[0].profile, b"new profile");

        store.delete_wallet("0xabc").unwrap();
        assert!(store.wallets().unwrap().is_empty());
    }

    #[test]
    fn a_master_record_is_replaced_by_the_next_write() {
        let store = memory();
        assert!(store.master().unwrap().is_none());
        store.put_master(b"one").unwrap();
        store.put_master(b"two").unwrap();
        assert_eq!(store.master().unwrap().as_deref(), Some(&b"two"[..]));
    }

    #[test]
    fn every_statement_that_writes_a_row_is_guarded_by_its_revision() {
        // The guard strings are the contract with the database; a refactor that drops one and
        // keeps the tests green would let a stale device overwrite a newer row.
        let source = include_str!("remote/d1.rs");
        assert!(source.contains("WHERE excluded.rev > wallet.rev"));
        assert!(source.contains("WHERE address = ? AND rev < ?"));
        assert!(source.contains("ON CONFLICT(k) DO UPDATE SET v = excluded.v"));
    }

    #[test]
    fn an_account_is_only_used_when_the_token_names_exactly_one() {
        assert_eq!(one_account(vec!["a".into()]), Some("a".into()));
        assert_eq!(one_account(vec!["a".into(), "a".into()]), Some("a".into()));
        assert_eq!(one_account(Vec::new()), None, "an empty list means no permission");
        assert_eq!(
            one_account(vec!["a".into(), "b".into()]),
            None,
            "never guess between accounts"
        );
    }

    #[test]
    fn errors_map_to_screen_keys() {
        assert_eq!(<&'static str>::from(RemoteError::Auth), "cloud.err_auth");
        assert_eq!(
            <&'static str>::from(RemoteError::NotFound),
            "cloud.err_missing"
        );
        assert_eq!(
            <&'static str>::from(RemoteError::Network),
            "cloud.err_network"
        );
        assert_eq!(
            <&'static str>::from(RemoteError::Account),
            "cloud.err_account"
        );
        assert_eq!(
            <&'static str>::from(RemoteError::Conflict),
            "cloud.err_conflict"
        );
    }
}
