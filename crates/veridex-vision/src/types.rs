//! Shared vision geometry and error types.

use thiserror::Error;
use veridex_core::NormBbox;

#[derive(Debug, Error)]
pub enum VisionError {
    #[error("Image processing error: {0}")]
    Image(String),

    #[error("OCR engine unavailable: {0}")]
    OcrUnavailable(String),

    #[error("OCR execution failed: {0}")]
    OcrFailed(String),

    #[error("AI vision API error: {0}")]
    AiApi(String),

    #[error("Invalid AI response JSON: {0}")]
    InvalidAiResponse(String),
}

pub type Result<T> = std::result::Result<T, VisionError>;

/// 2D floating-point image coordinate in pixel units.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point2f {
    pub x: f32,
    pub y: f32,
}

impl Point2f {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn dist(self, other: Self) -> f32 {
        ((self.x - other.x).powi(2) + (self.y - other.y).powi(2)).sqrt()
    }
}

/// Normalized axis-aligned rectangle `[x, y, width, height]` in `0.0..=1.0`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct NormRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl NormRect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        let x = x.clamp(0.0, 1.0);
        let y = y.clamp(0.0, 1.0);
        let w = w.clamp(0.0, 1.0 - x);
        let h = h.clamp(0.0, 1.0 - y);
        Self { x, y, w, h }
    }

    pub fn to_bbox(self) -> NormBbox {
        [self.x, self.y, self.w, self.h]
    }

    pub fn from_bbox(b: NormBbox) -> Self {
        Self::new(b[0], b[1], b[2], b[3])
    }

    pub fn from_pixel_rect(x: u32, y: u32, w: u32, h: u32, img_w: u32, img_h: u32) -> Self {
        let iw = img_w.max(1) as f32;
        let ih = img_h.max(1) as f32;
        Self::new(x as f32 / iw, y as f32 / ih, w as f32 / iw, h as f32 / ih)
    }

    pub fn to_pixel_rect(self, img_w: u32, img_h: u32) -> (u32, u32, u32, u32) {
        let x = (self.x * img_w as f32)
            .round()
            .clamp(0.0, img_w.saturating_sub(1) as f32) as u32;
        let y = (self.y * img_h as f32)
            .round()
            .clamp(0.0, img_h.saturating_sub(1) as f32) as u32;
        let w = ((self.w * img_w as f32).round() as u32)
            .max(1)
            .min(img_w.saturating_sub(x).max(1));
        let h = ((self.h * img_h as f32).round() as u32)
            .max(1)
            .min(img_h.saturating_sub(y).max(1));
        (x, y, w, h)
    }

    pub fn area(self) -> f32 {
        self.w * self.h
    }

    pub fn right(self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(self) -> f32 {
        self.y + self.h
    }

    pub fn intersects(self, other: Self) -> bool {
        self.x < other.right()
            && self.right() > other.x
            && self.y < other.bottom()
            && self.bottom() > other.y
    }

    pub fn expand(self, pad_x: f32, pad_y: f32) -> Self {
        Self::new(
            self.x - pad_x,
            self.y - pad_y,
            self.w + pad_x * 2.0,
            self.h + pad_y * 2.0,
        )
    }
}
