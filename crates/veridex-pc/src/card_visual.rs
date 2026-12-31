//! Executive business card visual renderer with GPU rounded-mesh backgrounds
//! and mandatory dual `[Logo Image] + [Company Text]` output.

use egui::epaint::{Mesh, Vertex};
use egui::{
    Color32, CornerRadius, Margin, Pos2, RichText, Shape, Stroke, TextureHandle, TextureId, Vec2,
};
use veridex_core::{is_dark_hex, parse_hex_rgb, BackgroundType, BusinessCard};

use crate::fonts::{bold_family, extrabold_family};
use crate::theme::Palette;

pub fn hex_to_color32(hex: &str, fallback: Color32) -> Color32 {
    parse_hex_rgb(hex)
        .map(|(r, g, b)| Color32::from_rgb(r, g, b))
        .unwrap_or(fallback)
}

/// Computes perimeter points of a rounded rectangle in clockwise order.
fn rounded_rect_points(rect: egui::Rect, radius: f32, segs: usize) -> Vec<Pos2> {
    let r = radius
        .min(rect.width() * 0.5)
        .min(rect.height() * 0.5)
        .max(0.0);
    if r <= 0.5 {
        return vec![
            rect.left_top(),
            rect.right_top(),
            rect.right_bottom(),
            rect.left_bottom(),
        ];
    }

    let corners = [
        (
            Pos2::new(rect.right() - r, rect.top() + r),
            -std::f32::consts::FRAC_PI_2,
            0.0,
        ),
        (
            Pos2::new(rect.right() - r, rect.bottom() - r),
            0.0,
            std::f32::consts::FRAC_PI_2,
        ),
        (
            Pos2::new(rect.left() + r, rect.bottom() - r),
            std::f32::consts::FRAC_PI_2,
            std::f32::consts::PI,
        ),
        (
            Pos2::new(rect.left() + r, rect.top() + r),
            std::f32::consts::PI,
            std::f32::consts::PI * 1.5,
        ),
    ];

    let mut pts = Vec::with_capacity(corners.len() * (segs + 1));
    for (center, a0, a1) in corners {
        for i in 0..=segs {
            let t = i as f32 / segs as f32;
            let angle = a0 + (a1 - a0) * t;
            pts.push(Pos2::new(
                center.x + angle.cos() * r,
                center.y + angle.sin() * r,
            ));
        }
    }
    pts
}

/// Builds a GPU triangle-fan UV mesh clipping a texture cleanly inside a rounded rectangle.
pub fn build_rounded_image_shape(
    rect: egui::Rect,
    radius: f32,
    texture_id: TextureId,
    tint: Color32,
) -> Shape {
    let perimeter = rounded_rect_points(rect, radius, 8);
    let mut mesh = Mesh::with_texture(texture_id);
    let w = rect.width().max(1.0);
    let h = rect.height().max(1.0);

    let to_uv = |p: Pos2| -> Pos2 {
        Pos2::new(
            ((p.x - rect.left()) / w).clamp(0.0, 1.0),
            ((p.y - rect.top()) / h).clamp(0.0, 1.0),
        )
    };

    let center = rect.center();
    mesh.vertices.push(Vertex {
        pos: center,
        uv: to_uv(center),
        color: tint,
    });
    for p in &perimeter {
        mesh.vertices.push(Vertex {
            pos: *p,
            uv: to_uv(*p),
            color: tint,
        });
    }
    let n = perimeter.len() as u32;
    for i in 0..n {
        let next = (i + 1) % n;
        mesh.indices.extend_from_slice(&[0, 1 + i, 1 + next]);
    }
    Shape::mesh(mesh)
}

