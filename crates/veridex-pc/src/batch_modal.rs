//! Batch business card image import and sequential review modal.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use egui::{Color32, CornerRadius, Margin, RichText, ScrollArea, Stroke, Vec2};
use image::DynamicImage;
use veridex_vision::{
    detect_sheet_cards, render_sheet_preview, rotate_90, DetectedSheetCard, ExtractionResult,
    NormRect, Point2f, SheetAiExtractionResult, MAX_CARDS_PER_SHEET,
};

use crate::fonts::bold_family;
use crate::form_modal::CardFormDraft;
use crate::textures::TextureCache;
use crate::theme::{responsive_window_rect, Palette};
use crate::viewer_modal::CardSide;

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
    pub path: Option<PathBuf>,
    pub source_image: Option<DynamicImage>,
    pub status: BatchItemStatus,
    pub draft: Option<CardFormDraft>,
}

pub enum BatchAction {
    None,
    Close,
    SetPrecisionMode(bool),
    StartExtraction {
        job_id: u64,
        index: usize,
        image: Box<DynamicImage>,
    },
    StartAiSheetSplit {
        job_id: u64,
        label: String,
        image: Box<DynamicImage>,
    },
    RotateAndReextract {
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
    PreviewImage {
        title: String,
        front: Option<Box<DynamicImage>>,
        back: Option<Box<DynamicImage>>,
        side: CardSide,
    },
}

pub struct BatchModalState {
    pub job_id: u64,
    pub items: Vec<BatchItem>,
    pub selected_index: usize,
    pub extracting_index: Option<usize>,
    pub cancelled: bool,
    pub precision_mode: bool,
    pub auto_split_sheets: bool,
    pub pending_ai_sheets: VecDeque<(String, DynamicImage)>,
    pub active_ai_sheet_label: Option<String>,
    pub total_ai_sheets_enqueued: usize,
    pub completed_ai_sheets: usize,
    pub sheet_preview: Option<DynamicImage>,
    pub show_sheet_preview: bool,
    pub last_split_notice: Option<String>,
}

impl BatchModalState {
    pub fn new(job_id: u64, precision_mode: bool) -> Self {
        Self {
            job_id,
            items: Vec::new(),
            selected_index: 0,
            extracting_index: None,
            cancelled: false,
            precision_mode,
            auto_split_sheets: true,
            pending_ai_sheets: VecDeque::new(),
            active_ai_sheet_label: None,
            total_ai_sheets_enqueued: 0,
            completed_ai_sheets: 0,
            sheet_preview: None,
            show_sheet_preview: false,
            last_split_notice: None,
        }
    }

    /// Returns `true` when either a single-card OCR job or an AI sheet precision split is active.
    pub fn is_busy(&self) -> bool {
        self.extracting_index.is_some() || self.active_ai_sheet_label.is_some()
    }

    /// Enqueues one or more pages of a scanned document into the AI precision sheet queue.
    pub fn enqueue_ai_sheet_pages(&mut self, label: &str, pages: Vec<DynamicImage>) -> usize {
        let multi = pages.len() > 1;
        let mut added = 0usize;
        for (p_idx, img) in pages.into_iter().enumerate() {
            let page_label = if multi {
                format!("{label} (p{})", p_idx + 1)
            } else {
                label.to_string()
            };
            self.pending_ai_sheets.push_back((page_label, img));
            self.total_ai_sheets_enqueued += 1;
            added += 1;
        }
        added
    }

    /// Loads image/PDF paths into either the AI precision sheet queue or the local queue.
    /// Returns `(ai_sheets_added, local_items_added)`.
    pub fn enqueue_paths(
        &mut self,
        paths: Vec<PathBuf>,
        force_split: bool,
        force_ai_sheet: bool,
    ) -> (usize, usize) {
        let use_ai_sheet =
            force_ai_sheet || (self.precision_mode && (self.auto_split_sheets || force_split));
        if use_ai_sheet {
            let mut ai_added = 0usize;
            for path in paths {
                if !is_supported_image(&path) {
                    continue;
                }
                let file_name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.display().to_string());
                if let Ok(pages) = veridex_vision::load_document_pages(&path) {
                    ai_added += self.enqueue_ai_sheet_pages(&file_name, pages);
                }
            }
            return (ai_added, 0);
        }
        let local_added = self.add_paths(paths, force_split);
        (0, local_added)
    }

    /// Pops the next queued AI precision sheet if no AI sheet request is currently running.
    pub fn next_ai_sheet_dispatch(&mut self) -> Option<(String, DynamicImage)> {
        if self.cancelled || self.active_ai_sheet_label.is_some() {
            return None;
        }
        let (label, img) = self.pending_ai_sheets.pop_front()?;
        self.active_ai_sheet_label = Some(label.clone());
        let cur = self.completed_ai_sheets + 1;
        let tot = self.total_ai_sheets_enqueued.max(cur);
        self.last_split_notice = Some(format!("AI 정밀 분할·추출 중 (시트 {cur}/{tot}): {label}"));
        Some((label, img))
    }

