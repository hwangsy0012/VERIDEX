//! VERIDEX local storage and cross-platform cloud sync library.

pub mod assets;
pub mod error;
pub mod local_db;

pub use assets::{atomic_write, sha256_hex, validate_asset_filename, AssetStore};
pub use error::{Result, SyncError};
pub use local_db::{CardSyncMeta, LocalRepository};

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
