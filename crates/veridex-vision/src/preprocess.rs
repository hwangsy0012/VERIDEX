//! Business card boundary detection, perspective rectification, and rotation utilities.

use image::{imageops::FilterType, DynamicImage, Rgba, RgbaImage};
use imageproc::contours::{find_contours, BorderType};
use imageproc::distance_transform::Norm;
use imageproc::edges::canny;
use imageproc::filter::gaussian_blur_f32;
use imageproc::geometric_transformations::{warp_into, Interpolation, Projection};
use imageproc::morphology::dilate;
use imageproc::point::Point;

use crate::types::Point2f;

const MAX_RECTIFIED_DIM: u32 = 1400;

/// Returns full-frame corner points ordered `[TL, TR, BR, BL]`.
pub fn full_frame_quad(width: u32, height: u32) -> [Point2f; 4] {
    let w = width.saturating_sub(1) as f32;
    let h = height.saturating_sub(1) as f32;
    [
        Point2f::new(0.0, 0.0),
        Point2f::new(w, 0.0),
        Point2f::new(w, h),
        Point2f::new(0.0, h),
    ]
}

/// Orders 4 arbitrary corner points into `[top-left, top-right, bottom-right, bottom-left]`.
pub fn order_quad(points: [Point2f; 4]) -> [Point2f; 4] {
    let mut tl = points[0];
    let mut br = points[0];
    let mut tr = points[0];
    let mut bl = points[0];

    let mut min_sum = f32::MAX;
    let mut max_sum = f32::MIN;
    let mut min_diff = f32::MAX;
    let mut max_diff = f32::MIN;

    for p in points {
        let sum = p.x + p.y;
        let diff = p.y - p.x;
        if sum < min_sum {
            min_sum = sum;
            tl = p;
        }
        if sum > max_sum {
            max_sum = sum;
            br = p;
        }
        if diff < min_diff {
            min_diff = diff;
            tr = p;
        }
        if diff > max_diff {
            max_diff = diff;
            bl = p;
        }
    }

    [tl, tr, br, bl]
}

/// Computes the signed polygon area using the shoelace formula.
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

/// Simplifies a closed contour by selecting the 4 extreme corners along sum/diff diagonals.
fn quad_from_contour(points: &[Point<i32>]) -> [Point2f; 4] {
    let mut min_sum = i64::MAX;
    let mut max_sum = i64::MIN;
    let mut min_diff = i64::MAX;
    let mut max_diff = i64::MIN;
    let mut tl = Point2f::default();
    let mut br = Point2f::default();
    let mut tr = Point2f::default();
    let mut bl = Point2f::default();

    for p in points {
        let sum = p.x as i64 + p.y as i64;
        let diff = p.y as i64 - p.x as i64;
        if sum < min_sum {
            min_sum = sum;
            tl = Point2f::new(p.x as f32, p.y as f32);
        }
        if sum > max_sum {
            max_sum = sum;
            br = Point2f::new(p.x as f32, p.y as f32);
        }
        if diff < min_diff {
            min_diff = diff;
            tr = Point2f::new(p.x as f32, p.y as f32);
        }
        if diff > max_diff {
            max_diff = diff;
            bl = Point2f::new(p.x as f32, p.y as f32);
        }
    }

    order_quad([tl, tr, br, bl])
}

/// Checks whether a quad is roughly convex and has reasonable business-card proportions.
fn is_plausible_card_quad(q: [Point2f; 4], img_area: f32) -> bool {
    let area = polygon_area(&q);
    if area < img_area * 0.24 || area > img_area * 0.985 {
        return false;
    }

    let top = q[0].dist(q[1]);
    let right = q[1].dist(q[2]);
    let bottom = q[2].dist(q[3]);
    let left = q[3].dist(q[0]);

    let min_side = top.min(right).min(bottom).min(left);
    if min_side < 20.0 {
        return false;
    }

    let max_w = top.max(bottom);
    let max_h = left.max(right);
    let ratio = max_w.max(max_h) / max_w.min(max_h).max(1.0);
    // Allow horizontal/vertical cards and slight perspective distortion (1.15 .. 2.75)
    (1.15..=2.75).contains(&ratio)
}

