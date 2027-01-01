//! VERIDEX core library.
//!
//! Platform-independent domain models, JSON schema v1, WCAG color utilities,
//! and conflict-free cross-platform merge logic.

pub mod color;
pub mod dedup;
pub mod merge;
pub mod model;
pub mod search;

pub use color::{
    classify_color_family, classify_hex_family, contrast_ratio, format_hex_rgb, is_dark_hex,
    parse_hex_rgb, recommended_text_color, relative_luminance, ColorFamily,
};
pub use dedup::{find_duplicates, merge_duplicate_into, DuplicateMatch};
pub use merge::{merge_cards, MergeOutcome};
pub use model::{
    device_column_name, new_memo_id, new_uuid, BackgroundType, BusinessCard, CardAssets, CardMemo,
    CloudIndex, ContactProfile, CropRegions, ExtraField, ForeignProfile, IndexEntry, MemoFieldTag,
    NormBbox, SearchFilter, SortOrder, SyncDeviceSlot, VisualTheme, MAX_SYNC_DEVICES,
};
pub use search::{
    card_choseong_blob, card_phone_digits_blob, extract_choseong, is_choseong_jamo,
    is_choseong_query, normalize_phone_digits,
};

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
