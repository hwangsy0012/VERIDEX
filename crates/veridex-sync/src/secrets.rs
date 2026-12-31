//! OS keyring secret storage wrapper (Windows Credential Manager).
//!
//! API keys and OAuth tokens are stored exclusively via the OS credential vault
//! and are never persisted in SQLite, JSON, TOML, or log messages.

use keyring::Entry;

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
