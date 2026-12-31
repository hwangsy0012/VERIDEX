//! Multi-card flatbed scanner sheet detection and automatic splitting (up to 12 cards per image).
//!
//! Uses triple-cue segmentation:
//! 1. **CIELAB color distance** against the estimated outer scanner-lid background
//!    (reliably isolates colored, dark, textured, or ivory cards).
//! 2. **Dual-scale Canny edge/shadow contour** segmentation with 1px zero-padding
//!    (catches white-on-white cards via subtle paper shadows and cards clipped at scan edges).
//! 3. **Recursive XY-Cut ink-island & white-gutter recovery**
//!    (recovers faint white-on-white cards with zero visible border shadow, prevents diagonal
//!    merging of adjacent cards, and expands truncated inner sub-box crops to full card bounds).
//!
//! Candidates are fitted with exact minimum-area rotated bounding rectangles, deduplicated
//! via score-ordered NMS, filtered against stray noise, capped at `MAX_CARDS_PER_SHEET` (12),
//! sorted in reading order (top-to-bottom rows, left-to-right), and individually perspective-rectified.

use image::{imageops::FilterType, DynamicImage, GrayImage, Luma, Rgba, RgbaImage};
use imageproc::contours::{find_contours, BorderType};
use imageproc::distance_transform::Norm;
use imageproc::edges::canny;
use imageproc::filter::gaussian_blur_f32;
use imageproc::morphology::{dilate, erode};
use imageproc::point::Point;

use crate::preprocess::{order_quad, rectify_perspective};
use crate::theme::rgb_to_lab;
use crate::types::Point2f;

/// Maximum number of business cards extracted from a single flatbed scan image.
pub const MAX_CARDS_PER_SHEET: usize = 12;

const WORKING_MAX_DIM: u32 = 1200;

/// A single business card detected and rectified from a multi-card scan sheet.
#[derive(Debug, Clone)]
pub struct DetectedSheetCard {
    /// 1-based reading-order index inside the sheet (`1..=12`).
    pub index: usize,
    /// Full-resolution quadrilateral corners `[TL, TR, BR, BL]` on the source image.
    pub quad: [Point2f; 4],
    /// Normalized axis-aligned bounds `[x, y, width, height]` in `0.0..=1.0`.
    pub bounds: [f32; 4],
    /// Heuristic geometric confidence score (`0.0..=1.0`).
    pub confidence: f32,
    /// Perspective-rectified individual business card image.
    pub image: DynamicImage,
}

/// Output produced by [`detect_sheet_cards`].
#[derive(Debug, Clone)]
pub struct SheetDetectionResult {
    pub cards: Vec<DetectedSheetCard>,
    pub source_width: u32,
    pub source_height: u32,
}

#[derive(Debug, Clone)]
struct CandidateRect {
    quad: [Point2f; 4],
    center: Point2f,
    bbox: [f32; 4], // x0, y0, x1, y1 in working coordinates
    height: f32,
    area: f32,
    rectangularity: f32,
    score: f32,
    from_xy_cut: bool,
}

#[derive(Debug, Clone, Copy)]
struct IntRect {
    x0: u32,
    y0: u32,
    x1: u32, // exclusive
    y1: u32, // exclusive
}

impl IntRect {
    fn width(self) -> u32 {
        self.x1.saturating_sub(self.x0)
    }

    fn height(self) -> u32 {
        self.y1.saturating_sub(self.y0)
    }

    fn area(self) -> u32 {
        self.width().saturating_mul(self.height())
    }
}

#[derive(Debug, Clone, Copy)]
struct CardSizeLimits {
    sheet_w: u32,
    sheet_h: u32,
    max_card_w: u32,
    max_card_h: u32,
    max_rot_w: u32,
    max_rot_h: u32,
    median_w: Option<u32>,
    median_h: Option<u32>,
}

impl CardSizeLimits {
    fn fits_single_card(self, w: u32, h: u32) -> bool {
        let fits_landscape = w <= self.max_card_w && h <= self.max_card_h;
        let fits_rotated = w <= self.max_rot_w && h <= self.max_rot_h;
        fits_landscape || fits_rotated
    }
}

#[derive(Debug, Clone)]
struct XyCell {
    cell_bounds: IntRect,
    ink_bbox: IntRect,
}

/// Detects and splits up to `max_cards` (capped at [`MAX_CARDS_PER_SHEET`]) business cards
/// from a single flatbed scan or multi-card table photo.
pub fn detect_sheet_cards(image: &DynamicImage, max_cards: usize) -> SheetDetectionResult {
    let orig_w = image.width();
    let orig_h = image.height();
    let cap = max_cards.clamp(1, MAX_CARDS_PER_SHEET);

    if orig_w < 120 || orig_h < 120 {
        return SheetDetectionResult {
            cards: Vec::new(),
            source_width: orig_w,
            source_height: orig_h,
        };
    }

    let max_dim = orig_w.max(orig_h);
    let scale = if max_dim > WORKING_MAX_DIM {
        WORKING_MAX_DIM as f32 / max_dim as f32
    } else {
        1.0
    };
    let sw = ((orig_w as f32 * scale).round() as u32).max(64);
    let sh = ((orig_h as f32 * scale).round() as u32).max(64);
    let img_area = (sw as f32) * (sh as f32);

    let small_rgba = image.resize_exact(sw, sh, FilterType::Triangle).to_rgba8();
    let gray = DynamicImage::ImageRgba8(small_rgba.clone()).to_luma8();

    let (bg_lab, bg_sigma) = estimate_background_lab(&small_rgba);
    let fg_mask = build_color_foreground_mask(&small_rgba, bg_lab, bg_sigma);
    let edge_mask_tight = build_edge_shadow_mask(&gray, 0.7, 5.0, 15.0, 1);
    let edge_mask_soft = build_edge_shadow_mask(&gray, 1.0, 5.0, 15.0, 2);
    let ink_mask = build_despeckled_ink_mask(&small_rgba, bg_lab);

    let mut primary_candidates = Vec::new();
    collect_candidates_from_mask(
        &fg_mask,
        sw,
        sh,
        img_area,
        0.62,
        1.0,
        false,
        &mut primary_candidates,
    );
    collect_candidates_from_mask(
        &edge_mask_tight,
        sw,
        sh,
        img_area,
        0.46,
        0.95,
        false,
        &mut primary_candidates,
    );
    collect_candidates_from_mask(
        &edge_mask_soft,
        sw,
        sh,
        img_area,
        0.56,
        0.78,
        true,
        &mut primary_candidates,
    );

    // Quick deduplicated pass to gauge typical card dimensions on this sheet
    let preliminary = nms_dedup(primary_candidates.clone());

    // Guard against false-splitting a single full-frame card photo
    if preliminary.len() == 1 && preliminary[0].area > img_area * 0.50 {
        return SheetDetectionResult {
            cards: Vec::new(),
            source_width: orig_w,
            source_height: orig_h,
        };
    }

    // Build integral image of ink pixels for fast density / upgrade checks
    let ink_integral = build_integral_image(&ink_mask);
    let limits = estimate_card_limits(&preliminary, sw, sh);

    // 3rd cue: recursive XY-Cut ink-island recovery (white-on-white / borderless / clipped cards)
    let is_light_bg = bg_lab[0] >= 75.0;
    let xy_candidates = if is_light_bg {
        collect_xy_cut_candidates(
            &ink_mask,
            &ink_integral,
            &small_rgba,
            bg_lab,
            &gray,
            limits,
            !preliminary.is_empty(),
            img_area,
        )
    } else {
        Vec::new()
    };

    let mut kept = merge_primary_and_xy_candidates(
        primary_candidates,
        xy_candidates,
        &ink_integral,
        sw,
        sh,
        limits,
    );

    // Discard tiny stray noise blobs when we have a clear cohort of cards
    if kept.len() >= 3 {
        let mut areas: Vec<f32> = kept.iter().map(|c| c.area).collect();
        areas.sort_by(|a, b| a.total_cmp(b));
        let median_area = areas[areas.len() / 2];
        kept.retain(|c| {
            let touches = bbox_touches_border(c.bbox, sw, sh, 4.0);
            let min_ratio = if touches { 0.22 } else { 0.35 };
            c.area >= median_area * min_ratio && c.area <= median_area * 2.8
        });
    }

    // Final guard against false-splitting a single full-frame card photo
    if kept.len() == 1 && kept[0].area > img_area * 0.50 {
        return SheetDetectionResult {
            cards: Vec::new(),
            source_width: orig_w,
            source_height: orig_h,
        };
    }

    // Keep highest-scoring candidates up to cap, then sort in reading order
    kept.sort_by(|a, b| b.score.total_cmp(&a.score));
    kept.truncate(cap);
    sort_reading_order(&mut kept);

    let inv = 1.0 / scale;
    let max_x = orig_w.saturating_sub(1) as f32;
    let max_y = orig_h.saturating_sub(1) as f32;

    let cards = kept
        .into_iter()
        .enumerate()
        .map(|(idx, c)| {
            let full_quad = order_quad(c.quad.map(|p| {
                Point2f::new((p.x * inv).clamp(0.0, max_x), (p.y * inv).clamp(0.0, max_y))
            }));
            let x0 = full_quad
                .iter()
                .map(|p| p.x)
                .fold(f32::MAX, f32::min)
                .clamp(0.0, max_x);
            let y0 = full_quad
                .iter()
                .map(|p| p.y)
                .fold(f32::MAX, f32::min)
                .clamp(0.0, max_y);
            let x1 = full_quad
                .iter()
                .map(|p| p.x)
                .fold(f32::MIN, f32::max)
                .clamp(0.0, max_x);
            let y1 = full_quad
                .iter()
                .map(|p| p.y)
                .fold(f32::MIN, f32::max)
                .clamp(0.0, max_y);

            let rectified = rectify_perspective(image, full_quad);
            DetectedSheetCard {
                index: idx + 1,
                quad: full_quad,
                bounds: [
                    x0 / orig_w as f32,
                    y0 / orig_h as f32,
                    (x1 - x0) / orig_w as f32,
                    (y1 - y0) / orig_h as f32,
                ],
                confidence: c.rectangularity.clamp(0.0, 1.0),
                image: rectified,
            }
        })
        .collect();

    SheetDetectionResult {
        cards,
        source_width: orig_w,
        source_height: orig_h,
    }
}

