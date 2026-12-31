//! Original front/back card image viewer with zoom, pan, and 90-degree rotation save-back.

use egui::{CornerRadius, RichText, ScrollArea, Vec2};
use image::DynamicImage;

use crate::fonts::bold_family;
use crate::textures::TextureCache;
use crate::theme::Palette;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardSide {
    Front,
    Back,
}

pub struct OriginalViewerState {
    pub card_id: String,
    pub card_title: String,
    pub side: CardSide,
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
    pub fn open(
        card_id: String,
        card_title: String,
        front_image: Option<DynamicImage>,
        back_image: Option<DynamicImage>,
    ) -> Self {
        let side = if front_image.is_some() {
            CardSide::Front
        } else {
            CardSide::Back
        };
        Self {
            card_id,
            card_title,
            side,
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

        egui::Window::new(format!("원본 명함 보기 — {}", self.card_title))
            .collapsible(false)
            .resizable(true)
            .default_size([820.0, 560.0])
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .open(&mut keep_open)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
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
                    ui.label(RichText::new("확대").size(12.0).color(p.text_muted));
                    ui.add(egui::Slider::new(&mut self.zoom, 0.4..=3.0).suffix("x"));
                    if ui.button("100%").clicked() {
                        self.zoom = 1.0;
                    }
                    ui.separator();
                    if ui.button("↺ 좌 90°").clicked() {
                        self.rotate_active(false, textures);
                    }
                    if ui.button("↻ 우 90°").clicked() {
                        self.rotate_active(true, textures);
                    }

                    if self.dirty_front || self.dirty_back {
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
                    let handle = match textures.get(tex_key) {
                        Some(h) => h,
                        None => textures.put_image(ctx, tex_key, img),
                    };
                    let base_w = img.width().min(900) as f32;
                    let base_h = img.height() as f32 * (base_w / img.width().max(1) as f32);
                    let display_size = Vec2::new(base_w * self.zoom, base_h * self.zoom);
                    ScrollArea::both()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.centered_and_justified(|ui| {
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