/// Ensures an inner colored band or framed box inside an already-cropped card is not mistaken
/// for the outer card boundary by requiring at least 80% of strong image edges to lie inside.
fn quad_contains_most_edges(
    quad: [Point2f; 4],
    edges: &image::GrayImage,
    sw: u32,
    sh: u32,
) -> bool {
    let cx = quad.iter().map(|p| p.x).sum::<f32>() * 0.25;
    let cy = quad.iter().map(|p| p.y).sum::<f32>() * 0.25;
    let expanded = quad.map(|p| {
        let dx = p.x - cx;
        let dy = p.y - cy;
        let len = (dx * dx + dy * dy).sqrt().max(1.0);
        Point2f::new(p.x + dx / len * 8.0, p.y + dy / len * 8.0)
    });

    let mut total = 0usize;
    let mut inside = 0usize;
    let margin = 3u32;
    for y in margin..sh.saturating_sub(margin) {
        for x in margin..sw.saturating_sub(margin) {
            if edges.get_pixel(x, y).0[0] > 0 {
                total += 1;
                if point_in_convex_quad(x as f32, y as f32, expanded) {
                    inside += 1;
                }
            }
        }
    }
    if total < 40 {
        return true;
    }
    (inside as f32 / total as f32) >= 0.80
}

fn point_in_convex_quad(px: f32, py: f32, q: [Point2f; 4]) -> bool {
    let mut pos = 0;
    let mut neg = 0;
    for i in 0..4 {
        let a = q[i];
        let b = q[(i + 1) % 4];
        let cross = (b.x - a.x) * (py - a.y) - (b.y - a.y) * (px - a.x);
        if cross >= 0.0 {
            pos += 1;
        } else {
            neg += 1;
        }
    }
    pos == 4 || neg == 4
}

/// Detects the dominant business card quadrilateral inside `image`.
///
/// Falls back cleanly to `full_frame_quad` when the image is already tightly cropped.
pub fn detect_card_quad(image: &DynamicImage) -> [Point2f; 4] {
    let orig_w = image.width();
    let orig_h = image.height();
    if orig_w < 64 || orig_h < 64 {
        return full_frame_quad(orig_w, orig_h);
    }

    let target_max = 640u32;
    let scale = if orig_w.max(orig_h) > target_max {
        target_max as f32 / orig_w.max(orig_h) as f32
    } else {
        1.0
    };
    let sw = ((orig_w as f32 * scale).round() as u32).max(1);
    let sh = ((orig_h as f32 * scale).round() as u32).max(1);

    let gray = image.resize_exact(sw, sh, FilterType::Triangle).to_luma8();
    let blurred = gaussian_blur_f32(&gray, 1.8);
    let edges = canny(&blurred, 45.0, 125.0);
    let closed = dilate(&edges, Norm::LInf, 1);

    let contours = find_contours::<i32>(&closed);
    let img_area = (sw as f32) * (sh as f32);

    let mut best_quad: Option<([Point2f; 4], f32)> = None;
    for contour in contours {
        if contour.border_type != BorderType::Outer || contour.points.len() < 16 {
            continue;
        }
        let quad = quad_from_contour(&contour.points);
        if !is_plausible_card_quad(quad, img_area) {
            continue;
        }
        if !quad_contains_most_edges(quad, &edges, sw, sh) {
            continue;
        }
        let area = polygon_area(&quad);
        if best_quad.map(|(_, ba)| area > ba).unwrap_or(true) {
            best_quad = Some((quad, area));
        }
    }

    match best_quad {
        Some((quad, _)) => {
            let inv = 1.0 / scale;
            let mapped = quad.map(|p| {
                Point2f::new(
                    (p.x * inv).clamp(0.0, orig_w.saturating_sub(1) as f32),
                    (p.y * inv).clamp(0.0, orig_h.saturating_sub(1) as f32),
                )
            });
            order_quad(mapped)
        }
        None => full_frame_quad(orig_w, orig_h),
    }
}

/// Applies a 3x3 projective perspective transform mapping `quad` to a flat rectangle.
pub fn rectify_perspective(image: &DynamicImage, quad: [Point2f; 4]) -> DynamicImage {
    let q = order_quad(quad);
    let top_w = q[0].dist(q[1]);
    let bot_w = q[3].dist(q[2]);
    let left_h = q[0].dist(q[3]);
    let right_h = q[1].dist(q[2]);

    let mut out_w = top_w.max(bot_w).round().max(32.0) as u32;
    let mut out_h = left_h.max(right_h).round().max(32.0) as u32;

    if out_w > MAX_RECTIFIED_DIM || out_h > MAX_RECTIFIED_DIM {
        let cap_scale = MAX_RECTIFIED_DIM as f32 / out_w.max(out_h) as f32;
        out_w = ((out_w as f32 * cap_scale).round() as u32).max(32);
        out_h = ((out_h as f32 * cap_scale).round() as u32).max(32);
    }

    let from = [
        (q[0].x, q[0].y),
        (q[1].x, q[1].y),
        (q[2].x, q[2].y),
        (q[3].x, q[3].y),
    ];
    let to = [
        (0.0, 0.0),
        ((out_w - 1) as f32, 0.0),
        ((out_w - 1) as f32, (out_h - 1) as f32),
        (0.0, (out_h - 1) as f32),
    ];

    let Some(proj) = Projection::from_control_points(from, to) else {
        return image.clone();
    };

    let src = image.to_rgba8();
    let mut dst = RgbaImage::from_pixel(out_w, out_h, Rgba([255, 255, 255, 255]));
    warp_into(
        &src,
        &proj,
        Interpolation::Bilinear,
        Rgba([255, 255, 255, 255]),
        &mut dst,
    );
    DynamicImage::ImageRgba8(dst)
}