/// Draws numbered emerald quad outlines onto a downscaled copy of the source sheet for preview UI.
pub fn render_sheet_preview(image: &DynamicImage, cards: &[DetectedSheetCard]) -> DynamicImage {
    let orig_w = image.width().max(1);
    let orig_h = image.height().max(1);
    let max_preview = 760u32;
    let scale = if orig_w.max(orig_h) > max_preview {
        max_preview as f32 / orig_w.max(orig_h) as f32
    } else {
        1.0
    };
    let pw = ((orig_w as f32 * scale).round() as u32).max(1);
    let ph = ((orig_h as f32 * scale).round() as u32).max(1);
    let mut canvas = image.resize_exact(pw, ph, FilterType::Triangle).to_rgba8();

    let outline = Rgba([16, 185, 129, 255]);
    let badge_bg = Rgba([24, 44, 78, 235]);
    let white = Rgba([255, 255, 255, 255]);

    for card in cards {
        let q = card.quad.map(|p| Point2f::new(p.x * scale, p.y * scale));
        for i in 0..4 {
            draw_thick_line(&mut canvas, q[i], q[(i + 1) % 4], 3, outline);
        }
        // Corner index badge at top-left
        let bx = (q[0].x as i32 + 4).clamp(0, pw as i32 - 22) as u32;
        let by = (q[0].y as i32 + 4).clamp(0, ph as i32 - 18) as u32;
        for y in by..(by + 16).min(ph) {
            for x in bx..(bx + 20).min(pw) {
                canvas.put_pixel(x, y, badge_bg);
            }
        }
        draw_small_number(&mut canvas, card.index, bx + 3, by + 3, white);
    }

    DynamicImage::ImageRgba8(canvas)
}

fn estimate_background_lab(img: &RgbaImage) -> ([f32; 3], f32) {
    let w = img.width();
    let h = img.height();
    let band = 12u32.min(w / 6).min(h / 6).max(1);
    let mut ls = Vec::new();
    let mut as_ = Vec::new();
    let mut bs = Vec::new();

    for y in (0..h).step_by(3) {
        for x in (0..w).step_by(3) {
            if x < band || y < band || x >= w - band || y >= h - band {
                let px = img.get_pixel(x, y).0;
                let lab = rgb_to_lab(px[0], px[1], px[2]);
                ls.push(lab.l as f32);
                as_.push(lab.a as f32);
                bs.push(lab.b as f32);
            }
        }
    }
    if ls.is_empty() {
        return ([100.0, 0.0, 0.0], 2.5);
    }
    let ml = median(&mut ls);
    let ma = median(&mut as_);
    let mb = median(&mut bs);

    let mut dists: Vec<f32> = ls
        .iter()
        .zip(as_.iter())
        .zip(bs.iter())
        .map(|((&l, &a), &b)| ((l - ml).powi(2) + (a - ma).powi(2) + (b - mb).powi(2)).sqrt())
        .collect();
    let sigma = median(&mut dists).max(1.5) * 1.4826;
    ([ml, ma, mb], sigma)
}

fn build_color_foreground_mask(img: &RgbaImage, bg: [f32; 3], bg_sigma: f32) -> GrayImage {
    let (w, h) = img.dimensions();
    let threshold = (bg_sigma * 3.0).clamp(6.0, 22.0);
    let thr_sq = threshold * threshold;
    let mut mask = GrayImage::new(w, h);

    for (x, y, px) in img.enumerate_pixels() {
        let lab = rgb_to_lab(px.0[0], px.0[1], px.0[2]);
        let dl = lab.l as f32 - bg[0];
        let da = lab.a as f32 - bg[1];
        let db = lab.b as f32 - bg[2];
        if dl * dl + da * da + db * db > thr_sq {
            mask.put_pixel(x, y, Luma([255]));
        }
    }

    let dilated = dilate(&mask, Norm::LInf, 1);
    erode(&dilated, Norm::LInf, 1)
}

fn build_edge_shadow_mask(
    gray: &GrayImage,
    sigma: f32,
    low: f32,
    high: f32,
    dilate_radius: u8,
) -> GrayImage {
    let blurred = gaussian_blur_f32(gray, sigma);
    let edges = canny(&blurred, low, high);
    dilate(&edges, Norm::LInf, dilate_radius)
}

fn build_despeckled_ink_mask(img: &RgbaImage, bg: [f32; 3]) -> GrayImage {
    let (w, h) = img.dimensions();
    let mut raw = GrayImage::new(w, h);
    let thr_sq = 13.0_f32 * 13.0_f32;

    for (x, y, px) in img.enumerate_pixels() {
        let lab = rgb_to_lab(px.0[0], px.0[1], px.0[2]);
        let dl = lab.l as f32 - bg[0];
        let da = lab.a as f32 - bg[1];
        let db = lab.b as f32 - bg[2];
        if dl * dl + da * da + db * db > thr_sq || (bg[0] - lab.l as f32) > 8.0 {
            raw.put_pixel(x, y, Luma([255]));
        }
    }

    // Despeckle isolated 1-pixel scanner dust (keep only if >= 2 of 8 neighbors are ink)
    let mut clean = GrayImage::new(w, h);
    for y in 0..h {
        let y0 = y.saturating_sub(1);
        let y1 = (y + 1).min(h - 1);
        for x in 0..w {
            if raw.get_pixel(x, y).0[0] == 0 {
                continue;
            }
            let x0 = x.saturating_sub(1);
            let x1 = (x + 1).min(w - 1);
            let mut neighbors = 0u8;
            for ny in y0..=y1 {
                for nx in x0..=x1 {
                    if (nx != x || ny != y) && raw.get_pixel(nx, ny).0[0] > 0 {
                        neighbors += 1;
                    }
                }
            }
            if neighbors >= 2 {
                clean.put_pixel(x, y, Luma([255]));
            }
        }
    }
    clean
}

fn pad_mask_1px(mask: &GrayImage) -> GrayImage {
    let (w, h) = mask.dimensions();
    let mut padded = GrayImage::new(w + 2, h + 2);
    for (x, y, px) in mask.enumerate_pixels() {
        if px.0[0] > 0 {
            padded.put_pixel(x + 1, y + 1, *px);
        }
    }
    padded
}

