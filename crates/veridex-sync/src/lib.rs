//! VERIDEX local storage and cross-platform cloud sync library.

pub mod assets;
pub mod error;
pub mod export;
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
pub use folder_remote::LocalFolderRemoteStorage;
pub use gdrive::{DriveFileMeta, GoogleDriveClient};
pub use local_db::{CardSyncMeta, LocalRepository, SearchHit};
pub use oauth::{
    authorize_interactive, build_auth_url, generate_pkce, refresh_access_token, PkceChallenge,
    DRIVE_SCOPE,
};
pub use remote::RemoteBackend;
pub use secrets::{
    delete_secret, has_secret, load_secret, store_secret, KEY_AI_API, KEY_GDRIVE_CLIENT_ID,
    KEY_GDRIVE_CLIENT_SECRET, KEY_GDRIVE_REFRESH_TOKEN,
};
pub use sync_engine::{sync_with_remote, SyncReport};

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
