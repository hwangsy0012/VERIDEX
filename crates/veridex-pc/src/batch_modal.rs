//! Batch business card image import and sequential review modal.

use std::path::{Path, PathBuf};

use egui::{Color32, CornerRadius, Margin, RichText, ScrollArea, Stroke, Vec2};
use image::DynamicImage;
use veridex_vision::ExtractionResult;

use crate::fonts::bold_family;
use crate::form_modal::CardFormDraft;
use crate::textures::TextureCache;
use crate::theme::Palette;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BatchItemStatus {
    Pending,
    Extracting,
    Ready,
    Saved,
    Skipped,
    Failed(String),
}

impl BatchItemStatus {
    pub fn label_ko(&self) -> &str {
        match self {
            Self::Pending => "대기",
            Self::Extracting => "추출 중...",
            Self::Ready => "검토 대기",
            Self::Saved => "저장됨",
            Self::Skipped => "건너뜀",
            Self::Failed(_) => "오류",
        }
    }

    pub fn color(&self, p: Palette) -> Color32 {
        match self {
            Self::Pending => p.text_muted,
            Self::Extracting => p.accent_gold,
            Self::Ready => p.accent_navy,
            Self::Saved => p.success,
            Self::Skipped => p.text_secondary,
            Self::Failed(_) => p.danger,
        }
    }
}

pub struct BatchItem {
    pub file_name: String,
    pub path: PathBuf,
    pub status: BatchItemStatus,
    pub draft: Option<CardFormDraft>,
}

pub enum BatchAction {
    None,
    Close,
    StartExtraction {
        job_id: u64,
        index: usize,
        image: Box<DynamicImage>,
    },
    CancelExtraction,
    SaveSingle {
        index: usize,
        draft: Box<CardFormDraft>,
    },
    SaveAllReady(Vec<(usize, CardFormDraft)>),
}

pub struct BatchModalState {
    pub job_id: u64,
    pub items: Vec<BatchItem>,
    pub selected_index: usize,
    pub extracting_index: Option<usize>,
    pub cancelled: bool,
}

impl BatchModalState {
    pub fn new(job_id: u64) -> Self {
        Self {
            job_id,
            items: Vec::new(),
            selected_index: 0,
            extracting_index: None,
            cancelled: false,
        }
    }