#[allow(clippy::too_many_arguments)]
fn collect_candidates_from_mask(
    mask: &GrayImage,
    sw: u32,
    sh: u32,
    img_area: f32,
    min_rectangularity: f32,
    weight: f32,
    strict_size_ceiling: bool,
    out: &mut Vec<CandidateRect>,
) {
    let padded = pad_mask_1px(mask);
    let contours = find_contours::<i32>(&padded);
    let sw_f = sw as f32;
    let sh_f = sh as f32;

    for contour in contours {
        if contour.border_type != BorderType::Outer || contour.points.len() < 20 {
            continue;
        }
        // Shift contour coordinates back by -1 to compensate for 1px zero-padding
        let shifted: Vec<Point<i32>> = contour
            .points
            .iter()
            .map(|p| {
                Point::new(
                    (p.x - 1).clamp(0, sw as i32 - 1),
                    (p.y - 1).clamp(0, sh as i32 - 1),
                )
            })
            .collect();

        let hull = convex_hull(&shifted);
        if hull.len() < 4 {
            continue;
        }
        let hull_area = polygon_area(&hull);
        if hull_area < img_area * 0.012 || hull_area > img_area * 0.48 {
            continue;
        }

        let Some((rect_quad, w, h)) = min_area_rect(&hull) else {
            continue;
        };
        let min_side = w.min(h);
        if min_side < 36.0 {
            continue;
        }
        let rect_area = (w * h).max(1.0);
        if rect_area < img_area * 0.014 || rect_area > img_area * 0.48 {
            continue;
        }

        let x0 = rect_quad.iter().map(|p| p.x).fold(f32::MAX, f32::min);
        let y0 = rect_quad.iter().map(|p| p.y).fold(f32::MAX, f32::min);
        let x1 = rect_quad.iter().map(|p| p.x).fold(f32::MIN, f32::max);
        let y1 = rect_quad.iter().map(|p| p.y).fold(f32::MIN, f32::max);
        let bbox = [x0, y0, x1, y1];
        let touches_border = bbox_touches_border(bbox, sw, sh, 4.0);

        if strict_size_ceiling && ((x1 - x0) > sw_f * 0.56 || (y1 - y0) > sh_f * 0.45) {
            continue;
        }

        let aspect = w.max(h) / min_side.max(1.0);
        let aspect_ok = if touches_border {
            (0.70..=2.75).contains(&aspect)
        } else {
            (1.20..=2.65).contains(&aspect)
        };
        if !aspect_ok {
            continue;
        }

        let rectangularity = hull_area / rect_area;
        if rectangularity < min_rectangularity {
            continue;
        }
        if rectangularity < 0.58 && contour.points.len() < 80 {
            continue;
        }

        let cx = rect_quad.iter().map(|p| p.x).sum::<f32>() * 0.25;
        let cy = rect_quad.iter().map(|p| p.y).sum::<f32>() * 0.25;

        // Favor classic business-card aspect (~1.75) and high rectangularity
        let aspect_bonus = (1.0 - ((aspect - 1.75).abs() / 1.5)).clamp(0.4, 1.0);
        let score = weight * rectangularity * aspect_bonus * rect_area.sqrt();

        out.push(CandidateRect {
            quad: order_quad(rect_quad),
            center: Point2f::new(cx, cy),
            bbox,
            height: h,
            area: rect_area,
            rectangularity,
            score,
            from_xy_cut: false,
        });
    }
}

fn nms_dedup(mut candidates: Vec<CandidateRect>) -> Vec<CandidateRect> {
    candidates.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut kept: Vec<CandidateRect> = Vec::new();
    for cand in candidates {
        let overlaps = kept
            .iter()
            .any(|k| point_in_quad(cand.center, k.quad) || bbox_iou(cand.bbox, k.bbox) > 0.25);
        if !overlaps {
            kept.push(cand);
        }
    }
    kept
}

fn estimate_card_limits(preliminary: &[CandidateRect], sw: u32, sh: u32) -> CardSizeLimits {
    let mut ws: Vec<f32> = Vec::new();
    let mut hs: Vec<f32> = Vec::new();
    for c in preliminary {
        let bw = c.bbox[2] - c.bbox[0];
        let bh = c.bbox[3] - c.bbox[1];
        // Ignore border-clipped cards when estimating nominal card dimensions
        if !bbox_touches_border(c.bbox, sw, sh, 4.0) && bw > bh * 1.15 {
            ws.push(bw);
            hs.push(bh);
        }
    }

    let (default_max_w, default_max_h, default_rot_w, default_rot_h) = if sh > sw {
        (
            (sw as f32 * 0.54).round() as u32,
            (sh as f32 * 0.27).round() as u32,
            (sw as f32 * 0.30).round() as u32,
            (sh as f32 * 0.42).round() as u32,
        )
    } else {
        (
            (sw as f32 * 0.42).round() as u32,
            (sh as f32 * 0.36).round() as u32,
            (sw as f32 * 0.28).round() as u32,
            (sh as f32 * 0.48).round() as u32,
        )
    };

    if ws.len() >= 2 && hs.len() >= 2 {
        let med_w = median(&mut ws);
        let med_h = median(&mut hs);
        CardSizeLimits {
            sheet_w: sw,
            sheet_h: sh,
            max_card_w: ((med_w * 1.32).round() as u32).clamp(
                (sw as f32 * 0.28) as u32,
                default_max_w.max((sw as f32 * 0.56) as u32),
            ),
            max_card_h: ((med_h * 1.32).round() as u32).clamp(
                (sh as f32 * 0.16) as u32,
                default_max_h.max((sh as f32 * 0.36) as u32),
            ),
            max_rot_w: ((med_h * 1.32).round() as u32).max(default_rot_w),
            max_rot_h: ((med_w * 1.32).round() as u32).max(default_rot_h),
            median_w: Some(med_w.round() as u32),
            median_h: Some(med_h.round() as u32),
        }
    } else {
        CardSizeLimits {
            sheet_w: sw,
            sheet_h: sh,
            max_card_w: default_max_w,
            max_card_h: default_max_h,
            max_rot_w: default_rot_w,
            max_rot_h: default_rot_h,
            median_w: None,
            median_h: None,
        }
    }
}

/// Builds a `(h+1) x (w+1)` integral image counting foreground ink pixels.
fn build_integral_image(mask: &GrayImage) -> (Vec<u32>, usize) {
    let (w, h) = mask.dimensions();
    let stride = (w + 1) as usize;
    let mut table = vec![0u32; (h + 1) as usize * stride];
    for y in 0..h as usize {
        let mut row_sum = 0u32;
        for x in 0..w as usize {
            if mask.get_pixel(x as u32, y as u32).0[0] > 0 {
                row_sum += 1;
            }
            table[(y + 1) * stride + (x + 1)] = table[y * stride + (x + 1)] + row_sum;
        }
    }
    (table, stride)
}

fn integral_sum(table: &[u32], stride: usize, r: IntRect) -> u32 {
    if r.x1 <= r.x0 || r.y1 <= r.y0 {
        return 0;
    }
    let x0 = r.x0 as usize;
    let y0 = r.y0 as usize;
    let x1 = r.x1 as usize;
    let y1 = r.y1 as usize;
    table[y1 * stride + x1] + table[y0 * stride + x0]
        - table[y1 * stride + x0]
        - table[y0 * stride + x1]
}

fn count_strong_ink_pixels(img: &RgbaImage, bg: [f32; 3], rect: IntRect) -> u32 {
    let (w, h) = img.dimensions();
    let x0 = rect.x0.max(4);
    let y0 = rect.y0.max(4);
    let x1 = rect.x1.min(w.saturating_sub(4));
    let y1 = rect.y1.min(h.saturating_sub(4));
    if x1 <= x0 || y1 <= y0 {
        return 0;
    }
    let mut count = 0u32;
    let thr_sq = 24.0_f32 * 24.0_f32;
    for y in y0..y1 {
        for x in x0..x1 {
            let px = img.get_pixel(x, y).0;
            let lab = rgb_to_lab(px[0], px[1], px[2]);
            let dl = lab.l as f32 - bg[0];
            let da = lab.a as f32 - bg[1];
            let db = lab.b as f32 - bg[2];
            if dl * dl + da * da + db * db > thr_sq || (bg[0] - lab.l as f32) > 20.0 {
                count += 1;
            }
        }
    }
    count
}

