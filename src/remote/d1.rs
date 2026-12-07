//! The D1 client: one statement per request over Cloudflare's REST API, with the revision
//! guards that make a stale write lose. Every route carries the account id, so discovery of
//! the account and the database lives here too.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use zeroize::Zeroizing;

use super::{DATABASE_NAME, Remote, RemoteError, Row};

const API: &str = "https://api.cloudflare.com/client/v4";
const TIMEOUT: Duration = Duration::from_secs(12);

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
        let auth = format!("Bearer {}", self.token.as_str());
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

    fn send_settings(&self) -> Result<Option<Vec<u8>>, RemoteError> {
        let (rows, _) = self.query("SELECT v FROM meta WHERE k = 'send_settings'", &[])?;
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

    fn put_send_settings(&self, record: &[u8]) -> Result<(), RemoteError> {
        let (_, changes) = self.query(
            "INSERT INTO meta (k, v, rev) VALUES ('send_settings', ?, ?) \
             ON CONFLICT(k) DO UPDATE SET v = excluded.v, rev = excluded.rev \
             WHERE excluded.rev > meta.rev",
            &[
                json!(crate::evm::hex_encode(record)),
                json!(self.next_rev()),
            ],
        )?;
        if changes == 0 {
            // Another device saved newer settings. The caller reads the winning row back, so
            // the local copy is replaced by the newer choice instead of silently winning.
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
pub(super) fn one_account(mut ids: Vec<String>) -> Option<String> {
    ids.sort();
    ids.dedup();
    if ids.len() == 1 {
        ids.pop()
    } else {
        None
    }
}
