//! Executive visual theme system for VERIDEX (Light Ivory & Dark Obsidian).

use egui::{Color32, CornerRadius, Stroke, Visuals};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeMode {
    #[default]
    Light,
    Dark,
}

impl ThemeMode {
    pub fn toggle(self) -> Self {
        match self {
            Self::Light => Self::Dark,
            Self::Dark => Self::Light,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Light => "라이트",
            Self::Dark => "다크",
        }
    }
}

/// Curated executive color palette tokens.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub window_bg: Color32,
    pub panel_bg: Color32,
    pub surface_bg: Color32,
    pub surface_elevated: Color32,
    pub border: Color32,
    pub border_subtle: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub accent_navy: Color32,
    pub accent_gold: Color32,
    pub important_bg: Color32,
    pub important_border: Color32,
    pub danger: Color32,
    pub success: Color32,
}

impl Palette {
    pub fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Light => Self {
                window_bg: Color32::from_rgb(245, 246, 248),
                panel_bg: Color32::from_rgb(252, 252, 253),
                surface_bg: Color32::from_rgb(255, 255, 255),
                surface_elevated: Color32::from_rgb(248, 250, 252),
                border: Color32::from_rgb(218, 224, 232),
                border_subtle: Color32::from_rgb(233, 237, 242),
                text_primary: Color32::from_rgb(15, 23, 42),
                text_secondary: Color32::from_rgb(51, 65, 85),
                text_muted: Color32::from_rgb(100, 116, 139),
                accent_navy: Color32::from_rgb(24, 44, 78),
                accent_gold: Color32::from_rgb(180, 132, 46),
                important_bg: Color32::from_rgb(255, 251, 235),
                important_border: Color32::from_rgb(217, 119, 6),
                danger: Color32::from_rgb(185, 28, 28),
                success: Color32::from_rgb(21, 128, 61),
            },
            ThemeMode::Dark => Self {
                window_bg: Color32::from_rgb(15, 19, 28),
                panel_bg: Color32::from_rgb(21, 27, 38),
                surface_bg: Color32::from_rgb(26, 34, 48),
                surface_elevated: Color32::from_rgb(33, 43, 60),
                border: Color32::from_rgb(54, 67, 89),
                border_subtle: Color32::from_rgb(40, 50, 68),
                text_primary: Color32::from_rgb(241, 245, 249),
                text_secondary: Color32::from_rgb(203, 213, 225),
                text_muted: Color32::from_rgb(148, 163, 184),
                accent_navy: Color32::from_rgb(56, 116, 203),
                accent_gold: Color32::from_rgb(217, 169, 78),
                important_bg: Color32::from_rgb(52, 41, 20),
                important_border: Color32::from_rgb(245, 158, 11),
                danger: Color32::from_rgb(239, 68, 68),
                success: Color32::from_rgb(74, 222, 128),
            },
        }
    }
}

/// Applies the executive visual theme to `egui::Context`.
pub fn apply_executive_theme(ctx: &egui::Context, mode: ThemeMode) {
    let p = Palette::for_mode(mode);
    let mut visuals = match mode {
        ThemeMode::Light => Visuals::light(),
        ThemeMode::Dark => Visuals::dark(),
    };

    visuals.window_fill = p.surface_bg;
    visuals.panel_fill = p.panel_bg;
    visuals.extreme_bg_color = p.window_bg;
    visuals.faint_bg_color = p.surface_elevated;
    visuals.override_text_color = Some(p.text_primary);
    visuals.window_corner_radius = CornerRadius::same(10);
    visuals.window_stroke = Stroke::new(1.0_f32, p.border);
    visuals.menu_corner_radius = CornerRadius::same(8);

    visuals.widgets.noninteractive.bg_fill = p.surface_bg;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border_subtle);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(6);

    visuals.widgets.inactive.bg_fill = p.surface_elevated;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.border);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(6);

    visuals.widgets.hovered.bg_fill = match mode {
        ThemeMode::Light => Color32::from_rgb(232, 238, 246),
        ThemeMode::Dark => Color32::from_rgb(44, 56, 78),
    };
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.accent_navy);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(6);

    visuals.widgets.active.bg_fill = p.accent_navy;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, p.accent_navy);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.active.corner_radius = CornerRadius::same(6);

    visuals.selection.bg_fill = match mode {
        ThemeMode::Light => Color32::from_rgba_unmultiplied(24, 44, 78, 38),
        ThemeMode::Dark => Color32::from_rgba_unmultiplied(56, 116, 203, 72),
    };
    visuals.selection.stroke = Stroke::new(1.5_f32, p.accent_navy);

    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 6.0);
    style.spacing.window_margin = egui::Margin::same(16);
    ctx.set_style(style);
}

/// Computes an initial centered window position and clamped default size without locking resizing.
pub fn responsive_window_rect(
    ctx: &egui::Context,
    desired_w: f32,
    desired_h: f32,
) -> (egui::Pos2, egui::Vec2) {
    let screen = ctx.screen_rect();
    let max_w = (screen.width() - 32.0).max(480.0);
    let max_h = (screen.height() - 32.0).max(360.0);
    let size = egui::vec2(desired_w.min(max_w), desired_h.min(max_h));
    let pos = egui::pos2(
        screen.left() + ((screen.width() - size.x) * 0.5).max(8.0),
        screen.top() + ((screen.height() - size.y) * 0.5).max(8.0),
    );
    (pos, size)
}