#[allow(clippy::too_many_arguments)]
fn collect_xy_cut_candidates(
    ink_mask: &GrayImage,
    ink_integral: &(Vec<u32>, usize),
    small_rgba: &RgbaImage,
    bg_lab: [f32; 3],
    gray: &GrayImage,
    limits: CardSizeLimits,
    has_primary_evidence: bool,
    img_area: f32,
) -> Vec<CandidateRect> {
    let full = IntRect {
        x0: 0,
        y0: 0,
        x1: limits.sheet_w,
        y1: limits.sheet_h,
    };
    let prefer_vertical_first = limits.sheet_h > limits.sheet_w;

    let mut v_cells = Vec::new();
    let mut h_cells = Vec::new();
    xy_cut_region(ink_mask, ink_integral, full, 0, true, limits, &mut v_cells);
    xy_cut_region(ink_mask, ink_integral, full, 0, false, limits, &mut h_cells);

    let v_score = xy_partition_score(&v_cells, ink_integral, limits);
    let h_score = xy_partition_score(&h_cells, ink_integral, limits);

    let cells = if v_score > h_score {
        v_cells
    } else if h_score > v_score {
        h_cells
    } else if prefer_vertical_first {
        v_cells
    } else {
        h_cells
    };

    // Check if primary had a single large card; also ensure fallback works cleanly
    if !has_primary_evidence && cells.len() == 1 {
        let cell_area = cells[0].ink_bbox.area() as f32;
        if cell_area > img_area * 0.45 {
            return Vec::new();
        }
    }

    let mut out = Vec::new();
    for cell in cells {
        // Reject blank scanner-lid bezel/shadow strips with negligible strong ink inside frame
        if count_strong_ink_pixels(small_rgba, bg_lab, cell.ink_bbox) < 90 {
            continue;
        }
        let expanded = expand_cell_to_card_bounds(cell, gray, limits);
        let bw = expanded.width() as f32;
        let bh = expanded.height() as f32;
        let area = bw * bh;
        if area < img_area * 0.011 || area > img_area * 0.48 {
            continue;
        }
        let touches_border = expanded.x0 <= 4
            || expanded.y0 <= 4
            || expanded.x1 >= limits.sheet_w.saturating_sub(4)
            || expanded.y1 >= limits.sheet_h.saturating_sub(4);
        // Reject thin interior slivers on portrait sheets (half-height row splits)
        if !touches_border && limits.sheet_h > limits.sheet_w && bh < limits.sheet_h as f32 * 0.115
        {
            continue;
        }
        let aspect = bw.max(bh) / bw.min(bh).max(1.0);
        let aspect_ok = if touches_border {
            (0.60..=2.85).contains(&aspect)
        } else {
            (1.15..=2.75).contains(&aspect)
        };
        if !aspect_ok {
            continue;
        }

        let x0 = expanded.x0 as f32;
        let y0 = expanded.y0 as f32;
        let x1 = expanded.x1.saturating_sub(1).max(expanded.x0) as f32;
        let y1 = expanded.y1.saturating_sub(1).max(expanded.y0) as f32;
        let quad = [
            Point2f::new(x0, y0),
            Point2f::new(x1, y0),
            Point2f::new(x1, y1),
            Point2f::new(x0, y1),
        ];
        let aspect_bonus = (1.0 - ((aspect - 1.75).abs() / 1.5)).clamp(0.4, 1.0);
        let score = 0.76 * 0.75 * aspect_bonus * area.sqrt();

        out.push(CandidateRect {
            quad,
            center: Point2f::new((x0 + x1) * 0.5, (y0 + y1) * 0.5),
            bbox: [x0, y0, x1, y1],
            height: y1 - y0,
            area,
            rectangularity: 0.75,
            score,
            from_xy_cut: true,
        });
    }
    out
}

fn xy_partition_score(
    cells: &[XyCell],
    ink_integral: &(Vec<u32>, usize),
    limits: CardSizeLimits,
) -> (usize, u32) {
    let valid_cells = cells
        .iter()
        .filter(|c| limits.fits_single_card(c.ink_bbox.width(), c.ink_bbox.height()))
        .count();
    let covered_ink: u32 = cells
        .iter()
        .filter(|c| limits.fits_single_card(c.ink_bbox.width(), c.ink_bbox.height()))
        .map(|c| integral_sum(&ink_integral.0, ink_integral.1, c.ink_bbox))
        .sum();
    (valid_cells, covered_ink)
}

fn xy_cut_region(
    ink_mask: &GrayImage,
    ink_integral: &(Vec<u32>, usize),
    rect: IntRect,
    depth: u32,
    prefer_vertical_first: bool,
    limits: CardSizeLimits,
    out: &mut Vec<XyCell>,
) {
    if depth > 8 || rect.width() < 44 || rect.height() < 28 {
        return;
    }
    let total_ink = integral_sum(&ink_integral.0, ink_integral.1, rect);
    if total_ink < 140 {
        return;
    }

    let Some(tight) = tight_ink_bbox(ink_mask, rect) else {
        return;
    };
    if tight.width() < 44 || tight.height() < 28 {
        return;
    }
    let tight_ink = integral_sum(&ink_integral.0, ink_integral.1, tight);
    if tight_ink < 140 {
        return;
    }

    let fits_w = tight.width() <= limits.max_card_w;
    let fits_h = tight.height() <= limits.max_card_h;
    let fits_rot = tight.width() <= limits.max_rot_w && tight.height() <= limits.max_rot_h;
    let fits_one = (fits_w && fits_h) || fits_rot;
    let oversized_w = tight.width() as f32 > limits.max_card_w as f32 * 1.45;
    let oversized_h = tight.height() as f32 > limits.max_card_h as f32 * 1.45;

    // Per-axis single-card guard: never chop a 1-card-wide column vertically or 1-card-tall row
    // horizontally across internal logo/text spacing; require a huge inter-card gutter instead.
    let v_fits = fits_w || fits_rot;
    let h_fits = fits_h || fits_rot;
    let min_v_valley = if v_fits {
        ((limits.sheet_w as f32 * 0.14) as u32).max(40)
    } else if oversized_w {
        4
    } else {
        8
    };
    let min_h_valley = if h_fits {
        ((limits.sheet_h as f32 * 0.10) as u32).max(40)
    } else if oversized_h {
        4
    } else {
        8
    };

    let v_split = find_best_valley(
        ink_mask,
        ink_integral,
        tight,
        true,
        min_v_valley,
        v_fits,
        limits,
    );
    let h_split = find_best_valley(
        ink_mask,
        ink_integral,
        tight,
        false,
        min_h_valley,
        h_fits,
        limits,
    );

    let mut chosen = if fits_one {
        // Already fits inside one card; only split if there is a wide obvious blank gutter
        match (v_split, h_split) {
            (Some(v), Some(h)) => {
                if v.1 >= h.1 {
                    Some((true, v.0))
                } else {
                    Some((false, h.0))
                }
            }
            (Some(v), None) => Some((true, v.0)),
            (None, Some(h)) => Some((false, h.0)),
            (None, None) => None,
        }
    } else if prefer_vertical_first {
        v_split
            .map(|v| (true, v.0))
            .or_else(|| h_split.map(|h| (false, h.0)))
    } else {
        h_split
            .map(|h| (false, h.0))
            .or_else(|| v_split.map(|v| (true, v.0)))
    };

    // If a vastly wider completely-empty band exists (e.g. blank sheet space before a small
    // scanner smudge), always cut across that blank band first rather than an internal line gap.
    if !fits_one {
        let chosen_w = match (chosen, v_split, h_split) {
            (Some((true, _)), Some((_, vw)), _) => vw,
            (Some((false, _)), _, Some((_, hw))) => hw,
            _ => 0,
        };
        if let Some((ev, ep, ew)) = find_widest_empty_band(ink_mask, tight, true, 28)
            .map(|(p, w)| (true, p, w))
            .into_iter()
            .chain(find_widest_empty_band(ink_mask, tight, false, 28).map(|(p, w)| (false, p, w)))
            .max_by_key(|&(_, _, w)| w)
        {
            if chosen.is_none() || ew >= chosen_w.saturating_mul(3) {
                chosen = Some((ev, ep));
            }
        }
    }

    if let Some((is_vertical, split_pos)) = chosen {
        let (a, b) = if is_vertical {
            (
                IntRect {
                    x0: rect.x0,
                    y0: rect.y0,
                    x1: split_pos,
                    y1: rect.y1,
                },
                IntRect {
                    x0: split_pos,
                    y0: rect.y0,
                    x1: rect.x1,
                    y1: rect.y1,
                },
            )
        } else {
            (
                IntRect {
                    x0: rect.x0,
                    y0: rect.y0,
                    x1: rect.x1,
                    y1: split_pos,
                },
                IntRect {
                    x0: rect.x0,
                    y0: split_pos,
                    x1: rect.x1,
                    y1: rect.y1,
                },
            )
        };
        xy_cut_region(
            ink_mask,
            ink_integral,
            a,
            depth + 1,
            prefer_vertical_first,
            limits,
            out,
        );
        xy_cut_region(
            ink_mask,
            ink_integral,
            b,
            depth + 1,
            prefer_vertical_first,
            limits,
            out,
        );
    } else if fits_one {
        out.push(XyCell {
            cell_bounds: rect,
            ink_bbox: tight,
        });
    } else if let Some((is_vertical, split_pos)) = find_widest_empty_band(ink_mask, tight, true, 16)
        .map(|(p, w)| (true, p, w))
        .into_iter()
        .chain(find_widest_empty_band(ink_mask, tight, false, 16).map(|(p, w)| (false, p, w)))
        .max_by_key(|&(_, _, w)| w)
        .map(|(v, p, _)| (v, p))
    {
        // Drop tiny isolated scanner smudges on sparse sheets by splitting across wide empty bands
        let (a, b) = if is_vertical {
            (
                IntRect {
                    x0: rect.x0,
                    y0: rect.y0,
                    x1: split_pos,
                    y1: rect.y1,
                },
                IntRect {
                    x0: split_pos,
                    y0: rect.y0,
                    x1: rect.x1,
                    y1: rect.y1,
                },
            )
        } else {
            (
                IntRect {
                    x0: rect.x0,
                    y0: rect.y0,
                    x1: rect.x1,
                    y1: split_pos,
                },
                IntRect {
                    x0: rect.x0,
                    y0: split_pos,
                    x1: rect.x1,
                    y1: rect.y1,
                },
            )
        };
        xy_cut_region(
            ink_mask,
            ink_integral,
            a,
            depth + 1,
            prefer_vertical_first,
            limits,
            out,
        );
        xy_cut_region(
            ink_mask,
            ink_integral,
            b,
            depth + 1,
            prefer_vertical_first,
            limits,
            out,
        );
    }
}

