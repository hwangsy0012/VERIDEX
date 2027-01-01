//! OS keyring secret storage wrapper (Windows Credential Manager).
//!
//! API keys and OAuth tokens are stored exclusively via the OS credential vault
//! and are never persisted in SQLite, JSON, TOML, or log messages.

use std::path::Path;

use keyring::Entry;

use crate::assets::sha256_hex;
use crate::error::{Result, SyncError};

const SERVICE_NAME: &str = "VERIDEX";

pub const KEY_AI_API: &str = "ai_vision_api_key";
pub const KEY_GDRIVE_CLIENT_ID: &str = "gdrive_client_id";
pub const KEY_GDRIVE_CLIENT_SECRET: &str = "gdrive_client_secret";
pub const KEY_GDRIVE_REFRESH_TOKEN: &str = "gdrive_refresh_token";

fn entry_for(account: &str) -> Result<Entry> {
    Entry::new(SERVICE_NAME, account).map_err(|e| SyncError::Remote(format!("keyring init: {e}")))
}

/// Saves a secret string under the VERIDEX OS credential vault entry.
pub fn store_secret(account: &str, secret: &str) -> Result<()> {
    let trimmed = secret.trim();
    if trimmed.is_empty() {
        return delete_secret(account);
    }
    entry_for(account)?
        .set_password(trimmed)
        .map_err(|e| SyncError::Remote(format!("keyring save: {e}")))
}

/// Retrieves a secret string if present.
pub fn load_secret(account: &str) -> Option<String> {
    let entry = entry_for(account).ok()?;
    match entry.get_password() {
        Ok(val) if !val.trim().is_empty() => Some(val),
        _ => None,
    }
}

/// Removes a stored secret if present.
pub fn delete_secret(account: &str) -> Result<()> {
    let entry = entry_for(account)?;
    match entry.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(SyncError::Remote(format!("keyring delete: {e}"))),
    }
}

/// Returns true if a non-empty secret is currently saved.
pub fn has_secret(account: &str) -> bool {
    load_secret(account).is_some()
}

/// Derives a stable, path-scoped OS keyring account key for a lightweight SQLite file DB password.
pub fn file_db_password_account(path: &Path) -> String {
    let normalized = path
        .canonicalize()
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .to_string();
    #[cfg(windows)]
    let normalized = normalized.to_lowercase();
    let digest = sha256_hex(normalized.as_bytes());
    format!("sqlite_file_db_pw_{}", &digest[..16])
}

/// Securely stores the encryption password for a lightweight SQLite file DB in the OS credential vault.
pub fn store_file_db_password(path: &Path, password: &str) -> Result<()> {
    let acct = file_db_password_account(path);
    store_secret(&acct, password)
}

/// Loads the saved encryption password for a lightweight SQLite file DB, if present.
pub fn load_file_db_password(path: &Path) -> Option<String> {
    let acct = file_db_password_account(path);
    load_secret(&acct)
}

/// Deletes the saved encryption password for a lightweight SQLite file DB.
pub fn delete_file_db_password(path: &Path) -> Result<()> {
    let acct = file_db_password_account(path);
    delete_secret(&acct)
}

/// Returns true if a password is stored in the OS credential vault for the given file DB path.
pub fn has_file_db_password(path: &Path) -> bool {
    load_file_db_password(path).is_some()
}
