//! Multi-card flatbed scanner sheet detection and automatic splitting (up to 12 cards per image).
//!
//! Uses dual-cue contour segmentation:
//! 1. **CIELAB color distance** against the estimated outer scanner-lid background
//!    (reliably isolates colored, dark, textured, or ivory cards).
//! 2. **Canny edge/shadow contour** segmentation
//!    (catches white-on-white cards via subtle paper edge shadows).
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
    let edge_mask = build_edge_shadow_mask(&gray);

    let mut candidates = Vec::new();
    collect_candidates_from_mask(&fg_mask, img_area, 0.62, 1.0, &mut candidates);
    collect_candidates_from_mask(&edge_mask, img_area, 0.46, 0.90, &mut candidates);

    // Score-ordered NMS deduplication across dual masks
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

    // Discard tiny stray noise blobs when we have a clear cohort of cards
    if kept.len() >= 3 {
        let mut areas: Vec<f32> = kept.iter().map(|c| c.area).collect();
        areas.sort_by(|a, b| a.total_cmp(b));
        let median_area = areas[areas.len() / 2];
        kept.retain(|c| c.area >= median_area * 0.35 && c.area <= median_area * 2.8);
    }

    // Guard against false-splitting a single full-frame card photo into internal logo/text boxes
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

    // Small morphological close (dilate 1 -> erode 1) fills bright logo spots without merging cards
    let dilated = dilate(&mask, Norm::LInf, 1);
    erode(&dilated, Norm::LInf, 1)
}

fn build_edge_shadow_mask(gray: &GrayImage) -> GrayImage {
    let blurred = gaussian_blur_f32(gray, 0.8);
    let edges = canny(&blurred, 6.0, 18.0);
    dilate(&edges, Norm::LInf, 2)
}

fn collect_candidates_from_mask(
    mask: &GrayImage,
    img_area: f32,
    min_rectangularity: f32,
    weight: f32,
    out: &mut Vec<CandidateRect>,
) {
    let contours = find_contours::<i32>(mask);
    for contour in contours {
        if contour.border_type != BorderType::Outer || contour.points.len() < 20 {
            continue;
        }
        let hull = convex_hull(&contour.points);
        if hull.len() < 4 {
            continue;
        }
        let hull_area = polygon_area(&hull);
        if hull_area < img_area * 0.014 || hull_area > img_area * 0.48 {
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
        if rect_area < img_area * 0.015 || rect_area > img_area * 0.48 {
            continue;
        }

        let aspect = w.max(h) / min_side.max(1.0);
        if !(1.20..=2.65).contains(&aspect) {
            continue;
        }

        let rectangularity = hull_area / rect_area;
        if rectangularity < min_rectangularity {
            continue;
        }
        // Require a substantial contour when accepting L-shaped edge/shadow hulls
        if rectangularity < 0.58 && contour.points.len() < 80 {
            continue;
        }

        let cx = rect_quad.iter().map(|p| p.x).sum::<f32>() * 0.25;
        let cy = rect_quad.iter().map(|p| p.y).sum::<f32>() * 0.25;
        let x0 = rect_quad.iter().map(|p| p.x).fold(f32::MAX, f32::min);
        let y0 = rect_quad.iter().map(|p| p.y).fold(f32::MAX, f32::min);
        let x1 = rect_quad.iter().map(|p| p.x).fold(f32::MIN, f32::max);
        let y1 = rect_quad.iter().map(|p| p.y).fold(f32::MIN, f32::max);

        // Favor classic business-card aspect (~1.75) and high rectangularity
        let aspect_bonus = (1.0 - ((aspect - 1.75).abs() / 1.5)).clamp(0.4, 1.0);
        let score = weight * rectangularity * aspect_bonus * rect_area.sqrt();

        out.push(CandidateRect {
            quad: order_quad(rect_quad),
            center: Point2f::new(cx, cy),
            bbox: [x0, y0, x1, y1],
            height: h,
            area: rect_area,
            rectangularity,
            score,
        });
    }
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
    let ix0 = a[0].max(b[0]);
    let iy0 = a[1].max(b[1]);
    let ix1 = a[2].min(b[2]);
    let iy1 = a[3].min(b[3]);
    let iw = (ix1 - ix0).max(0.0);
    let ih = (iy1 - iy0).max(0.0);
    let inter = iw * ih;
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
        // Reading order: card 1 is top-left, card 12 is bottom-right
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
}