fn find_widest_empty_band(
    ink_mask: &GrayImage,
    tight: IntRect,
    vertical: bool,
    min_width: u32,
) -> Option<(u32, u32)> {
    let (start, end) = if vertical {
        (tight.x0, tight.x1)
    } else {
        (tight.y0, tight.y1)
    };
    let len = end.saturating_sub(start);
    if len < min_width + 20 {
        return None;
    }
    let mut proj = vec![0u32; len as usize];
    if vertical {
        for y in tight.y0..tight.y1 {
            for x in tight.x0..tight.x1 {
                if ink_mask.get_pixel(x, y).0[0] > 0 {
                    proj[(x - start) as usize] += 1;
                }
            }
        }
    } else {
        for y in tight.y0..tight.y1 {
            for x in tight.x0..tight.x1 {
                if ink_mask.get_pixel(x, y).0[0] > 0 {
                    proj[(y - start) as usize] += 1;
                }
            }
        }
    }
    let mut best: Option<(u32, u32)> = None;
    let mut i = 0usize;
    while i < proj.len() {
        if proj[i] == 0 {
            let run_start = i;
            while i < proj.len() && proj[i] == 0 {
                i += 1;
            }
            let run_len = (i - run_start) as u32;
            if run_len >= min_width && run_start > 0 && i < proj.len() {
                let mid = start + run_start as u32 + run_len / 2;
                if best.map(|(_, bw)| run_len > bw).unwrap_or(true) {
                    best = Some((mid, run_len));
                }
            }
        } else {
            i += 1;
        }
    }
    best
}

fn tight_ink_bbox(mask: &GrayImage, rect: IntRect) -> Option<IntRect> {
    let mut min_x = u32::MAX;
    let mut min_y = u32::MAX;
    let mut max_x = 0u32;
    let mut max_y = 0u32;
    let mut found = false;

    for y in rect.y0..rect.y1 {
        for x in rect.x0..rect.x1 {
            if mask.get_pixel(x, y).0[0] > 0 {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
                found = true;
            }
        }
    }
    if found {
        Some(IntRect {
            x0: min_x,
            y0: min_y,
            x1: max_x + 1,
            y1: max_y + 1,
        })
    } else {
        None
    }
}

/// Finds the widest clean projection valley splitting `tight` into two non-trivial regions.
/// Returns `Some((split_coord, valley_width))`.
fn find_best_valley(
    ink_mask: &GrayImage,
    ink_integral: &(Vec<u32>, usize),
    tight: IntRect,
    vertical: bool,
    min_valley_width: u32,
    require_substantial_halves: bool,
    limits: CardSizeLimits,
) -> Option<(u32, u32)> {
    let (start, end, orth_span) = if vertical {
        (tight.x0, tight.x1, tight.height())
    } else {
        (tight.y0, tight.y1, tight.width())
    };
    let len = end.saturating_sub(start);
    if len < 56 {
        return None;
    }

    let mut proj = vec![0u32; len as usize];
    if vertical {
        for y in tight.y0..tight.y1 {
            for x in tight.x0..tight.x1 {
                if ink_mask.get_pixel(x, y).0[0] > 0 {
                    proj[(x - start) as usize] += 1;
                }
            }
        }
    } else {
        for y in tight.y0..tight.y1 {
            for x in tight.x0..tight.x1 {
                if ink_mask.get_pixel(x, y).0[0] > 0 {
                    proj[(y - start) as usize] += 1;
                }
            }
        }
    }

    let valley_thr = if require_substantial_halves {
        0
    } else {
        1u32.max((orth_span as f32 * 0.008) as u32)
    };
    // Require each split half to be at least card-scale when not hugely oversized,
    // so internal spacing between a card's logo/name/contact lines is never cut.
    let min_half_extent = if require_substantial_halves {
        let dim = if vertical {
            limits.sheet_w
        } else {
            limits.sheet_h
        };
        ((dim as f32 * 0.14) as u32).max(48)
    } else if vertical {
        ((limits.sheet_w as f32 * 0.14) as u32).max(48)
    } else {
        ((limits.sheet_h as f32 * 0.09) as u32).max(42)
    };

    let mut best: Option<(u32, u32)> = None;
    let mut i = 0usize;
    while i < proj.len() {
        if proj[i] <= valley_thr {
            let run_start = i;
            while i < proj.len() && proj[i] <= valley_thr {
                i += 1;
            }
            let run_len = (i - run_start) as u32;
            let left_extent = run_start as u32;
            let right_extent = (proj.len() - i) as u32;
            if run_len >= min_valley_width
                && left_extent >= min_half_extent
                && right_extent >= min_half_extent
            {
                let mid = start + run_start as u32 + run_len / 2;
                let (r_a, r_b) = if vertical {
                    (
                        IntRect {
                            x0: tight.x0,
                            y0: tight.y0,
                            x1: mid,
                            y1: tight.y1,
                        },
                        IntRect {
                            x0: mid,
                            y0: tight.y0,
                            x1: tight.x1,
                            y1: tight.y1,
                        },
                    )
                } else {
                    (
                        IntRect {
                            x0: tight.x0,
                            y0: tight.y0,
                            x1: tight.x1,
                            y1: mid,
                        },
                        IntRect {
                            x0: tight.x0,
                            y0: mid,
                            x1: tight.x1,
                            y1: tight.y1,
                        },
                    )
                };
                let ink_a = integral_sum(&ink_integral.0, ink_integral.1, r_a);
                let ink_b = integral_sum(&ink_integral.0, ink_integral.1, r_b);
                if ink_a >= 140 && ink_b >= 140 && best.map(|(_, bw)| run_len > bw).unwrap_or(true)
                {
                    best = Some((mid, run_len));
                }
            }
        } else {
            i += 1;
        }
    }
    best
}

fn expand_cell_to_card_bounds(cell: XyCell, gray: &GrayImage, limits: CardSizeLimits) -> IntRect {
    let cb = cell.cell_bounds;
    let ib = cell.ink_bbox;

    // Desired nominal margin up to 22px (or half available gutter), clamped strictly to cell_bounds
    let avail_l = ib.x0.saturating_sub(cb.x0);
    let avail_r = cb.x1.saturating_sub(ib.x1);
    let avail_t = ib.y0.saturating_sub(cb.y0);
    let avail_b = cb.y1.saturating_sub(ib.y1);

    let mut pad_l = avail_l.min(22);
    let mut pad_r = avail_r.min(22);
    let mut pad_t = avail_t.min(22);
    let mut pad_b = avail_b.min(22);

    // If nominal card size is known, gently allow extra expansion toward it (never crossing cell_bounds)
    if let (Some(mw), Some(mh)) = (limits.median_w, limits.median_h) {
        if ib.width() < mw {
            let extra_x = ((mw - ib.width()) / 2).min(42);
            pad_l = pad_l.max(extra_x.min(avail_l));
            pad_r = pad_r.max(extra_x.min(avail_r));
        }
        if ib.height() < mh {
            let extra_y = ((mh - ib.height()) / 2).min(36);
            pad_t = pad_t.max(extra_y.min(avail_t));
            pad_b = pad_b.max(extra_y.min(avail_b));
        }
    }

    let search_x0 = ib.x0.saturating_sub(pad_l).max(cb.x0);
    let search_x1 = (ib.x1 + pad_r).min(cb.x1);
    let search_y0 = ib.y0.saturating_sub(pad_t).max(cb.y0);
    let search_y1 = (ib.y1 + pad_b).min(cb.y1);

    // Snap each side to a subtle vertical/horizontal gradient edge inside the margin band if clear
    let x0 = snap_vertical_edge(gray, search_x0, ib.x0, search_y0, search_y1)
        .unwrap_or(ib.x0.saturating_sub(pad_l.min(18)).max(cb.x0));
    let x1 = snap_vertical_edge(gray, ib.x1, search_x1, search_y0, search_y1)
        .unwrap_or((ib.x1 + pad_r.min(18)).min(cb.x1));
    let y0 = snap_horizontal_edge(gray, search_y0, ib.y0, search_x0, search_x1)
        .unwrap_or(ib.y0.saturating_sub(pad_t.min(18)).max(cb.y0));
    let y1 = snap_horizontal_edge(gray, ib.y1, search_y1, search_x0, search_x1)
        .unwrap_or((ib.y1 + pad_b.min(18)).min(cb.y1));

    IntRect {
        x0: x0.max(cb.x0),
        y0: y0.max(cb.y0),
        x1: x1.min(cb.x1).max(x0 + 1),
        y1: y1.min(cb.y1).max(y0 + 1),
    }
}

