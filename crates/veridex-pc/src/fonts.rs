//! Windows Korean typography setup for VERIDEX.
//!
//! Registers dedicated `Bold` and `ExtraBold` font families alongside
//! `Proportional` and `Monospace` so important memos and brand titles
//! render with genuine bold Korean TTF glyphs rather than faux brightening.

use std::sync::Arc;

use egui::{FontData, FontDefinitions, FontFamily};
use tracing::{info, warn};

pub const FONT_FAMILY_BOLD: &str = "Bold";
pub const FONT_FAMILY_EXTRABOLD: &str = "ExtraBold";

/// Returns a `FontFamily` representing genuine bold glyphs.
pub fn bold_family() -> FontFamily {
    FontFamily::Name(FONT_FAMILY_BOLD.into())
}

/// Returns a `FontFamily` representing genuine extra-bold glyphs.
pub fn extrabold_family() -> FontFamily {
    FontFamily::Name(FONT_FAMILY_EXTRABOLD.into())
}

#[derive(Debug, Clone)]
pub struct FontLoadReport {
    pub regular_source: Option<String>,
    pub bold_source: Option<String>,
    pub extrabold_source: Option<String>,
}

fn try_load_first(candidates: &[&str]) -> Option<(String, Vec<u8>)> {
    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            return Some(((*path).to_string(), bytes));
        }
    }
    None
}

/// Configures Korean Regular, Bold, and ExtraBold font families on the given `egui::Context`.
pub fn configure_korean_fonts(ctx: &egui::Context) -> FontLoadReport {
    let mut fonts = FontDefinitions::default();

    let regular_candidates = [
        r"assets\fonts\Pretendard-Regular.ttf",
        r"C:\Windows\Fonts\NanumSquareR.ttf",
        r"C:\Windows\Fonts\NanumBarunGothic.ttf",
        r"C:\Windows\Fonts\NanumGothic.ttf",
        r"C:\Windows\Fonts\malgun.ttf",
    ];
    let bold_candidates = [
        r"assets\fonts\Pretendard-Bold.ttf",
        r"C:\Windows\Fonts\NanumSquareB.ttf",
        r"C:\Windows\Fonts\NanumBarunGothicBold.ttf",
        r"C:\Windows\Fonts\NanumGothicBold.ttf",
        r"C:\Windows\Fonts\malgunbd.ttf",
    ];
    let extrabold_candidates = [
        r"assets\fonts\Pretendard-ExtraBold.ttf",
        r"C:\Windows\Fonts\NanumSquareEB.ttf",
        r"C:\Windows\Fonts\NanumGothicExtraBold.ttf",
    ];

    let mut report = FontLoadReport {
        regular_source: None,
        bold_source: None,
        extrabold_source: None,
    };

    if let Some((path, bytes)) = try_load_first(&regular_candidates) {
        fonts.font_data.insert(
            "veridex_regular".to_owned(),
            Arc::new(FontData::from_owned(bytes)),
        );
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, "veridex_regular".to_owned());
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .push("veridex_regular".to_owned());
        info!(font = %path, "Loaded Korean Regular font");
        report.regular_source = Some(path);
    } else {
        warn!("No Korean Regular font found; falling back to egui default");
    }

    if let Some((path, bytes)) = try_load_first(&bold_candidates) {
        fonts.font_data.insert(
            "veridex_bold".to_owned(),
            Arc::new(FontData::from_owned(bytes)),
        );
        let prop_fallbacks = fonts
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        let bold_list = fonts.families.entry(bold_family()).or_default();
        bold_list.push("veridex_bold".to_owned());
        if report.regular_source.is_some() {
            bold_list.push("veridex_regular".to_owned());
        }
        for name in prop_fallbacks {
            if name != "veridex_regular" && name != "veridex_bold" {
                bold_list.push(name);
            }
        }
        info!(font = %path, "Loaded Korean Bold font");
        report.bold_source = Some(path);
    } else {
        warn!("No Korean Bold font found; Bold family will alias Proportional");
        let fallback = fonts
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        fonts.families.insert(bold_family(), fallback);
    }

    if let Some((path, bytes)) = try_load_first(&extrabold_candidates) {
        fonts.font_data.insert(
            "veridex_extrabold".to_owned(),
            Arc::new(FontData::from_owned(bytes)),
        );
        let eb_list = fonts.families.entry(extrabold_family()).or_default();
        eb_list.push("veridex_extrabold".to_owned());
        if report.bold_source.is_some() {
            eb_list.push("veridex_bold".to_owned());
        }
        if report.regular_source.is_some() {
            eb_list.push("veridex_regular".to_owned());
        }
        info!(font = %path, "Loaded Korean ExtraBold font");
        report.extrabold_source = Some(path);
    } else {
        let fallback = fonts
            .families
            .get(&bold_family())
            .cloned()
            .unwrap_or_default();
        fonts.families.insert(extrabold_family(), fallback);
        report.extrabold_source = report.bold_source.clone();
    }

    ctx.set_fonts(fonts);
    report
}
