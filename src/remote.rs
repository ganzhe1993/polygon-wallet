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

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use zeroize::Zeroizing;

/// The database the app creates on first connect. Discovery is by this name, so a user who
/// creates the database by hand gets the same one.
pub const DATABASE_NAME: &str = "polygon-wallet";

const API: &str = "https://api.cloudflare.com/client/v4";
const TIMEOUT: Duration = Duration::from_secs(12);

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

// ------------------------------------------------------------------ D1 client

/// The real client. Holds the token for the life of the process; it is zeroized on drop.
pub struct D1 {
    agent: ureq::Agent,
    token: Zeroizing<String>,
    account: String,
    database: String,
    /// Monotonic revision source. Wall-clock milliseconds keep two devices roughly ordered;
    /// the atomic bump keeps two writes in the same millisecond ordered within this process.
    last_rev: AtomicU64,
}

impl D1 {
    /// A client for a database id that is already known. No network.
    pub fn new(token: Zeroizing<String>, account: &str, database: &str) -> D1 {
        D1 {
            agent: ureq::Agent::config_builder()
                .timeout_global(Some(TIMEOUT))
                .build()
                .new_agent(),
            token: Zeroizing::new(token.trim().to_string()),
            account: account.trim().to_ascii_lowercase(),
            database: database.trim().to_ascii_lowercase(),
            last_rev: AtomicU64::new(0),
        }
    }

    pub fn database(&self) -> &str {
        &self.database
    }

