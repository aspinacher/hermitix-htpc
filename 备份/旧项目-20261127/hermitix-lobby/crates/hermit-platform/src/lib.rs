//! 平台适配（ADR-001/008）：密钥存储端口与实现。
use hermit_core::{HermitError, HermitResult};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// 密钥存储端口：凭据不入 SQLite、不入日志（ADR-008）。
pub trait SecretStore: Send + Sync {
    fn set_secret(&self, service: &str, key: &str, value: &str) -> HermitResult<()>;
    fn get_secret(&self, service: &str, key: &str) -> HermitResult<Option<String>>;
    fn delete_secret(&self, service: &str, key: &str) -> HermitResult<()>;
}

/// 开发与测试用内存实现。
pub struct InMemorySecretStore {
    map: Mutex<HashMap<String, String>>,
}

impl InMemorySecretStore {
    pub fn new() -> Self {
        Self { map: Mutex::new(HashMap::new()) }
    }

    fn k(service: &str, key: &str) -> String {
        format!("{service}/{key}")
    }
}

impl Default for InMemorySecretStore {
    fn default() -> Self {
        Self::new()
    }
}

impl SecretStore for InMemorySecretStore {
    fn set_secret(&self, service: &str, key: &str, value: &str) -> HermitResult<()> {
        self.map.lock().unwrap().insert(Self::k(service, key), String::from(value));
        Ok(())
    }

    fn get_secret(&self, service: &str, key: &str) -> HermitResult<Option<String>> {
        Ok(self.map.lock().unwrap().get(&Self::k(service, key)).cloned())
    }

    fn delete_secret(&self, service: &str, key: &str) -> HermitResult<()> {
        self.map.lock().unwrap().remove(&Self::k(service, key));
        Ok(())
    }
}

#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
pub struct KeyringSecretStore;

#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
impl KeyringSecretStore {
    fn entry(&self, service: &str, key: &str) -> HermitResult<keyring::Entry> {
        keyring::Entry::new(service, key).map_err(|e| HermitError::Internal(format!("keyring entry: {e}")))
    }
}

#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
impl SecretStore for KeyringSecretStore {
    fn set_secret(&self, service: &str, key: &str, value: &str) -> HermitResult<()> {
        self.entry(service, key)?.set_password(value)
            .map_err(|e| HermitError::Internal(format!("keyring set: {e}")))
    }

    fn get_secret(&self, service: &str, key: &str) -> HermitResult<Option<String>> {
        match self.entry(service, key)?.get_password() {
            Ok(v) => Ok(Some(v)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(HermitError::Internal(format!("keyring get: {e}"))),
        }
    }

    fn delete_secret(&self, service: &str, key: &str) -> HermitResult<()> {
        match self.entry(service, key)?.delete_credential() {
            Ok(()) => Ok(()),
            Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(HermitError::Internal(format!("keyring delete: {e}"))),
        }
    }
}

/// 默认实现：三桌面平台用系统密钥库，其余目标回退内存实现。
pub fn default_secret_store() -> Arc<dyn SecretStore> {
    #[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
    {
        Arc::new(KeyringSecretStore)
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        Arc::new(InMemorySecretStore::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_memory_store_set_get_delete() {
        let s = InMemorySecretStore::new();
        s.set_secret("hermit", "steam_key", "abc").unwrap();
        assert_eq!(s.get_secret("hermit", "steam_key").unwrap(), Some(String::from("abc")));
        s.set_secret("hermit", "steam_key", "def").unwrap();
        assert_eq!(s.get_secret("hermit", "steam_key").unwrap(), Some(String::from("def")));
        s.delete_secret("hermit", "steam_key").unwrap();
        assert_eq!(s.get_secret("hermit", "steam_key").unwrap(), None);
    }
}