    /// Marks the active AI sheet call as succeeded and populates its extracted cards.
    pub fn finish_ai_sheet_ok(
        &mut self,
        label: &str,
        source_image: &DynamicImage,
        res: SheetAiExtractionResult,
    ) -> usize {
        self.active_ai_sheet_label = None;
        self.completed_ai_sheets += 1;
        let count = self.apply_ai_sheet_result(label, source_image, res);
        self.last_split_notice = Some(format!(
            "AI 정밀 시트 완료 ({}/{}) · '{label}'에서 {count}장 추출됨",
            self.completed_ai_sheets,
            self.total_ai_sheets_enqueued.max(self.completed_ai_sheets)
        ));
        count
    }

    /// Marks the active AI sheet call as failed/empty and falls back to local sheet splitting.
    pub fn finish_ai_sheet_fallback(&mut self, label: &str, source_image: DynamicImage) {
        self.active_ai_sheet_label = None;
        self.completed_ai_sheets += 1;
        self.add_sheet_image(label, source_image);
    }

    /// Cancels active and pending AI sheet or local extraction jobs.
    pub fn cancel_all(&mut self) {
        self.cancelled = true;
        self.pending_ai_sheets.clear();
        self.active_ai_sheet_label = None;
        self.extracting_index = None;
        for item in &mut self.items {
            if item.status == BatchItemStatus::Extracting {
                item.status = BatchItemStatus::Pending;
            }
        }
    }