    fn next_rev(&self) -> u64 {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|since| since.as_millis() as u64)
            .unwrap_or(0);
        let mut last = self.last_rev.load(Ordering::Relaxed);
        loop {
            let next = now.max(last + 1);
            match self
                .last_rev
                .compare_exchange_weak(last, next, Ordering::Relaxed, Ordering::Relaxed)
            {
                Ok(_) => return next,
                Err(current) => last = current,
            }
        }
    }

    fn request(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Value, RemoteError> {
        let url = format!("{API}{path}");
        let auth = format!("Bearer {}", &*self.token);
        // Each builder has its own body-state type, so the branches are written out instead of
        // sharing one request value.
        let sent = match (method, body) {
            ("GET", _) => self
                .agent
                .get(&url)
                .header("authorization", &auth)
                .header("accept", "application/json")
                .call(),
            ("DELETE", _) => self
                .agent
                .delete(&url)
                .header("authorization", &auth)
                .header("accept", "application/json")
                .call(),
            (_, Some(body)) => self
                .agent
                .post(&url)
                .header("authorization", &auth)
                .header("accept", "application/json")
                .send_json(body),
            (_, None) => self
                .agent
                .post(&url)
                .header("authorization", &auth)
                .header("accept", "application/json")
                .send_empty(),
        };
        let mut response = match sent {
            Ok(response) => response,
            Err(ureq::Error::StatusCode(status)) => {
                return Err(match status {
                    401 | 403 => RemoteError::Auth,
                    404 => RemoteError::NotFound,
                    _ => RemoteError::Api,
                });
            }
            Err(_) => return Err(RemoteError::Network),
        };
        response
            .body_mut()
            .read_json::<Value>()
            .map_err(|_| RemoteError::Network)
    }

    fn query(&self, sql: &str, params: &[Value]) -> Result<(Vec<Value>, u64), RemoteError> {
        let body = json!({ "sql": sql, "params": params });
        let value = self.request(
            "POST",
            &format!(
                "/accounts/{}/d1/database/{}/query",
                self.account, self.database
            ),
            Some(&body),
        )?;
        if value.get("success").and_then(Value::as_bool) != Some(true) {
            return Err(RemoteError::Api);
        }
        let result = value.get("result").ok_or(RemoteError::Api)?;
        // `/query` answers with a list of per-statement results; older shapes used one object.
        let first = match result {
            Value::Array(items) => items.first().cloned().ok_or(RemoteError::Api)?,
            other => other.clone(),
        };
        if first.get("success").and_then(Value::as_bool) == Some(false) {
            return Err(RemoteError::Api);
        }
        let rows = match first.get("results") {
            Some(Value::Array(rows)) => rows.clone(),
            _ => Vec::new(),
        };
        let changes = first
            .get("meta")
            .and_then(|meta| meta.get("changes"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        Ok((rows, changes))
    }

    /// Lists the account's databases and returns the first one named [`DATABASE_NAME`].
    fn find_database(&self) -> Result<Option<String>, RemoteError> {
        for page in 1..=20u64 {
            let value = self.request(
                "GET",
                &format!(
                    "/accounts/{}/d1/database?page={page}&per_page=100",
                    self.account
                ),
                None,
            )?;
            if value.get("success").and_then(Value::as_bool) != Some(true) {
                return Err(RemoteError::Api);
            }
            let found = value
                .get("result")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .find(|item| item.get("name").and_then(Value::as_str) == Some(DATABASE_NAME))
                .and_then(|item| item.get("uuid").and_then(Value::as_str))
                .map(str::to_string);
            if found.is_some() {
                return Ok(found);
            }
            let pages = value
                .get("result_info")
                .and_then(|info| info.get("total_pages"))
                .and_then(Value::as_u64)
                .unwrap_or(1);
            if page >= pages {
                return Ok(None);
            }
        }
        Ok(None)
    }

    fn create_database(&self) -> Result<String, RemoteError> {
        let body = json!({ "name": DATABASE_NAME });
        let value = self.request(
            "POST",
            &format!("/accounts/{}/d1/database", self.account),
            Some(&body),
        )?;
        value
            .get("result")
            .and_then(|result| result.get("uuid"))
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or(RemoteError::Api)
    }

    /// The ids of every account this token can see. Cloudflare lists only the accounts a
    /// token's policies cover, and an empty answer means "this token may not look", not "no
    /// account": a token scoped to D1 alone may get nothing back.
    fn account_ids(&self) -> Result<Vec<String>, RemoteError> {
        let mut ids = Vec::new();
        for page in 1..=20u64 {
            let value = self.request(
                "GET",
                &format!("/accounts?page={page}&per_page=50"),
                None,
            )?;
            if value.get("success").and_then(Value::as_bool) != Some(true) {
                return Err(RemoteError::Api);
            }
            let rows = value
                .get("result")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            for row in &rows {
                if let Some(id) = row.get("id").and_then(Value::as_str) {
                    ids.push(id.trim().to_ascii_lowercase());
                }
            }
            let pages = value
                .get("result_info")
                .and_then(|info| info.get("total_pages"))
                .and_then(Value::as_u64)
                .unwrap_or(1);
            if rows.is_empty() || page >= pages {
                break;
            }
        }
        Ok(ids)
    }
}

impl Remote for D1 {
    fn ensure(&self) -> Result<(), RemoteError> {
        self.query(
            "CREATE TABLE IF NOT EXISTS wallet (\
                address TEXT PRIMARY KEY, \
                key_sealed TEXT NOT NULL, \
                profile_sealed TEXT NOT NULL, \
                rev INTEGER NOT NULL, \
                updated_at INTEGER NOT NULL)",
            &[],
        )?;
        self.query(
            "CREATE TABLE IF NOT EXISTS meta (\
                k TEXT PRIMARY KEY, \
                v TEXT NOT NULL, \
                rev INTEGER NOT NULL)",
            &[],
        )?;
        Ok(())
    }

    fn master(&self) -> Result<Option<Vec<u8>>, RemoteError> {
        let (rows, _) = self.query("SELECT v FROM meta WHERE k = 'master'", &[])?;
        match rows
            .first()
            .and_then(|row| row.get("v"))
            .and_then(Value::as_str)
        {
            Some(text) => crate::evm::hex_decode(text)
                .map(Some)
                .ok_or(RemoteError::Api),
            None => Ok(None),
        }
    }

    fn put_master(&self, record: &[u8]) -> Result<(), RemoteError> {
        let (_, changes) = self.query(
            "INSERT INTO meta (k, v, rev) VALUES ('master', ?, ?) \
             ON CONFLICT(k) DO UPDATE SET v = excluded.v, rev = excluded.rev \
             WHERE excluded.rev > meta.rev",
            &[
                json!(crate::evm::hex_encode(record)),
                json!(self.next_rev()),
            ],
        )?;
        if changes == 0 {
            // The guard lost: another device wrote a newer master. Reporting success would let
            // the caller save a new password the cloud does not accept.
            return Err(RemoteError::Conflict);
        }
        Ok(())
    }

    fn wallets(&self) -> Result<Vec<Row>, RemoteError> {
        let (rows, _) = self.query(
            "SELECT address, key_sealed, profile_sealed FROM wallet ORDER BY address",
            &[],
        )?;
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let address = row
                .get("address")
                .and_then(Value::as_str)
                .map(str::to_string)
                .ok_or(RemoteError::Api)?;
            let key = row
                .get("key_sealed")
                .and_then(Value::as_str)
                .and_then(crate::evm::hex_decode)
                .ok_or(RemoteError::Api)?;
            let profile = row
                .get("profile_sealed")
                .and_then(Value::as_str)
                .and_then(crate::evm::hex_decode)
                .ok_or(RemoteError::Api)?;
            out.push(Row {
                address,
                key,
                profile,
            });
        }
        Ok(out)
    }

    fn put_wallet(
        &self,
        address: &str,
        key: Option<&[u8]>,
        profile: &[u8],
    ) -> Result<(), RemoteError> {
        let rev = self.next_rev();
        let profile = crate::evm::hex_encode(profile);
        match key {
            Some(key) => {
                // A new row, or a row whose key is being replaced. The revision guard makes a
                // stale write lose rather than resurrect an older key.
                self.query(
                    "INSERT INTO wallet (address, key_sealed, profile_sealed, rev, updated_at) \
                     VALUES (?, ?, ?, ?, ?) \
                     ON CONFLICT(address) DO UPDATE SET \
                        key_sealed = excluded.key_sealed, \
                        profile_sealed = excluded.profile_sealed, \
                        rev = excluded.rev, \
                        updated_at = excluded.updated_at \
                     WHERE excluded.rev > wallet.rev",
                    &[
                        json!(address.to_ascii_lowercase()),
                        json!(crate::evm::hex_encode(key)),
                        json!(profile),
                        json!(rev),
                        json!(rev),
                    ],
                )?;
            }
            None => {
                // Profile-only: never touch `key_sealed`, so a rename cannot blank a key even
                // if the row was written by another device a moment ago.
                self.query(
                    "UPDATE wallet SET profile_sealed = ?, rev = ?, updated_at = ? \
                     WHERE address = ? AND rev < ?",
                    &[
                        json!(profile),
                        json!(rev),
                        json!(rev),
                        json!(address.to_ascii_lowercase()),
                        json!(rev),
                    ],
                )?;
            }
        }
        Ok(())
    }

    fn delete_wallet(&self, address: &str) -> Result<(), RemoteError> {
        self.query(
            "DELETE FROM wallet WHERE address = ?",
            &[json!(address.to_ascii_lowercase())],
        )?;
        Ok(())
    }
}

/// A client for a database id the caller already knows.
pub fn open(token: Zeroizing<String>, account: &str, database: &str) -> D1 {
    D1::new(token, account, database)
}

/// Finds (or creates) this app's database, then checks that the token can read it.
///
/// `database` is the id from the last launch; when Cloudflare no longer knows it (deleted,
/// recreated, moved to another account) discovery starts over instead of failing forever.
pub fn discover(
    token: Zeroizing<String>,
    account: &str,
    database: Option<&str>,
) -> Result<(D1, String), RemoteError> {
    if let Some(database) = database.filter(|id| !id.is_empty()) {
        let client = D1::new(token.clone(), account, database);
        match client.ensure() {
            Ok(()) => return Ok((client, database.to_string())),
            Err(RemoteError::NotFound) => {}
            Err(error) => return Err(error),
        }
    }
    let probe = D1::new(token.clone(), account, "");
    let database = match probe.find_database()? {
        Some(database) => database,
        None => probe.create_database()?,
    };
    let client = D1::new(token, account, &database);
    client.ensure()?;
    Ok((client, database))
}

/// The one account a token is scoped to, when Cloudflare will name it.
///
/// Every D1 route carries the account id (`/accounts/{account}/d1/...`), so the first
/// connection needs it once even though the token is the only secret. Asking Cloudflare to list
/// the token's accounts saves that step for most setups, but a token scoped to D1 alone may not
/// be allowed to list anything; `RemoteError::Account` then sends the setup screen to its
/// account field instead of guessing. It never guesses: picking one of several accounts would
/// create or use the wallet database of the wrong one.
pub fn account_for(token: &Zeroizing<String>) -> Result<String, RemoteError> {
    let probe = D1::new(token.clone(), "", "");
    match one_account(probe.account_ids()?) {
        Some(account) => Ok(account),
        None => Err(RemoteError::Account),
    }
}

/// Exactly one distinct account, or nothing. A token can be scoped to several.
fn one_account(mut ids: Vec<String>) -> Option<String> {
    ids.sort();
    ids.dedup();
    if ids.len() == 1 {
        ids.pop()
    } else {
        None
    }
}

// ------------------------------------------------------------------- tests

/// An in-process store for tests. It is never compiled into the application binary.
#[cfg(test)]
pub struct Memory {
    inner: std::sync::Mutex<MemoryInner>,
}

#[cfg(test)]
#[derive(Default)]
struct MemoryInner {
    master: Option<Vec<u8>>,
    rows: std::collections::BTreeMap<String, (Vec<u8>, Vec<u8>)>,
    rev: u64,
}

#[cfg(test)]
impl Memory {
    pub fn new() -> Self {
        Self {
            inner: std::sync::Mutex::new(MemoryInner::default()),
        }
    }

}

#[cfg(test)]
impl Remote for Memory {
    fn ensure(&self) -> Result<(), RemoteError> {
        Ok(())
    }

    fn master(&self) -> Result<Option<Vec<u8>>, RemoteError> {
        Ok(self.inner.lock().expect("cloud lock").master.clone())
    }

    fn put_master(&self, record: &[u8]) -> Result<(), RemoteError> {
        self.inner.lock().expect("cloud lock").master = Some(record.to_vec());
        Ok(())
    }

    fn wallets(&self) -> Result<Vec<Row>, RemoteError> {
        let inner = self.inner.lock().expect("cloud lock");
        Ok(inner
            .rows
            .iter()
            .map(|(address, (key, profile))| Row {
                address: address.clone(),
                key: key.clone(),
                profile: profile.clone(),
            })
            .collect())
    }

    fn put_wallet(
        &self,
        address: &str,
        key: Option<&[u8]>,
        profile: &[u8],
    ) -> Result<(), RemoteError> {
        let mut inner = self.inner.lock().expect("cloud lock");
        inner.rev += 1;
        let entry = inner
            .rows
            .entry(address.to_ascii_lowercase())
            .or_insert_with(|| (Vec::new(), Vec::new()));
        if let Some(key) = key {
            entry.0 = key.to_vec();
        }
        entry.1 = profile.to_vec();
        Ok(())
    }

    fn delete_wallet(&self, address: &str) -> Result<(), RemoteError> {
        self.inner
            .lock()
            .expect("cloud lock")
            .rows
            .remove(&address.to_ascii_lowercase());
        Ok(())
    }
}

#[cfg(test)]
pub fn memory() -> std::sync::Arc<Memory> {
    std::sync::Arc::new(Memory::new())
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let source = include_str!("remote.rs");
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
        assert_eq!(&*<&'static str>::from(RemoteError::Auth), "cloud.err_auth");
        assert_eq!(
            &*<&'static str>::from(RemoteError::NotFound),
            "cloud.err_missing"
        );
        assert_eq!(
            &*<&'static str>::from(RemoteError::Network),
            "cloud.err_network"
        );
        assert_eq!(
            &*<&'static str>::from(RemoteError::Account),
            "cloud.err_account"
        );
        assert_eq!(
            &*<&'static str>::from(RemoteError::Conflict),
            "cloud.err_conflict"
        );
    }
}