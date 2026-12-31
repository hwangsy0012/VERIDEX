//! Company logo, portrait photo, and background graphic extraction + sample card artwork.

use image::{imageops::FilterType, DynamicImage, GenericImageView, Luma, Rgba, RgbaImage};
use imageproc::distance_transform::Norm;
use imageproc::morphology::{dilate, erode};
use imageproc::region_labelling::{connected_components, Connectivity};
use veridex_core::parse_hex_rgb;

use crate::background::extract_background_texture;
use crate::theme::{analyze_visual_theme, rgb_to_lab};
use crate::types::NormRect;

/// All visual artifacts extracted from a rectified business card.
#[derive(Debug, Clone)]
pub struct ExtractedVisualAssets {
    pub logo: Option<DynamicImage>,
    pub logo_bbox: Option<NormRect>,
    pub portrait: Option<DynamicImage>,
    pub portrait_bbox: Option<NormRect>,
    pub background: DynamicImage,
}

/// Crops a normalized rectangle out of `image` with safe bounds clamping.
pub fn crop_norm_rect(image: &DynamicImage, rect: NormRect) -> DynamicImage {
    let (x, y, w, h) = rect.to_pixel_rect(image.width(), image.height());
    image.crop_imm(x, y, w, h)
}

/// Removes a uniform card background around a logo image into smooth alpha transparency.
pub fn make_transparent_logo(logo: &DynamicImage, bg_rgb: (u8, u8, u8)) -> DynamicImage {
    let bg_lab = rgb_to_lab(bg_rgb.0, bg_rgb.1, bg_rgb.2);
    let mut out = logo.to_rgba8();
    let total = (out.width() * out.height()).max(1) as usize;
    let mut cleared = 0usize;

    for px in out.pixels_mut() {
        let p_lab = rgb_to_lab(px[0], px[1], px[2]);
        let de = p_lab.delta_e(bg_lab);
        if de < 10.0 {
            px[3] = 0;
            cleared += 1;
        } else if de < 18.0 {
            let alpha = (((de - 10.0) / 8.0) * 255.0).clamp(0.0, 255.0) as u8;
            px[3] = alpha;
        }
    }

    // Only keep transparent cutout if background didn't swallow the entire logo
    if cleared > total * 92 / 100 {
        return logo.clone();
    }
    DynamicImage::ImageRgba8(out)
}

/// Extracts logo, portrait, and inpainted background image.
///
/// When `explicit_logo` or `explicit_portrait` are supplied (e.g. from AI Vision or manual crop),
/// those high-precision coordinates are cropped directly. Otherwise local connected-component
/// heuristics detect candidate graphic regions outside `text_rects`.
pub fn detect_and_extract_assets(
    rectified: &DynamicImage,
    text_rects: &[NormRect],
    explicit_logo: Option<NormRect>,
    explicit_portrait: Option<NormRect>,
) -> ExtractedVisualAssets {
    let theme = analyze_visual_theme(rectified, text_rects);
    let bg_rgb = parse_hex_rgb(&theme.primary_color).unwrap_or((255, 255, 255));

    let (auto_logo, auto_portrait) = if explicit_logo.is_none() || explicit_portrait.is_none() {
        detect_local_graphic_candidates(rectified, text_rects, bg_rgb)
    } else {
        (None, None)
    };

    let logo_bbox = explicit_logo.or(auto_logo);
    let portrait_bbox = explicit_portrait.or(auto_portrait);

    let logo = logo_bbox.map(|r| {
        let cropped = crop_norm_rect(rectified, r);
        make_transparent_logo(&cropped, bg_rgb)
    });
    let portrait = portrait_bbox.map(|r| crop_norm_rect(rectified, r));

    let mut fg_rects = text_rects.to_vec();
    if let Some(r) = logo_bbox {
        fg_rects.push(r);
    }
    if let Some(r) = portrait_bbox {
        fg_rects.push(r);
    }
    let background = extract_background_texture(rectified, &fg_rects);

    ExtractedVisualAssets {
        logo,
        logo_bbox,
        portrait,
        portrait_bbox,
        background,
    }
}

