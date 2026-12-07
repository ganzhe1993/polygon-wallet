//! An in-process `Remote` for tests and scenes. Never compiled into the application binary.

use super::{Remote, RemoteError, Row};

/// An in-process store for tests. It is never compiled into the application binary.
#[cfg(test)]
pub struct Memory {
    inner: std::sync::Mutex<MemoryInner>,
}

#[cfg(test)]
#[derive(Default)]
struct MemoryInner {
    master: Option<Vec<u8>>,
    send_settings: Option<Vec<u8>>,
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

    fn send_settings(&self) -> Result<Option<Vec<u8>>, RemoteError> {
        Ok(self
            .inner
            .lock()
            .expect("cloud lock")
            .send_settings
            .clone())
    }

    fn put_send_settings(&self, record: &[u8]) -> Result<(), RemoteError> {
        self.inner.lock().expect("cloud lock").send_settings = Some(record.to_vec());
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
