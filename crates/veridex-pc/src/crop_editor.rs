//! Interactive visual crop, background re-extraction, and eyedropper color inspector.

use egui::{Color32, CornerRadius, Margin, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use image::DynamicImage;
use veridex_core::{format_hex_rgb, parse_hex_rgb, BackgroundType, BusinessCard, VisualTheme};
use veridex_vision::{
    analyze_visual_theme, auto_rectify, crop_norm_rect, extract_background_texture,
    make_transparent_logo, NormRect,
};

use crate::fonts::bold_family;
use crate::textures::TextureCache;
use crate::theme::Palette;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CropTool {
    Logo,
    Portrait,
    Eyedropper,
}

impl CropTool {
    fn label(self) -> &'static str {
        match self {
            Self::Logo => "로고 영역 지정",
            Self::Portrait => "인물 사진 지정",
            Self::Eyedropper => "바탕색 스포이드",
        }
    }
}

pub struct CropInspectorState {
    pub card_id: String,
    pub card_title: String,
    pub tool: CropTool,
    pub original: DynamicImage,
    pub logo: Option<DynamicImage>,
    pub portrait: Option<DynamicImage>,
    pub background: DynamicImage,
    pub logo_bbox: Option<NormRect>,
    pub portrait_bbox: Option<NormRect>,
    pub theme: VisualTheme,
    pub transparent_logo: bool,
    drag_start: Option<Pos2>,
    drag_current: Option<Pos2>,
}

pub struct CropApplyPayload {
    pub card_id: String,
    pub original: DynamicImage,
    pub logo: Option<DynamicImage>,
    pub portrait: Option<DynamicImage>,
    pub background: DynamicImage,
    pub logo_bbox: Option<NormRect>,
    pub portrait_bbox: Option<NormRect>,
    pub theme: VisualTheme,
}

pub enum CropInspectorAction {
    None,
    Close,
    Apply(Box<CropApplyPayload>),
}

impl CropInspectorState {
    pub fn open(
        card: &BusinessCard,
        original: DynamicImage,
        logo: Option<DynamicImage>,
        portrait: Option<DynamicImage>,
        background: Option<DynamicImage>,
    ) -> Self {
        let logo_bbox = card.assets.crop_regions.logo_bbox.map(NormRect::from_bbox);
        let portrait_bbox = card
            .assets
            .crop_regions
            .portrait_bbox
            .map(NormRect::from_bbox);
        let bg = background.unwrap_or_else(|| {
            let mut fg = Vec::new();
            if let Some(r) = logo_bbox {
                fg.push(r);
            }
            if let Some(r) = portrait_bbox {
                fg.push(r);
            }
            extract_background_texture(&original, &fg)
        });
        Self {
            card_id: card.id.clone(),
            card_title: card.profile.display_name().to_string(),
            tool: CropTool::Logo,
            original,
            logo,
            portrait,
            background: bg,
            logo_bbox,
            portrait_bbox,
            theme: card.visual_theme.clone(),
            transparent_logo: true,
            drag_start: None,
            drag_current: None,
        }
    }

    fn refresh_background(&mut self) {
        let mut fg = Vec::new();
        if let Some(r) = self.logo_bbox {
            fg.push(r);
        }
        if let Some(r) = self.portrait_bbox {
            fg.push(r);
        }
        self.background = extract_background_texture(&self.original, &fg);
    }

    fn apply_rect(&mut self, rect: NormRect, textures: &mut TextureCache) {
        if rect.w < 0.02 || rect.h < 0.02 {
            return;
        }
        let bg_rgb = parse_hex_rgb(&self.theme.primary_color).unwrap_or((255, 255, 255));
        match self.tool {
            CropTool::Logo => {
                let cropped = crop_norm_rect(&self.original, rect);
                self.logo = Some(if self.transparent_logo {
                    make_transparent_logo(&cropped, bg_rgb)
                } else {
                    cropped
                });
                self.logo_bbox = Some(rect);
                textures.remove("crop::logo");
                self.refresh_background();
                textures.remove("crop::bg");
            }
            CropTool::Portrait => {
                self.portrait = Some(crop_norm_rect(&self.original, rect));
                self.portrait_bbox = Some(rect);
                textures.remove("crop::portrait");
                self.refresh_background();
                textures.remove("crop::bg");
            }
            CropTool::Eyedropper => {}
        }
    }