    /// Loads image paths into the local batch queue. When `auto_split_sheets` is enabled,
    /// multi-card flatbed scans (up to `MAX_CARDS_PER_SHEET` = 12 per image) are auto-split.
    pub fn add_paths(&mut self, paths: Vec<PathBuf>, force_split: bool) -> usize {
        let mut added = 0usize;
        for path in paths {
            if !is_supported_image(&path) {
                continue;
            }
            let file_name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string());

            let is_pdf = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"));

            if self.auto_split_sheets || force_split || is_pdf {
                if let Ok(pages) = veridex_vision::load_document_pages(&path) {
                    let multi = pages.len() > 1;
                    for (p_idx, img) in pages.into_iter().enumerate() {
                        let page_label = if multi {
                            format!("{file_name} (p{})", p_idx + 1)
                        } else {
                            file_name.clone()
                        };
                        let count = if self.auto_split_sheets || force_split {
                            self.add_sheet_image(&page_label, img)
                        } else {
                            self.items.push(BatchItem {
                                file_name: page_label,
                                path: None,
                                source_image: Some(img),
                                status: BatchItemStatus::Pending,
                                draft: None,
                            });
                            1
                        };
                        added += count;
                    }
                    continue;
                }
            }

            if self.items.iter().any(|i| i.path.as_ref() == Some(&path)) {
                continue;
            }
            self.items.push(BatchItem {
                file_name,
                path: Some(path),
                source_image: None,
                status: BatchItemStatus::Pending,
                draft: None,
            });
            added += 1;
        }
        added
    }

    /// Detects up to 12 business cards in a single scan image and enqueues each rectified card.
    pub fn add_sheet_image(&mut self, label: &str, image: DynamicImage) -> usize {
        let res = detect_sheet_cards(&image, MAX_CARDS_PER_SHEET);
        if res.cards.len() >= 2 {
            let count = res.cards.len();
            self.sheet_preview = Some(render_sheet_preview(&image, &res.cards));
            self.show_sheet_preview = false;
            self.last_split_notice = Some(format!(
                "'{label}'에서 명함 {count}장을 자동 분리했습니다 (최대 {MAX_CARDS_PER_SHEET}장)."
            ));
            for card in res.cards {
                self.items.push(BatchItem {
                    file_name: format!("{label} #{:02}", card.index),
                    path: None,
                    source_image: Some(card.image),
                    status: BatchItemStatus::Pending,
                    draft: None,
                });
            }
            return count;
        }

        // Single card image — enqueue directly without false splitting
        self.items.push(BatchItem {
            file_name: label.to_string(),
            path: None,
            source_image: Some(image),
            status: BatchItemStatus::Pending,
            draft: None,
        });
        1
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
            if let Some(in_mem) = self.items[idx].source_image.clone() {
                self.items[idx].status = BatchItemStatus::Extracting;
                self.extracting_index = Some(idx);
                return Some((idx, in_mem));
            }
            if let Some(ref path) = self.items[idx].path {
                match veridex_vision::load_image_file(path) {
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
            } else {
                self.items[idx].status = BatchItemStatus::Failed("이미지 데이터 없음".into());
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
        draft.front_image_dirty = true;
        draft.apply_extracted_profile(res.profile);
        draft.visual_theme = res.visual_theme;
        draft.logo_dirty = res.logo.is_some();
        draft.extracted_logo = res.logo;
        draft.portrait_dirty = res.portrait.is_some();
        draft.extracted_portrait = res.portrait;
        draft.extracted_background = Some(res.background);
        draft.logo_bbox = res.logo_bbox.map(|r| r.to_bbox());
        draft.portrait_bbox = res.portrait_bbox.map(|r| r.to_bbox());

        item.draft = Some(draft);
        item.status = BatchItemStatus::Ready;
    }

    /// Populates already-extracted cards from a single full-sheet AI Vision response.
    pub fn apply_ai_sheet_result(
        &mut self,
        label: &str,
        source_image: &DynamicImage,
        res: SheetAiExtractionResult,
    ) -> usize {
        let preview_cards: Vec<DetectedSheetCard> = res
            .cards
            .iter()
            .map(|c| {
                let x0 = c.bounds[0] * source_image.width() as f32;
                let y0 = c.bounds[1] * source_image.height() as f32;
                let x1 = (c.bounds[0] + c.bounds[2]) * source_image.width() as f32;
                let y1 = (c.bounds[1] + c.bounds[3]) * source_image.height() as f32;
                DetectedSheetCard {
                    index: c.index,
                    quad: [
                        Point2f::new(x0, y0),
                        Point2f::new(x1, y0),
                        Point2f::new(x1, y1),
                        Point2f::new(x0, y1),
                    ],
                    bounds: c.bounds,
                    confidence: 1.0,
                    image: c.extraction.rectified_image.clone(),
                }
            })
            .collect();
        self.sheet_preview = Some(render_sheet_preview(source_image, &preview_cards));
        self.show_sheet_preview = false;

        let count = res.cards.len();
        self.last_split_notice = Some(format!(
            "'{label}'에서 Gemini Helium AI로 명함 {count}장을 한 번에 분할·추출했습니다."
        ));
        let start_idx = self.items.len();
        for card in res.cards {
            let item = BatchItem {
                file_name: format!("{label} #{:02}", card.index),
                path: None,
                source_image: Some(card.extraction.rectified_image.clone()),
                status: BatchItemStatus::Pending,
                draft: None,
            };
            let idx = self.items.len();
            self.items.push(item);
            let _ = NormRect::default();
            self.apply_extraction_result(idx, card.extraction);
        }
        if count > 0 {
            self.selected_index = start_idx;
        }
        count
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

        let (default_pos, default_size) = responsive_window_rect(ctx, 1220.0, 800.0);
        egui::Window::new("명함 일괄 등록 및 순차 검수")
            .id(egui::Id::new("veridex_batch_modal"))
            .collapsible(false)
            .resizable(true)
            .movable(true)
            .default_pos(default_pos)
            .default_size(default_size)
            .min_size([780.0, 520.0])
            .constrain_to(ctx.screen_rect())
            .open(&mut keep_open)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let ai_sheet_btn = egui::Button::new(
                        RichText::new("AI 시트 정밀 분할 (Helium)...")
                            .family(bold_family())
                            .color(Color32::WHITE),
                    )
                    .fill(p.accent_navy);
                    if ui
                        .add(ai_sheet_btn)
                        .on_hover_text(
                            "Google Gemini Helium API로 여러 스캔 시트·다중 페이지 PDF(시트당 최대 12장)를 순차 정밀 분할·회전·추출합니다 (오류 시 로컬 분할로 자동 폴백)",
                        )
                        .clicked()
                    {
                        if let Some(files) = rfd::FileDialog::new()
                            .set_title("AI 정밀 분할할 다중 명함 스캔 시트/PDF 선택 (복수 선택 가능)")
                            .add_filter(
                                "이미지 및 PDF",
                                &["png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff", "pdf"],
                            )
                            .pick_files()
                        {
                            self.cancelled = false;
                            let (ai_added, _) = self.enqueue_paths(files, true, true);
                            if ai_added > 0 {
                                if let Some((label, img)) = self.next_ai_sheet_dispatch() {
                                    action = BatchAction::StartAiSheetSplit {
                                        job_id: self.job_id,
                                        label,
                                        image: Box::new(img),
                                    };
                                }
                            }
                        }
                    }
                    let sheet_btn = egui::Button::new(
                        RichText::new("로컬 시트 분할 (최대 12장)...")
                            .family(bold_family())
                            .color(p.text_primary),
                    );
                    if ui
                        .add(sheet_btn)
                        .on_hover_text(
                            "정밀 모드와 무관하게 로컬 오프라인 엔진으로 스캔 시트(최대 12장)를 즉시 분할합니다",
                        )
                        .clicked()
                    {
                        if let Some(files) = rfd::FileDialog::new()
                            .set_title("다중 명함 스캔 시트 선택 (최대 12장 자동 분할)")
                            .add_filter(
                                "이미지 및 PDF",
                                &["png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff", "pdf"],
                            )
                            .pick_files()
                        {
                            self.cancelled = false;
                            self.add_paths(files, true);
                            if let Some((idx, img)) = self.next_pending_dispatch() {
                                action = BatchAction::StartExtraction {
                                    job_id: self.job_id,
                                    index: idx,
                                    image: Box::new(img),
                                };
                            }
                        }
                    }
                    if ui.button("이미지/PDF 여러 장...").clicked() {
                        if let Some(files) = rfd::FileDialog::new()
                            .set_title("일괄 등록할 명함 이미지 또는 PDF 선택")
                            .add_filter(
                                "이미지 및 PDF",
                                &["png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff", "pdf"],
                            )
                            .pick_files()
                        {
                            self.cancelled = false;
                            let (ai_added, _) = self.enqueue_paths(files, false, false);
                            if ai_added > 0 {
                                if let Some((label, img)) = self.next_ai_sheet_dispatch() {
                                    action = BatchAction::StartAiSheetSplit {
                                        job_id: self.job_id,
                                        label,
                                        image: Box::new(img),
                                    };
                                }
                            } else if let Some((idx, img)) = self.next_pending_dispatch() {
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
                            let (ai_added, _) = self.enqueue_paths(files, false, false);
                            if ai_added > 0 {
                                if let Some((label, img)) = self.next_ai_sheet_dispatch() {
                                    action = BatchAction::StartAiSheetSplit {
                                        job_id: self.job_id,
                                        label,
                                        image: Box::new(img),
                                    };
                                }
                            } else if let Some((idx, img)) = self.next_pending_dispatch() {
                                action = BatchAction::StartExtraction {
                                    job_id: self.job_id,
                                    index: idx,
                                    image: Box::new(img),
                                };
                            }
                        }
                    }

                    if self.sheet_preview.is_some() {
                        ui.toggle_value(&mut self.show_sheet_preview, "시트 분할 영역 보기");
                    }

                    if self.is_busy()
                        && ui
                            .button(RichText::new("추출 취소").color(p.danger))
                            .clicked()
                    {
                        self.cancel_all();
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

                ui.horizontal_wrapped(|ui| {
                    let prec_resp = ui
                        .checkbox(
                            &mut self.precision_mode,
                            RichText::new("일괄 처리 정밀 모드 (AI 시트 정밀 분할·추출)")
                                .family(bold_family())
                                .size(12.0),
                        )
                        .on_hover_text(
                            "활성화 시 여러 파일·폴더·다중 페이지 PDF·드래그 앤 드롭을 Google Gemini Helium AI 정밀 분할·추출로 순차 처리합니다 (API 키 미등록/오류 시 로컬 모드로 자동 폴백)",
                        );
                    if prec_resp.changed() {
                        action = BatchAction::SetPrecisionMode(self.precision_mode);
                    }
                    if self.precision_mode {
                        egui::Frame::new()
                            .fill(p.important_bg)
                            .stroke(Stroke::new(1.0_f32, p.accent_gold))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(Margin::symmetric(8, 2))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new("정밀 모드 ON · AI 우선 + 로컬 자동 폴백")
                                        .family(bold_family())
                                        .size(10.5)
                                        .color(p.important_border),
                                );
                            });
                    }
                    ui.separator();
                    ui.checkbox(
                        &mut self.auto_split_sheets,
                        "다중 명함 시트 자동 분할 (1장당 최대 12장)",
                    );
                });
                if let Some(ref notice) = self.last_split_notice {
                    ui.label(RichText::new(format!("• {notice}")).size(11.5).color(p.success));
                }

                if self.show_sheet_preview {
                    if let Some(ref prev) = self.sheet_preview {
                        let pkey = format!("batch::{}::sheet_preview", self.job_id);
                        let tex = textures
                            .get(&pkey)
                            .unwrap_or_else(|| textures.put_image(ctx, &pkey, prev));
                        egui::Frame::new()
                            .fill(p.surface_elevated)
                            .stroke(Stroke::new(1.0_f32, p.border))
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(Margin::same(8))
                            .show(ui, |ui| {
                                ui.vertical_centered(|ui| {
                                    ui.add(
                                        egui::Image::new(&tex)
                                            .max_size(egui::vec2(680.0, 260.0))
                                            .corner_radius(CornerRadius::same(4)),
                                    );
                                });
                            });
                        ui.add_space(6.0);
                    }
                }

                ui.add_space(6.0);
                let total = self.items.len();
                let done = self.completed_count();
                let (progress, bar_text) = if let Some(ref active_sheet) =
                    self.active_ai_sheet_label
                {
                    let stot = self.total_ai_sheets_enqueued.max(1);
                    let scur = (self.completed_ai_sheets + 1).min(stot);
                    let p_val = self.completed_ai_sheets as f32 / stot as f32;
                    (
                        p_val,
                        format!(
                            "AI 정밀 분할·추출 중 (시트 {scur}/{stot}): {active_sheet} — 추출된 명함 {total}건"
                        ),
                    )
                } else {
                    let p_val = if total == 0 {
                        0.0_f32
                    } else {
                        done as f32 / total as f32
                    };
                    let txt = if let Some(ex_idx) = self.extracting_index {
                        let cur = self
                            .items
                            .get(ex_idx)
                            .map(|i| i.file_name.as_str())
                            .unwrap_or("");
                        format!("추출 중 ({done}/{total}): {cur}")
                    } else if total == 0 {
                        if self.precision_mode {
                            "파일 또는 폴더를 선택하면 AI 정밀 모드로 일괄 분할·추출합니다."
                                .to_string()
                        } else {
                            "이미지 파일 또는 폴더를 선택하여 일괄 등록을 시작하세요.".to_string()
                        }
                    } else {
                        format!("진행률: {done} / {total}건 완료")
                    };
                    (p_val, txt)
                };
                if self.active_ai_sheet_label.is_some() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.add(egui::ProgressBar::new(progress).text(bar_text));
                    });
                } else {
                    ui.add(egui::ProgressBar::new(progress).text(bar_text));
                }
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(6.0);

                if self.items.is_empty() {
                    ui.vertical_centered(|ui| {
                        ui.add_space(80.0);
                        if self.active_ai_sheet_label.is_some() {
                            ui.spinner();
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new(
                                    "Google Gemini Helium 정밀 모드로 스캔 시트를 분석하는 중입니다...",
                                )
                                .family(bold_family())
                                .size(14.0)
                                .color(p.accent_navy),
                            );
                        } else {
                            ui.label(
                                RichText::new("등록할 명함 사진이 없습니다.")
                                    .family(bold_family())
                                    .size(15.0)
                                    .color(p.text_secondary),
                            );
                        }
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("지원 형식: PNG, JPG, JPEG, WEBP, BMP, TIF, TIFF, PDF")
                                .size(12.0)
                                .color(p.text_muted),
                        );
                    });
                    return;
                }

                let footer_reserve = 52.0_f32;
                let body_h = (ui.available_height() - footer_reserve).max(180.0);
                let total_w = ui.available_width();
                let queue_w = (total_w * 0.25).clamp(220.0, 290.0);
                let right_w = (total_w - queue_w - 22.0).max(320.0);
                let idx = self.selected_index.min(self.items.len() - 1);
                let job_id = self.job_id;
                let item_file = self.items[idx].file_name.clone();
                let item_status = self.items[idx].status.clone();

                ui.allocate_ui_with_layout(
                    Vec2::new(total_w, body_h),
                    egui::Layout::left_to_right(egui::Align::TOP),
                    |ui| {
                        // Left queue list
                        ui.allocate_ui_with_layout(
                            Vec2::new(queue_w, body_h),
                            egui::Layout::top_down(egui::Align::LEFT),
                            |ui| {
                                ScrollArea::vertical()
                                    .id_salt("batch_queue_scroll")
                                    .auto_shrink([false, false])
                                    .show(ui, |ui| {
                                        for i in 0..self.items.len() {
                                            let selected = i == self.selected_index;
                                            let (name, status_label, status_color) = {
                                                let it = &self.items[i];
                                                let sub = it
                                                    .draft
                                                    .as_ref()
                                                    .map(|d| format!("{} · {}", d.name, d.company))
                                                    .filter(|s| s.trim() != "·")
                                                    .unwrap_or_else(|| it.file_name.clone());
                                                (
                                                    sub,
                                                    it.status.label_ko().to_string(),
                                                    it.status.color(p),
                                                )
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
                                                            RichText::new(format!(
                                                                "{:02}. {name}",
                                                                i + 1
                                                            ))
                                                            .family(bold_family())
                                                            .size(12.0)
                                                            .color(p.text_primary),
                                                        );
                                                        ui.with_layout(
                                                            egui::Layout::right_to_left(
                                                                egui::Align::Center,
                                                            ),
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
                                                self.selected_index = i;
                                            }
                                            ui.add_space(4.0);
                                        }
                                    });
                            },
                        );

                        ui.separator();

                        // Right sequential review editor (large readable preview + expanded fields)
                        ui.allocate_ui_with_layout(
                            Vec2::new(right_w, body_h),
                            egui::Layout::top_down(egui::Align::LEFT),
                            |ui| {
                                ScrollArea::vertical()
                                    .id_salt("batch_review_scroll")
                                    .auto_shrink([false, false])
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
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
                                            if let Some(ref d) = self.items[idx].draft {
                                                if d.front_image.is_some() || d.back_image.is_some()
                                                {
                                                    ui.with_layout(
                                                        egui::Layout::right_to_left(
                                                            egui::Align::Center,
                                                        ),
                                                        |ui| {
                                                            if ui
                                                                .small_button("큰 창으로 확대 보기")
                                                                .clicked()
                                                            {
                                                                action =
                                                                    BatchAction::PreviewImage {
                                                                        title: item_file.clone(),
                                                                        front: d
                                                                            .front_image
                                                                            .clone()
                                                                            .map(Box::new),
                                                                        back: d
                                                                            .back_image
                                                                            .clone()
                                                                            .map(Box::new),
                                                                        side: CardSide::Front,
                                                                    };
                                                            }
                                                        },
                                                    );
                                                }
                                            }
                                        });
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
                                        let preview_w = (ui.available_width() - 12.0).max(280.0);
                                        if let Some(ref front) = draft.front_image {
                                            let key = format!("batch::{job_id}::{idx}::front");
                                            let tex = textures.get(&key).unwrap_or_else(|| {
                                                textures.put_image(ctx, &key, front)
                                            });
                                            let resp = ui.add(
                                                egui::Image::new(&tex)
                                                    .max_size(egui::vec2(preview_w, 340.0))
                                                    .corner_radius(CornerRadius::same(8))
                                                    .sense(egui::Sense::click()),
                                            );
                                            if resp
                                                .on_hover_text("클릭하면 큰 창으로 확대합니다")
                                                .clicked()
                                            {
                                                action = BatchAction::PreviewImage {
                                                    title: item_file.clone(),
                                                    front: draft.front_image.clone().map(Box::new),
                                                    back: draft.back_image.clone().map(Box::new),
                                                    side: CardSide::Front,
                                                };
                                            }
                                        }
                                        if draft.back_image.is_some()
                                            || draft.extracted_logo.is_some()
                                        {
                                            ui.add_space(6.0);
                                            ui.horizontal_wrapped(|ui| {
                                                if let Some(ref back) = draft.back_image {
                                                    let bkey =
                                                        format!("batch::{job_id}::{idx}::back");
                                                    let btex =
                                                        textures.get(&bkey).unwrap_or_else(|| {
                                                            textures.put_image(ctx, &bkey, back)
                                                        });
                                                    ui.vertical(|ui| {
                                                        ui.label(
                                                            RichText::new("뒷면 원본")
                                                                .size(10.5)
                                                                .color(p.success),
                                                        );
                                                        let resp = ui.add(
                                                            egui::Image::new(&btex)
                                                                .max_size(egui::vec2(
                                                                    preview_w.min(480.0),
                                                                    240.0,
                                                                ))
                                                                .corner_radius(CornerRadius::same(
                                                                    6,
                                                                ))
                                                                .sense(egui::Sense::click()),
                                                        );
                                                        if resp.clicked() {
                                                            action = BatchAction::PreviewImage {
                                                                title: item_file.clone(),
                                                                front: draft
                                                                    .front_image
                                                                    .clone()
                                                                    .map(Box::new),
                                                                back: draft
                                                                    .back_image
                                                                    .clone()
                                                                    .map(Box::new),
                                                                side: CardSide::Back,
                                                            };
                                                        }
                                                    });
                                                }
                                                if let Some(ref logo) = draft.extracted_logo {
                                                    let key =
                                                        format!("batch::{job_id}::{idx}::logo");
                                                    let tex =
                                                        textures.get(&key).unwrap_or_else(|| {
                                                            textures.put_image(ctx, &key, logo)
                                                        });
                                                    ui.vertical(|ui| {
                                                        ui.label(
                                                            RichText::new("추출 로고")
                                                                .size(10.5)
                                                                .color(p.text_muted),
                                                        );
                                                        ui.add(
                                                            egui::Image::new(&tex)
                                                                .max_size(egui::vec2(140.0, 84.0))
                                                                .corner_radius(CornerRadius::same(
                                                                    4,
                                                                )),
                                                        );
                                                    });
                                                }
                                            });
                                        }

                                        ui.add_space(10.0);
                                        let field_w = (ui.available_width() - 115.0).max(200.0);
                                        egui::Grid::new("batch_edit_grid")
                                            .num_columns(2)
                                            .spacing([10.0, 6.0])
                                            .show(ui, |ui| {
                                                edit_row(ui, "성명", &mut draft.name, field_w);
                                                edit_row(
                                                    ui,
                                                    "한자 성명",
                                                    &mut draft.name_hanja,
                                                    field_w,
                                                );
                                                edit_row(
                                                    ui,
                                                    "영문 성명",
                                                    &mut draft.name_sub,
                                                    field_w,
                                                );
                                                edit_row(
                                                    ui,
                                                    "회사/기관명",
                                                    &mut draft.company,
                                                    field_w,
                                                );
                                                edit_row(
                                                    ui,
                                                    "부서명",
                                                    &mut draft.department,
                                                    field_w,
                                                );
                                                edit_row(ui, "직책", &mut draft.title, field_w);
                                                if draft.mobiles.is_empty() {
                                                    draft.mobiles.push(String::new());
                                                }
                                                edit_row(
                                                    ui,
                                                    "휴대폰",
                                                    &mut draft.mobiles[0],
                                                    field_w,
                                                );
                                                if draft.phones.is_empty() {
                                                    draft.phones.push(String::new());
                                                }
                                                edit_row(
                                                    ui,
                                                    "유선전화",
                                                    &mut draft.phones[0],
                                                    field_w,
                                                );
                                                if draft.direct_phones.is_empty() {
                                                    draft.direct_phones.push(String::new());
                                                }
                                                edit_row(
                                                    ui,
                                                    "직통전화",
                                                    &mut draft.direct_phones[0],
                                                    field_w,
                                                );
                                                if draft.faxes.is_empty() {
                                                    draft.faxes.push(String::new());
                                                }
                                                edit_row(ui, "팩스", &mut draft.faxes[0], field_w);
                                                if draft.emails.is_empty() {
                                                    draft.emails.push(String::new());
                                                }
                                                edit_row(
                                                    ui,
                                                    "이메일",
                                                    &mut draft.emails[0],
                                                    field_w,
                                                );
                                                edit_row(
                                                    ui,
                                                    "우편번호",
                                                    &mut draft.postal_code,
                                                    field_w,
                                                );
                                                if draft.addresses.is_empty() {
                                                    draft.addresses.push(String::new());
                                                }
                                                edit_row(
                                                    ui,
                                                    "주소",
                                                    &mut draft.addresses[0],
                                                    field_w,
                                                );
                                                if draft.websites.is_empty() {
                                                    draft.websites.push(String::new());
                                                }
                                                edit_row(
                                                    ui,
                                                    "웹사이트",
                                                    &mut draft.websites[0],
                                                    field_w,
                                                );
                                                edit_row(
                                                    ui,
                                                    "슬로건",
                                                    &mut draft.slogan,
                                                    field_w,
                                                );
                                            });
                                        if !draft.credentials.is_empty()
                                            || !draft.secondary_affiliations.is_empty()
                                            || !draft.sns_links.is_empty()
                                            || !draft.business_areas.is_empty()
                                            || !draft.career_history.is_empty()
                                            || !draft.certifications.is_empty()
                                        {
                                            ui.add_space(6.0);
                                            egui::Frame::new()
                                                .fill(p.surface_elevated)
                                                .stroke(Stroke::new(1.0_f32, p.border_subtle))
                                                .corner_radius(CornerRadius::same(6))
                                                .inner_margin(Margin::symmetric(10, 6))
                                                .show(ui, |ui| {
                                                    ui.set_min_width(ui.available_width());
                                                    if !draft.credentials.is_empty() {
                                                        ui.label(
                                                            RichText::new(format!(
                                                                "학위·자격: {}",
                                                                draft.credentials.join(", ")
                                                            ))
                                                            .size(11.5),
                                                        );
                                                    }
                                                    if !draft.secondary_affiliations.is_empty() {
                                                        ui.label(
                                                            RichText::new(format!(
                                                                "겸임소속: {}",
                                                                draft
                                                                    .secondary_affiliations
                                                                    .join(" / ")
                                                            ))
                                                            .size(11.5),
                                                        );
                                                    }
                                                    if !draft.sns_links.is_empty() {
                                                        ui.label(
                                                            RichText::new(format!(
                                                                "SNS/채널: {}",
                                                                draft.sns_links.join(", ")
                                                            ))
                                                            .size(11.5),
                                                        );
                                                    }
                                                    if !draft.business_areas.is_empty() {
                                                        ui.label(
                                                            RichText::new(format!(
                                                                "주요업무: {}",
                                                                draft.business_areas.join(", ")
                                                            ))
                                                            .size(11.5),
                                                        );
                                                    }
                                                    if !draft.career_history.is_empty() {
                                                        ui.label(
                                                            RichText::new(format!(
                                                                "주요경력: {}건 추출됨 (저장 후 편집에서 상세 확인)",
                                                                draft.career_history.len()
                                                            ))
                                                            .size(11.5),
                                                        );
                                                    }
                                                    if !draft.certifications.is_empty() {
                                                        ui.label(
                                                            RichText::new(format!(
                                                                "인증·지정: {}",
                                                                draft.certifications.join(", ")
                                                            ))
                                                            .size(11.5),
                                                        );
                                                    }
                                                });
                                        }
                                    });
                            },
                        );
                    },
                );

                ui.add_space(6.0);
                ui.separator();
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(idx > 0, egui::Button::new("◀ 이전"))
                        .clicked()
                    {
                        self.selected_index = idx.saturating_sub(1);
                    }
                    let can_rotate = self.extracting_index.is_none()
                        && self.items[idx]
                            .draft
                            .as_ref()
                            .and_then(|d| d.front_image.as_ref())
                            .is_some();
                    if ui
                        .add_enabled(can_rotate, egui::Button::new("↻ 90° 회전 후 재추출"))
                        .on_hover_text("방향이 돌아간 명함을 90° 시계방향 회전하고 다시 OCR 추출합니다")
                        .clicked()
                    {
                        if let Some(front) = self.items[idx]
                            .draft
                            .as_ref()
                            .and_then(|d| d.front_image.clone())
                        {
                            let rotated = rotate_90(&front, 1);
                            self.items[idx].source_image = Some(rotated.clone());
                            self.items[idx].status = BatchItemStatus::Extracting;
                            self.extracting_index = Some(idx);
                            action = BatchAction::RotateAndReextract {
                                job_id: self.job_id,
                                index: idx,
                                image: Box::new(rotated),
                            };
                        }
                    }
                    let can_skip = self.items[idx].status == BatchItemStatus::Ready;
                    if ui
                        .add_enabled(can_skip, egui::Button::new("뒷면 사진 추가..."))
                        .on_hover_text("이 명함의 뒷면 원본 이미지를 함께 저장합니다")
                        .clicked()
                    {
                        if let Some(back_img) =
                            crate::form_modal::pick_image_file("명함 뒷면 이미지/PDF 선택")
                        {
                            if let Some(ref mut d) = self.items[idx].draft {
                                d.back_image = Some(back_img);
                                d.back_image_dirty = true;
                                textures.remove(&format!("batch::{job_id}::{idx}::back"));
                            }
                        }
                    }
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

        if !keep_open {
            return BatchAction::Close;
        }
        action
    }
}