fn snap_vertical_edge(
    gray: &GrayImage,
    band_x0: u32,
    band_x1: u32,
    y0: u32,
    y1: u32,
) -> Option<u32> {
    if band_x1 <= band_x0 + 2 || y1 <= y0 + 8 {
        return None;
    }
    let w = gray.width();
    let h = (y1 - y0) as f32;
    let mut best_x = None;
    let mut best_strength = 0.0_f32;
    for x in band_x0.max(1)..band_x1.min(w.saturating_sub(1)) {
        let mut grad = 0u32;
        for y in (y0..y1).step_by(2) {
            let l = gray.get_pixel(x - 1, y).0[0] as i32;
            let r = gray.get_pixel(x + 1, y).0[0] as i32;
            grad += (r - l).unsigned_abs();
        }
        let avg = grad as f32 / (h * 0.5).max(1.0);
        if avg > 4.5 && avg > best_strength {
            best_strength = avg;
            best_x = Some(x);
        }
    }
    best_x
}

fn snap_horizontal_edge(
    gray: &GrayImage,
    band_y0: u32,
    band_y1: u32,
    x0: u32,
    x1: u32,
) -> Option<u32> {
    if band_y1 <= band_y0 + 2 || x1 <= x0 + 8 {
        return None;
    }
    let h = gray.height();
    let w = (x1 - x0) as f32;
    let mut best_y = None;
    let mut best_strength = 0.0_f32;
    for y in band_y0.max(1)..band_y1.min(h.saturating_sub(1)) {
        let mut grad = 0u32;
        for x in (x0..x1).step_by(2) {
            let u = gray.get_pixel(x, y - 1).0[0] as i32;
            let d = gray.get_pixel(x, y + 1).0[0] as i32;
            grad += (d - u).unsigned_abs();
        }
        let avg = grad as f32 / (w * 0.5).max(1.0);
        if avg > 4.5 && avg > best_strength {
            best_strength = avg;
            best_y = Some(y);
        }
    }
    best_y
}

fn merge_primary_and_xy_candidates(
    primary: Vec<CandidateRect>,
    xy_candidates: Vec<CandidateRect>,
    ink_integral: &(Vec<u32>, usize),
    sw: u32,
    sh: u32,
    limits: CardSizeLimits,
) -> Vec<CandidateRect> {
    let mut filtered_primary = Vec::new();
    for p in primary {
        // Reject merged blobs (e.g. diagonal 2-card quads) spanning >= 2 distinct XY-Cut card centers
        let contained_xy = xy_candidates
            .iter()
            .filter(|xy| point_in_quad(xy.center, p.quad))
            .count();
        if contained_xy >= 2 {
            continue;
        }
        filtered_primary.push(p);
    }

    let mut primary_kept = nms_dedup(filtered_primary);

    // Upgrade truncated primary sub-boxes if an enclosing XY-Cut cell captures >= 1.25x more ink
    let mut upgraded_xy_used = vec![false; xy_candidates.len()];
    for pk in &mut primary_kept {
        let pk_rect = bbox_to_int_rect(pk.bbox, sw, sh);
        let pk_ink = integral_sum(&ink_integral.0, ink_integral.1, pk_rect);
        let pk_area = ((pk.bbox[2] - pk.bbox[0]).max(1.0)) * ((pk.bbox[3] - pk.bbox[1]).max(1.0));

        for (xi, xy) in xy_candidates.iter().enumerate() {
            let xy_rect = bbox_to_int_rect(xy.bbox, sw, sh);
            if !limits.fits_single_card(xy_rect.width(), xy_rect.height()) {
                continue;
            }
            let inter = bbox_intersection_area(pk.bbox, xy.bbox);
            if inter < pk_area * 0.75 {
                continue;
            }
            let xy_ink = integral_sum(&ink_integral.0, ink_integral.1, xy_rect);
            if xy_ink as f32 >= (pk_ink as f32 * 1.25).max(180.0) {
                // Only upgrade if the XY-Cut box does not accidentally swallow another primary card
                *pk = xy.clone();
                upgraded_xy_used[xi] = true;
                break;
            }
        }
    }

    // Add uncovered XY-Cut cards
    let mut merged = nms_dedup(primary_kept);
    let mut xy_remaining: Vec<CandidateRect> = xy_candidates
        .into_iter()
        .enumerate()
        .filter_map(|(i, c)| if upgraded_xy_used[i] { None } else { Some(c) })
        .collect();
    xy_remaining.sort_by(|a, b| b.score.total_cmp(&a.score));

    for xy in xy_remaining {
        let overlaps = merged
            .iter()
            .any(|k| point_in_quad(xy.center, k.quad) || bbox_iou(xy.bbox, k.bbox) > 0.22);
        if !overlaps {
            merged.push(xy);
        }
    }

    // Re-check any accidental primary-on-xy overlap after upgrades
    let mut final_kept: Vec<CandidateRect> = Vec::new();
    merged.sort_by(|a, b| {
        b.from_xy_cut
            .cmp(&a.from_xy_cut)
            .reverse()
            .then_with(|| b.score.total_cmp(&a.score))
    });
    for cand in merged {
        let overlaps = final_kept
            .iter()
            .any(|k| point_in_quad(cand.center, k.quad) || bbox_iou(cand.bbox, k.bbox) > 0.25);
        if !overlaps {
            final_kept.push(cand);
        }
    }
    final_kept
}

fn bbox_touches_border(bbox: [f32; 4], sw: u32, sh: u32, margin: f32) -> bool {
    bbox[0] <= margin
        || bbox[1] <= margin
        || bbox[2] >= sw as f32 - 1.0 - margin
        || bbox[3] >= sh as f32 - 1.0 - margin
}

fn bbox_to_int_rect(bbox: [f32; 4], sw: u32, sh: u32) -> IntRect {
    let x0 = (bbox[0].floor() as i32).clamp(0, sw as i32 - 1) as u32;
    let y0 = (bbox[1].floor() as i32).clamp(0, sh as i32 - 1) as u32;
    let x1 = (bbox[2].ceil() as i32).clamp(x0 as i32 + 1, sw as i32) as u32;
    let y1 = (bbox[3].ceil() as i32).clamp(y0 as i32 + 1, sh as i32) as u32;
    IntRect { x0, y0, x1, y1 }
}

fn bbox_intersection_area(a: [f32; 4], b: [f32; 4]) -> f32 {
    let ix0 = a[0].max(b[0]);
    let iy0 = a[1].max(b[1]);
    let ix1 = a[2].min(b[2]);
    let iy1 = a[3].min(b[3]);
    (ix1 - ix0).max(0.0) * (iy1 - iy0).max(0.0)
}

/// Computes the convex hull of contour points using Andrew's monotone chain algorithm.
fn convex_hull(points: &[Point<i32>]) -> Vec<Point2f> {
    let mut pts: Vec<(i32, i32)> = points.iter().map(|p| (p.x, p.y)).collect();
    pts.sort_unstable();
    pts.dedup();
    if pts.len() < 3 {
        return Vec::new();
    }

    let cross = |o: (i32, i32), a: (i32, i32), b: (i32, i32)| -> i64 {
        (a.0 as i64 - o.0 as i64) * (b.1 as i64 - o.1 as i64)
            - (a.1 as i64 - o.1 as i64) * (b.0 as i64 - o.0 as i64)
    };

    let mut lower = Vec::new();
    for &p in &pts {
        while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], p) <= 0 {
            lower.pop();
        }
        lower.push(p);
    }

    let mut upper = Vec::new();
    for &p in pts.iter().rev() {
        while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], p) <= 0 {
            upper.pop();
        }
        upper.push(p);
    }

    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
        .into_iter()
        .map(|(x, y)| Point2f::new(x as f32, y as f32))
        .collect()
}

