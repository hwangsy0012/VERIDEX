//! VERIDEX local storage and cross-platform cloud sync library.

pub mod assets;
pub mod error;
pub mod export;
pub mod file_db;
pub mod folder_remote;
pub mod gdrive;
pub mod local_db;
pub mod oauth;
pub mod remote;
pub mod secrets;
pub mod sync_engine;

pub use assets::{atomic_write, sha256_hex, validate_asset_filename, AssetStore};
pub use error::{Result, SyncError};
pub use export::{
    export_backup_zip, export_csv, export_printable_card_html, export_vcard,
    render_printable_card_html, restore_backup_zip, BackupManifest, RestoreReport,
};
pub use file_db::{
    decrypt_db_bytes, encrypt_db_bytes, inspect_file_db, FileDbStatus, LightweightFileDb,
};
pub use folder_remote::{detect_google_drive_desktop_dir, LocalFolderRemoteStorage};
pub use gdrive::{DriveFileMeta, GoogleDriveClient};
pub use local_db::{CardSyncMeta, LocalRepository, SearchHit};
pub use oauth::{
    authorize_interactive, build_auth_url, generate_pkce, refresh_access_token, PkceChallenge,
    DRIVE_SCOPE,
};
pub use remote::RemoteBackend;
pub use secrets::{
    delete_file_db_password, delete_secret, file_db_password_account, has_file_db_password,
    has_secret, load_file_db_password, load_secret, store_file_db_password, store_secret,
    KEY_AI_API, KEY_GDRIVE_CLIENT_ID, KEY_GDRIVE_CLIENT_SECRET, KEY_GDRIVE_REFRESH_TOKEN,
};
pub use sync_engine::{sync_with_remote, sync_with_remote_for_device, SyncReport};

pub fn storage_module_name() -> &'static str {
    "veridex-sync"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storage_module_name_matches_crate() {
        assert_eq!(storage_module_name(), "veridex-sync");
    }
}
