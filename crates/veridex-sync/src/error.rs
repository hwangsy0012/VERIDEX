//! Error types for `veridex-sync`.

use thiserror::Error;
use veridex_core::SyncDeviceSlot;

#[derive(Debug, Error)]
pub enum SyncError {
    #[error("SQLite database error: {0}")]
    Db(#[from] rusqlite::Error),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("Card not found: {0}")]
    NotFound(String),

    #[error("Memo not found: {0}")]
    MemoNotFound(String),

    #[error("Invalid asset filename: {0}")]
    InvalidAssetName(String),

    #[error("Password required for encrypted file DB: {0}")]
    PasswordRequired(String),

    #[error("Invalid password or corrupted encrypted file DB")]
    InvalidPassword,

    #[error("Device sync limit reached (max 5): incoming='{incoming_device}'")]
    DeviceLimitReached {
        incoming_device: String,
        existing_devices: Vec<SyncDeviceSlot>,
    },

    #[error("Remote storage error: {0}")]
    Remote(String),
}

pub type Result<T> = std::result::Result<T, SyncError>;