/// Rotates an image by a multiple of 90 degrees clockwise (negative for CCW).
pub fn rotate_90(image: &DynamicImage, quarter_turns: i32) -> DynamicImage {
    match quarter_turns.rem_euclid(4) {
        1 => image.rotate90(),
        2 => image.rotate180(),
        3 => image.rotate270(),
        _ => image.clone(),
    }
}

/// Convenience function running automatic boundary detection followed by rectification.
pub fn auto_rectify(image: &DynamicImage) -> (DynamicImage, [Point2f; 4]) {
    let quad = detect_card_quad(image);
    let rectified = rectify_perspective(image, quad);
    (rectified, quad)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_card_on_desk() -> (DynamicImage, [Point2f; 4]) {
        let mut canvas = RgbaImage::from_pixel(600, 420, Rgba([60, 65, 72, 255]));
        // Draw bright ivory business card quadrilateral tilted slightly
        let quad = [
            Point2f::new(110.0, 95.0),
            Point2f::new(500.0, 75.0),
            Point2f::new(515.0, 315.0),
            Point2f::new(95.0, 325.0),
        ];
        for y in 0..420u32 {
            for x in 0..600u32 {
                if point_in_quad(x as f32, y as f32, quad) {
                    canvas.put_pixel(x, y, Rgba([245, 240, 232, 255]));
                }
            }
        }
        (DynamicImage::ImageRgba8(canvas), quad)
    }

    fn point_in_quad(px: f32, py: f32, q: [Point2f; 4]) -> bool {
        let mut pos = 0;
        let mut neg = 0;
        for i in 0..4 {
            let a = q[i];
            let b = q[(i + 1) % 4];
            let cross = (b.x - a.x) * (py - a.y) - (b.y - a.y) * (px - a.x);
            if cross >= 0.0 {
                pos += 1;
            } else {
                neg += 1;
            }
        }
        pos == 4 || neg == 4
    }

    #[test]
    fn detects_and_rectifies_tilted_card() {
        let (img, expected) = make_card_on_desk();
        let detected = detect_card_quad(&img);
        for (d, e) in detected.iter().zip(expected.iter()) {
            assert!(
                d.dist(*e) < 18.0,
                "detected corner {d:?} too far from expected {e:?}"
            );
        }

        let rect = rectify_perspective(&img, detected);
        assert!(rect.width() > 350 && rect.width() < 460);
        assert!(rect.height() > 200 && rect.height() < 280);
        let center = rect
            .to_rgba8()
            .get_pixel(rect.width() / 2, rect.height() / 2)
            .0;
        assert!(
            center[0] > 230 && center[1] > 225,
            "expected ivory interior, got {center:?}"
        );
    }

    #[test]
    fn cropped_card_with_colored_band_keeps_full_frame() {
        let mut img = RgbaImage::from_pixel(640, 380, Rgba([250, 250, 248, 255]));
        // Dark header/logo & text-like bars in the top half
        for y in 40..68 {
            for x in 40..280 {
                img.put_pixel(x, y, Rgba([20, 40, 75, 255]));
            }
        }
        for row in [105u32, 130, 155] {
            for y in row..row + 12 {
                for x in 40..360 {
                    img.put_pixel(x, y, Rgba([35, 35, 40, 255]));
                }
            }
        }
        // Colored bottom sub-box covering ~40% of the card
        for y in 210..360 {
            for x in 20..620 {
                img.put_pixel(x, y, Rgba([18, 86, 128, 255]));
            }
        }
        let full = full_frame_quad(640, 380);
        let detected = detect_card_quad(&DynamicImage::ImageRgba8(img));
        assert_eq!(detected, full, "must not re-crop into colored bottom band");
    }

    #[test]
    fn rotate_90_swaps_dimensions() {
        let img = DynamicImage::new_rgba8(200, 100);
        let r1 = rotate_90(&img, 1);
        assert_eq!((r1.width(), r1.height()), (100, 200));
        let r4 = rotate_90(&img, 4);
        assert_eq!((r4.width(), r4.height()), (200, 100));
    }
}
