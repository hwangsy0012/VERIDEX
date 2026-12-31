//! Local offline OCR engine backed by Windows WinRT `Windows.Media.Ocr` (Korean + English).

use image::DynamicImage;

use crate::assets::detect_and_extract_assets;
use crate::ocr::{ExtractionResult, OcrLine, OcrWord};
use crate::parser::parse_ocr_lines;
use crate::preprocess::auto_rectify;
use crate::theme::analyze_visual_theme;
use crate::types::{NormRect, Result, VisionError};

/// Runs local OCR on `image` and returns recognized lines with normalized bounding boxes.
#[cfg(windows)]
pub fn run_local_ocr(image: &DynamicImage) -> Result<Vec<OcrLine>> {
    use windows::core::HSTRING;
    use windows::Globalization::Language;
    use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::Streams::DataWriter;

    let max_dim =
        OcrEngine::MaxImageDimension().map_err(|e| VisionError::OcrUnavailable(e.to_string()))?;
    let working = if image.width() > max_dim || image.height() > max_dim {
        image.resize(max_dim, max_dim, image::imageops::FilterType::Triangle)
    } else {
        image.clone()
    };

    let w = working.width();
    let h = working.height();
    let rgba = working.to_rgba8();

    let writer = DataWriter::new().map_err(|e| VisionError::OcrFailed(e.to_string()))?;
    writer
        .WriteBytes(rgba.as_raw())
        .map_err(|e| VisionError::OcrFailed(e.to_string()))?;
    let buffer = writer
        .DetachBuffer()
        .map_err(|e| VisionError::OcrFailed(e.to_string()))?;

    let bitmap =
        SoftwareBitmap::CreateCopyFromBuffer(&buffer, BitmapPixelFormat::Rgba8, w as i32, h as i32)
            .map_err(|e| VisionError::OcrFailed(e.to_string()))?;

    let ko_lang = Language::CreateLanguage(&HSTRING::from("ko"))
        .map_err(|e| VisionError::OcrUnavailable(e.to_string()))?;

    let engine = if OcrEngine::IsLanguageSupported(&ko_lang).unwrap_or(false) {
        OcrEngine::TryCreateFromLanguage(&ko_lang)
    } else {
        OcrEngine::TryCreateFromUserProfileLanguages()
    }
    .map_err(|e| VisionError::OcrUnavailable(e.to_string()))?;

    let mut lines = recognize_with_engine(&engine, &bitmap, w, h)?;

    // Optional English secondary pass for sharper email/URL/domain tokens
    if let Ok(en_lang) = Language::CreateLanguage(&HSTRING::from("en-US")) {
        if OcrEngine::IsLanguageSupported(&en_lang).unwrap_or(false) {
            if let Ok(en_engine) = OcrEngine::TryCreateFromLanguage(&en_lang) {
                if let Ok(en_lines) = recognize_with_engine(&en_engine, &bitmap, w, h) {
                    merge_english_hints(&mut lines, en_lines);
                }
            }
        }
    }

    lines.sort_by(|a, b| {
        a.rect
            .y
            .partial_cmp(&b.rect.y)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| {
                a.rect
                    .x
                    .partial_cmp(&b.rect.x)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
    });

    let _ = OcrWord {
        text: String::new(),
        rect: NormRect::default(),
    };
    Ok(lines)
}

#[cfg(windows)]
fn recognize_with_engine(
    engine: &windows::Media::Ocr::OcrEngine,
    bitmap: &windows::Graphics::Imaging::SoftwareBitmap,
    img_w: u32,
    img_h: u32,
) -> Result<Vec<OcrLine>> {
    let result = engine
        .RecognizeAsync(bitmap)
        .map_err(|e| VisionError::OcrFailed(e.to_string()))?
        .get()
        .map_err(|e| VisionError::OcrFailed(e.to_string()))?;

    let ocr_lines = result
        .Lines()
        .map_err(|e| VisionError::OcrFailed(e.to_string()))?;

    let mut out = Vec::new();
    for line in ocr_lines {
        let text = line.Text().map(|s| s.to_string()).unwrap_or_default();
        let trimmed = text.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut words = Vec::new();
        let mut min_x = f32::MAX;
        let mut min_y = f32::MAX;
        let mut max_r = 0.0_f32;
        let mut max_b = 0.0_f32;

        if let Ok(line_words) = line.Words() {
            for word in line_words {
                let wt = word.Text().map(|s| s.to_string()).unwrap_or_default();
                if let Ok(br) = word.BoundingRect() {
                    let nr = NormRect::from_pixel_rect(
                        br.X.max(0.0) as u32,
                        br.Y.max(0.0) as u32,
                        br.Width.max(1.0) as u32,
                        br.Height.max(1.0) as u32,
                        img_w,
                        img_h,
                    );
                    min_x = min_x.min(nr.x);
                    min_y = min_y.min(nr.y);
                    max_r = max_r.max(nr.right());
                    max_b = max_b.max(nr.bottom());
                    words.push(OcrWord { text: wt, rect: nr });
                }
            }
        }

        let line_rect = if max_r > min_x && max_b > min_y {
            NormRect::new(min_x, min_y, max_r - min_x, max_b - min_y)
        } else {
            NormRect::default()
        };

        out.push(OcrLine {
            text: trimmed.to_string(),
            rect: line_rect,
            words,
        });
    }
    Ok(out)
}

#[cfg(windows)]
fn merge_english_hints(ko_lines: &mut [OcrLine], en_lines: Vec<OcrLine>) {
    for el in en_lines {
        let lower = el.text.to_lowercase();
        let is_ascii_contact =
            lower.contains('@') || lower.contains("www.") || lower.contains("http");
        if !is_ascii_contact {
            continue;
        }
        if let Some(target) = ko_lines.iter_mut().find(|kl| kl.rect.intersects(el.rect)) {
            if el.text.contains('@') && !target.text.contains('@') {
                target.text = el.text.clone();
            }
        }
    }
}

#[cfg(not(windows))]
pub fn run_local_ocr(_image: &DynamicImage) -> Result<Vec<OcrLine>> {
    Err(VisionError::OcrUnavailable(
        "Local Windows OCR is only available on Windows".into(),
    ))
}

/// Scores horizontal OCR readability so sideways-scanned cards can be auto-rotated upright.
fn horizontal_ocr_score(lines: &[OcrLine]) -> f32 {
    lines
        .iter()
        .map(|l| {
            let char_count = l.text.chars().count() as f32;
            let orient_bonus = if l.rect.w > l.rect.h * 1.15 {
                1.35
            } else {
                0.75
            };
            char_count * orient_bonus
        })
        .sum()
}

/// Runs the complete offline local extraction pipeline:
/// rectification → upright auto-orientation (for sideways portrait scans) →
/// WinRT OCR → visual theme analysis → logo/portrait/background extraction.
pub fn extract_local(raw_image: &DynamicImage) -> ExtractionResult {
    let (mut rectified, _) = auto_rectify(raw_image);
    let (mut ocr_lines, fallback_notice) = match run_local_ocr(&rectified) {
        Ok(lines) => (lines, None),
        Err(err) => (Vec::new(), Some(format!("로컬 OCR 오류: {err}"))),
    };

    // Sideways-scanned cards (e.g., 4x3 cards packed on A4) often come out portrait;
    // try 90° CW/CCW only if a rotated orientation yields clearly stronger horizontal text.
    if rectified.height() as f32 > rectified.width() as f32 * 1.2 {
        let base_score = horizontal_ocr_score(&ocr_lines);
        let mut best_score = base_score;
        let mut best_img: Option<DynamicImage> = None;
        let mut best_lines: Option<Vec<OcrLine>> = None;

        for turns in [1, 3] {
            let rotated = crate::preprocess::rotate_90(&rectified, turns);
            if let Ok(lines) = run_local_ocr(&rotated) {
                let s = horizontal_ocr_score(&lines);
                if s > base_score * 1.25 + 4.0 && s > best_score {
                    best_score = s;
                    best_img = Some(rotated);
                    best_lines = Some(lines);
                }
            }
        }
        if let (Some(img), Some(lines)) = (best_img, best_lines) {
            rectified = img;
            ocr_lines = lines;
        }
    }

    let text_rects: Vec<NormRect> = ocr_lines
        .iter()
        .map(|l| l.rect)
        .filter(|r| r.area() > 0.0001)
        .collect();

    let visual_theme = analyze_visual_theme(&rectified, &text_rects);
    let assets = detect_and_extract_assets(&rectified, &text_rects, None, None);

    let profile = parse_ocr_lines(&ocr_lines);

    ExtractionResult {
        rectified_image: rectified,
        profile,
        visual_theme,
        logo: assets.logo,
        logo_bbox: assets.logo_bbox,
        portrait: assets.portrait,
        portrait_bbox: assets.portrait_bbox,
        background: assets.background,
        ocr_lines,
        used_ai: false,
        fallback_notice,
    }
}

#[cfg(test)]
mod tests {
    use image::{Rgba, RgbaImage};

    use super::*;

    /// Renders a clean crisp 5x7 bitmap word onto an RGBA canvas for deterministic OCR testing.
    fn draw_bitmap_text(img: &mut RgbaImage, text: &str, start_x: u32, start_y: u32, scale: u32) {
        let fg = Rgba([15, 23, 42, 255]);
        let mut cursor_x = start_x;
        for ch in text.chars() {
            let glyph: [u8; 7] = match ch {
                'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
                'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
                'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
                'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
                'D' => [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C],
                'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
                '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
                '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
                '2' => [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F],
                '3' => [0x1E, 0x01, 0x01, 0x0E, 0x01, 0x01, 0x1E],
                '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
                '5' => [0x1F, 0x10, 0x10, 0x1E, 0x01, 0x01, 0x1E],
                '6' => [0x0E, 0x10, 0x10, 0x1E, 0x11, 0x11, 0x0E],
                '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
                '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
                '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
                _ => [0x00; 7],
            };
            for (row, bits) in glyph.iter().enumerate() {
                for col in 0..5u32 {
                    if (bits & (1 << (4 - col))) != 0 {
                        for sy in 0..scale {
                            for sx in 0..scale {
                                let px = cursor_x + col * scale + sx;
                                let py = start_y + row as u32 * scale + sy;
                                if px < img.width() && py < img.height() {
                                    img.put_pixel(px, py, fg);
                                }
                            }
                        }
                    }
                }
            }
            cursor_x += 7 * scale;
        }
    }

    #[test]
    #[cfg(windows)]
    fn windows_ocr_recognizes_rendered_text_with_bboxes() {
        let mut canvas = RgbaImage::from_pixel(900, 320, Rgba([255, 255, 255, 255]));
        draw_bitmap_text(&mut canvas, "VERIDEX", 80, 60, 8);
        draw_bitmap_text(&mut canvas, "010-1234-5678", 80, 175, 7);

        let lines = run_local_ocr(&DynamicImage::ImageRgba8(canvas))
            .expect("Windows.Media.Ocr should succeed on Windows with Korean/English packs");
        assert!(!lines.is_empty(), "OCR returned no lines");
        let joined = lines
            .iter()
            .map(|l| l.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            joined.contains("VERIDEX") || joined.contains("1234") || joined.contains("5678"),
            "unexpected OCR text: {joined:?}"
        );
        assert!(lines.iter().any(|l| l.rect.area() > 0.001));
    }
}
