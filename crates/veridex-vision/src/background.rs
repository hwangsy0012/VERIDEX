//! Text/logo/portrait mask-inpainting background texture extraction (`background.png`).

use image::{imageops::FilterType, DynamicImage, Rgba, RgbaImage};

use crate::types::NormRect;

const MAX_BACKGROUND_WIDTH: u32 = 900;

/// Produces a clean, foreground-removed background texture preserving colors,
/// gradients, diagonal stripes, and corner motifs.
pub fn extract_background_texture(
    image: &DynamicImage,
    foreground_rects: &[NormRect],
) -> DynamicImage {
    let working = if image.width() > MAX_BACKGROUND_WIDTH {
        let new_h = ((image.height() as f32 * MAX_BACKGROUND_WIDTH as f32) / image.width() as f32)
            .round()
            .max(16.0) as u32;
        image.resize_exact(MAX_BACKGROUND_WIDTH, new_h, FilterType::Triangle)
    } else {
        image.clone()
    };

    if foreground_rects.is_empty() {
        return working;
    }

    let mut rgba = working.to_rgba8();
    let (w, h) = rgba.dimensions();
    let total = (w * h) as usize;
    let mut masked = vec![false; total];

    // Mark dilated foreground regions (padding prevents text halo fringes)
    for rect in foreground_rects {
        let expanded = rect.expand(0.008, 0.012);
        let (x0, y0, rw, rh) = expanded.to_pixel_rect(w, h);
        let x1 = (x0 + rw).min(w);
        let y1 = (y0 + rh).min(h);
        for y in y0..y1 {
            let row = (y * w) as usize;
            for x in x0..x1 {
                masked[row + x as usize] = true;
            }
        }
    }

    let unmasked_count = masked.iter().filter(|&&m| !m).count();
    if unmasked_count == 0 || unmasked_count == total {
        return DynamicImage::ImageRgba8(rgba);
    }

    // Iterative inward-marching boundary-propagated diffusion inpainting
    let mut known = masked.iter().map(|&m| !m).collect::<Vec<bool>>();
    let mut next_rgba = rgba.clone();
    let mut next_known = known.clone();

    let neighbors: [(i32, i32); 8] = [
        (-1, 0),
        (1, 0),
        (0, -1),
        (0, 1),
        (-1, -1),
        (1, -1),
        (-1, 1),
        (1, 1),
    ];

    let max_iters = (w.max(h) / 3).clamp(24, 180);
    for _ in 0..max_iters {
        let mut filled_any = false;
        for y in 0..h {
            for x in 0..w {
                let idx = (y * w + x) as usize;
                if known[idx] {
                    continue;
                }
                let mut sum_r = 0.0_f32;
                let mut sum_g = 0.0_f32;
                let mut sum_b = 0.0_f32;
                let mut weight = 0.0_f32;
                for (dx, dy) in neighbors {
                    let nx = x as i32 + dx;
                    let ny = y as i32 + dy;
                    if nx >= 0 && ny >= 0 && nx < w as i32 && ny < h as i32 {
                        let nidx = (ny as u32 * w + nx as u32) as usize;
                        if known[nidx] {
                            let wt = if dx == 0 || dy == 0 { 1.0 } else { 0.707 };
                            let px = rgba.get_pixel(nx as u32, ny as u32).0;
                            sum_r += px[0] as f32 * wt;
                            sum_g += px[1] as f32 * wt;
                            sum_b += px[2] as f32 * wt;
                            weight += wt;
                        }
                    }
                }
                if weight > 0.0 {
                    next_rgba.put_pixel(
                        x,
                        y,
                        Rgba([
                            (sum_r / weight).round() as u8,
                            (sum_g / weight).round() as u8,
                            (sum_b / weight).round() as u8,
                            255,
                        ]),
                    );
                    next_known[idx] = true;
                    filled_any = true;
                }
            }
        }
        rgba = next_rgba.clone();
        known = next_known.clone();
        if !filled_any {
            break;
        }
    }

    // Gentle 2-pass seam smoothing strictly inside the previously masked regions
    let mut smoothed = rgba.clone();
    for _ in 0..2 {
        for y in 1..h.saturating_sub(1) {
            for x in 1..w.saturating_sub(1) {
                if !masked[(y * w + x) as usize] {
                    continue;
                }
                let p = average_3x3(&rgba, x, y);
                smoothed.put_pixel(x, y, p);
            }
        }
        rgba = smoothed.clone();
    }

    DynamicImage::ImageRgba8(rgba)
}

fn average_3x3(img: &RgbaImage, cx: u32, cy: u32) -> Rgba<u8> {
    let mut r = 0u32;
    let mut g = 0u32;
    let mut b = 0u32;
    let mut n = 0u32;
    for dy in -1i32..=1 {
        for dx in -1i32..=1 {
            let px = img
                .get_pixel((cx as i32 + dx) as u32, (cy as i32 + dy) as u32)
                .0;
            r += px[0] as u32;
            g += px[1] as u32;
            b += px[2] as u32;
            n += 1;
        }
    }
    Rgba([(r / n) as u8, (g / n) as u8, (b / n) as u8, 255])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inpaints_masked_text_rect_to_match_surrounding_background() {
        let mut img = RgbaImage::from_pixel(240, 140, Rgba([30, 52, 84, 255]));
        // Draw bright white fake text block in center
        for y in 55..85 {
            for x in 60..180 {
                img.put_pixel(x, y, Rgba([255, 255, 255, 255]));
            }
        }
        let rect = NormRect::from_pixel_rect(60, 55, 120, 30, 240, 140);
        let out = extract_background_texture(&DynamicImage::ImageRgba8(img), &[rect]);
        let center = out.to_rgba8().get_pixel(120, 70).0;
        assert!(
            (center[0] as i32 - 30).abs() <= 4
                && (center[1] as i32 - 52).abs() <= 4
                && (center[2] as i32 - 84).abs() <= 4,
            "expected inpainted center near navy [30,52,84], got {center:?}"
        );
    }
}
