//! Executive business card visual renderer with mandatory dual `[Logo Image] + [Company Text]` output.

use egui::{Color32, CornerRadius, Margin, RichText, Stroke, TextureHandle, Vec2};
use veridex_core::{is_dark_hex, parse_hex_rgb, BusinessCard};

use crate::fonts::{bold_family, extrabold_family};
use crate::theme::Palette;

pub fn hex_to_color32(hex: &str, fallback: Color32) -> Color32 {
    parse_hex_rgb(hex)
        .map(|(r, g, b)| Color32::from_rgb(r, g, b))
        .unwrap_or(fallback)
}

/// Renders the compact logo image (or monogram badge) alongside the text company name.
pub fn render_dual_company_inline(
    ui: &mut egui::Ui,
    card: &BusinessCard,
    logo_tex: Option<&TextureHandle>,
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
            RichText::new(card.profile.display_company())
                .family(bold_family())
                .size(text_size)
                .color(text_color),
        );
    });
}

/// Renders the rich executive card visual header displayed at the top of the detail view.
pub fn render_executive_card_header(
    ui: &mut egui::Ui,
    card: &BusinessCard,
    logo_tex: Option<&TextureHandle>,
    portrait_tex: Option<&TextureHandle>,
    p: Palette,
) {
    let primary = hex_to_color32(&card.visual_theme.primary_color, p.accent_navy);
    let on_primary = hex_to_color32(&card.visual_theme.recommended_text_color, Color32::WHITE);
    let accent = hex_to_color32(&card.visual_theme.accent_color, p.accent_gold);
    let dark_bg = is_dark_hex(&card.visual_theme.primary_color);

    egui::Frame::new()
        .fill(primary)
        .stroke(Stroke::new(1.5_f32, accent))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(26))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.set_min_height(168.0);

            ui.horizontal(|ui| {
                // Left side: Logo + Company Name + Person Name + Title
                ui.vertical(|ui| {
                    ui.set_min_width(
                        (ui.available_width() - if portrait_tex.is_some() { 130.0 } else { 0.0 })
                            .max(220.0),
                    );

                    // Brand header: ALWAYS shows BOTH logo image and text company name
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
                            ui.label(
                                RichText::new(card.profile.display_company())
                                    .family(extrabold_family())
                                    .size(19.0)
                                    .color(on_primary),
                            );
                            if !card.profile.company_sub.is_empty() {
                                ui.label(
                                    RichText::new(&card.profile.company_sub)
                                        .size(11.5)
                                        .color(on_primary.linear_multiply(0.80)),
                                );
                            }
                        });
                    });

                    ui.add_space(22.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(card.profile.display_name())
                                .family(extrabold_family())
                                .size(28.0)
                                .color(on_primary),
                        );
                        if !card.profile.name_sub.is_empty() {
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(&card.profile.name_sub)
                                    .size(14.5)
                                    .color(on_primary.linear_multiply(0.84)),
                            );
                        }
                    });

                    let role = card.profile.role_summary();
                    if !role.is_empty() {
                        ui.add_space(2.0);
                        ui.label(
                            RichText::new(role)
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
}
