//! Local offline OCR engine backed by Windows WinRT `Windows.Media.Ocr` (Korean + English).

use image::DynamicImage;

use crate::assets::detect_and_extract_assets;
#[cfg(windows)]
use crate::ocr::OcrWord;
use crate::ocr::{ExtractionResult, OcrLine};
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

    // Optional English secondary pass for sharper email/URL/domain/phone tokens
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
fn merge_english_hints(ko_lines: &mut Vec<OcrLine>, en_lines: Vec<OcrLine>) {
    for el in en_lines {
        let lower = el.text.to_lowercase();
        let en_digits = el.text.chars().filter(|c| c.is_ascii_digit()).count();
        let has_contact_domain = lower.contains('@')
            || lower.contains("www.")
            || lower.contains("http")
            || lower.contains(".go.kr")
            || lower.contains(".or.kr")
            || lower.contains(".co.kr")
            || lower.contains(".re.kr")
            || lower.contains(".ac.kr")
            || lower.contains(".com");
        let has_contact_label = lower.contains("tel")
            || lower.contains("fax")
            || lower.contains("mobile")
            || lower.contains("c.p")
            || lower.contains("h.p")
            || lower.contains("e-mail")
            || lower.contains("email")
            || lower.contains("web");
        let is_ascii_contact = has_contact_domain || en_digits >= 6 || has_contact_label;
        if !is_ascii_contact {
            continue;
        }

        // Find best matching Korean line by strong 2D overlap (not just touching corners)
        let best_match = ko_lines
            .iter()
            .enumerate()
            .filter_map(|(idx, kl)| {
                let x_ov =
                    (kl.rect.right().min(el.rect.right()) - kl.rect.x.max(el.rect.x)).max(0.0);
                let y_ov =
                    (kl.rect.bottom().min(el.rect.bottom()) - kl.rect.y.max(el.rect.y)).max(0.0);
                let min_w = kl.rect.w.min(el.rect.w).max(1e-4);
                let min_h = kl.rect.h.min(el.rect.h).max(1e-4);
                if y_ov >= 0.45 * min_h && x_ov >= 0.25 * min_w {
                    Some((idx, (x_ov * y_ov)))
                } else {
                    None
                }
            })
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(idx, _)| idx);

        if let Some(idx) = best_match {
            let target = &mut ko_lines[idx];
            // Protect Korean street address lines from being overwritten by garbled English OCR
            if looks_like_ko_address(&target.text) {
                continue;
            }
            let ko_digits = target.text.chars().filter(|c| c.is_ascii_digit()).count();
            let ko_has_hanja = target
                .text
                .chars()
                .any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c));
            let ko_has_broken_email = target.text.contains('@') && target.text.contains(' ');
            let en_has_email = el.text.contains('@') && !el.text.contains(' ');
            let en_clean_ascii = el.text.chars().all(|c| c.is_ascii() || c.is_whitespace());
            let en_has_url = has_clean_ascii_url(&el.text);
            let ko_has_url = has_clean_ascii_url(&target.text);

            let should_replace = (el.text.contains('@')
                && (!target.text.contains('@') || (ko_has_broken_email && en_has_email)))
                || (en_has_url && !ko_has_url)
                || (en_digits > ko_digits && en_digits >= 6)
                || (en_digits >= 6
                    && en_digits == ko_digits
                    && en_clean_ascii
                    && (ko_has_hanja || !target.text.is_ascii()));
            if should_replace {
                target.text = el.text.clone();
            }
        } else if el.text.contains('@') || lower.contains("www.") || en_digits >= 8 {
            ko_lines.push(el);
        }
    }
}

#[cfg(windows)]
fn has_clean_ascii_url(text: &str) -> bool {
    text.split_whitespace().any(|tok| {
        if !tok.is_ascii() {
            return false;
        }
        let l = tok.to_lowercase();
        if l.contains('@') {
            return false;
        }
        l.contains("www.")
            || l.contains("http://")
            || l.contains("https://")
            || l.contains(".go.kr")
            || l.contains(".or.kr")
            || l.contains(".co.kr")
            || l.contains(".re.kr")
            || l.contains(".ac.kr")
            || l.contains(".com")
    })
}

