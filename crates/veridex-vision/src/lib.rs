//! VERIDEX vision and dual-mode OCR library.
//!
//! Provides card rectification, CIELAB dominant palette analysis,
//! logo/portrait/background extraction, and local/AI OCR pipelines.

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
