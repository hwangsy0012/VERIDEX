//! Color conversion, WCAG 2.1 contrast calculation, and color-family classification.

use serde::{Deserialize, Serialize};

/// Coarse color family used for UI filtering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColorFamily {
    #[default]
    Monochrome,
    NavyBlue,
    GreenTeal,
    RedBurgundy,
    GoldWarm,
    Purple,
}

impl ColorFamily {
    pub const ALL: [Self; 6] = [
        Self::Monochrome,
        Self::NavyBlue,
        Self::GreenTeal,
        Self::RedBurgundy,
        Self::GoldWarm,
        Self::Purple,
    ];

    pub fn label_ko(self) -> &'static str {
        match self {
            Self::Monochrome => "무채색",
            Self::NavyBlue => "네이비·블루",
            Self::GreenTeal => "그린·틸",
            Self::RedBurgundy => "레드·버건디",
            Self::GoldWarm => "골드·웜톤",
            Self::Purple => "퍼플·바이올렛",
        }
    }
}

/// Parses `#RRGGBB` or `RRGGBB` hex strings into `(r, g, b)`.
pub fn parse_hex_rgb(hex: &str) -> Option<(u8, u8, u8)> {
    let clean = hex.trim().trim_start_matches('#');
    if clean.len() == 3 {
        let mut chars = clean.chars();
        let r = u8::from_str_radix(&chars.next()?.to_string().repeat(2), 16).ok()?;
        let g = u8::from_str_radix(&chars.next()?.to_string().repeat(2), 16).ok()?;
        let b = u8::from_str_radix(&chars.next()?.to_string().repeat(2), 16).ok()?;
        return Some((r, g, b));
    }
    if clean.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&clean[0..2], 16).ok()?;
    let g = u8::from_str_radix(&clean[2..4], 16).ok()?;
    let b = u8::from_str_radix(&clean[4..6], 16).ok()?;
    Some((r, g, b))
}

/// Formats `(r, g, b)` as uppercase `#RRGGBB`.
pub fn format_hex_rgb(r: u8, g: u8, b: u8) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

fn srgb_channel_to_linear(c: u8) -> f64 {
    let v = (c as f64) / 255.0;
    if v <= 0.03928 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// Computes WCAG 2.1 relative luminance in `[0.0, 1.0]`.
pub fn relative_luminance(r: u8, g: u8, b: u8) -> f64 {
    let rl = srgb_channel_to_linear(r);
    let gl = srgb_channel_to_linear(g);
    let bl = srgb_channel_to_linear(b);
    0.2126 * rl + 0.7152 * gl + 0.0722 * bl
}

/// Computes WCAG 2.1 contrast ratio between two RGB colors (`1.0` to `21.0`).
pub fn contrast_ratio(rgb1: (u8, u8, u8), rgb2: (u8, u8, u8)) -> f64 {
    let l1 = relative_luminance(rgb1.0, rgb1.1, rgb1.2);
    let l2 = relative_luminance(rgb2.0, rgb2.1, rgb2.2);
    let (lighter, darker) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (lighter + 0.05) / (darker + 0.05)
}

/// Returns a high-contrast text hex color (`#F8FAFC` or `#0F172A`) for the given background.
pub fn recommended_text_color(bg_hex: &str) -> String {
    let bg = parse_hex_rgb(bg_hex).unwrap_or((30, 41, 59));
    let light_text = (248, 250, 252);
    let dark_text = (15, 23, 42);
    if contrast_ratio(bg, light_text) >= contrast_ratio(bg, dark_text) {
        "#F8FAFC".to_string()
    } else {
        "#0F172A".to_string()
    }
}

/// Returns `true` if the hex color is perceptually dark.
pub fn is_dark_hex(hex: &str) -> bool {
    let rgb = parse_hex_rgb(hex).unwrap_or((30, 41, 59));
    relative_luminance(rgb.0, rgb.1, rgb.2) < 0.40
}

/// Classifies an RGB color into a coarse `ColorFamily`.
pub fn classify_color_family(r: u8, g: u8, b: u8) -> ColorFamily {
    let rf = r as f64 / 255.0;
    let gf = g as f64 / 255.0;
    let bf = b as f64 / 255.0;
    let max = rf.max(gf).max(bf);
    let min = rf.min(gf).min(bf);
    let delta = max - min;

    if max < 0.08 || delta < 0.06 || (delta / max.max(1e-6)) < 0.14 {
        return ColorFamily::Monochrome;
    }

    let hue = if (max - rf).abs() < 1e-6 {
        60.0 * (((gf - bf) / delta).rem_euclid(6.0))
    } else if (max - gf).abs() < 1e-6 {
        60.0 * (((bf - rf) / delta) + 2.0)
    } else {
        60.0 * (((rf - gf) / delta) + 4.0)
    };

    match hue {
        h if !(20.0..335.0).contains(&h) => ColorFamily::RedBurgundy,
        h if (20.0..75.0).contains(&h) => ColorFamily::GoldWarm,
        h if (75.0..190.0).contains(&h) => ColorFamily::GreenTeal,
        h if (190.0..260.0).contains(&h) => ColorFamily::NavyBlue,
        _ => ColorFamily::Purple,
    }
}

/// Classifies a hex string into `ColorFamily`, defaulting to `Monochrome`.
pub fn classify_hex_family(hex: &str) -> ColorFamily {
    parse_hex_rgb(hex)
        .map(|(r, g, b)| classify_color_family(r, g, b))
        .unwrap_or(ColorFamily::Monochrome)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_roundtrip_and_shorthand() {
        assert_eq!(parse_hex_rgb("#1e293b"), Some((30, 41, 59)));
        assert_eq!(parse_hex_rgb("fff"), Some((255, 255, 255)));
        assert_eq!(format_hex_rgb(30, 41, 59), "#1E293B");
        assert_eq!(parse_hex_rgb("invalid"), None);
    }

    #[test]
    fn wcag_contrast_picks_readable_text() {
        assert_eq!(recommended_text_color("#1E293B"), "#F8FAFC");
        assert_eq!(recommended_text_color("#FFFFFF"), "#0F172A");
        assert!(contrast_ratio((0, 0, 0), (255, 255, 255)) > 20.0);
    }

    #[test]
    fn classifies_color_families_accurately() {
        assert_eq!(classify_hex_family("#FFFFFF"), ColorFamily::Monochrome);
        assert_eq!(classify_hex_family("#20242A"), ColorFamily::Monochrome);
        assert_eq!(classify_hex_family("#1B3B6F"), ColorFamily::NavyBlue);
        assert_eq!(classify_hex_family("#147A6E"), ColorFamily::GreenTeal);
        assert_eq!(classify_hex_family("#8B1E2D"), ColorFamily::RedBurgundy);
        assert_eq!(classify_hex_family("#C59A3D"), ColorFamily::GoldWarm);
        assert_eq!(classify_hex_family("#5B3A8A"), ColorFamily::Purple);
    }
}
