//! VERIDEX vision and dual-mode OCR library.

pub mod ai_ocr;
pub mod assets;
pub mod background;
pub mod io;
pub mod local_ocr;
pub mod ocr;
pub mod parser;
pub mod preprocess;
pub mod sheet;
pub mod theme;
pub mod types;

pub use ai_ocr::{
    build_gemini_request_body, build_gemini_sheet_request_body, build_openai_request_body,
    extract_business_card, extract_gemini_text_and_usage, extract_sheet_with_ai, extract_with_ai,
    parse_ai_bbox, parse_ai_json_into_result, parse_ai_sheet_json_into_result,
    strip_markdown_fences, test_ai_connection, AiConnectionTestReport, SheetAiCardResult,
    SheetAiExtractionResult,
};
pub use assets::{
    crop_norm_rect, detect_and_extract_assets, generate_sample_artwork, make_transparent_logo,
    ExtractedVisualAssets, SampleArtwork,
};
pub use background::extract_background_texture;
pub use io::{load_document_pages, load_image_bytes, load_image_file, load_pdf_bytes};
pub use local_ocr::{extract_local, extract_with_external_ocr_lines, run_local_ocr};
pub use ocr::{
    AiProviderConfig, AiProviderKind, AiUsageStats, ExtractionMode, ExtractionResult, OcrLine,
    OcrWord,
};
pub use parser::{parse_ocr_lines, parse_raw_text};
pub use preprocess::{
    auto_rectify, detect_card_quad, full_frame_quad, order_quad, rectify_perspective, rotate_90,
};
pub use sheet::{
    detect_sheet_cards, render_sheet_preview, DetectedSheetCard, SheetDetectionResult,
    MAX_CARDS_PER_SHEET,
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