    fn pick_color_at(&mut self, nx: f32, ny: f32) {
        let x = ((nx * self.original.width() as f32).round() as u32)
            .min(self.original.width().saturating_sub(1));
        let y = ((ny * self.original.height() as f32).round() as u32)
            .min(self.original.height().saturating_sub(1));
        let px = self.original.to_rgba8().get_pixel(x, y).0;
        self.theme.primary_color = format_hex_rgb(px[0], px[1], px[2]);
        self.theme.refresh_derived();
    }

    pub fn render(
        &mut self,
        ctx: &egui::Context,
        textures: &mut TextureCache,
        p: Palette,
    ) -> CropInspectorAction {
        let mut keep_open = true;
        let mut action = CropInspectorAction::None;

        let (default_pos, default_size) = crate::theme::responsive_window_rect(ctx, 1140.0, 760.0);
        egui::Window::new(format!("그래픽·영역 정밀 보정 — {}", self.card_title))
            .id(egui::Id::new("veridex_crop_inspector_modal"))
            .collapsible(false)
            .resizable(true)
            .movable(true)
            .default_pos(default_pos)
            .default_size(default_size)
            .min_size([720.0, 500.0])
            .constrain_to(ctx.screen_rect())
            .open(&mut keep_open)
            .show(ctx, |ui| {
                // Toolbar
                ui.horizontal_wrapped(|ui| {
                    for tool in [CropTool::Logo, CropTool::Portrait, CropTool::Eyedropper] {
                        if ui
                            .selectable_label(self.tool == tool, tool.label())
                            .clicked()
                        {
                            self.tool = tool;
                        }
                    }
                    ui.separator();
                    ui.checkbox(&mut self.transparent_logo, "로고 배경 투명화");
                    if ui.button("자동 원근 보정").clicked() {
                        let (rectified, _) = auto_rectify(&self.original);
                        self.original = rectified;
                        self.theme = analyze_visual_theme(&self.original, &[]);
                        self.refresh_background();
                        clear_crop_textures(textures);
                    }
                    if ui.button("배경 재추출").clicked() {
                        self.refresh_background();
                        textures.remove("crop::bg");
                    }
                    if ui.button("테마 자동 분석").clicked() {
                        let mut excl = Vec::new();
                        if let Some(r) = self.logo_bbox {
                            excl.push(r);
                        }
                        if let Some(r) = self.portrait_bbox {
                            excl.push(r);
                        }
                        self.theme = analyze_visual_theme(&self.original, &excl);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let save_btn = egui::Button::new(
                            RichText::new("적용 및 저장")
                                .family(bold_family())
                                .color(Color32::WHITE),
                        )
                        .fill(p.accent_navy);
                        if ui.add(save_btn).clicked() {
                            action = CropInspectorAction::Apply(Box::new(CropApplyPayload {
                                card_id: self.card_id.clone(),
                                original: self.original.clone(),
                                logo: self.logo.clone(),
                                portrait: self.portrait.clone(),
                                background: self.background.clone(),
                                logo_bbox: self.logo_bbox,
                                portrait_bbox: self.portrait_bbox,
                                theme: self.theme.clone(),
                            }));
                        }
                    });
                });

                ui.add_space(6.0);
                ui.separator();
                ui.add_space(8.0);

                ui.columns(2, |cols| {
                    // Left column: interactive card canvas
                    cols[0].label(
                        RichText::new(match self.tool {
                            CropTool::Logo => "드래그하여 회사 로고 영역을 지정하세요.",
                            CropTool::Portrait => "드래그하여 인물 사진 영역을 지정하세요.",
                            CropTool::Eyedropper => "명함 바탕을 클릭하여 주조색을 추출하세요.",
                        })
                        .size(12.0)
                        .color(p.text_muted),
                    );
                    cols[0].add_space(4.0);

                    let orig_tex = match textures.get("crop::orig") {
                        Some(h) => h,
                        None => textures.put_image(ctx, "crop::orig", &self.original),
                    };
                    let max_w = cols[0].available_width().clamp(280.0, 820.0);
                    let aspect =
                        self.original.height() as f32 / self.original.width().max(1) as f32;
                    let max_h = (cols[0].available_height() - 16.0).clamp(240.0, 640.0);
                    let size = Vec2::new(max_w, (max_w * aspect).min(max_h));
                    let (rect, resp) = cols[0].allocate_exact_size(size, Sense::click_and_drag());
                    cols[0].painter().image(
                        orig_tex.id(),
                        rect,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );

                    // Draw existing bounding boxes
                    if let Some(lb) = self.logo_bbox {
                        paint_norm_rect(
                            &cols[0],
                            rect,
                            lb,
                            Color32::from_rgb(56, 189, 248),
                            "로고",
                        );
                    }
                    if let Some(pb) = self.portrait_bbox {
                        paint_norm_rect(
                            &cols[0],
                            rect,
                            pb,
                            Color32::from_rgb(245, 158, 11),
                            "인물사진",
                        );
                    }

                    // Pointer interaction
                    if self.tool == CropTool::Eyedropper {
                        if resp.clicked() {
                            if let Some(pos) = resp.interact_pointer_pos() {
                                let nx = ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
                                let ny = ((pos.y - rect.top()) / rect.height()).clamp(0.0, 1.0);
                                self.pick_color_at(nx, ny);
                            }
                        }
                    } else {
                        if resp.drag_started() {
                            self.drag_start = resp.interact_pointer_pos();
                            self.drag_current = self.drag_start;
                        }
                        if resp.dragged() {
                            self.drag_current = resp.interact_pointer_pos();
                        }
                        if let (Some(a), Some(b)) = (self.drag_start, self.drag_current) {
                            let drag_rect = Rect::from_two_pos(a, b).intersect(rect);
                            cols[0].painter().rect_stroke(
                                drag_rect,
                                CornerRadius::same(2),
                                Stroke::new(2.0_f32, Color32::WHITE),
                                egui::StrokeKind::Inside,
                            );
                        }
                        if resp.drag_stopped() {
                            if let (Some(a), Some(b)) =
                                (self.drag_start.take(), self.drag_current.take())
                            {
                                let sel = Rect::from_two_pos(a, b).intersect(rect);
                                let nr = NormRect::new(
                                    (sel.left() - rect.left()) / rect.width(),
                                    (sel.top() - rect.top()) / rect.height(),
                                    sel.width() / rect.width(),
                                    sel.height() / rect.height(),
                                );
                                self.apply_rect(nr, textures);
                            }
                        }
                    }

                    // Right column: extracted asset previews & theme controls
                    let right = &mut cols[1];
                    right.label(
                        RichText::new("추출된 시각 요소 미리보기")
                            .family(bold_family())
                            .size(13.5),
                    );
                    right.add_space(6.0);

                    right.horizontal(|ui| {
                        // Logo preview
                        egui::Frame::new()
                            .fill(p.surface_elevated)
                            .stroke(Stroke::new(1.0_f32, p.border))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::same(10))
                            .show(ui, |ui| {
                                ui.set_min_size(Vec2::new(140.0, 108.0));
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("회사 로고").family(bold_family()).size(11.5),
                                    );
                                    if self.logo.is_some() && ui.small_button("삭제").clicked() {
                                        self.logo = None;
                                        self.logo_bbox = None;
                                        textures.remove("crop::logo");
                                    }
                                });
                                if let Some(ref logo) = self.logo {
                                    let tex = match textures.get("crop::logo") {
                                        Some(h) => h,
                                        None => textures.put_image(ctx, "crop::logo", logo),
                                    };
                                    ui.add(egui::Image::new(&tex).max_size(Vec2::new(120.0, 72.0)));
                                } else {
                                    ui.label(
                                        RichText::new("(미지정)").size(11.0).color(p.text_muted),
                                    );
                                }
                            });

                        // Portrait preview
                        egui::Frame::new()
                            .fill(p.surface_elevated)
                            .stroke(Stroke::new(1.0_f32, p.border))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::same(10))
                            .show(ui, |ui| {
                                ui.set_min_size(Vec2::new(140.0, 108.0));
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("인물 사진").family(bold_family()).size(11.5),
                                    );
                                    if self.portrait.is_some() && ui.small_button("삭제").clicked()
                                    {
                                        self.portrait = None;
                                        self.portrait_bbox = None;
                                        textures.remove("crop::portrait");
                                    }
                                });
                                if let Some(ref portrait) = self.portrait {
                                    let tex = match textures.get("crop::portrait") {
                                        Some(h) => h,
                                        None => textures.put_image(ctx, "crop::portrait", portrait),
                                    };
                                    ui.add(egui::Image::new(&tex).max_size(Vec2::new(110.0, 72.0)));
                                } else {
                                    ui.label(
                                        RichText::new("(미지정)").size(11.0).color(p.text_muted),
                                    );
                                }
                            });
                    });

                    right.add_space(10.0);
                    right.label(
                        RichText::new("배경 무늬/텍스처 (background.png)")
                            .family(bold_family())
                            .size(11.5),
                    );
                    let bg_tex = match textures.get("crop::bg") {
                        Some(h) => h,
                        None => textures.put_image(ctx, "crop::bg", &self.background),
                    };
                    right.add(
                        egui::Image::new(&bg_tex)
                            .max_size(Vec2::new(340.0, 130.0))
                            .corner_radius(CornerRadius::same(6)),
                    );

                    right.add_space(10.0);
                    right.horizontal(|ui| {
                        ui.label(RichText::new("배경 유형:").family(bold_family()).size(12.0));
                        egui::ComboBox::from_id_salt("crop_bg_type")
                            .selected_text(self.theme.background_type.label_ko())
                            .show_ui(ui, |ui| {
                                for bt in [
                                    BackgroundType::Solid,
                                    BackgroundType::Gradient,
                                    BackgroundType::Pattern,
                                    BackgroundType::Texture,
                                ] {
                                    ui.selectable_value(
                                        &mut self.theme.background_type,
                                        bt,
                                        bt.label_ko(),
                                    );
                                }
                            });
                    });
                    right.add_space(6.0);
                    right.horizontal(|ui| {
                        swatch(ui, "주조색", &self.theme.primary_color);
                        swatch(ui, "보조색", &self.theme.secondary_color);
                        swatch(ui, "강조색", &self.theme.accent_color);
                        swatch(ui, "권장글자", &self.theme.recommended_text_color);
                    });
                });
            });

        if !keep_open {
            clear_crop_textures(textures);
            return CropInspectorAction::Close;
        }
        action
    }
}