/// Builds a smooth GPU vertex-colored directional linear gradient inside a rounded rectangle.
pub fn build_rounded_gradient_shape(
    rect: egui::Rect,
    radius: f32,
    color_a: Color32,
    color_b: Color32,
    angle_deg: f32,
) -> Shape {
    let perimeter = rounded_rect_points(rect, radius, 8);
    let mut mesh = Mesh::default();
    let rad = angle_deg.to_radians();
    let dir = Vec2::new(rad.cos(), rad.sin());
    let center = rect.center();
    let half_span = (rect.width() * dir.x.abs() + rect.height() * dir.y.abs()) * 0.5;
    let inv_span = if half_span > 1.0 {
        1.0 / (2.0 * half_span)
    } else {
        1.0
    };

    let sample_color = |p: Pos2| -> Color32 {
        let proj = (p.x - center.x) * dir.x + (p.y - center.y) * dir.y;
        let t = (proj * inv_span + 0.5).clamp(0.0, 1.0);
        lerp_color(color_a, color_b, t)
    };

    mesh.vertices.push(Vertex {
        pos: center,
        uv: Pos2::ZERO,
        color: sample_color(center),
    });
    for p in &perimeter {
        mesh.vertices.push(Vertex {
            pos: *p,
            uv: Pos2::ZERO,
            color: sample_color(*p),
        });
    }
    let n = perimeter.len() as u32;
    for i in 0..n {
        let next = (i + 1) % n;
        mesh.indices.extend_from_slice(&[0, 1 + i, 1 + next]);
    }
    Shape::mesh(mesh)
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let mix = |x: u8, y: u8| -> u8 { (x as f32 + (y as f32 - x as f32) * t).round() as u8 };
    Color32::from_rgba_unmultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}

/// Renders the compact logo image (or monogram badge) alongside a custom company name text.
pub fn render_dual_company_inline_text(
    ui: &mut egui::Ui,
    card: &BusinessCard,
    logo_tex: Option<&TextureHandle>,
    company_text: &str,
    logo_size: f32,
    text_size: f32,
    text_color: Color32,
) {
    let primary = hex_to_color32(
        &card.visual_theme.primary_color,
        Color32::from_rgb(24, 44, 78),
    );
    let on_primary = hex_to_color32(&card.visual_theme.recommended_text_color, Color32::WHITE);

    ui.horizontal(|ui| {
        if let Some(tex) = logo_tex {
            let pad_fill = if is_dark_hex(&card.visual_theme.primary_color) {
                Color32::from_rgba_unmultiplied(255, 255, 255, 28)
            } else {
                Color32::from_rgba_unmultiplied(15, 23, 42, 12)
            };
            egui::Frame::new()
                .fill(pad_fill)
                .corner_radius(CornerRadius::same(4))
                .inner_margin(Margin::same(2))
                .show(ui, |ui| {
                    ui.add(
                        egui::Image::new(tex)
                            .max_size(Vec2::new(logo_size, logo_size))
                            .corner_radius(CornerRadius::same(3)),
                    );
                });
        } else {
            egui::Frame::new()
                .fill(primary)
                .corner_radius(CornerRadius::same(5))
                .inner_margin(Margin::symmetric(5, 3))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(card.profile.company_initials())
                            .family(bold_family())
                            .size((text_size - 1.5).max(9.5))
                            .color(on_primary),
                    );
                });
        }
        ui.label(
            RichText::new(company_text)
                .family(bold_family())
                .size(text_size)
                .color(text_color),
        );
    });
}

/// Renders the compact logo image (or monogram badge) alongside the primary text company name.
pub fn render_dual_company_inline(
    ui: &mut egui::Ui,
    card: &BusinessCard,
    logo_tex: Option<&TextureHandle>,
    logo_size: f32,
    text_size: f32,
    text_color: Color32,
) {
    render_dual_company_inline_text(
        ui,
        card,
        logo_tex,
        card.profile.display_company(),
        logo_size,
        text_size,
        text_color,
    );
}

pub const MAX_OVERLAY_OPACITY: f32 = 0.85;
pub const DEFAULT_GLOBAL_OVERLAY_OPACITY: f32 = 0.25;

/// Resolves the effective header readability scrim opacity.
/// When `emphasize_background` is enabled, returns `0.0`.
/// Otherwise uses `global_override` when enabled, or falls back to `card_opacity`, clamped to `0.0..=0.85`.
pub fn resolve_effective_overlay_opacity(
    card_opacity: f32,
    global_override: Option<f32>,
    emphasize_background: bool,
) -> f32 {
    if emphasize_background {
        return 0.0;
    }
    global_override
        .unwrap_or(card_opacity)
        .clamp(0.0, MAX_OVERLAY_OPACITY)
}

