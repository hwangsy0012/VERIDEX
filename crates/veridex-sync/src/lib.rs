//! VERIDEX local storage and cross-platform cloud sync library.
//!
//! Manages local SQLite indexing, per-card asset folders, exports,
//! OS keyring secrets, and Google Drive synchronization.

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