/// Finds the exact minimum-area rotated bounding rectangle enclosing a convex hull.
fn min_area_rect(hull: &[Point2f]) -> Option<([Point2f; 4], f32, f32)> {
    if hull.len() < 3 {
        return None;
    }
    let mut best_area = f32::MAX;
    let mut best_result: Option<([Point2f; 4], f32, f32)> = None;

    for i in 0..hull.len() {
        let p0 = hull[i];
        let p1 = hull[(i + 1) % hull.len()];
        let dx = p1.x - p0.x;
        let dy = p1.y - p0.y;
        let len = (dx * dx + dy * dy).sqrt();
        if len < 1e-4 {
            continue;
        }
        let ux = dx / len;
        let uy = dy / len;
        let vx = -uy;
        let vy = ux;

        let mut min_u = f32::MAX;
        let mut max_u = f32::MIN;
        let mut min_v = f32::MAX;
        let mut max_v = f32::MIN;

        for p in hull {
            let u = p.x * ux + p.y * uy;
            let v = p.x * vx + p.y * vy;
            min_u = min_u.min(u);
            max_u = max_u.max(u);
            min_v = min_v.min(v);
            max_v = max_v.max(v);
        }

        let w = max_u - min_u;
        let h = max_v - min_v;
        let area = w * h;
        let aspect = w.max(h) / w.min(h).max(1.0);
        let better = if area < best_area * 0.98 {
            true
        } else if area <= best_area * 1.02 {
            best_result
                .map(|(_, bw, bh)| {
                    let b_aspect = bw.max(bh) / bw.min(bh).max(1.0);
                    (aspect - 1.75).abs() < (b_aspect - 1.75).abs()
                })
                .unwrap_or(true)
        } else {
            false
        };
        if better {
            best_area = best_area.min(area);
            let c0 = Point2f::new(ux * min_u + vx * min_v, uy * min_u + vy * min_v);
            let c1 = Point2f::new(ux * max_u + vx * min_v, uy * max_u + vy * min_v);
            let c2 = Point2f::new(ux * max_u + vx * max_v, uy * max_u + vy * max_v);
            let c3 = Point2f::new(ux * min_u + vx * max_v, uy * min_u + vy * max_v);
            best_result = Some(([c0, c1, c2, c3], w, h));
        }
    }

    best_result
}

fn sort_reading_order(cards: &mut [CandidateRect]) {
    if cards.len() <= 1 {
        return;
    }
    let mut heights: Vec<f32> = cards.iter().map(|c| c.height).collect();
    heights.sort_by(|a, b| a.total_cmp(b));
    let row_tol = heights[heights.len() / 2] * 0.45;

    cards.sort_by(|a, b| a.center.y.total_cmp(&b.center.y));
    let mut row_start = 0usize;
    while row_start < cards.len() {
        let anchor_y = cards[row_start].center.y;
        let mut row_end = row_start + 1;
        while row_end < cards.len() && (cards[row_end].center.y - anchor_y).abs() <= row_tol {
            row_end += 1;
        }
        cards[row_start..row_end].sort_by(|a, b| a.center.x.total_cmp(&b.center.x));
        row_start = row_end;
    }
}

fn polygon_area(pts: &[Point2f]) -> f32 {
    if pts.len() < 3 {
        return 0.0;
    }
    let mut sum = 0.0_f32;
    for i in 0..pts.len() {
        let j = (i + 1) % pts.len();
        sum += pts[i].x * pts[j].y - pts[j].x * pts[i].y;
    }
    (sum * 0.5).abs()
}