#[derive(Debug, Clone)]
struct Blob {
    rect: NormRect,
    skin_ratio: f32,
    variance: f32,
    area_ratio: f32,
}

fn detect_local_graphic_candidates(
    image: &DynamicImage,
    text_rects: &[NormRect],
    bg_rgb: (u8, u8, u8),
) -> (Option<NormRect>, Option<NormRect>) {
    let sw = 240u32;
    let sh = ((image.height() as f32 * sw as f32) / image.width().max(1) as f32)
        .round()
        .max(60.0) as u32;
    let small = image.resize_exact(sw, sh, FilterType::Triangle).to_rgba8();
    let bg_lab = rgb_to_lab(bg_rgb.0, bg_rgb.1, bg_rgb.2);

    let mut fg_mask = imageproc::definitions::Image::from_pixel(sw, sh, Luma([0u8]));
    for y in 0..sh {
        let ny = y as f32 / sh as f32;
        for x in 0..sw {
            let nx = x as f32 / sw as f32;
            let in_text = text_rects.iter().any(|r| {
                let e = r.expand(0.004, 0.006);
                nx >= e.x && nx <= e.right() && ny >= e.y && ny <= e.bottom()
            });
            if in_text {
                continue;
            }
            let px = small.get_pixel(x, y).0;
            let de = rgb_to_lab(px[0], px[1], px[2]).delta_e(bg_lab);
            if de > 15.0 {
                fg_mask.put_pixel(x, y, Luma([255u8]));
            }
        }
    }

    // Small morphological close merges multi-petal/multi-element emblems into one logo region
    let fg_mask = erode(&dilate(&fg_mask, Norm::LInf, 2), Norm::LInf, 1);

    let labels = connected_components(&fg_mask, Connectivity::Eight, Luma([0u8]));
    let max_label = labels.pixels().map(|p| p.0[0]).max().unwrap_or(0);
    if max_label == 0 {
        return (None, None);
    }

    let mut stats = vec![
        (u32::MAX, u32::MAX, 0u32, 0u32, 0u32, 0u32, 0.0f64, 0.0f64);
        (max_label + 1) as usize
    ];
    for y in 0..sh {
        for x in 0..sw {
            let lbl = labels.get_pixel(x, y).0[0] as usize;
            if lbl == 0 {
                continue;
            }
            let st = &mut stats[lbl];
            st.0 = st.0.min(x);
            st.1 = st.1.min(y);
            st.2 = st.2.max(x);
            st.3 = st.3.max(y);
            st.4 += 1;
            let px = small.get_pixel(x, y).0;
            let lum = 0.299 * px[0] as f64 + 0.587 * px[1] as f64 + 0.114 * px[2] as f64;
            st.6 += lum;
            st.7 += lum * lum;
            if is_skin_tone(px[0], px[1], px[2]) {
                st.5 += 1;
            }
        }
    }

    let img_area = (sw * sh) as f32;
    let mut blobs = Vec::new();
    for st in stats.into_iter().skip(1) {
        if st.4 < 24 {
            continue;
        }
        let bw = st.2.saturating_sub(st.0) + 1;
        let bh = st.3.saturating_sub(st.1) + 1;
        let rect = NormRect::from_pixel_rect(st.0, st.1, bw, bh, sw, sh);
        let area_ratio = rect.area();
        if area_ratio < 0.006 || area_ratio > 0.32 || img_area <= 0.0 {
            continue;
        }
        let n = st.4 as f64;
        let mean = st.6 / n;
        let var = (st.7 / n - mean * mean).max(0.0).sqrt() as f32;
        blobs.push(Blob {
            rect,
            skin_ratio: st.5 as f32 / st.4 as f32,
            variance: var,
            area_ratio,
        });
    }

    // Portrait candidate: require realistic skin-tone ratio and natural photo variance
    let portrait = blobs
        .iter()
        .filter(|b| {
            let aspect = b.rect.w / b.rect.h.max(0.01);
            b.area_ratio >= 0.045
                && (0.60..=1.18).contains(&aspect)
                && b.skin_ratio > 0.22
                && b.variance > 20.0
        })
        .max_by(|a, b| {
            a.area_ratio
                .partial_cmp(&b.area_ratio)
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|b| b.rect.expand(0.008, 0.008));

    // Logo candidate: distinct graphic symbol not overlapping portrait
    let logo = blobs
        .iter()
        .filter(|b| {
            if let Some(p) = portrait {
                if b.rect.intersects(p) {
                    return false;
                }
            }
            let aspect = b.rect.w / b.rect.h.max(0.01);
            b.rect.h >= 0.035
                && b.rect.w >= 0.03
                && (0.38..=4.5).contains(&aspect)
                && b.area_ratio >= 0.006
                && b.area_ratio <= 0.18
        })
        .max_by(|a, b| {
            let score_a = brand_zone_score(a.rect) * a.area_ratio;
            let score_b = brand_zone_score(b.rect) * b.area_ratio;
            score_a
                .partial_cmp(&score_b)
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|b| b.rect.expand(0.01, 0.012));

    (logo, portrait)
}

fn brand_zone_score(r: NormRect) -> f32 {
    let mut s = 1.0_f32;
    if r.y < 0.45 {
        s += 0.6;
    }
    if r.x < 0.45 {
        s += 0.4;
    }
    s
}

fn is_skin_tone(r: u8, g: u8, b: u8) -> bool {
    r > 95
        && g > 40
        && b > 20
        && r > g
        && r > b
        && (r.saturating_sub(g) > 15)
        && (r.max(g).max(b) - r.min(g).min(b) > 15)
}

/// Procedural studio-grade sample artwork bundle (logo, pattern background, optional portrait, composite original).
pub struct SampleArtwork {
    pub original: DynamicImage,
    pub logo: DynamicImage,
    pub portrait: Option<DynamicImage>,
    pub background: DynamicImage,
}

/// Generates crisp procedural visual assets for built-in executive showcase cards.
pub fn generate_sample_artwork(style_index: usize) -> SampleArtwork {
    let (w, h) = (900u32, 514u32);
    let mut bg = RgbaImage::new(w, h);
    let mut logo = RgbaImage::from_pixel(128, 128, Rgba([0, 0, 0, 0]));
    let mut portrait_opt = None;

    match style_index % 3 {
        // Style 0: Deep Navy with Gold architectural diagonal accent lines (Technovation)
        0 => {
            for y in 0..h {
                for x in 0..w {
                    let t = (x as f32 / w as f32 * 0.6 + y as f32 / h as f32 * 0.4).clamp(0.0, 1.0);
                    let r = (20.0 + t * 22.0) as u8;
                    let g = (37.0 + t * 32.0) as u8;
                    let b = (63.0 + t * 46.0) as u8;
                    bg.put_pixel(x, y, Rgba([r, g, b, 255]));
                }
            }
            // Subtle architectural corner diagonal gold hairlines
            for y in 0..h {
                for x in 0..w {
                    let d = (x as i32 + y as i32) - (w as i32 + h as i32 - 220);
                    if (0..=4).contains(&d) || (34..=36).contains(&d) || (70..=71).contains(&d) {
                        blend_px(&mut bg, x, y, Rgba([197, 154, 61, 140]));
                    }
                    if y < 6 {
                        blend_px(&mut bg, x, y, Rgba([197, 154, 61, 210]));
                    }
                }
            }
            // Geometric Hexagon Tech Logo
            for y in 0..128u32 {
                for x in 0..128u32 {
                    let dx = x as f32 - 64.0;
                    let dy = y as f32 - 64.0;
                    let hex = (dx.abs() * 0.866 + dy.abs() * 0.5).max(dy.abs());
                    if (36.0..=52.0).contains(&hex) {
                        logo.put_pixel(x, y, Rgba([212, 175, 55, 255]));
                    } else if hex < 20.0 {
                        logo.put_pixel(x, y, Rgba([56, 189, 248, 255]));
                    }
                }
            }
        }
        // Style 1: Warm Ivory Washi with subtle geometric diamond pattern (Hanbit Design Studio)
        1 => {
            for y in 0..h {
                for x in 0..w {
                    let wave = (((x as f32 * 0.04).sin() + (y as f32 * 0.04).cos()) * 3.0) as i32;
                    let r = (245 + wave).clamp(232, 252) as u8;
                    let g = (241 + wave).clamp(228, 248) as u8;
                    let b = (233 + wave).clamp(218, 242) as u8;
                    bg.put_pixel(x, y, Rgba([r, g, b, 255]));

                    let lx = (x % 48) as i32 - 24;
                    let ly = (y % 48) as i32 - 24;
                    let diamond = lx.abs() + ly.abs();
                    if (22..=23).contains(&diamond) {
                        blend_px(&mut bg, x, y, Rgba([139, 94, 52, 34]));
                    }
                    // Warm terracotta left stripe
                    if x < 24 {
                        blend_px(&mut bg, x, y, Rgba([139, 94, 52, 210]));
                    }
                }
            }
            // Minimalist dual-circle studio emblem logo
            for y in 0..128u32 {
                for x in 0..128u32 {
                    let d1 = ((x as f32 - 48.0).powi(2) + (y as f32 - 64.0).powi(2)).sqrt();
                    let d2 = ((x as f32 - 80.0).powi(2) + (y as f32 - 64.0).powi(2)).sqrt();
                    if d1 < 34.0 && d2 < 34.0 {
                        logo.put_pixel(x, y, Rgba([180, 118, 62, 255]));
                    } else if d1 < 34.0 {
                        logo.put_pixel(x, y, Rgba([139, 94, 52, 235]));
                    } else if d2 < 34.0 {
                        logo.put_pixel(x, y, Rgba([44, 62, 80, 215]));
                    }
                }
            }
            // Stylized clean executive portrait silhouette avatar
            let mut pimg = RgbaImage::from_pixel(180, 220, Rgba([224, 216, 204, 255]));
            for y in 0..220u32 {
                for x in 0..180u32 {
                    let cx = x as f32 - 90.0;
                    let head =
                        (cx * cx / (34.0 * 34.0)) + ((y as f32 - 78.0).powi(2) / (40.0 * 40.0));
                    let shoulders =
                        (cx * cx / (72.0 * 72.0)) + ((y as f32 - 210.0).powi(2) / (95.0 * 95.0));
                    if head <= 1.0 {
                        pimg.put_pixel(x, y, Rgba([218, 182, 154, 255]));
                    } else if shoulders <= 1.0 && y > 130 {
                        pimg.put_pixel(x, y, Rgba([58, 72, 92, 255]));
                    }
                }
            }
            portrait_opt = Some(DynamicImage::ImageRgba8(pimg));
        }
        // Style 2: Deep Forest Emerald Legal Gradient with Crest Logo (Sejong Arc Law)
        _ => {
            for y in 0..h {
                for x in 0..w {
                    let t =
                        (x as f32 / w as f32 * 0.45 + y as f32 / h as f32 * 0.55).clamp(0.0, 1.0);
                    let r = (14.0 + t * 14.0) as u8;
                    let g = (66.0 - t * 28.0) as u8;
                    let b = (58.0 - t * 22.0) as u8;
                    bg.put_pixel(x, y, Rgba([r, g, b, 255]));
                    if x == 32 || x == w - 33 || y == 32 || y == h - 33 {
                        blend_px(&mut bg, x, y, Rgba([212, 175, 55, 110]));
                    }
                }
            }
            // Shield / Arc Crest Logo
            for y in 0..128u32 {
                for x in 0..128u32 {
                    let dx = (x as f32 - 64.0).abs();
                    let in_shield = if y < 74 {
                        dx < 42.0 && y >= 18
                    } else {
                        let t = (y - 74) as f32 / 40.0;
                        dx < 42.0 * (1.0 - t) && y <= 114
                    };
                    let inner_arc = (dx.powi(2) + (y as f32 - 62.0).powi(2)).sqrt();
                    if in_shield && (dx > 34.0 || y < 25 || inner_arc < 16.0) {
                        logo.put_pixel(x, y, Rgba([212, 175, 55, 255]));
                    } else if in_shield {
                        logo.put_pixel(x, y, Rgba([18, 56, 50, 255]));
                    }
                }
            }
        }
    }

    // Compose original card preview from background + logo + portrait
    let mut original = bg.clone();
    overlay_rgba(&mut original, &logo, 52, 46);
    if let Some(ref portrait) = portrait_opt {
        let p_rgba = portrait.resize(130, 160, FilterType::Triangle).to_rgba8();
        overlay_rgba(&mut original, &p_rgba, (w - 180) as i64, 64);
    }

    // Sanity check image bounds helper usage
    let _ = DynamicImage::ImageRgba8(bg.clone()).dimensions();

    SampleArtwork {
        original: DynamicImage::ImageRgba8(original),
        logo: DynamicImage::ImageRgba8(logo),
        portrait: portrait_opt,
        background: DynamicImage::ImageRgba8(bg),
    }
}

fn blend_px(img: &mut RgbaImage, x: u32, y: u32, src: Rgba<u8>) {
    let dst = img.get_pixel(x, y).0;
    let a = src.0[3] as f32 / 255.0;
    let r = (src.0[0] as f32 * a + dst[0] as f32 * (1.0 - a)) as u8;
    let g = (src.0[1] as f32 * a + dst[1] as f32 * (1.0 - a)) as u8;
    let b = (src.0[2] as f32 * a + dst[2] as f32 * (1.0 - a)) as u8;
    img.put_pixel(x, y, Rgba([r, g, b, 255]));
}

fn overlay_rgba(canvas: &mut RgbaImage, sprite: &RgbaImage, ox: i64, oy: i64) {
    let (cw, ch) = canvas.dimensions();
    for y in 0..sprite.height() {
        for x in 0..sprite.width() {
            let tx = ox + x as i64;
            let ty = oy + y as i64;
            if tx >= 0 && ty >= 0 && tx < cw as i64 && ty < ch as i64 {
                let px = *sprite.get_pixel(x, y);
                if px.0[3] > 0 {
                    blend_px(canvas, tx as u32, ty as u32, px);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_logo_portrait_and_background_with_explicit_bboxes() {
        let art = generate_sample_artwork(1);
        let logo_rect = NormRect::new(0.05, 0.08, 0.16, 0.28);
        let portrait_rect = NormRect::new(0.78, 0.12, 0.18, 0.36);
        let extracted =
            detect_and_extract_assets(&art.original, &[], Some(logo_rect), Some(portrait_rect));
        assert!(extracted.logo.is_some());
        assert!(extracted.portrait.is_some());
        assert!(extracted.background.width() > 200);
        assert!(extracted.background.height() > 120);
    }

    #[test]
    fn detects_local_logo_and_portrait_without_explicit_hints() {
        let art = generate_sample_artwork(1);
        let extracted = detect_and_extract_assets(&art.original, &[], None, None);
        assert!(extracted.logo.is_some() || extracted.portrait.is_some());
        assert!(extracted.background.width() > 200);
    }
}