/// Renders the rich executive card visual header with GPU rounded texture/gradient background
/// and WCAG auto-contrast readability scrim. When `show_foreign` is `true` and the card has
/// foreign/back-side details, displays the foreign-language header with a subtle badge.
#[allow(clippy::too_many_arguments)]
pub fn render_executive_card_header(
    ui: &mut egui::Ui,
    card: &BusinessCard,
    logo_tex: Option<&TextureHandle>,
    portrait_tex: Option<&TextureHandle>,
    bg_tex: Option<&TextureHandle>,
    emphasize_background: bool,
    global_overlay_opacity: Option<f32>,
    show_foreign: bool,
    p: Palette,
) {
    let foreign_opt = show_foreign
        .then(|| card.profile.effective_foreign_profile())
        .flatten();
    let (header_company, header_company_sub, header_name, header_name_sub, header_role) =
        if let Some(ref fp) = foreign_opt {
            (
                fp.display_company(card.profile.display_company())
                    .to_string(),
                card.profile.company.clone(),
                fp.display_name(card.profile.display_name()).to_string(),
                card.profile.name.clone(),
                {
                    let fr = fp.role_summary();
                    if fr.is_empty() {
                        card.profile.role_summary()
                    } else {
                        fr
                    }
                },
            )
        } else {
            (
                card.profile.display_company().to_string(),
                card.profile.company_sub.clone(),
                card.profile.display_name().to_string(),
                card.profile.name_sub.clone(),
                card.profile.role_summary(),
            )
        };
    let primary = hex_to_color32(&card.visual_theme.primary_color, p.accent_navy);
    let secondary = hex_to_color32(&card.visual_theme.secondary_color, primary);
    let on_primary = hex_to_color32(&card.visual_theme.recommended_text_color, Color32::WHITE);
    let accent = hex_to_color32(&card.visual_theme.accent_color, p.accent_gold);
    let dark_bg = is_dark_hex(&card.visual_theme.primary_color);
    let radius = 14.0_f32;

    // Reserve painter slots behind foreground content for exact dynamic-height GPU backgrounds
    let bg_idx = ui.painter().add(Shape::Noop);
    let scrim_idx = ui.painter().add(Shape::Noop);
    let border_idx = ui.painter().add(Shape::Noop);

    let frame_resp = egui::Frame::new()
        .fill(Color32::TRANSPARENT)
        .corner_radius(CornerRadius::same(radius as u8))
        .inner_margin(Margin::same(26))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.set_min_height(168.0);

            ui.horizontal(|ui| {
                // Left side: Logo + Company Name + Person Name + Title
                ui.vertical(|ui| {
                    let reserve_right = if portrait_tex.is_some() { 130.0 } else { 0.0 };
                    ui.set_min_width((ui.available_width() - reserve_right).max(220.0));

                    ui.horizontal(|ui| {
                        let logo_pad = if dark_bg {
                            Color32::from_rgba_unmultiplied(255, 255, 255, 36)
                        } else {
                            Color32::from_rgba_unmultiplied(15, 23, 42, 16)
                        };
                        egui::Frame::new()
                            .fill(logo_pad)
                            .stroke(Stroke::new(1.0_f32, accent))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::same(6))
                            .show(ui, |ui| {
                                if let Some(tex) = logo_tex {
                                    ui.add(
                                        egui::Image::new(tex)
                                            .max_size(Vec2::new(42.0, 42.0))
                                            .corner_radius(CornerRadius::same(4)),
                                    );
                                } else {
                                    ui.label(
                                        RichText::new(card.profile.company_initials())
                                            .family(extrabold_family())
                                            .size(18.0)
                                            .color(on_primary),
                                    );
                                }
                            });

                        ui.add_space(6.0);
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(&header_company)
                                        .family(extrabold_family())
                                        .size(19.0)
                                        .color(on_primary),
                                );
                                if foreign_opt.is_some() {
                                    egui::Frame::new()
                                        .fill(Color32::from_rgba_unmultiplied(255, 255, 255, 34))
                                        .stroke(Stroke::new(1.0_f32, accent))
                                        .corner_radius(CornerRadius::same(4))
                                        .inner_margin(Margin::symmetric(5, 1))
                                        .show(ui, |ui| {
                                            ui.label(
                                                RichText::new("외국어 (뒷면)")
                                                    .family(bold_family())
                                                    .size(9.5)
                                                    .color(on_primary),
                                            );
                                        });
                                }
                            });
                            if !header_company_sub.is_empty()
                                && header_company_sub != header_company
                            {
                                ui.label(
                                    RichText::new(&header_company_sub)
                                        .size(11.5)
                                        .color(on_primary.linear_multiply(0.80)),
                                );
                            }
                        });
                    });

                    ui.add_space(22.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(&header_name)
                                .family(extrabold_family())
                                .size(28.0)
                                .color(on_primary),
                        );
                        if !header_name_sub.is_empty() && header_name_sub != header_name {
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(&header_name_sub)
                                    .size(14.5)
                                    .color(on_primary.linear_multiply(0.84)),
                            );
                        }
                    });

                    if !header_role.is_empty() {
                        ui.add_space(2.0);
                        ui.label(
                            RichText::new(&header_role)
                                .family(bold_family())
                                .size(13.5)
                                .color(accent),
                        );
                    }
                });

                // Right side: Framed Portrait photo when present
                if let Some(ptex) = portrait_tex {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        egui::Frame::new()
                            .fill(Color32::from_rgba_unmultiplied(255, 255, 255, 28))
                            .stroke(Stroke::new(2.0_f32, accent))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(Margin::same(4))
                            .show(ui, |ui| {
                                ui.add(
                                    egui::Image::new(ptex)
                                        .max_size(Vec2::new(98.0, 120.0))
                                        .corner_radius(CornerRadius::same(7)),
                                );
                            });
                    });
                }
            });
        });

    let card_rect = frame_resp.response.rect;
    let bg_shape = match (card.visual_theme.background_type, bg_tex) {
        (BackgroundType::Pattern | BackgroundType::Texture, Some(tex)) => {
            build_rounded_image_shape(card_rect, radius, tex.id(), Color32::WHITE)
        }
        (BackgroundType::Gradient, _) => build_rounded_gradient_shape(
            card_rect,
            radius,
            primary,
            secondary,
            card.visual_theme.gradient_angle_deg,
        ),
        (_, Some(tex)) if card.assets.background.is_some() => {
            build_rounded_image_shape(card_rect, radius, tex.id(), Color32::WHITE)
        }
        _ => build_rounded_gradient_shape(
            card_rect,
            radius,
            primary,
            lerp_color(primary, secondary, 0.45),
            card.visual_theme.gradient_angle_deg,
        ),
    };
    ui.painter().set(bg_idx, bg_shape);

    // WCAG auto-contrast readability scrim layered over complex textures/patterns
    let eff_opacity = resolve_effective_overlay_opacity(
        card.visual_theme.overlay_opacity,
        global_overlay_opacity,
        emphasize_background,
    );
    if eff_opacity > 0.01 {
        let alpha = (eff_opacity * 255.0).round() as u8;
        let scrim_color = if dark_bg {
            Color32::from_rgba_unmultiplied(10, 15, 28, alpha)
        } else {
            Color32::from_rgba_unmultiplied(250, 248, 244, alpha)
        };
        ui.painter().set(
            scrim_idx,
            Shape::rect_filled(card_rect, CornerRadius::same(radius as u8), scrim_color),
        );
    }

    ui.painter().set(
        border_idx,
        Shape::rect_stroke(
            card_rect,
            CornerRadius::same(radius as u8),
            Stroke::new(1.5_f32, accent),
            egui::StrokeKind::Inside,
        ),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_effective_overlay_opacity_with_global_override_and_clamping() {
        assert!((resolve_effective_overlay_opacity(0.32, None, false) - 0.32).abs() < 1e-6);
        assert!((resolve_effective_overlay_opacity(0.32, Some(0.55), false) - 0.55).abs() < 1e-6);
        assert_eq!(
            resolve_effective_overlay_opacity(0.32, Some(0.55), true),
            0.0
        );
        assert_eq!(resolve_effective_overlay_opacity(-0.4, None, false), 0.0);
        assert_eq!(
            resolve_effective_overlay_opacity(0.2, Some(1.5), false),
            MAX_OVERLAY_OPACITY
        );
    }
}
