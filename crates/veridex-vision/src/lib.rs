//! VERIDEX vision and dual-mode OCR library.

pub mod preprocess;
pub mod theme;
pub mod types;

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
