//! Shared OCR and dual-mode extraction pipeline types.

use image::DynamicImage;
use serde::{Deserialize, Serialize};
use veridex_core::{ContactProfile, VisualTheme};

use crate::types::NormRect;

/// A single recognized word with normalized bounding coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct OcrWord {
    pub text: String,
    pub rect: NormRect,
}

/// A single recognized line of text with its enclosing normalized bounding box.
#[derive(Debug, Clone, PartialEq)]
pub struct OcrLine {
    pub text: String,
    pub rect: NormRect,
    pub words: Vec<OcrWord>,
}

/// User-selectable extraction strategy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtractionMode {
    /// Offline-only local Windows OCR + Rust vision extraction.
    LocalOnly,
    /// Dual mode: tries AI Vision API first, transparently falling back to local OCR on failure.
    #[default]
    AiWithLocalFallback,
}

impl ExtractionMode {
    pub fn label_ko(self) -> &'static str {
        match self {
            Self::LocalOnly => "로컬 OCR / 비전 전용 (오프라인)",
            Self::AiWithLocalFallback => "듀얼 모드 (Google Gemini Helium 우선 + 로컬 자동 폴백)",
        }
    }
}

/// Supported multimodal AI Vision providers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiProviderKind {
    #[default]
    Gemini,
    OpenAiCompatible,
}

impl AiProviderKind {
    pub fn label_ko(self) -> &'static str {
        match self {
            Self::Gemini => "Google Gemini Vision",
            Self::OpenAiCompatible => "OpenAI 호환 Vision API",
        }
    }

    pub fn default_model(self) -> &'static str {
        match self {
            Self::Gemini => "gemini-helium",
            Self::OpenAiCompatible => "gpt-4o-mini",
        }
    }

    pub fn default_endpoint(self) -> &'static str {
        match self {
            Self::Gemini => "https://generativelanguage.googleapis.com/v1beta",
            Self::OpenAiCompatible => "https://api.openai.com/v1",
        }
    }
}

/// Non-secret AI provider configuration (API key lives strictly inside OS keyring).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AiProviderConfig {
    pub mode: ExtractionMode,
    pub provider: AiProviderKind,
    pub model: String,
    pub endpoint: String,
}

impl Default for AiProviderConfig {
    fn default() -> Self {
        Self {
            mode: ExtractionMode::AiWithLocalFallback,
            provider: AiProviderKind::Gemini,
            model: AiProviderKind::Gemini.default_model().to_string(),
            endpoint: AiProviderKind::Gemini.default_endpoint().to_string(),
        }
    }
}

/// Token usage metadata returned by multimodal AI Vision APIs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiUsageStats {
    pub prompt_tokens: u64,
    pub candidates_tokens: u64,
    pub thoughts_tokens: u64,
    pub total_tokens: u64,
}

/// Complete output of running the VERIDEX extraction pipeline on a business card photo.
#[derive(Debug, Clone)]
pub struct ExtractionResult {
    pub rectified_image: DynamicImage,
    pub profile: ContactProfile,
    pub visual_theme: VisualTheme,
    pub logo: Option<DynamicImage>,
    pub logo_bbox: Option<NormRect>,
    pub portrait: Option<DynamicImage>,
    pub portrait_bbox: Option<NormRect>,
    pub background: DynamicImage,
    pub ocr_lines: Vec<OcrLine>,
    pub used_ai: bool,
    pub fallback_notice: Option<String>,
    pub ai_usage: Option<AiUsageStats>,
}