fn point_in_quad(p: Point2f, q: [Point2f; 4]) -> bool {
    let mut pos = 0;
    let mut neg = 0;
    for i in 0..4 {
        let a = q[i];
        let b = q[(i + 1) % 4];
        let cross = (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
        if cross >= 0.0 {
            pos += 1;
        } else {
            neg += 1;
        }
    }
    pos == 4 || neg == 4
}

fn bbox_iou(a: [f32; 4], b: [f32; 4]) -> f32 {
    let inter = bbox_intersection_area(a, b);
    let area_a = ((a[2] - a[0]).max(0.0)) * ((a[3] - a[1]).max(0.0));
    let area_b = ((b[2] - b[0]).max(0.0)) * ((b[3] - b[1]).max(0.0));
    let union = area_a + area_b - inter;
    if union <= 1e-3 {
        0.0
    } else {
        inter / union
    }
}

fn median(values: &mut [f32]) -> f32 {
    values.sort_by(|a, b| a.total_cmp(b));
    values[values.len() / 2]
}

fn draw_thick_line(img: &mut RgbaImage, a: Point2f, b: Point2f, thickness: i32, color: Rgba<u8>) {
    let steps = (a.dist(b).ceil() as i32).max(1);
    let w = img.width() as i32;
    let h = img.height() as i32;
    let half = thickness / 2;
    for s in 0..=steps {
        let t = s as f32 / steps as f32;
        let x = (a.x + (b.x - a.x) * t).round() as i32;
        let y = (a.y + (b.y - a.y) * t).round() as i32;
        for dy in -half..=half {
            for dx in -half..=half {
                let px = x + dx;
                let py = y + dy;
                if px >= 0 && py >= 0 && px < w && py < h {
                    img.put_pixel(px as u32, py as u32, color);
                }
            }
        }
    }
}

fn draw_small_number(img: &mut RgbaImage, num: usize, x0: u32, y0: u32, color: Rgba<u8>) {
    let text = num.to_string();
    let mut cx = x0;
    for ch in text.chars() {
        let glyph: [u8; 5] = match ch {
            '0' => [0x7, 0x5, 0x5, 0x5, 0x7],
            '1' => [0x2, 0x6, 0x2, 0x2, 0x7],
            '2' => [0x7, 0x1, 0x7, 0x4, 0x7],
            '3' => [0x7, 0x1, 0x7, 0x1, 0x7],
            '4' => [0x5, 0x5, 0x7, 0x1, 0x1],
            '5' => [0x7, 0x4, 0x7, 0x1, 0x7],
            '6' => [0x7, 0x4, 0x7, 0x5, 0x7],
            '7' => [0x7, 0x1, 0x1, 0x2, 0x2],
            '8' => [0x7, 0x5, 0x7, 0x5, 0x7],
            '9' => [0x7, 0x5, 0x7, 0x1, 0x7],
            _ => [0; 5],
        };
        for (ry, bits) in glyph.iter().enumerate() {
            for rx in 0..3u32 {
                if (bits & (1 << (2 - rx))) != 0 {
                    let px = cx + rx * 2;
                    let py = y0 + ry as u32 * 2;
                    for dy in 0..2 {
                        for dx in 0..2 {
                            if px + dx < img.width() && py + dy < img.height() {
                                img.put_pixel(px + dx, py + dy, color);
                            }
                        }
                    }
                }
            }
        }
        cx += 8;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[allow(clippy::too_many_arguments)]
    fn draw_rotated_card(
        canvas: &mut RgbaImage,
        cx: f32,
        cy: f32,
        w: f32,
        h: f32,
        angle_deg: f32,
        fill: Rgba<u8>,
        shadow: Option<Rgba<u8>>,
    ) {
        let rad = angle_deg.to_radians();
        let cos = rad.cos();
        let sin = rad.sin();
        let hw = w * 0.5;
        let hh = h * 0.5;
        let pad = (hw.hypot(hh) + 8.0).ceil() as i32;
        let x0 = (cx as i32 - pad).max(0) as u32;
        let y0 = (cy as i32 - pad).max(0) as u32;
        let x1 = (cx as i32 + pad).min(canvas.width() as i32 - 1) as u32;
        let y1 = (cy as i32 + pad).min(canvas.height() as i32 - 1) as u32;

        if let Some(sh_col) = shadow {
            for y in y0..=y1 {
                for x in x0..=x1 {
                    let dx = x as f32 - (cx + 8.0);
                    let dy = y as f32 - (cy + 8.0);
                    let lx = dx * cos + dy * sin;
                    let ly = -dx * sin + dy * cos;
                    if lx.abs() <= hw && ly.abs() <= hh {
                        canvas.put_pixel(x, y, sh_col);
                    }
                }
            }
        }

        for y in y0..=y1 {
            for x in x0..=x1 {
                let dx = x as f32 - cx;
                let dy = y as f32 - cy;
                let lx = dx * cos + dy * sin;
                let ly = -dx * sin + dy * cos;
                if lx.abs() <= hw && ly.abs() <= hh {
                    canvas.put_pixel(x, y, fill);
                }
            }
        }
    }

    fn draw_printed_card_content(canvas: &mut RgbaImage, x0: u32, y0: u32, w: u32, h: u32) {
        let ink = Rgba([30, 41, 59, 255]);
        let accent = Rgba([37, 99, 235, 255]);
        // Top logo bar
        for y in (y0 + h / 10)..(y0 + h / 5).min(canvas.height()) {
            for x in (x0 + w / 10)..(x0 + w / 3).min(canvas.width()) {
                canvas.put_pixel(x, y, accent);
            }
        }
        // Name line
        for y in (y0 + h * 36 / 100)..(y0 + h * 46 / 100).min(canvas.height()) {
            for x in (x0 + w / 10)..(x0 + w * 48 / 100).min(canvas.width()) {
                canvas.put_pixel(x, y, ink);
            }
        }
        // Contact lines
        for row in [62u32, 74, 84] {
            for y in (y0 + h * row / 100)..(y0 + h * (row + 5) / 100).min(canvas.height()) {
                for x in (x0 + w / 10)..(x0 + w * 86 / 100).min(canvas.width()) {
                    canvas.put_pixel(x, y, ink);
                }
            }
        }
    }

    #[test]
    fn splits_12_cards_in_4x3_portrait_a4_grid() {
        let mut sheet = RgbaImage::from_pixel(2400, 3400, Rgba([248, 248, 246, 255]));
        let palette = [
            Rgba([24, 44, 78, 255]),
            Rgba([198, 152, 66, 255]),
            Rgba([220, 212, 198, 255]),
            Rgba([45, 92, 82, 255]),
            Rgba([130, 38, 42, 255]),
            Rgba([55, 65, 81, 255]),
        ];
        let mut idx = 0;
        for row in 0..4 {
            for col in 0..3 {
                let cx = 420.0 + col as f32 * 780.0;
                let cy = 460.0 + row as f32 * 820.0;
                let tilt = ((idx % 5) as f32 - 2.0) * 1.8;
                draw_rotated_card(
                    &mut sheet,
                    cx,
                    cy,
                    660.0,
                    390.0,
                    tilt,
                    palette[idx % palette.len()],
                    None,
                );
                idx += 1;
            }
        }

        let res = detect_sheet_cards(&DynamicImage::ImageRgba8(sheet), MAX_CARDS_PER_SHEET);
        assert_eq!(res.cards.len(), 12, "expected 12 cards on 4x3 A4 sheet");
        for (i, c) in res.cards.iter().enumerate() {
            assert_eq!(c.index, i + 1);
            assert!(c.image.width() > 500 && c.image.height() > 250);
        }
        assert!(res.cards[0].bounds[0] < res.cards[2].bounds[0]);
        assert!(res.cards[0].bounds[1] < res.cards[9].bounds[1]);
    }

    #[test]
    fn splits_12_cards_in_3x4_landscape_grid() {
        let mut sheet = RgbaImage::from_pixel(3200, 2400, Rgba([244, 246, 248, 255]));
        for row in 0..3 {
            for col in 0..4 {
                let cx = 440.0 + col as f32 * 760.0;
                let cy = 440.0 + row as f32 * 740.0;
                draw_rotated_card(
                    &mut sheet,
                    cx,
                    cy,
                    640.0,
                    380.0,
                    if (row + col) % 2 == 0 { 1.5 } else { -1.5 },
                    Rgba([30, 58, 95, 255]),
                    None,
                );
            }
        }

        let res = detect_sheet_cards(&DynamicImage::ImageRgba8(sheet), MAX_CARDS_PER_SHEET);
        assert_eq!(
            res.cards.len(),
            12,
            "expected 12 cards on 3x4 landscape sheet"
        );
    }

    #[test]
    fn caps_detection_at_max_12_cards() {
        let mut sheet = RgbaImage::from_pixel(3400, 2600, Rgba([245, 245, 245, 255]));
        for row in 0..3 {
            for col in 0..5 {
                let cx = 360.0 + col as f32 * 670.0;
                let cy = 480.0 + row as f32 * 780.0;
                draw_rotated_card(
                    &mut sheet,
                    cx,
                    cy,
                    560.0,
                    330.0,
                    0.0,
                    Rgba([32, 64, 110, 255]),
                    None,
                );
            }
        }

        let res = detect_sheet_cards(&DynamicImage::ImageRgba8(sheet), 20);
        assert_eq!(
            res.cards.len(),
            MAX_CARDS_PER_SHEET,
            "must strictly cap detected cards at 12"
        );
    }

    #[test]
    fn single_card_photo_does_not_false_split() {
        let mut img = RgbaImage::from_pixel(800, 560, Rgba([60, 65, 72, 255]));
        draw_rotated_card(
            &mut img,
            400.0,
            280.0,
            660.0,
            400.0,
            2.0,
            Rgba([245, 240, 232, 255]),
            None,
        );
        let res = detect_sheet_cards(&DynamicImage::ImageRgba8(img), MAX_CARDS_PER_SHEET);
        assert!(
            res.cards.len() <= 1,
            "single full-frame card photo must not split into {} pieces",
            res.cards.len()
        );
    }

    #[test]
    fn splits_white_cards_on_white_lid_with_subtle_shadow() {
        let mut sheet = RgbaImage::from_pixel(2400, 3400, Rgba([252, 252, 252, 255]));
        for row in 0..3 {
            for col in 0..2 {
                let cx = 640.0 + col as f32 * 1120.0;
                let cy = 620.0 + row as f32 * 1020.0;
                draw_rotated_card(
                    &mut sheet,
                    cx,
                    cy,
                    780.0,
                    460.0,
                    0.0,
                    Rgba([250, 249, 246, 255]),
                    Some(Rgba([210, 213, 218, 255])),
                );
            }
        }

        let res = detect_sheet_cards(&DynamicImage::ImageRgba8(sheet), MAX_CARDS_PER_SHEET);
        assert_eq!(
            res.cards.len(),
            6,
            "expected all 6 white-on-white shadowed cards to be detected"
        );
    }

    #[test]
    fn recovers_left_edge_clipped_cards_on_2x4_sheet() {
        let mut sheet = RgbaImage::from_pixel(2150, 3035, Rgba([255, 255, 255, 255]));
        for row in 0..4 {
            let y0 = 180 + row * 710;
            // Left card heavily clipped against x=0 edge
            draw_printed_card_content(&mut sheet, 0, y0, 760, 560);
            // Full right card
            draw_printed_card_content(&mut sheet, 1080, y0, 960, 560);
        }
        let res = detect_sheet_cards(&DynamicImage::ImageRgba8(sheet), MAX_CARDS_PER_SHEET);
        assert_eq!(
            res.cards.len(),
            8,
            "expected all 8 cards including 4 left-edge clipped cards"
        );
    }

    #[test]
    fn recovers_white_on_white_cards_via_ink_xy_cut_without_shadows() {
        let mut sheet = RgbaImage::from_pixel(2400, 3400, Rgba([255, 255, 255, 255]));
        for row in 0..3 {
            for col in 0..2 {
                let x0 = 160 + col * 1120;
                let y0 = 260 + row * 1020;
                draw_printed_card_content(&mut sheet, x0, y0, 960, 540);
            }
        }
        let res = detect_sheet_cards(&DynamicImage::ImageRgba8(sheet), MAX_CARDS_PER_SHEET);
        assert_eq!(
            res.cards.len(),
            6,
            "expected all 6 borderless white-on-white cards via XY-Cut"
        );
    }

    #[test]
    fn ignores_small_scanner_smudge_on_sparse_sheet() {
        let mut sheet = RgbaImage::from_pixel(2400, 3400, Rgba([255, 255, 255, 255]));
        draw_printed_card_content(&mut sheet, 1200, 200, 980, 560);
        // Faint small smudge near bottom-right
        for y in 3000..3020 {
            for x in 2050..2080 {
                sheet.put_pixel(x, y, Rgba([220, 222, 225, 255]));
            }
        }
        let res = detect_sheet_cards(&DynamicImage::ImageRgba8(sheet), MAX_CARDS_PER_SHEET);
        assert_eq!(
            res.cards.len(),
            1,
            "expected 1 card and scanner smudge ignored"
        );
    }
}
