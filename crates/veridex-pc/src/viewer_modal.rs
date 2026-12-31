//! Original front/back card image viewer with zoom, pan, and 90-degree rotation save-back.

use egui::{CornerRadius, RichText, ScrollArea, Vec2};
use image::DynamicImage;

use crate::fonts::bold_family;
use crate::textures::TextureCache;
use crate::theme::{responsive_window_rect, Palette};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CardSide {
    #[default]
    Front,
    Back,
}

pub struct OriginalViewerState {
    pub card_id: String,
    pub card_title: String,
    pub side: CardSide,
    pub fit_to_window: bool,
    pub zoom: f32,
    pub front_image: Option<DynamicImage>,
    pub back_image: Option<DynamicImage>,
    pub dirty_front: bool,
    pub dirty_back: bool,
}

pub enum ViewerAction {
    None,
    Close,
    SaveRotated {
        card_id: String,
        front: Option<DynamicImage>,
        back: Option<DynamicImage>,
    },
}

impl OriginalViewerState {
    pub fn open_side(
        card_id: String,
        card_title: String,
        front_image: Option<DynamicImage>,
        back_image: Option<DynamicImage>,
        preferred_side: CardSide,
    ) -> Self {
        let side = match preferred_side {
            CardSide::Front if front_image.is_some() => CardSide::Front,
            CardSide::Back if back_image.is_some() => CardSide::Back,
            _ if front_image.is_some() => CardSide::Front,
            _ => CardSide::Back,
        };
        Self {
            card_id,
            card_title,
            side,
            fit_to_window: true,
            zoom: 1.0,
            front_image,
            back_image,
            dirty_front: false,
            dirty_back: false,
        }
    }

    pub fn render(
        &mut self,
        ctx: &egui::Context,
        textures: &mut TextureCache,
        p: Palette,
    ) -> ViewerAction {
        let mut keep_open = true;
        let mut action = ViewerAction::None;
        let (default_pos, default_size) = responsive_window_rect(ctx, 1220.0, 820.0);

        egui::Window::new(format!("원본 명함 보기 — {}", self.card_title))
            .id(egui::Id::new("veridex_original_viewer_modal"))
            .collapsible(false)
            .resizable(true)
            .movable(true)
            .default_pos(default_pos)
            .default_size(default_size)
            .min_size([520.0, 380.0])
            .constrain_to(ctx.screen_rect())
            .open(&mut keep_open)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if self.front_image.is_some()
                        && ui
                            .selectable_label(self.side == CardSide::Front, "앞면")
                            .clicked()
                    {
                        self.side = CardSide::Front;
                    }
                    if self.back_image.is_some()
                        && ui
                            .selectable_label(self.side == CardSide::Back, "뒷면")
                            .clicked()
                    {
                        self.side = CardSide::Back;
                    }
                    ui.separator();
                    if ui
                        .selectable_label(self.fit_to_window, "창에 맞춤")
                        .clicked()
                    {
                        self.fit_to_window = true;
                    }
                    for preset in [1.0_f32, 1.5, 2.0, 3.0] {
                        let lbl = format!("{}%", (preset * 100.0) as i32);
                        let active = !self.fit_to_window && (self.zoom - preset).abs() < 0.05;
                        if ui.selectable_label(active, lbl).clicked() {
                            self.fit_to_window = false;
                            self.zoom = preset;
                        }
                    }
                    if ui
                        .add(egui::Slider::new(&mut self.zoom, 0.5..=4.0).suffix("x"))
                        .changed()
                    {
                        self.fit_to_window = false;
                    }
                    ui.separator();
                    if ui.button("↺ 좌 90°").clicked() {
                        self.rotate_active(false, textures);
                    }
                    if ui.button("↻ 우 90°").clicked() {
                        self.rotate_active(true, textures);
                    }

                    if !self.card_id.is_empty() && (self.dirty_front || self.dirty_back) {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let btn = egui::Button::new(
                                RichText::new("회전 저장")
                                    .family(bold_family())
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(p.accent_navy);
                            if ui.add(btn).clicked() {
                                action = ViewerAction::SaveRotated {
                                    card_id: self.card_id.clone(),
                                    front: self
                                        .dirty_front
                                        .then(|| self.front_image.clone())
                                        .flatten(),
                                    back: self
                                        .dirty_back
                                        .then(|| self.back_image.clone())
                                        .flatten(),
                                };
                            }
                        });
                    }
                });

                ui.separator();

                let (tex_key, active_img) = match self.side {
                    CardSide::Front => ("viewer::front", self.front_image.as_ref()),
                    CardSide::Back => ("viewer::back", self.back_image.as_ref()),
                };

                if let Some(img) = active_img {
                    // Ctrl + mouse wheel zoom
                    let scroll_y = ctx.input(|i| {
                        if i.modifiers.ctrl {
                            i.raw_scroll_delta.y
                        } else {
                            0.0
                        }
                    });
                    if scroll_y.abs() > 0.1 {
                        let factor = if scroll_y > 0.0 { 1.15 } else { 1.0 / 1.15 };
                        self.fit_to_window = false;
                        self.zoom = (self.zoom * factor).clamp(0.5, 4.0);
                    }

                    let handle = match textures.get(tex_key) {
                        Some(h) => h,
                        None => textures.put_image(ctx, tex_key, img),
                    };
                    let iw = img.width().max(1) as f32;
                    let ih = img.height().max(1) as f32;
                    let avail = ui.available_size();
                    let display_size = if self.fit_to_window {
                        let target_w = (avail.x - 24.0).max(200.0);
                        let target_h = (avail.y - 24.0).max(160.0);
                        let scale = (target_w / iw).min(target_h / ih);
                        Vec2::new(iw * scale, ih * scale)
                    } else {
                        let base_w = iw.min(1600.0);
                        let base_h = ih * (base_w / iw);
                        Vec2::new(base_w * self.zoom, base_h * self.zoom)
                    };
                    ScrollArea::both()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.vertical_centered(|ui| {
                                ui.add(
                                    egui::Image::new(&handle)
                                        .fit_to_exact_size(display_size)
                                        .corner_radius(CornerRadius::same(6)),
                                );
                            });
                        });
                } else {
                    ui.centered_and_justified(|ui| {
                        ui.label(
                            RichText::new("표시할 원본 이미지가 없습니다.")
                                .size(13.0)
                                .color(p.text_muted),
                        );
                    });
                }
            });

        if !keep_open {
            textures.remove("viewer::front");
            textures.remove("viewer::back");
            return ViewerAction::Close;
        }
        action
    }

    fn rotate_active(&mut self, clockwise: bool, textures: &mut TextureCache) {
        let (target, dirty, key) = match self.side {
            CardSide::Front => (
                &mut self.front_image,
                &mut self.dirty_front,
                "viewer::front",
            ),
            CardSide::Back => (&mut self.back_image, &mut self.dirty_back, "viewer::back"),
        };
        if let Some(img) = target.take() {
            let rotated = if clockwise {
                img.rotate90()
            } else {
                img.rotate270()
            };
            *target = Some(rotated);
            *dirty = true;
            textures.remove(key);
        }
    }
}