fn clear_crop_textures(textures: &mut TextureCache) {
    textures.remove("crop::orig");
    textures.remove("crop::logo");
    textures.remove("crop::portrait");
    textures.remove("crop::bg");
}

fn paint_norm_rect(ui: &egui::Ui, canvas: Rect, nr: NormRect, color: Color32, label: &str) {
    let r = Rect::from_min_size(
        Pos2::new(
            canvas.left() + nr.x * canvas.width(),
            canvas.top() + nr.y * canvas.height(),
        ),
        Vec2::new(nr.w * canvas.width(), nr.h * canvas.height()),
    );
    ui.painter().rect_stroke(
        r,
        CornerRadius::same(2),
        Stroke::new(2.0_f32, color),
        egui::StrokeKind::Inside,
    );
    ui.painter().text(
        r.left_top() + Vec2::new(4.0, 2.0),
        egui::Align2::LEFT_TOP,
        label,
        egui::FontId::new(11.0, bold_family()),
        color,
    );
}

fn swatch(ui: &mut egui::Ui, label: &str, hex: &str) {
    let rgb = parse_hex_rgb(hex).unwrap_or((128, 128, 128));
    let color = Color32::from_rgb(rgb.0, rgb.1, rgb.2);
    ui.vertical(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(56.0, 24.0), Sense::hover());
        ui.painter().rect_filled(rect, CornerRadius::same(4), color);
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(4),
            Stroke::new(1.0_f32, Color32::from_gray(160)),
            egui::StrokeKind::Inside,
        );
        ui.label(RichText::new(format!("{label}\n{hex}")).size(10.0));
    });
}
