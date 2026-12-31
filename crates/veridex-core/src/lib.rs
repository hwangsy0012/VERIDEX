//! VERIDEX core library.
//!
//! Platform-independent domain models, JSON schema v1, color utilities,
//! search normalization, duplicate detection, and conflict-free merging.

pub const APP_NAME: &str = "VERIDEX";
pub const APP_SUBTITLE: &str = "Executive Business Card & Relationship Index";
pub const APP_SUBTITLE_KO: &str = "프로페셔널 명함·인물 기록 원장";
pub const SCHEMA_VERSION: u32 = 1;

/// Returns the semantic version compiled into the workspace.
pub fn app_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metadata_constants_are_valid() {
        assert_eq!(APP_NAME, "VERIDEX");
        assert!(!app_version().is_empty());
        assert_eq!(SCHEMA_VERSION, 1);
    }
}