#[cfg(windows)]
fn looks_like_ko_address(text: &str) -> bool {
    let has_admin = text.contains('시')
        || text.contains('군')
        || text.contains('구')
        || text.contains('읍')
        || text.contains('면');
    let has_road = text.contains('로') || text.contains('길') || text.contains('동');
    has_admin && has_road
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
    let base_score = horizontal_ocr_score(&ocr_lines);
    if rectified.height() as f32 > rectified.width() as f32 * 1.05 {
        let mut best_score = base_score;
        let mut best_img: Option<DynamicImage> = None;
        let mut best_lines: Option<Vec<OcrLine>> = None;

        for turns in [1, 3] {
            let rotated = crate::preprocess::rotate_90(&rectified, turns);
            if let Ok(lines) = run_local_ocr(&rotated) {
                let s = horizontal_ocr_score(&lines);
                if s > base_score * 1.20 + 3.0 && s > best_score {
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
    } else if base_score < 12.0 {
        let rotated = crate::preprocess::rotate_90(&rectified, 2);
        if let Ok(lines) = run_local_ocr(&rotated) {
            let s = horizontal_ocr_score(&lines);
            if s > base_score * 1.35 + 4.0 {
                rectified = rotated;
                ocr_lines = lines;
            }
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
        ai_usage: None,
    }
}

/// Runs the shared VERIDEX profile parser, visual theme analyzer, and logo/portrait extractor
/// using OCR lines supplied by a platform-native engine (e.g., Android ML Kit Korean+Latin).
pub fn extract_with_external_ocr_lines(
    raw_image: &DynamicImage,
    ocr_lines: Vec<OcrLine>,
) -> ExtractionResult {
    let text_rects: Vec<NormRect> = ocr_lines
        .iter()
        .map(|l| l.rect)
        .filter(|r| r.area() > 0.0001)
        .collect();

    let visual_theme = analyze_visual_theme(raw_image, &text_rects);
    let assets = detect_and_extract_assets(raw_image, &text_rects, None, None);
    let profile = parse_ocr_lines(&ocr_lines);

    ExtractionResult {
        rectified_image: raw_image.clone(),
        profile,
        visual_theme,
        logo: assets.logo,
        logo_bbox: assets.logo_bbox,
        portrait: assets.portrait,
        portrait_bbox: assets.portrait_bbox,
        background: assets.background,
        ocr_lines,
        used_ai: false,
        fallback_notice: None,
        ai_usage: None,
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

    #[test]
    fn extract_with_external_ocr_lines_parses_korean_card_and_theme() {
        let canvas = RgbaImage::from_pixel(900, 500, Rgba([27, 46, 75, 255]));
        let lines = vec![
            OcrLine {
                text: "(주)베리덱스".into(),
                rect: NormRect::new(0.08, 0.12, 0.35, 0.08),
                words: Vec::new(),
            },
            OcrLine {
                text: "홍길동".into(),
                rect: NormRect::new(0.08, 0.36, 0.24, 0.12),
                words: Vec::new(),
            },
            OcrLine {
                text: "전략기획본부 수석연구원".into(),
                rect: NormRect::new(0.08, 0.50, 0.42, 0.07),
                words: Vec::new(),
            },
            OcrLine {
                text: "010-1234-5678".into(),
                rect: NormRect::new(0.08, 0.65, 0.32, 0.06),
                words: Vec::new(),
            },
            OcrLine {
                text: "hong@veridex.co.kr".into(),
                rect: NormRect::new(0.08, 0.74, 0.38, 0.06),
                words: Vec::new(),
            },
        ];
        let res = extract_with_external_ocr_lines(&DynamicImage::ImageRgba8(canvas), lines);
        assert!(!res.used_ai);
        assert_eq!(res.profile.name, "홍길동");
        assert!(res.profile.company.contains("베리덱스"));
        assert!(res.profile.mobiles.iter().any(|m| m.contains("1234-5678")));
        assert!(res.profile.emails.iter().any(|e| e == "hong@veridex.co.kr"));
    }
}
