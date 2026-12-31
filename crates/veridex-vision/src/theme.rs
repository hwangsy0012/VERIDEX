//! CIELAB K-Means++ dominant palette extraction and background type classification.

use image::{imageops::FilterType, DynamicImage};
use veridex_core::{
    classify_color_family, format_hex_rgb, recommended_text_color, BackgroundType, VisualTheme,
};

use crate::types::NormRect;

/// Perceptually uniform CIELAB color.
#[derive(Debug, Clone, Copy, Default)]
pub struct Lab {
    pub l: f64,
    pub a: f64,
    pub b: f64,
}

impl Lab {
    pub fn delta_e(self, other: Self) -> f64 {
        ((self.l - other.l).powi(2) + (self.a - other.a).powi(2) + (self.b - other.b).powi(2))
            .sqrt()
    }
}

fn srgb_to_linear(v: u8) -> f64 {
    let x = v as f64 / 255.0;
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(x: f64) -> u8 {
    let c = x.clamp(0.0, 1.0);
    let s = if c <= 0.0031308 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (s * 255.0).round().clamp(0.0, 255.0) as u8
}

/// Converts sRGB `(r, g, b)` to CIELAB (D65 reference white).
pub fn rgb_to_lab(r: u8, g: u8, b: u8) -> Lab {
    let rl = srgb_to_linear(r);
    let gl = srgb_to_linear(g);
    let bl = srgb_to_linear(b);

    let x = (0.4124564 * rl + 0.3575761 * gl + 0.1804375 * bl) / 0.95047;
    let y = 0.2126729 * rl + 0.7151522 * gl + 0.0721750 * bl;
    let z = (0.0193339 * rl + 0.1191920 * gl + 0.9503041 * bl) / 1.08883;

    let f = |t: f64| -> f64 {
        if t > 0.008856 {
            t.cbrt()
        } else {
            7.787 * t + 16.0 / 116.0
        }
    };

    let fx = f(x);
    let fy = f(y);
    let fz = f(z);

    Lab {
        l: 116.0 * fy - 16.0,
        a: 500.0 * (fx - fy),
        b: 200.0 * (fy - fz),
    }
}

/// Converts CIELAB back to sRGB `(r, g, b)`.
pub fn lab_to_rgb(lab: Lab) -> (u8, u8, u8) {
    let fy = (lab.l + 16.0) / 116.0;
    let fx = lab.a / 500.0 + fy;
    let fz = fy - lab.b / 200.0;

    let inv = |t: f64| -> f64 {
        let t3 = t * t * t;
        if t3 > 0.008856 {
            t3
        } else {
            (t - 16.0 / 116.0) / 7.787
        }
    };

    let x = inv(fx) * 0.95047;
    let y = inv(fy);
    let z = inv(fz) * 1.08883;

    let rl = 3.2404542 * x - 1.5371385 * y - 0.4985314 * z;
    let gl = -0.9692660 * x + 1.8760108 * y + 0.0415560 * z;
    let bl = 0.0556434 * x - 0.2040259 * y + 1.0572252 * z;

    (linear_to_srgb(rl), linear_to_srgb(gl), linear_to_srgb(bl))
}

#[derive(Debug, Clone)]
struct Cluster {
    centroid: Lab,
    count: usize,
}

/// Deterministic K-Means++ clustering in CIELAB space.
fn kmeans_lab(samples: &[Lab], k: usize) -> Vec<Cluster> {
    if samples.is_empty() || k == 0 {
        return vec![Cluster {
            centroid: rgb_to_lab(30, 41, 59),
            count: 1,
        }];
    }
    let k = k.min(samples.len());
    let mut centroids: Vec<Lab> = Vec::with_capacity(k);

    // Deterministic first seed: median sample index for reproducibility
    centroids.push(samples[samples.len() / 2]);

    // Farthest-point K-Means++ seeding (deterministic & outlier-resilient on cards)
    while centroids.len() < k {
        let mut best_idx = 0;
        let mut best_dist = -1.0_f64;
        for (i, s) in samples.iter().enumerate() {
            let min_d = centroids
                .iter()
                .map(|c| s.delta_e(*c))
                .fold(f64::MAX, f64::min);
            if min_d > best_dist {
                best_dist = min_d;
                best_idx = i;
            }
        }
        centroids.push(samples[best_idx]);
    }

    let mut assignments = vec![0usize; samples.len()];
    for _ in 0..14 {
        let mut changed = false;
        for (i, s) in samples.iter().enumerate() {
            let mut best_c = 0usize;
            let mut best_d = f64::MAX;
            for (ci, c) in centroids.iter().enumerate() {
                let d = s.delta_e(*c);
                if d < best_d {
                    best_d = d;
                    best_c = ci;
                }
            }
            if assignments[i] != best_c {
                assignments[i] = best_c;
                changed = true;
            }
        }

        let mut sums = vec![(0.0_f64, 0.0_f64, 0.0_f64, 0usize); k];
        for (s, &ci) in samples.iter().zip(assignments.iter()) {
            sums[ci].0 += s.l;
            sums[ci].1 += s.a;
            sums[ci].2 += s.b;
            sums[ci].3 += 1;
        }
        for (ci, sum) in sums.iter().enumerate() {
            if sum.3 > 0 {
                let n = sum.3 as f64;
                centroids[ci] = Lab {
                    l: sum.0 / n,
                    a: sum.1 / n,
                    b: sum.2 / n,
                };
            }
        }
        if !changed {
            break;
        }
    }

    let mut counts = vec![0usize; k];
    for &ci in &assignments {
        counts[ci] += 1;
    }

    let mut clusters: Vec<Cluster> = centroids
        .into_iter()
        .zip(counts)
        .filter(|(_, count)| *count > 0)
        .map(|(centroid, count)| Cluster { centroid, count })
        .collect();
    clusters.sort_by_key(|a| std::cmp::Reverse(a.count));
    clusters
}

/// Analyzes a rectified business card image to produce its `VisualTheme`.
///
/// Any normalized rectangles in `exclude_rects` (text, logo, portrait) are masked out
/// so palette clustering and pattern analysis focus strictly on the card background.
pub fn analyze_visual_theme(image: &DynamicImage, exclude_rects: &[NormRect]) -> VisualTheme {
    let small = image.resize(160, 100, FilterType::Triangle).to_rgba8();
    let (w, h) = small.dimensions();
    if w < 8 || h < 8 {
        return VisualTheme::default();
    }

    let mut samples = Vec::with_capacity((w * h) as usize);
    let mut grid_lab = vec![Lab::default(); (w * h) as usize];

    for y in 0..h {
        let ny = y as f32 / h as f32;
        for x in 0..w {
            let nx = x as f32 / w as f32;
            let px = small.get_pixel(x, y).0;
            let lab = rgb_to_lab(px[0], px[1], px[2]);
            grid_lab[(y * w + x) as usize] = lab;

            let masked = exclude_rects
                .iter()
                .any(|r| nx >= r.x && nx <= r.right() && ny >= r.y && ny <= r.bottom());
            if !masked {
                samples.push(lab);
            }
        }
    }

    // Fallback if masks covered nearly the entire image
    if samples.len() < 40 {
        samples.extend_from_slice(&grid_lab);
    }

    let clusters = kmeans_lab(&samples, 4);
    let primary_lab = clusters[0].centroid;
    let primary_rgb = lab_to_rgb(primary_lab);
    let primary_hex = format_hex_rgb(primary_rgb.0, primary_rgb.1, primary_rgb.2);

    // Secondary color: distinct neighbor cluster or gentle shade
    let secondary_rgb = clusters
        .iter()
        .skip(1)
        .find(|c| c.centroid.delta_e(primary_lab) >= 6.0)
        .map(|c| lab_to_rgb(c.centroid))
        .unwrap_or_else(|| {
            let shifted = Lab {
                l: (primary_lab.l + if primary_lab.l < 50.0 { 10.0 } else { -8.0 })
                    .clamp(0.0, 100.0),
                a: primary_lab.a,
                b: primary_lab.b,
            };
            lab_to_rgb(shifted)
        });
    let secondary_hex = format_hex_rgb(secondary_rgb.0, secondary_rgb.1, secondary_rgb.2);

    // Accent color: most chromatic distinct cluster, else executive gold/navy fallback
    let accent_rgb = clusters
        .iter()
        .skip(1)
        .filter(|c| c.centroid.delta_e(primary_lab) >= 14.0)
        .max_by(|a, b| {
            let ca = (a.centroid.a.powi(2) + a.centroid.b.powi(2)).sqrt();
            let cb = (b.centroid.a.powi(2) + b.centroid.b.powi(2)).sqrt();
            ca.partial_cmp(&cb).unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|c| lab_to_rgb(c.centroid))
        .unwrap_or_else(|| {
            if primary_lab.l < 50.0 {
                (212, 175, 55)
            } else {
                (24, 44, 78)
            }
        });
    let accent_hex = format_hex_rgb(accent_rgb.0, accent_rgb.1, accent_rgb.2);

    let (background_type, gradient_angle_deg, overlay_opacity) =
        classify_background_structure(&grid_lab, w, h, &samples, primary_lab);

    VisualTheme {
        background_type,
        primary_color: primary_hex.clone(),
        secondary_color: secondary_hex,
        accent_color: accent_hex,
        recommended_text_color: recommended_text_color(&primary_hex),
        gradient_angle_deg,
        overlay_opacity,
        color_family: classify_color_family(primary_rgb.0, primary_rgb.1, primary_rgb.2),
    }
}

fn classify_background_structure(
    grid: &[Lab],
    w: u32,
    h: u32,
    samples: &[Lab],
    primary: Lab,
) -> (BackgroundType, f32, f32) {
    // 1. Average color variance around dominant background
    let mean_de =
        samples.iter().map(|s| s.delta_e(primary)).sum::<f64>() / samples.len().max(1) as f64;

    // 2. Smoothness vs high-frequency pattern/edge energy via Lab gradient magnitude
    let mut grad_sum = 0.0_f64;
    let mut high_edge_count = 0usize;
    let mut total_inner = 0usize;

    let mut dx_sum = 0.0_f64;
    let mut dy_sum = 0.0_f64;

    for y in 1..(h - 1) {
        for x in 1..(w - 1) {
            let l_left = grid[(y * w + (x - 1)) as usize];
            let l_right = grid[(y * w + (x + 1)) as usize];
            let l_up = grid[((y - 1) * w + x) as usize];
            let l_down = grid[((y + 1) * w + x) as usize];

            let gx = l_right.delta_e(l_left);
            let gy = l_down.delta_e(l_up);
            let mag = (gx * gx + gy * gy).sqrt();
            grad_sum += mag;
            if mag > 12.0 {
                high_edge_count += 1;
            }
            dx_sum += l_right.l - l_left.l;
            dy_sum += l_down.l - l_up.l;
            total_inner += 1;
        }
    }

    let avg_grad = grad_sum / total_inner.max(1) as f64;
    let edge_ratio = high_edge_count as f64 / total_inner.max(1) as f64;

    // Corner-to-corner drift measures smooth gradients accurately
    let tl = average_patch(grid, w, h, 0, 0, w / 5, h / 5);
    let tr = average_patch(grid, w, h, w - w / 5, 0, w, h / 5);
    let bl = average_patch(grid, w, h, 0, h - h / 5, w / 5, h);
    let br = average_patch(grid, w, h, w - w / 5, h - h / 5, w, h);
    let corner_drift = tl.delta_e(br).max(tr.delta_e(bl));

    // Compute smooth gradient angle (degrees)
    let angle = if dx_sum.abs() > 0.1 || dy_sum.abs() > 0.1 {
        (dy_sum.atan2(dx_sum).to_degrees() as f32).rem_euclid(360.0)
    } else {
        135.0
    };

    if edge_ratio > 0.12 {
        (BackgroundType::Pattern, angle, 0.34)
    } else if mean_de > 4.5 && corner_drift > 11.0 && avg_grad < 8.5 {
        (BackgroundType::Gradient, angle, 0.20)
    } else if avg_grad > 3.2 && mean_de > 3.5 {
        (BackgroundType::Texture, angle, 0.26)
    } else {
        (BackgroundType::Solid, 135.0, 0.16)
    }
}

fn average_patch(grid: &[Lab], w: u32, h: u32, x0: u32, y0: u32, x1: u32, y1: u32) -> Lab {
    let mut sum_l = 0.0;
    let mut sum_a = 0.0;
    let mut sum_b = 0.0;
    let mut n = 0usize;
    for y in y0..y1.min(h) {
        for x in x0..x1.min(w) {
            let p = grid[(y * w + x) as usize];
            sum_l += p.l;
            sum_a += p.a;
            sum_b += p.b;
            n += 1;
        }
    }
    if n == 0 {
        return Lab::default();
    }
    let nf = n as f64;
    Lab {
        l: sum_l / nf,
        a: sum_a / nf,
        b: sum_b / nf,
    }
}

#[cfg(test)]
mod tests {
    use image::{Rgba, RgbaImage};
    use veridex_core::ColorFamily;

    use super::*;

    #[test]
    fn lab_rgb_roundtrip_is_accurate() {
        for &(r, g, b) in &[(27, 46, 75), (245, 242, 235), (20, 122, 110), (139, 30, 45)] {
            let back = lab_to_rgb(rgb_to_lab(r, g, b));
            assert!((back.0 as i32 - r as i32).abs() <= 1);
            assert!((back.1 as i32 - g as i32).abs() <= 1);
            assert!((back.2 as i32 - b as i32).abs() <= 1);
        }
    }

    #[test]
    fn classifies_solid_dark_navy_and_text_contrast() {
        let img =
            DynamicImage::ImageRgba8(RgbaImage::from_pixel(300, 180, Rgba([27, 46, 75, 255])));
        let theme = analyze_visual_theme(&img, &[]);
        assert_eq!(theme.background_type, BackgroundType::Solid);
        assert_eq!(theme.color_family, ColorFamily::NavyBlue);
        assert_eq!(theme.recommended_text_color, "#F8FAFC");
    }

    #[test]
    fn classifies_diagonal_gradient_card() {
        let mut img = RgbaImage::new(300, 180);
        for y in 0..180u32 {
            for x in 0..300u32 {
                let t = (x as f32 / 300.0 + y as f32 / 180.0) * 0.5;
                let r = (16.0 + t * 50.0) as u8;
                let g = (40.0 + t * 110.0) as u8;
                let b = (60.0 + t * 120.0) as u8;
                img.put_pixel(x, y, Rgba([r, g, b, 255]));
            }
        }
        let theme = analyze_visual_theme(&DynamicImage::ImageRgba8(img), &[]);
        assert_eq!(theme.background_type, BackgroundType::Gradient);
    }

    #[test]
    fn classifies_striped_pattern_card() {
        let mut img = RgbaImage::new(300, 180);
        for y in 0..180u32 {
            for x in 0..300u32 {
                let stripe = ((x + y) / 10) % 2 == 0;
                let px = if stripe {
                    Rgba([245, 242, 235, 255])
                } else {
                    Rgba([195, 180, 155, 255])
                };
                img.put_pixel(x, y, px);
            }
        }
        let theme = analyze_visual_theme(&DynamicImage::ImageRgba8(img), &[]);
        assert_eq!(theme.background_type, BackgroundType::Pattern);
        assert_eq!(theme.recommended_text_color, "#0F172A");
    }
}