    pub fn add_paths(&mut self, paths: Vec<PathBuf>) {
        for path in paths {
            if !is_supported_image(&path) {
                continue;
            }
            if self.items.iter().any(|i| i.path == path) {
                continue;
            }
            let file_name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string());
            self.items.push(BatchItem {
                file_name,
                path,
                status: BatchItemStatus::Pending,
                draft: None,
            });
        }
    }

    pub fn next_pending_dispatch(&mut self) -> Option<(usize, DynamicImage)> {
        if self.cancelled || self.extracting_index.is_some() {
            return None;
        }
        while let Some(idx) = self
            .items
            .iter()
            .position(|i| i.status == BatchItemStatus::Pending)
        {
            match image::open(&self.items[idx].path) {
                Ok(img) => {
                    self.items[idx].status = BatchItemStatus::Extracting;
                    self.extracting_index = Some(idx);
                    return Some((idx, img));
                }
                Err(err) => {
                    self.items[idx].status =
                        BatchItemStatus::Failed(format!("이미지 열기 실패: {err}"));
                }
            }
        }
        None
    }

    pub fn apply_extraction_result(&mut self, index: usize, res: ExtractionResult) {
        if self.extracting_index == Some(index) {
            self.extracting_index = None;
        }
        let Some(item) = self.items.get_mut(index) else {
            return;
        };
        let mut draft = CardFormDraft::blank();
        draft.front_image = Some(res.rectified_image);
        draft.name = res.profile.name;
        draft.name_sub = res.profile.name_sub;
        draft.company = res.profile.company;
        draft.company_sub = res.profile.company_sub;
        draft.department = res.profile.department;
        draft.title = res.profile.title;
        if !res.profile.mobiles.is_empty() {
            draft.mobiles = res.profile.mobiles;
        }
        draft.phones = res.profile.phones;
        draft.faxes = res.profile.faxes;
        if !res.profile.emails.is_empty() {
            draft.emails = res.profile.emails;
        }
        draft.addresses = res.profile.addresses;
        draft.websites = res.profile.websites;
        draft.raw_ocr_text = res.profile.raw_ocr_text;
        draft.visual_theme = res.visual_theme;
        draft.extracted_logo = res.logo;
        draft.extracted_portrait = res.portrait;
        draft.extracted_background = Some(res.background);
        draft.logo_bbox = res.logo_bbox.map(|r| r.to_bbox());
        draft.portrait_bbox = res.portrait_bbox.map(|r| r.to_bbox());

        item.draft = Some(draft);
        item.status = BatchItemStatus::Ready;
    }

    pub fn mark_saved(&mut self, index: usize, advance: bool) {
        if let Some(item) = self.items.get_mut(index) {
            item.status = BatchItemStatus::Saved;
        }
        if advance {
            self.move_to_next_ready(index);
        }
    }

    fn move_to_next_ready(&mut self, from: usize) {
        if let Some(next) = self
            .items
            .iter()
            .enumerate()
            .skip(from + 1)
            .find(|(_, i)| i.status == BatchItemStatus::Ready)
            .map(|(idx, _)| idx)
        {
            self.selected_index = next;
        } else if from + 1 < self.items.len() {
            self.selected_index = from + 1;
        }
    }

    pub fn completed_count(&self) -> usize {
        self.items
            .iter()
            .filter(|i| {
                matches!(
                    i.status,
                    BatchItemStatus::Ready
                        | BatchItemStatus::Saved
                        | BatchItemStatus::Skipped
                        | BatchItemStatus::Failed(_)
                )
            })
            .count()
    }

    pub fn ready_count(&self) -> usize {
        self.items
            .iter()
            .filter(|i| i.status == BatchItemStatus::Ready)
            .count()
    }

    pub fn render(
        &mut self,
        ctx: &egui::Context,
        textures: &mut TextureCache,
        p: Palette,
    ) -> BatchAction {
        let mut keep_open = true;
        let mut action = BatchAction::None;

        egui::Window::new("명함 일괄 등록 및 순차 검수")
            .collapsible(false)
            .resizable(true)
            .default_size([940.0, 620.0])
            .min_size([760.0, 500.0])
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .open(&mut keep_open)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui.button("이미지 여러 장 선택...").clicked() {
                        if let Some(files) = rfd::FileDialog::new()
                            .set_title("일괄 등록할 명함 이미지 선택")
                            .add_filter("이미지", &["png", "jpg", "jpeg", "webp", "bmp"])
                            .pick_files()
                        {
                            self.cancelled = false;
                            self.add_paths(files);
                            if let Some((idx, img)) = self.next_pending_dispatch() {
                                action = BatchAction::StartExtraction {
                                    job_id: self.job_id,
                                    index: idx,
                                    image: Box::new(img),
                                };
                            }
                        }
                    }
                    if ui.button("폴더 선택...").clicked() {
                        if let Some(dir) = rfd::FileDialog::new()
                            .set_title("명함 이미지가 있는 폴더 선택")
                            .pick_folder()
                        {
                            let files = collect_images_in_folder(&dir);
                            self.cancelled = false;
                            self.add_paths(files);
                            if let Some((idx, img)) = self.next_pending_dispatch() {
                                action = BatchAction::StartExtraction {
                                    job_id: self.job_id,
                                    index: idx,
                                    image: Box::new(img),
                                };
                            }
                        }
                    }

                    if self.extracting_index.is_some()
                        && ui
                            .button(RichText::new("추출 취소").color(p.danger))
                            .clicked()
                    {
                        self.cancelled = true;
                        self.extracting_index = None;
                        for item in &mut self.items {
                            if item.status == BatchItemStatus::Extracting {
                                item.status = BatchItemStatus::Pending;
                            }
                        }
                        action = BatchAction::CancelExtraction;
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let ready = self.ready_count();
                        let save_all_btn = egui::Button::new(
                            RichText::new(format!("미저장 항목 모두 일괄 저장 ({ready}건)"))
                                .family(bold_family())
                                .color(Color32::WHITE),
                        )
                        .fill(p.accent_navy);
                        if ui.add_enabled(ready > 0, save_all_btn).clicked() {
                            let payload: Vec<(usize, CardFormDraft)> = self
                                .items
                                .iter()
                                .enumerate()
                                .filter(|(_, i)| i.status == BatchItemStatus::Ready)
                                .filter_map(|(idx, i)| {
                                    i.draft.clone().filter(|d| d.is_valid()).map(|d| (idx, d))
                                })
                                .collect();
                            if !payload.is_empty() {
                                action = BatchAction::SaveAllReady(payload);
                            }
                        }
                    });
                });

                ui.add_space(6.0);
                let total = self.items.len();
                let done = self.completed_count();
                let progress = if total == 0 {
                    0.0_f32
                } else {
                    done as f32 / total as f32
                };
                let bar_text = if let Some(ex_idx) = self.extracting_index {
                    let cur = self
                        .items
                        .get(ex_idx)
                        .map(|i| i.file_name.as_str())
                        .unwrap_or("");
                    format!("추출 중 ({done}/{total}): {cur}")
                } else if total == 0 {
                    "이미지 파일 또는 폴더를 선택하여 일괄 등록을 시작하세요.".to_string()
                } else {
                    format!("진행률: {done} / {total}건 완료")
                };
                ui.add(egui::ProgressBar::new(progress).text(bar_text));
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(6.0);

                if self.items.is_empty() {
                    ui.vertical_centered(|ui| {
                        ui.add_space(80.0);
                        ui.label(
                            RichText::new("등록할 명함 사진이 없습니다.")
                                .family(bold_family())
                                .size(15.0)
                                .color(p.text_secondary),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("지원 형식: PNG, JPG, JPEG, WEBP, BMP")
                                .size(12.0)
                                .color(p.text_muted),
                        );
                    });
                    return;
                }

                ui.columns(2, |cols| {
                    // Left queue list
                    cols[0].set_max_width(290.0);
                    ScrollArea::vertical()
                        .id_salt("batch_queue_scroll")
                        .max_height(430.0)
                        .show(&mut cols[0], |ui| {
                            for idx in 0..self.items.len() {
                                let selected = idx == self.selected_index;
                                let (name, status_label, status_color) = {
                                    let it = &self.items[idx];
                                    let sub = it
                                        .draft
                                        .as_ref()
                                        .map(|d| format!("{} · {}", d.name, d.company))
                                        .filter(|s| s.trim() != "·")
                                        .unwrap_or_else(|| it.file_name.clone());
                                    (sub, it.status.label_ko().to_string(), it.status.color(p))
                                };
                                let fill = if selected {
                                    p.important_bg
                                } else {
                                    p.surface_elevated
                                };
                                let stroke = if selected {
                                    Stroke::new(1.5_f32, p.accent_navy)
                                } else {
                                    Stroke::new(1.0_f32, p.border)
                                };
                                let resp = egui::Frame::new()
                                    .fill(fill)
                                    .stroke(stroke)
                                    .corner_radius(CornerRadius::same(6))
                                    .inner_margin(Margin::symmetric(10, 7))
                                    .show(ui, |ui| {
                                        ui.set_min_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(format!("{:02}. {name}", idx + 1))
                                                    .family(bold_family())
                                                    .size(12.0)
                                                    .color(p.text_primary),
                                            );
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    ui.label(
                                                        RichText::new(status_label)
                                                            .size(10.5)
                                                            .color(status_color),
                                                    );
                                                },
                                            );
                                        });
                                    })
                                    .response
                                    .interact(egui::Sense::click());
                                if resp.clicked() {
                                    self.selected_index = idx;
                                }
                                ui.add_space(4.0);
                            }
                        });

                    // Right sequential review editor
                    let ui = &mut cols[1];
                    let idx = self.selected_index.min(self.items.len() - 1);
                    let job_id = self.job_id;
                    let item_file = self.items[idx].file_name.clone();
                    let item_status = self.items[idx].status.clone();

                    ScrollArea::vertical()
                        .id_salt("batch_review_scroll")
                        .max_height(430.0)
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(format!(
                                    "[{:02}/{:02}] {item_file}",
                                    idx + 1,
                                    self.items.len()
                                ))
                                .family(bold_family())
                                .size(13.5)
                                .color(p.text_primary),
                            );
                            if let BatchItemStatus::Failed(ref err) = item_status {
                                ui.add_space(8.0);
                                ui.label(RichText::new(err).color(p.danger));
                                return;
                            }

                            let Some(draft) = self.items[idx].draft.as_mut() else {
                                ui.add_space(16.0);
                                ui.label(
                                    RichText::new(match item_status {
                                        BatchItemStatus::Extracting => {
                                            "OCR 및 이미지 추출을 수행하는 중입니다..."
                                        }
                                        _ => "추출 대기 중입니다.",
                                    })
                                    .color(p.text_muted),
                                );
                                return;
                            };

                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                if let Some(ref front) = draft.front_image {
                                    let key = format!("batch::{job_id}::{idx}::front");
                                    let tex = textures
                                        .get(&key)
                                        .unwrap_or_else(|| textures.put_image(ctx, &key, front));
                                    ui.add(
                                        egui::Image::new(&tex)
                                            .max_size(egui::vec2(260.0, 145.0))
                                            .corner_radius(CornerRadius::same(6)),
                                    );
                                }
                                if let Some(ref logo) = draft.extracted_logo {
                                    let key = format!("batch::{job_id}::{idx}::logo");
                                    let tex = textures
                                        .get(&key)
                                        .unwrap_or_else(|| textures.put_image(ctx, &key, logo));
                                    ui.vertical(|ui| {
                                        ui.label(
                                            RichText::new("추출 로고")
                                                .size(10.5)
                                                .color(p.text_muted),
                                        );
                                        ui.add(
                                            egui::Image::new(&tex)
                                                .max_size(egui::vec2(120.0, 72.0))
                                                .corner_radius(CornerRadius::same(4)),
                                        );
                                    });
                                }
                            });

                            ui.add_space(8.0);
                            egui::Grid::new("batch_edit_grid")
                                .num_columns(2)
                                .spacing([10.0, 6.0])
                                .show(ui, |ui| {
                                    edit_row(ui, "성명", &mut draft.name);
                                    edit_row(ui, "회사명", &mut draft.company);
                                    edit_row(ui, "부서명", &mut draft.department);
                                    edit_row(ui, "직책", &mut draft.title);
                                    if draft.mobiles.is_empty() {
                                        draft.mobiles.push(String::new());
                                    }
                                    edit_row(ui, "휴대폰", &mut draft.mobiles[0]);
                                    if draft.emails.is_empty() {
                                        draft.emails.push(String::new());
                                    }
                                    edit_row(ui, "이메일", &mut draft.emails[0]);
                                    if draft.addresses.is_empty() {
                                        draft.addresses.push(String::new());
                                    }
                                    edit_row(ui, "주소", &mut draft.addresses[0]);
                                });
                        });

                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(idx > 0, egui::Button::new("◀ 이전"))
                            .clicked()
                        {
                            self.selected_index = idx.saturating_sub(1);
                        }
                        let can_skip = self.items[idx].status == BatchItemStatus::Ready;
                        if ui
                            .add_enabled(can_skip, egui::Button::new("건너뛰기"))
                            .clicked()
                        {
                            self.items[idx].status = BatchItemStatus::Skipped;
                            self.move_to_next_ready(idx);
                        }
                        let can_save =
                            matches!(
                                self.items[idx].status,
                                BatchItemStatus::Ready | BatchItemStatus::Skipped
                            ) && self.items[idx].draft.as_ref().is_some_and(|d| d.is_valid());
                        let save_next = egui::Button::new(
                            RichText::new("저장 후 다음 ▶")
                                .family(bold_family())
                                .color(Color32::WHITE),
                        )
                        .fill(p.accent_navy);
                        if ui.add_enabled(can_save, save_next).clicked() {
                            if let Some(d) = self.items[idx].draft.clone() {
                                action = BatchAction::SaveSingle {
                                    index: idx,
                                    draft: Box::new(d),
                                };
                            }
                        }
                    });
                });
            });

        if !keep_open {
            return BatchAction::Close;
        }
        action
    }
}

fn edit_row(ui: &mut egui::Ui, label: &str, value: &mut String) {
    ui.label(RichText::new(label).family(bold_family()).size(12.0));
    ui.add(egui::TextEdit::singleline(value).desired_width(340.0));
    ui.end_row();
}

pub fn collect_images_in_folder(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() && is_supported_image(&path) {
            out.push(path);
        }
    }
    out.sort();
    out
}

fn is_supported_image(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "webp" | "bmp"
            )
        })
        .unwrap_or(false)
}