fn edit_row(ui: &mut egui::Ui, label: &str, value: &mut String, width: f32) {
    ui.label(RichText::new(label).family(bold_family()).size(12.0));
    ui.add(egui::TextEdit::singleline(value).desired_width(width));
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
                "png" | "jpg" | "jpeg" | "webp" | "bmp" | "tif" | "tiff" | "pdf"
            )
        })
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn precision_mode_queues_multiple_sheets_and_dispatches_sequentially() {
        let mut modal = BatchModalState::new(1, true);
        let img1 = DynamicImage::new_rgb8(600, 400);
        let img2 = DynamicImage::new_rgb8(600, 400);
        let added = modal.enqueue_ai_sheet_pages("scan.pdf", vec![img1, img2]);
        assert_eq!(added, 2);
        assert_eq!(modal.total_ai_sheets_enqueued, 2);
        assert_eq!(modal.pending_ai_sheets.len(), 2);

        let (lbl1, s1) = modal.next_ai_sheet_dispatch().expect("first sheet");
        assert_eq!(lbl1, "scan.pdf (p1)");
        assert!(modal.is_busy());
        // Cannot dispatch second while first is still active
        assert!(modal.next_ai_sheet_dispatch().is_none());

        modal.finish_ai_sheet_fallback(&lbl1, s1);
        assert_eq!(modal.completed_ai_sheets, 1);
        assert_eq!(modal.items.len(), 1);
        assert!(!modal.is_busy());

        let (lbl2, _) = modal.next_ai_sheet_dispatch().expect("second sheet");
        assert_eq!(lbl2, "scan.pdf (p2)");
        modal.cancel_all();
        assert!(!modal.is_busy());
        assert!(modal.pending_ai_sheets.is_empty());
        assert!(modal.next_ai_sheet_dispatch().is_none());
    }

    #[test]
    fn local_mode_bypasses_ai_sheet_queue() {
        let mut modal = BatchModalState::new(2, false);
        let tmp =
            std::env::temp_dir().join(format!("veridex_batch_test_{}.png", std::process::id()));
        DynamicImage::new_rgb8(400, 240)
            .save(&tmp)
            .expect("save temp png");

        let (ai_added, local_added) = modal.enqueue_paths(vec![tmp.clone()], false, false);
        let _ = std::fs::remove_file(&tmp);

        assert_eq!(ai_added, 0);
        assert_eq!(local_added, 1);
        assert!(modal.pending_ai_sheets.is_empty());
        assert_eq!(modal.items.len(), 1);
    }
}
