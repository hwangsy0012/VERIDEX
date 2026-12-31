//! VERIDEX vision and dual-mode OCR library.

pub mod assets;
pub mod background;
pub mod local_ocr;
pub mod ocr;
pub mod parser;
pub mod preprocess;
pub mod theme;
pub mod types;

pub use assets::{
    crop_norm_rect, detect_and_extract_assets, generate_sample_artwork, make_transparent_logo,
    ExtractedVisualAssets, SampleArtwork,
};
pub use background::extract_background_texture;
pub use local_ocr::{extract_local, run_local_ocr};
pub use ocr::{
    AiProviderConfig, AiProviderKind, ExtractionMode, ExtractionResult, OcrLine, OcrWord,
};
pub use parser::{parse_ocr_lines, parse_raw_text};
pub use preprocess::{
    auto_rectify, detect_card_quad, full_frame_quad, order_quad, rectify_perspective, rotate_90,
};
pub use theme::{analyze_visual_theme, lab_to_rgb, rgb_to_lab, Lab};
pub use types::{NormRect, Point2f, Result, VisionError};

pub fn engine_name() -> &'static str {
    "veridex-vision"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_name_matches_crate() {
        assert_eq!(engine_name(), "veridex-vision");
    }
}
