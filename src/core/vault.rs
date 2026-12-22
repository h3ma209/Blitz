//! Local vault file + `{{vault:key}}` resolution (beside `secret://`).
//!
//! File: `{data_dir}/blitz/vault.json` — flat `{ "key": "value", … }`.
//! Also falls back to SecretsStore service `Blitz (vault)` / account=`key`.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::secrets::{service_name, SecretsStore};

/// Keychain / store account_id used for vault entries.
pub const VAULT_ACCOUNT_ID: &str = "vault";

#[derive(Debug, Error)]
pub enum VaultError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultStore {
    #[serde(default)]
    pub entries: HashMap<String, String>,
    /// Keys whose secret values live in the OS Keychain (`SecretsStore`) rather than `vault.json`.
    #[serde(default)]
    pub keychain_keys: BTreeSet<String>,
}

impl VaultStore {
    pub fn path_under(root: &Path) -> PathBuf {
        root.join("vault.json")
    }

    pub fn load(root: &Path) -> Result<Self, VaultError> {
        let path = Self::path_under(root);
        if !path.exists() {
            return Ok(Self::default());
        }
        let text = fs::read_to_string(path)?;
        Ok(serde_json::from_str(&text)?)
    }

    pub fn save(&self, root: &Path) -> Result<(), VaultError> {
        if crate::storage::json_store::is_read_only() {
            return Ok(());
        }
        fs::create_dir_all(root)?;
        let path = Self::path_under(root);
        let tmp_path = root.join(format!("vault.json.tmp.{}", uuid::Uuid::new_v4()));
        let text = serde_json::to_string_pretty(self)?;
        fs::write(&tmp_path, text)?;
        fs::rename(&tmp_path, &path)?;
        Ok(())
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.entries.get(key).map(|s| s.as_str())
    }

    pub fn set(&mut self, key: impl Into<String>, value: impl Into<String>) {
        self.entries.insert(key.into(), value.into());
    }

    /// Store a secret in `SecretsStore` (OS Keychain) and track its key name without writing the value to `vault.json`.
    pub fn store_in_keychain(
        &mut self,
        store: &dyn SecretsStore,
        key: &str,
        value: &str,
    ) -> Result<(), String> {
        let k = key.trim();
        if k.is_empty() {
            return Err("vault key cannot be empty".into());
        }
        store
            .set(&service_name(VAULT_ACCOUNT_ID), k, value)
            .map_err(|e| e.to_string())?;
        self.keychain_keys.insert(k.to_string());
        self.entries.remove(k);
        Ok(())
    }

    /// Delete a secret from `SecretsStore` (OS Keychain) and untrack its key name.
    pub fn delete_from_keychain(&mut self, store: &dyn SecretsStore, key: &str) -> Result<(), String> {
        let k = key.trim();
        if k.is_empty() {
            return Ok(());
        }
        let _ = store.delete(&service_name(VAULT_ACCOUNT_ID), k);
        self.keychain_keys.remove(k);
        Ok(())
    }

    /// Read all tracked keychain-backed `(key, value)` pairs from `SecretsStore`.
    pub fn keychain_rows(&self, store: &dyn SecretsStore) -> Vec<(String, String)> {
        let svc = service_name(VAULT_ACCOUNT_ID);
        self.keychain_keys
            .iter()
            .map(|k| {
                let val = store.get(&svc, k).unwrap_or_default();
                (k.clone(), val)
            })
            .collect()
    }

    /// Move all plaintext `entries` into `SecretsStore` (OS Keychain) and clear plaintext `entries`.
    pub fn migrate_entries_to_keychain(&mut self, store: &dyn SecretsStore) -> Result<usize, String> {
        let keys: Vec<(String, String)> = self
            .entries
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let mut moved = 0;
        for (k, v) in keys {
            self.store_in_keychain(store, &k, &v)?;
            moved += 1;
        }
        Ok(moved)
    }
}

/// Resolve a vault key: in-memory/file map first, then SecretsStore.
pub fn resolve_vault_key(
    vault: &VaultStore,
    store: Option<&dyn SecretsStore>,
    key: &str,
) -> Option<String> {
    if let Some(v) = vault.get(key) {
        return Some(v.to_string());
    }
    if let Some(store) = store {
        if let Ok(v) = store.get(&service_name(VAULT_ACCOUNT_ID), key) {
            return Some(v);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::InMemorySecrets;
    use std::env;

    #[test]
    fn vault_file_roundtrip() {
        let dir = env::temp_dir().join(format!("blitz-vault-{}", uuid::Uuid::new_v4()));
        let mut v = VaultStore::default();
        v.set("api_token", "tok-1");
        v.save(&dir).unwrap();
        let loaded = VaultStore::load(&dir).unwrap();
        assert_eq!(loaded.get("api_token"), Some("tok-1"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_falls_back_to_secrets() {
        let vault = VaultStore::default();
        let store = InMemorySecrets::default();
        store
            .set(&service_name(VAULT_ACCOUNT_ID), "secret_key", "from-kc")
            .unwrap();
        assert_eq!(
            resolve_vault_key(&vault, Some(&store), "secret_key").as_deref(),
            Some("from-kc")
        );
    }

    #[test]
    fn keychain_store_migrate_and_delete() {
        let dir = env::temp_dir().join(format!("blitz-vault-kc-{}", uuid::Uuid::new_v4()));
        let store = InMemorySecrets::default();
        let mut vault = VaultStore::default();
        vault.set("token_a", "val_a");
        vault.set("token_b", "val_b");

        let moved = vault.migrate_entries_to_keychain(&store).unwrap();
        assert_eq!(moved, 2);
        assert!(vault.entries.is_empty());
        assert_eq!(vault.keychain_keys.len(), 2);
        vault.save(&dir).unwrap();

        let loaded = VaultStore::load(&dir).unwrap();
        assert!(loaded.entries.is_empty());
        assert_eq!(
            resolve_vault_key(&loaded, Some(&store), "token_a").as_deref(),
            Some("val_a")
        );
        assert_eq!(loaded.keychain_rows(&store).len(), 2);

        let mut loaded = loaded;
        loaded.delete_from_keychain(&store, "token_a").unwrap();
        assert_eq!(resolve_vault_key(&loaded, Some(&store), "token_a"), None);
        let _ = fs::remove_dir_all(&dir);
    }
}
