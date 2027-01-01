//! Primary VERIDEX desktop application (2-panel Master-Detail executive layout).

use std::path::PathBuf;
use std::time::{Duration, Instant};

use egui::{Color32, CornerRadius, Margin, RichText, ScrollArea, Stroke, Vec2};
use tracing::{info, warn};
use veridex_core::{
    app_version, find_duplicates, merge_duplicate_into, BusinessCard, ColorFamily, DuplicateMatch,
    MemoFieldTag, SearchFilter, SortOrder, SyncDeviceSlot, APP_NAME, APP_SUBTITLE, APP_SUBTITLE_KO,
};
use veridex_sync::{
    delete_file_db_password, delete_secret, has_file_db_password, has_secret,
    load_file_db_password, load_secret, store_file_db_password, store_secret, LightweightFileDb,
    LocalRepository, SearchHit, KEY_AI_API,
};
use veridex_vision::AiProviderConfig;

use crate::async_bus::{AsyncBus, BackgroundCommand, BackgroundEvent};
use crate::batch_modal::{BatchAction, BatchModalState};
use crate::card_visual::{
    hex_to_color32, render_dual_company_inline, render_dual_company_inline_text,
    render_executive_card_header, DEFAULT_GLOBAL_OVERLAY_OPACITY, MAX_OVERLAY_OPACITY,
};
use crate::crop_editor::{CropInspectorAction, CropInspectorState};
use crate::fonts::{bold_family, configure_korean_fonts, extrabold_family};
use crate::form_modal::{
    pick_image_file, render_extra_fields_editor, render_multi_field, CardFormDraft,
};
use crate::memo_panel::{MemoAction, MemoPanelState};
use crate::onboarding::{OnboardingAction, OnboardingState};
use crate::settings_modal::{
    FileDbPasswordMode, SettingsAction, SettingsModalState, SyncMode, SyncSettings,
};
use crate::state::{SyncStatus, ToastKind, ToastQueue};
use crate::textures::{card_asset_key, encode_png, TextureCache};
use crate::theme::{apply_executive_theme, responsive_window_rect, Palette, ThemeMode};
use crate::viewer_modal::{CardSide, OriginalViewerState, ViewerAction};

pub fn resolve_data_dir() -> (PathBuf, bool) {
    let custom_env = std::env::var("VERIDEX_DATA_DIR").ok();
    let portable_env = std::env::var("VERIDEX_PORTABLE")
        .ok()
        .map(|v| {
            let t = v.trim();
            t == "1" || t.eq_ignore_ascii_case("true")
        })
        .unwrap_or(false);
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from));
    resolve_data_dir_with(custom_env.as_deref(), exe_dir.as_deref(), portable_env)
}

pub fn is_portable_mode() -> bool {
    resolve_data_dir().1
}

pub fn resolve_data_dir_with(
    custom_env: Option<&str>,
    exe_dir: Option<&std::path::Path>,
    portable_env: bool,
) -> (PathBuf, bool) {
    if let Some(custom) = custom_env {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            return (PathBuf::from(trimmed), false);
        }
    }
    if let Some(dir) = exe_dir {
        let has_flag = dir.join("portable.flag").exists() || dir.join("veridex.portable").exists();
        if portable_env || has_flag {
            return (dir.join("data"), true);
        }
    }
    if let Some(proj) = directories::ProjectDirs::from("com", "Veridex", "VERIDEX") {
        return (proj.data_local_dir().to_path_buf(), false);
    }
    (PathBuf::from("local_data"), false)
}

struct DbPasswordModalState {
    path: PathBuf,
    mode: FileDbPasswordMode,
    is_existing_encrypted: bool,
    password: String,
    confirm: String,
    error_hint: Option<String>,
}

struct DeviceLimitModalState {
    incoming_device: String,
    existing_devices: Vec<SyncDeviceSlot>,
    selected_victim: String,
}

pub struct VeridexApp {
    repo: LocalRepository,
    async_bus: AsyncBus,
    textures: TextureCache,
    cards: Vec<BusinessCard>,
    sync_devices: Vec<SyncDeviceSlot>,
    selected_card_id: Option<String>,
    search_filter: SearchFilter,
    search_hits: Vec<SearchHit>,
    companies: Vec<String>,
    sort_order: SortOrder,
    theme_mode: ThemeMode,
    toasts: ToastQueue,
    sync_status: SyncStatus,
    form_draft: Option<CardFormDraft>,
    pending_duplicate: Option<(CardFormDraft, Vec<DuplicateMatch>)>,
    focus_search_pending: bool,
    delete_confirm_id: Option<String>,
    viewer: Option<OriginalViewerState>,
    crop_inspector: Option<CropInspectorState>,
    batch_modal: Option<BatchModalState>,
    next_batch_job_id: u64,
    settings_modal: Option<SettingsModalState>,
    db_password_modal: Option<DbPasswordModalState>,
    device_limit_modal: Option<DeviceLimitModalState>,
    onboarding: Option<OnboardingState>,
    memo_panel: MemoPanelState,
    ai_config: AiProviderConfig,
    sync_settings: SyncSettings,
    auto_extract_on_import: bool,
    batch_precision_mode: bool,
    extracting: bool,
    extracting_back: bool,
    syncing: bool,
    last_synced_at: Option<chrono::DateTime<chrono::Local>>,
    compare_original: bool,
    global_overlay_enabled: bool,
    global_overlay_opacity: f32,
    show_foreign_profile: bool,
    is_portable: bool,
    started_at: Instant,
    auto_exit_after: Option<Duration>,
    frames_rendered: u64,
}

impl VeridexApp {
    pub fn new(cc: &eframe::CreationContext<'_>, auto_exit_after: Option<Duration>) -> Self {
        let font_report = configure_korean_fonts(&cc.egui_ctx);
        let (data_dir, is_portable) = resolve_data_dir();
        let repo = LocalRepository::open(&data_dir).expect("failed to initialize local repository");

        let theme_mode = match repo.get_setting("theme_mode").ok().flatten().as_deref() {
            Some("dark") => ThemeMode::Dark,
            _ => ThemeMode::Light,
        };
        let (global_overlay_enabled, global_overlay_opacity) = parse_global_overlay_settings(
            repo.get_setting("global_overlay_enabled")
                .ok()
                .flatten()
                .as_deref(),
            repo.get_setting("global_overlay_opacity")
                .ok()
                .flatten()
                .as_deref(),
        );
        apply_executive_theme(&cc.egui_ctx, theme_mode);

        let async_bus = AsyncBus::new(cc.egui_ctx.clone());
        async_bus.send(BackgroundCommand::Ping);

        let cards = repo.list_cards(SortOrder::UpdatedDesc).unwrap_or_default();
        let sync_devices = repo.list_sync_devices().unwrap_or_default();
        let companies = repo.list_companies().unwrap_or_default();
        let search_hits = cards
            .iter()
            .cloned()
            .map(|card| SearchHit {
                card,
                matched_in_memo: false,
            })
            .collect();
        let selected_card_id = cards.first().map(|c| c.id.clone());
        let dirty_count = repo.dirty_card_count().unwrap_or(0);

        info!(
            version = app_version(),
            data_dir = %data_dir.display(),
            cards = cards.len(),
            regular = ?font_report.regular_source,
            bold = ?font_report.bold_source,
            "VERIDEX initialized"
        );

        let ai_config: AiProviderConfig = repo
            .get_setting("ai_config_json")
            .ok()
            .flatten()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let sync_settings: SyncSettings = repo
            .get_setting("sync_settings_json")
            .ok()
            .flatten()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let auto_extract_on_import = repo
            .get_setting("auto_extract_on_import")
            .ok()
            .flatten()
            .map(|v| v != "false")
            .unwrap_or(true);
        let batch_precision_mode = repo
            .get_setting("batch_precision_mode")
            .ok()
            .flatten()
            .map(|v| v == "true")
            .unwrap_or(ai_config.mode == veridex_vision::ExtractionMode::AiWithLocalFallback);

        let initial_sync_status = if sync_settings.mode == SyncMode::Disabled {
            SyncStatus::LocalOnly { dirty_count }
        } else {
            SyncStatus::Pending { dirty_count }
        };

        let onboarding_completed = repo
            .get_setting("onboarding_completed")
            .ok()
            .flatten()
            .map(|v| v == "true")
            .unwrap_or(false);
        let onboarding = if !onboarding_completed && auto_exit_after.is_none() && cards.is_empty() {
            Some(OnboardingState::new(ai_config.mode))
        } else {
            None
        };

        Self {
            repo,
            async_bus,
            textures: TextureCache::default(),
            cards,
            sync_devices,
            selected_card_id,
            search_filter: SearchFilter::default(),
            search_hits,
            companies,
            sort_order: SortOrder::UpdatedDesc,
            theme_mode,
            toasts: ToastQueue::new(),
            sync_status: initial_sync_status,
            form_draft: None,
            pending_duplicate: None,
            focus_search_pending: false,
            delete_confirm_id: None,
            viewer: None,
            crop_inspector: None,
            batch_modal: None,
            next_batch_job_id: 1,
            settings_modal: None,
            db_password_modal: None,
            device_limit_modal: None,
            onboarding,
            memo_panel: MemoPanelState::default(),
            ai_config,
            sync_settings,
            auto_extract_on_import,
            batch_precision_mode,
            extracting: false,
            extracting_back: false,
            syncing: false,
            last_synced_at: None,
            compare_original: false,
            global_overlay_enabled,
            global_overlay_opacity,
            show_foreign_profile: false,
            is_portable,
            started_at: Instant::now(),
            auto_exit_after,
            frames_rendered: 0,
        }
    }

    fn reload_cards(&mut self) {
        match self.repo.list_cards(self.sort_order) {
            Ok(list) => {
                self.cards = list;
                self.sync_devices = self.repo.list_sync_devices().unwrap_or_default();
                self.companies = self.repo.list_companies().unwrap_or_default();
                self.refresh_search();
                if let Some(modal) = self.settings_modal.as_mut() {
                    modal.registered_devices = self.sync_devices.clone();
                }
                if let Some(sel) = &self.selected_card_id {
                    if !self.cards.iter().any(|c| &c.id == sel) {
                        self.selected_card_id = self.cards.first().map(|c| c.id.clone());
                    }
                } else {
                    self.selected_card_id = self.cards.first().map(|c| c.id.clone());
                }
                self.refresh_sync_status();
            }
            Err(err) => {
                warn!(error = %err, "Failed to reload cards");
                self.toasts
                    .push(ToastKind::Error, format!("목록 불러오기 실패: {err}"));
            }
        }
    }

    fn refresh_sync_status(&mut self) {
        if self.syncing {
            self.sync_status = SyncStatus::Syncing;
            return;
        }
        let dirty_count = self.repo.dirty_card_count().unwrap_or(0);
        if self.sync_settings.mode == SyncMode::Disabled {
            self.sync_status = SyncStatus::LocalOnly { dirty_count };
        } else if dirty_count > 0 {
            self.sync_status = SyncStatus::Pending { dirty_count };
        } else {
            let label = self
                .last_synced_at
                .map(|dt| dt.format("%H:%M").to_string())
                .unwrap_or_default();
            self.sync_status = SyncStatus::Synced {
                last_synced_label: label,
            };
        }
    }

    fn trigger_sync(&mut self) {
        self.trigger_sync_with_options(None, None);
    }

    fn trigger_sync_with_options(
        &mut self,
        evict_device: Option<String>,
        file_db_password_override: Option<String>,
    ) {
        if self.syncing {
            return;
        }
        if self.sync_settings.mode == SyncMode::Disabled {
            self.toasts.push(
                ToastKind::Info,
                "설정 → 저장 / 동기화 탭에서 폴더, 계정 또는 파일 DB를 먼저 지정하세요.",
            );
            return;
        }
        self.syncing = true;
        self.sync_status = SyncStatus::Syncing;
        self.async_bus.send(BackgroundCommand::SyncNow {
            data_dir: self.repo.data_dir().to_path_buf(),
            sync_settings: self.sync_settings.clone(),
            evict_device,
            file_db_password_override,
        });
    }

    fn refresh_search(&mut self) {
        if let Ok(hits) = self.repo.search_cards(&self.search_filter, self.sort_order) {
            self.search_hits = hits;
        }
    }

    fn open_edit_form(&mut self, card: &BusinessCard) {
        let mut draft = CardFormDraft::from_card(card);
        if let Some(f) = card.assets.original_front.as_deref() {
            draft.front_image = self
                .repo
                .asset_path(&card.id, f)
                .and_then(|p| veridex_vision::load_image_file(&p).ok());
        }
        if let Some(f) = card.assets.original_back.as_deref() {
            draft.back_image = self
                .repo
                .asset_path(&card.id, f)
                .and_then(|p| veridex_vision::load_image_file(&p).ok());
        }
        if let Some(f) = card.assets.logo.as_deref() {
            draft.extracted_logo = self
                .repo
                .asset_path(&card.id, f)
                .and_then(|p| veridex_vision::load_image_file(&p).ok());
        }
        if let Some(f) = card.assets.portrait.as_deref() {
            draft.extracted_portrait = self
                .repo
                .asset_path(&card.id, f)
                .and_then(|p| veridex_vision::load_image_file(&p).ok());
        }
        draft.preview_side = if draft.front_image.is_some() {
            CardSide::Front
        } else {
            CardSide::Back
        };
        draft.preview_fit = true;
        draft.preview_zoom = 1.0;
        self.textures.remove("draft::front");
        self.textures.remove("draft::back");
        self.textures.remove("draft::logo");
        self.textures.remove("draft::portrait");
        self.form_draft = Some(draft);
    }

    fn handle_list_context_action(&mut self, action: ListContextAction) {
        match action {
            ListContextAction::Edit(card) => self.open_edit_form(&card),
            ListContextAction::OpenOriginal(card) => {
                self.open_original_viewer_side(&card, CardSide::Front)
            }
            ListContextAction::CropInspector(card) => self.open_crop_inspector(&card),
            ListContextAction::ReExtractFront(card) => {
                self.open_edit_form(&card);
                let img = self.form_draft.as_ref().and_then(|d| d.front_image.clone());
                if let Some(front) = img {
                    self.trigger_extraction(front);
                } else {
                    self.toasts
                        .push(ToastKind::Warning, "저장된 앞면 원본 이미지가 없습니다.");
                }
            }
            ListContextAction::ReExtractBack(card) => {
                self.open_edit_form(&card);
                let img = self.form_draft.as_ref().and_then(|d| d.back_image.clone());
                if let Some(back) = img {
                    self.trigger_back_extraction(back);
                } else {
                    self.toasts
                        .push(ToastKind::Info, "저장된 뒷면 원본 이미지가 없습니다.");
                }
            }
            ListContextAction::ExportVcard(card) => {
                let default_name = format!("{}.vcf", safe_export_stem(card.profile.display_name()));
                if let Some(path) = rfd::FileDialog::new()
                    .set_title("vCard (.vcf) 추출")
                    .set_file_name(&default_name)
                    .add_filter("vCard", &["vcf"])
                    .save_file()
                {
                    match veridex_sync::export_vcard(std::slice::from_ref(&*card), &path) {
                        Ok(_) => self.toasts.push(
                            ToastKind::Success,
                            format!("vCard 추출 완료: {}", path.display()),
                        ),
                        Err(err) => self
                            .toasts
                            .push(ToastKind::Error, format!("vCard 추출 실패: {err}")),
                    }
                }
            }
            ListContextAction::ExportCsv(card) => {
                let default_name = format!("{}.csv", safe_export_stem(card.profile.display_name()));
                if let Some(path) = rfd::FileDialog::new()
                    .set_title("CSV (.csv) 추출")
                    .set_file_name(&default_name)
                    .add_filter("CSV", &["csv"])
                    .save_file()
                {
                    match veridex_sync::export_csv(std::slice::from_ref(&*card), &path) {
                        Ok(_) => self.toasts.push(
                            ToastKind::Success,
                            format!("CSV 추출 완료: {}", path.display()),
                        ),
                        Err(err) => self
                            .toasts
                            .push(ToastKind::Error, format!("CSV 추출 실패: {err}")),
                    }
                }
            }
            ListContextAction::CopySummary(card) => {
                self.copy_text("명함 연락처", &format_card_clipboard_summary(&card));
            }
            ListContextAction::PrintCard(card) => {
                let short_id = &card.id[..card.id.len().min(12)];
                let tmp_path = std::env::temp_dir().join(format!("veridex_print_{short_id}.html"));
                match veridex_sync::export_printable_card_html(&self.repo, &card, &tmp_path, true) {
                    Ok(()) => {
                        if let Err(err) = open::that(&tmp_path) {
                            self.toasts
                                .push(ToastKind::Error, format!("인쇄 창 열기 실패: {err}"));
                        } else {
                            self.toasts.push(
                                ToastKind::Success,
                                "인쇄 창을 브라우저로 열었습니다. (프린터 출력 또는 PDF 저장 가능)",
                            );
                        }
                    }
                    Err(err) => self
                        .toasts
                        .push(ToastKind::Error, format!("출력 문서 생성 실패: {err}")),
                }
            }
            ListContextAction::SavePrintableHtml(card) => {
                let default_name = format!(
                    "{}_명함.html",
                    safe_export_stem(card.profile.display_name())
                );
                if let Some(path) = rfd::FileDialog::new()
                    .set_title("출력용 명함 문서 저장 (.html)")
                    .set_file_name(&default_name)
                    .add_filter("HTML 문서", &["html"])
                    .save_file()
                {
                    match veridex_sync::export_printable_card_html(&self.repo, &card, &path, false)
                    {
                        Ok(()) => self.toasts.push(
                            ToastKind::Success,
                            format!("출력용 문서 저장 완료: {}", path.display()),
                        ),
                        Err(err) => self
                            .toasts
                            .push(ToastKind::Error, format!("문서 저장 실패: {err}")),
                    }
                }
            }
            ListContextAction::Delete(id) => {
                self.delete_confirm_id = Some(id);
            }
        }
    }

    fn open_crop_inspector(&mut self, card: &BusinessCard) {
        let Some(front_name) = card.assets.original_front.as_deref() else {
            self.toasts
                .push(ToastKind::Info, "보정할 원본 앞면 이미지가 없습니다.");
            return;
        };
        let Some(original) = self
            .repo
            .asset_path(&card.id, front_name)
            .and_then(|p| veridex_vision::load_image_file(&p).ok())
        else {
            self.toasts
                .push(ToastKind::Warning, "원본 이미지를 불러올 수 없습니다.");
            return;
        };
        let logo = card
            .assets
            .logo
            .as_deref()
            .and_then(|f| self.repo.asset_path(&card.id, f))
            .and_then(|p| veridex_vision::load_image_file(&p).ok());
        let portrait = card
            .assets
            .portrait
            .as_deref()
            .and_then(|f| self.repo.asset_path(&card.id, f))
            .and_then(|p| veridex_vision::load_image_file(&p).ok());
        self.crop_inspector = Some(CropInspectorState::open(card, original, logo, portrait));
    }

    fn render_crop_inspector(&mut self, ctx: &egui::Context, p: Palette) {
        let Some(mut inspector) = self.crop_inspector.take() else {
            return;
        };
        match inspector.render(ctx, &mut self.textures, p) {
            CropInspectorAction::None => {
                self.crop_inspector = Some(inspector);
            }
            CropInspectorAction::Close => {}
            CropInspectorAction::Apply(payload) => {
                let crate::crop_editor::CropApplyPayload {
                    card_id,
                    original,
                    logo,
                    portrait,
                    logo_bbox,
                    portrait_bbox,
                    theme,
                } = *payload;
                if let Ok(Some(mut card)) = self.repo.get_card(&card_id) {
                    if let Some(bytes) = encode_png(&original) {
                        if self
                            .repo
                            .save_asset(&card_id, "original.png", &bytes)
                            .is_ok()
                        {
                            card.assets.original_front = Some("original.png".into());
                        }
                    }
                    if let Some(l) = logo {
                        if let Some(bytes) = encode_png(&l) {
                            if self.repo.save_asset(&card_id, "logo.png", &bytes).is_ok() {
                                card.assets.logo = Some("logo.png".into());
                            }
                        }
                    } else {
                        let _ = self.repo.assets().remove_asset(&card_id, "logo.png");
                        card.assets.logo = None;
                    }
                    if let Some(pt) = portrait {
                        if let Some(bytes) = encode_png(&pt) {
                            if self
                                .repo
                                .save_asset(&card_id, "portrait.png", &bytes)
                                .is_ok()
                            {
                                card.assets.portrait = Some("portrait.png".into());
                            }
                        }
                    } else {
                        let _ = self.repo.assets().remove_asset(&card_id, "portrait.png");
                        card.assets.portrait = None;
                    }
                    card.assets.crop_regions.logo_bbox = logo_bbox.map(|r| r.to_bbox());
                    card.assets.crop_regions.portrait_bbox = portrait_bbox.map(|r| r.to_bbox());
                    card.visual_theme = theme;
                    card.visual_theme.refresh_derived();
                    card.touch("pc-windows");
                    let _ = self.repo.upsert_card(&card, true);
                    self.textures.invalidate_card(&card_id);
                    self.reload_cards();
                    self.toasts.push(
                        ToastKind::Success,
                        "로고·사진 및 테마 보정 결과를 저장했습니다.",
                    );
                }
            }
        }
    }

    fn save_form_draft(&mut self, draft: CardFormDraft) {
        self.save_form_draft_internal(draft, true);
    }

    fn save_form_draft_no_dedup(&mut self, draft: CardFormDraft) {
        self.save_form_draft_internal(draft, false);
    }

    fn save_form_draft_internal(&mut self, draft: CardFormDraft, check_duplicates: bool) {
        if !draft.is_valid() {
            self.toasts.push(
                ToastKind::Warning,
                "성명 또는 회사명 중 하나 이상을 입력해 주세요.",
            );
            return;
        }
        let is_new = draft.editing_id.is_none();
        if check_duplicates && is_new {
            let candidate = BusinessCard::new(draft.to_profile());
            let dupes = find_duplicates(&candidate, &self.cards);
            if !dupes.is_empty() {
                self.pending_duplicate = Some((draft, dupes));
                return;
            }
        }
        let mut card = if let Some(ref id) = draft.editing_id {
            match self.repo.get_card(id).ok().flatten() {
                Some(mut existing) => {
                    existing.profile = draft.to_profile();
                    existing.visual_theme = draft.visual_theme.clone();
                    existing.visual_theme.refresh_derived();
                    existing.touch("pc-windows");
                    existing
                }
                None => BusinessCard::new(draft.to_profile()),
            }
        } else {
            let mut c = BusinessCard::new(draft.to_profile());
            c.visual_theme = draft.visual_theme.clone();
            c.visual_theme.refresh_derived();
            c
        };

        if draft.front_image_dirty || is_new {
            if let Some(ref front) = draft.front_image {
                if let Some(bytes) = encode_png(front) {
                    if self
                        .repo
                        .save_asset(&card.id, "original.png", &bytes)
                        .is_ok()
                    {
                        card.assets.original_front = Some("original.png".into());
                    }
                }
            }
        }
        if draft.back_image_dirty || is_new {
            if let Some(ref back) = draft.back_image {
                if let Some(bytes) = encode_png(back) {
                    if self
                        .repo
                        .save_asset(&card.id, "original_back.png", &bytes)
                        .is_ok()
                    {
                        card.assets.original_back = Some("original_back.png".into());
                    }
                }
            }
        }
        if draft.logo_dirty || is_new {
            if let Some(ref logo) = draft.extracted_logo {
                if let Some(bytes) = encode_png(logo) {
                    if self.repo.save_asset(&card.id, "logo.png", &bytes).is_ok() {
                        card.assets.logo = Some("logo.png".into());
                    }
                }
            }
        }
        if draft.portrait_dirty || is_new {
            if let Some(ref portrait) = draft.extracted_portrait {
                if let Some(bytes) = encode_png(portrait) {
                    if self
                        .repo
                        .save_asset(&card.id, "portrait.png", &bytes)
                        .is_ok()
                    {
                        card.assets.portrait = Some("portrait.png".into());
                    }
                }
            }
        }
        card.assets.crop_regions.logo_bbox = draft.logo_bbox;
        card.assets.crop_regions.portrait_bbox = draft.portrait_bbox;

        let card_id = card.id.clone();
        match self.repo.upsert_card(&card, true) {
            Ok(_) => {
                self.textures.invalidate_card(&card_id);
                self.selected_card_id = Some(card_id);
                self.form_draft = None;
                self.reload_cards();
                self.toasts.push(
                    ToastKind::Success,
                    if is_new {
                        "새 명함이 등록되었습니다."
                    } else {
                        "명함 정보가 저장되었습니다."
                    },
                );
            }
            Err(err) => {
                self.toasts
                    .push(ToastKind::Error, format!("저장 실패: {err}"));
            }
        }
    }

    fn trigger_extraction(&mut self, img: image::DynamicImage) {
        if self.extracting {
            return;
        }
        self.extracting = true;
        let api_key = load_secret(KEY_AI_API);
        self.async_bus.send(BackgroundCommand::ExtractCard {
            image: Box::new(img),
            config: self.ai_config.clone(),
            api_key,
        });
        self.toasts
            .push(ToastKind::Info, "OCR 및 로고·사진 추출을 시작했습니다...");
    }

    fn trigger_back_extraction(&mut self, img: image::DynamicImage) {
        if self.extracting_back {
            return;
        }
        self.extracting_back = true;
        let api_key = load_secret(KEY_AI_API);
        self.async_bus.send(BackgroundCommand::ExtractBackCard {
            image: Box::new(img),
            config: self.ai_config.clone(),
            api_key,
        });
        self.toasts.push(
            ToastKind::Info,
            "뒷면 외국어 신상명세 OCR 추출을 시작했습니다...",
        );
    }

    fn process_events(&mut self) {
        for ev in self.async_bus.try_recv_all() {
            match ev {
                BackgroundEvent::Pong => info!("Async worker bus responded to ping"),
                BackgroundEvent::ExtractionDone(res) => {
                    self.extracting = false;
                    let mut draft = self.form_draft.take().unwrap_or_else(CardFormDraft::blank);
                    draft.front_image = Some(res.rectified_image);
                    draft.front_image_dirty = true;
                    draft.preview_side = CardSide::Front;
                    draft.apply_extracted_profile(res.profile);
                    draft.visual_theme = res.visual_theme;
                    draft.logo_dirty = res.logo.is_some();
                    draft.extracted_logo = res.logo;
                    draft.portrait_dirty = res.portrait.is_some();
                    draft.extracted_portrait = res.portrait;
                    draft.logo_bbox = res.logo_bbox.map(|r| r.to_bbox());
                    draft.portrait_bbox = res.portrait_bbox.map(|r| r.to_bbox());
                    self.textures.remove("draft::front");
                    self.textures.remove("draft::logo");
                    self.textures.remove("draft::portrait");
                    self.form_draft = Some(draft);

                    if let Some(notice) = res.fallback_notice {
                        self.toasts.push(ToastKind::Warning, notice);
                    } else if res.used_ai {
                        self.toasts.push(
                            ToastKind::Success,
                            "AI 고정밀 추출(인적사항·로고·사진) 완료!",
                        );
                    } else {
                        self.toasts
                            .push(ToastKind::Success, "로컬 OCR 및 로고·사진 추출 완료!");
                    }
                }
                BackgroundEvent::BackExtractionDone(res) => {
                    self.extracting_back = false;
                    if let Some(mut draft) = self.form_draft.take() {
                        draft.back_image = Some(res.rectified_image);
                        draft.back_image_dirty = true;
                        draft.preview_side = CardSide::Back;
                        draft.foreign =
                            veridex_core::ForeignProfile::from_contact_profile(&res.profile);
                        if draft.name_sub.trim().is_empty() && !draft.foreign.name.is_empty() {
                            draft.name_sub = draft.foreign.name.clone();
                        }
                        if draft.company_sub.trim().is_empty() && !draft.foreign.company.is_empty()
                        {
                            draft.company_sub = draft.foreign.company.clone();
                        }
                        draft.editing_foreign_tab = true;
                        self.textures.remove("draft::back");
                        self.form_draft = Some(draft);
                    }
                    if let Some(notice) = res.fallback_notice {
                        self.toasts.push(ToastKind::Warning, notice);
                    } else {
                        self.toasts.push(
                            ToastKind::Success,
                            "뒷면 원본 저장 및 외국어 신상명세 추출 완료!",
                        );
                    }
                }
                BackgroundEvent::BatchItemDone {
                    job_id,
                    index,
                    result,
                } => {
                    let next_dispatch = if let Some(modal) = self.batch_modal.as_mut() {
                        if modal.job_id == job_id {
                            modal.apply_extraction_result(index, *result);
                            modal
                                .next_pending_dispatch()
                                .map(|(ni, img)| (job_id, ni, img))
                        } else {
                            None
                        }
                    } else {
                        None
                    };
                    if let Some((jid, ni, img)) = next_dispatch {
                        self.dispatch_batch_item(jid, ni, img);
                    }
                }
                BackgroundEvent::SheetAiDone {
                    job_id,
                    label,
                    source_image,
                    result,
                } => {
                    let mut next_ai_sheet = None;
                    let mut fallback_dispatch = None;
                    if let Some(modal) = self.batch_modal.as_mut() {
                        if modal.job_id == job_id {
                            match result {
                                Ok(sheet_res) if !sheet_res.cards.is_empty() => {
                                    let count =
                                        modal.finish_ai_sheet_ok(&label, &source_image, sheet_res);
                                    self.toasts.push(
                                        ToastKind::Success,
                                        format!("'{label}' AI 시트 분할·추출 완료 ({count}장)"),
                                    );
                                }
                                Ok(_) => {
                                    modal.finish_ai_sheet_fallback(&label, *source_image);
                                    self.toasts.push(
                                        ToastKind::Warning,
                                        format!("'{label}' AI 결과가 비어 있어 로컬 분할로 자동 전환했습니다."),
                                    );
                                }
                                Err(err) => {
                                    modal.finish_ai_sheet_fallback(&label, *source_image);
                                    self.toasts.push(
                                        ToastKind::Warning,
                                        format!("'{label}' AI 시트 분할 실패로 로컬 분할로 자동 전환: {err}"),
                                    );
                                }
                            }
                            if let Some((n_label, n_img)) = modal.next_ai_sheet_dispatch() {
                                next_ai_sheet = Some((job_id, n_label, n_img));
                            }
                            if let Some((ni, img)) = modal.next_pending_dispatch() {
                                fallback_dispatch = Some((job_id, ni, img));
                            }
                        }
                    }
                    if let Some((jid, n_label, n_img)) = next_ai_sheet {
                        self.dispatch_ai_sheet(jid, n_label, n_img);
                    }
                    if let Some((jid, ni, img)) = fallback_dispatch {
                        self.dispatch_batch_item(jid, ni, img);
                    }
                }
                BackgroundEvent::AiConnectionTested(report) => {
                    let kind = if report.ok {
                        ToastKind::Success
                    } else {
                        ToastKind::Warning
                    };
                    let msg = format!("외부 AI 연결 확인: {}", report.summary_ko);
                    if let Some(modal) = self.settings_modal.as_mut() {
                        modal.testing_ai_connection = false;
                        modal.ai_test_report = Some(report);
                    }
                    self.toasts.push(kind, msg);
                }
                BackgroundEvent::SyncFinished(res) => {
                    self.syncing = false;
                    match res {
                        Ok((report, folder_id_opt)) => {
                            if let Some(fid) = folder_id_opt {
                                if self.sync_settings.gdrive_folder_id.as_deref() != Some(&fid) {
                                    self.sync_settings.gdrive_folder_id = Some(fid);
                                    if let Ok(json) = serde_json::to_string(&self.sync_settings) {
                                        let _ = self.repo.set_setting("sync_settings_json", &json);
                                    }
                                }
                            }
                            self.last_synced_at = Some(chrono::Local::now());
                            self.textures.clear();
                            self.reload_cards();
                            if let Some(modal) = self.settings_modal.as_mut() {
                                let fp = self.sync_settings.sqlite_file_path.trim();
                                modal.sqlite_pw_saved = !fp.is_empty()
                                    && has_file_db_password(std::path::Path::new(fp));
                                modal.registered_devices = self.sync_devices.clone();
                            }
                            self.toasts.push(ToastKind::Success, report.summary_ko());
                        }
                        Err(err) => {
                            self.sync_status = SyncStatus::Error(err.clone());
                            self.toasts.push(ToastKind::Error, err);
                        }
                    }
                }
                BackgroundEvent::SyncNeedsFileDbPassword {
                    path,
                    is_existing_encrypted,
                    error_hint,
                } => {
                    self.syncing = false;
                    self.refresh_sync_status();
                    self.db_password_modal = Some(DbPasswordModalState {
                        path,
                        mode: FileDbPasswordMode::UnlockOrCreate,
                        is_existing_encrypted,
                        password: String::new(),
                        confirm: String::new(),
                        error_hint,
                    });
                }
                BackgroundEvent::DeviceLimitReached {
                    incoming_device,
                    existing_devices,
                } => {
                    self.syncing = false;
                    self.refresh_sync_status();
                    let default_victim = existing_devices
                        .first()
                        .map(|d| d.name.clone())
                        .unwrap_or_default();
                    self.device_limit_modal = Some(DeviceLimitModalState {
                        incoming_device,
                        existing_devices,
                        selected_victim: default_victim,
                    });
                }
                BackgroundEvent::GoogleDriveConnected {
                    folder_id,
                    folder_name,
                } => {
                    self.sync_settings.gdrive_folder_id = Some(folder_id);
                    self.sync_settings.gdrive_folder_name = folder_name.clone();
                    if let Ok(json) = serde_json::to_string(&self.sync_settings) {
                        let _ = self.repo.set_setting("sync_settings_json", &json);
                    }
                    if let Some(modal) = self.settings_modal.as_mut() {
                        modal.gdrive_connected = true;
                        modal.sync_settings.gdrive_folder_id =
                            self.sync_settings.gdrive_folder_id.clone();
                    }
                    self.toasts.push(
                        ToastKind::Success,
                        format!("Google Drive '{folder_name}' 폴더에 연결되었습니다."),
                    );
                }
                BackgroundEvent::GoogleDriveAuthFailed(err) => {
                    self.toasts
                        .push(ToastKind::Error, format!("Google 계정 연결 실패: {err}"));
                }
                BackgroundEvent::StatusMessage(msg) => self.toasts.push(ToastKind::Info, msg),
            }
        }
        self.toasts.prune();
    }

    fn handle_file_drop_and_paste(&mut self, ctx: &egui::Context, p: Palette) {
        let hovering = ctx.input(|i| !i.raw.hovered_files.is_empty());
        if hovering {
            egui::Area::new(egui::Id::new("drop_overlay"))
                .fixed_pos(egui::pos2(0.0, 0.0))
                .show(ctx, |ui| {
                    let rect = ctx.screen_rect();
                    ui.painter().rect_filled(
                        rect,
                        CornerRadius::ZERO,
                        Color32::from_rgba_unmultiplied(24, 44, 78, 165),
                    );
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "명함 이미지를 놓아 새 명함 등록 시작",
                        egui::FontId::new(24.0, extrabold_family()),
                        Color32::WHITE,
                    );
                });
        }

        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if dropped.len() >= 2 {
            let paths: Vec<PathBuf> = dropped.into_iter().filter_map(|f| f.path).collect();
            if !paths.is_empty() {
                let jid = self.next_batch_job_id;
                self.next_batch_job_id += 1;
                let mut modal = BatchModalState::new(jid, self.batch_precision_mode);
                let (ai_added, local_added) = modal.enqueue_paths(paths, false, false);
                if ai_added > 0 {
                    if let Some((label, img)) = modal.next_ai_sheet_dispatch() {
                        self.dispatch_ai_sheet(jid, label, img);
                    }
                    self.toasts.push(
                        ToastKind::Success,
                        format!("드롭된 {ai_added}개 시트를 AI 정밀 모드 대기열에 추가했습니다."),
                    );
                } else {
                    if let Some((idx, img)) = modal.next_pending_dispatch() {
                        self.dispatch_batch_item(jid, idx, img);
                    }
                    self.toasts.push(
                        ToastKind::Success,
                        format!("드롭된 이미지에서 명함 {local_added}건을 대기열에 추가했습니다."),
                    );
                }
                self.batch_modal = Some(modal);
            }
        } else if let Some(file) = dropped.into_iter().next() {
            let label = file
                .path
                .as_ref()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "scan.png".into());
            let pages_opt = file
                .path
                .as_ref()
                .and_then(|path| veridex_vision::load_document_pages(path).ok())
                .or_else(|| {
                    file.bytes
                        .as_ref()
                        .and_then(|b| veridex_vision::load_image_bytes(b).ok().map(|i| vec![i]))
                });
            if let Some(pages) = pages_opt {
                if pages.len() > 1 {
                    let jid = self.next_batch_job_id;
                    self.next_batch_job_id += 1;
                    let mut modal = BatchModalState::new(jid, self.batch_precision_mode);
                    if self.batch_precision_mode {
                        let added = modal.enqueue_ai_sheet_pages(&label, pages);
                        if let Some((n_lbl, n_img)) = modal.next_ai_sheet_dispatch() {
                            self.dispatch_ai_sheet(jid, n_lbl, n_img);
                        }
                        self.toasts.push(
                            ToastKind::Success,
                            format!("PDF {added}페이지를 AI 정밀 모드 대기열에 추가했습니다."),
                        );
                    } else {
                        let mut added = 0usize;
                        for (pi, img) in pages.into_iter().enumerate() {
                            added += modal.add_sheet_image(&format!("{label} (p{})", pi + 1), img);
                        }
                        if let Some((idx, first_img)) = modal.next_pending_dispatch() {
                            self.dispatch_batch_item(jid, idx, first_img);
                        }
                        self.toasts.push(
                            ToastKind::Success,
                            format!("PDF에서 명함 {added}건을 대기열에 추가했습니다."),
                        );
                    }
                    self.batch_modal = Some(modal);
                } else if let Some(image) = pages.into_iter().next() {
                    self.import_single_or_sheet_image(
                        &label,
                        image,
                        "드롭된 명함 파일(이미지/PDF)을 불러왔습니다.",
                    );
                }
            } else {
                self.toasts.push(
                    ToastKind::Warning,
                    "지원하지 않는 파일 형식입니다. (PNG/JPG/WEBP/BMP/TIFF/PDF)",
                );
            }
        }

        // Ctrl+V clipboard image paste (only when no text input is actively focused)
        let wants_kb = ctx.wants_keyboard_input();
        let paste_pressed =
            !wants_kb && ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::V));
        if paste_pressed {
            if let Ok(mut clipboard) = arboard::Clipboard::new() {
                if let Ok(img_data) = clipboard.get_image() {
                    if let Some(rgba) = image::RgbaImage::from_raw(
                        img_data.width as u32,
                        img_data.height as u32,
                        img_data.bytes.into_owned(),
                    ) {
                        self.import_single_or_sheet_image(
                            "clipboard.png",
                            image::DynamicImage::ImageRgba8(rgba),
                            "클립보드 명함 이미지를 붙여넣었습니다.",
                        );
                    }
                }
            }
        }
        // Global keyboard shortcuts
        let (ctrl_n, ctrl_f, ctrl_e, esc, arrow_up, arrow_down, ctrl_s) = ctx.input(|i| {
            (
                i.modifiers.ctrl && i.key_pressed(egui::Key::N),
                i.modifiers.ctrl && i.key_pressed(egui::Key::F),
                i.modifiers.ctrl && i.key_pressed(egui::Key::E),
                i.key_pressed(egui::Key::Escape),
                i.key_pressed(egui::Key::ArrowUp),
                i.key_pressed(egui::Key::ArrowDown),
                i.modifiers.ctrl && i.key_pressed(egui::Key::S),
            )
        });
        if ctrl_n && self.form_draft.is_none() {
            self.form_draft = Some(CardFormDraft::blank());
        }
        if ctrl_f {
            self.focus_search_pending = true;
        }
        if ctrl_s {
            if self.form_draft.is_some() {
                if let Some(d) = self.form_draft.clone() {
                    self.save_form_draft(d);
                }
            } else if !wants_kb {
                self.trigger_sync();
            }
        }
        let no_modal_open = self.form_draft.is_none()
            && self.pending_duplicate.is_none()
            && self.delete_confirm_id.is_none()
            && self.viewer.is_none()
            && self.crop_inspector.is_none()
            && self.settings_modal.is_none()
            && self.batch_modal.is_none();
        if ctrl_e && !wants_kb && no_modal_open {
            if let Some(ref sel_id) = self.selected_card_id.clone() {
                if let Some(card) = self.cards.iter().find(|c| &c.id == sel_id).cloned() {
                    self.open_edit_form(&card);
                }
            }
        }
        if (arrow_up || arrow_down) && !wants_kb && no_modal_open && !self.search_hits.is_empty() {
            let cur_pos = self
                .selected_card_id
                .as_deref()
                .and_then(|id| self.search_hits.iter().position(|h| h.card.id == id))
                .unwrap_or(0);
            let next_pos = if arrow_up {
                cur_pos.saturating_sub(1)
            } else {
                (cur_pos + 1).min(self.search_hits.len() - 1)
            };
            self.selected_card_id = Some(self.search_hits[next_pos].card.id.clone());
            self.show_foreign_profile = false;
        }
        if esc {
            if self.pending_duplicate.is_some() {
                self.pending_duplicate = None;
            } else if self.delete_confirm_id.is_some() {
                self.delete_confirm_id = None;
            } else if self.crop_inspector.is_some() {
                self.crop_inspector = None;
            } else if self.viewer.is_some() {
                self.viewer = None;
            } else if self.settings_modal.is_some() {
                self.settings_modal = None;
            } else if self.batch_modal.is_some() {
                self.batch_modal = None;
            } else if self.form_draft.is_some() {
                self.form_draft = None;
            }
        }
        let _ = p;
    }

    fn import_single_or_sheet_image(
        &mut self,
        label: &str,
        img: image::DynamicImage,
        single_notice: &str,
    ) {
        let sheet = veridex_vision::detect_sheet_cards(&img, veridex_vision::MAX_CARDS_PER_SHEET);
        if sheet.cards.len() >= 2 {
            let count = sheet.cards.len();
            let jid = self.next_batch_job_id;
            self.next_batch_job_id += 1;
            let mut modal = BatchModalState::new(jid, self.batch_precision_mode);
            if self.batch_precision_mode {
                modal.enqueue_ai_sheet_pages(label, vec![img]);
                if let Some((n_lbl, n_img)) = modal.next_ai_sheet_dispatch() {
                    self.dispatch_ai_sheet(jid, n_lbl, n_img);
                }
                self.batch_modal = Some(modal);
                self.toasts.push(
                    ToastKind::Success,
                    "다중 명함 시트를 감지했습니다. AI 정밀 모드로 분할·추출합니다.",
                );
                return;
            }
            modal.sheet_preview = Some(veridex_vision::render_sheet_preview(&img, &sheet.cards));
            modal.last_split_notice = Some(format!(
                "'{label}'에서 명함 {count}장을 자동 분리했습니다 (최대 {}장).",
                veridex_vision::MAX_CARDS_PER_SHEET
            ));
            for card in sheet.cards {
                modal.items.push(crate::batch_modal::BatchItem {
                    file_name: format!("{label} #{:02}", card.index),
                    path: None,
                    source_image: Some(card.image),
                    status: crate::batch_modal::BatchItemStatus::Pending,
                    draft: None,
                });
            }
            if let Some((idx, first_img)) = modal.next_pending_dispatch() {
                self.dispatch_batch_item(jid, idx, first_img);
            }
            self.batch_modal = Some(modal);
            self.toasts.push(
                ToastKind::Success,
                format!("스캔 이미지에서 명함 {count}장을 자동 분리했습니다!"),
            );
        } else {
            self.open_draft_with_image(img, single_notice);
        }
    }

    fn open_draft_with_image(&mut self, img: image::DynamicImage, notice: &str) {
        self.textures.remove("draft::front");
        let mut draft = self.form_draft.take().unwrap_or_else(CardFormDraft::blank);
        draft.front_image = Some(img.clone());
        draft.front_image_dirty = true;
        draft.preview_side = CardSide::Front;
        self.form_draft = Some(draft);
        self.toasts.push(ToastKind::Success, notice);
        if self.auto_extract_on_import {
            self.trigger_extraction(img);
        }
    }

    fn copy_text(&mut self, label: &str, text: &str) {
        match arboard::Clipboard::new().and_then(|mut cb| cb.set_text(text.to_string())) {
            Ok(_) => self
                .toasts
                .push(ToastKind::Success, format!("{label} 복사됨: {text}")),
            Err(err) => self
                .toasts
                .push(ToastKind::Error, format!("클립보드 복사 실패: {err}")),
        }
    }

    fn open_url(&mut self, raw_url: &str) {
        let url = if raw_url.starts_with("http://")
            || raw_url.starts_with("https://")
            || raw_url.starts_with("mailto:")
        {
            raw_url.to_string()
        } else {
            format!("https://{raw_url}")
        };
        if let Err(err) = open::that(&url) {
            self.toasts
                .push(ToastKind::Error, format!("링크 열기 실패: {err}"));
        }
    }

    fn open_original_viewer_side(&mut self, card: &BusinessCard, preferred_side: CardSide) {
        let front = card
            .assets
            .original_front
            .as_deref()
            .and_then(|f| self.repo.asset_path(&card.id, f))
            .and_then(|p| veridex_vision::load_image_file(&p).ok());
        let back = card
            .assets
            .original_back
            .as_deref()
            .and_then(|f| self.repo.asset_path(&card.id, f))
            .and_then(|p| veridex_vision::load_image_file(&p).ok());
        if front.is_none() && back.is_none() {
            self.toasts
                .push(ToastKind::Info, "저장된 원본 명함 이미지가 없습니다.");
            return;
        }
        self.textures.remove("viewer::front");
        self.textures.remove("viewer::back");
        self.viewer = Some(OriginalViewerState::open_side(
            card.id.clone(),
            card.profile.display_name().to_string(),
            front,
            back,
            preferred_side,
        ));
    }

    fn dispatch_batch_item(&self, job_id: u64, index: usize, image: image::DynamicImage) {
        let api_key = load_secret(KEY_AI_API);
        let mut cfg = self.ai_config.clone();
        if self.batch_precision_mode {
            cfg.mode = veridex_vision::ExtractionMode::AiWithLocalFallback;
        }
        self.async_bus.send(BackgroundCommand::ExtractBatchItem {
            job_id,
            index,
            image: Box::new(image),
            config: cfg,
            api_key,
        });
    }

    fn dispatch_ai_sheet(&self, job_id: u64, label: String, image: image::DynamicImage) {
        let api_key = load_secret(KEY_AI_API);
        let mut cfg = self.ai_config.clone();
        cfg.mode = veridex_vision::ExtractionMode::AiWithLocalFallback;
        self.async_bus.send(BackgroundCommand::ExtractSheetAi {
            job_id,
            label,
            image: Box::new(image),
            config: cfg,
            api_key,
        });
    }

    fn render_batch_modal(&mut self, ctx: &egui::Context, p: Palette) {
        let Some(mut modal) = self.batch_modal.take() else {
            return;
        };
        match modal.render(ctx, &mut self.textures, p) {
            BatchAction::None => {
                self.batch_modal = Some(modal);
            }
            BatchAction::Close => {}
            BatchAction::SetPrecisionMode(enabled) => {
                self.batch_precision_mode = enabled;
                let _ = self.repo.set_setting(
                    "batch_precision_mode",
                    if enabled { "true" } else { "false" },
                );
                self.toasts.push(
                    ToastKind::Info,
                    if enabled {
                        "일괄 처리 정밀 모드(AI 우선 + 로컬 폴백)가 활성화되었습니다."
                    } else {
                        "일괄 처리 일반 모드(로컬 분할 우선)로 전환되었습니다."
                    },
                );
                self.batch_modal = Some(modal);
            }
            BatchAction::CancelExtraction => {
                self.toasts
                    .push(ToastKind::Info, "일괄 추출을 취소했습니다.");
                self.batch_modal = Some(modal);
            }
            BatchAction::StartExtraction {
                job_id,
                index,
                image,
            } => {
                self.dispatch_batch_item(job_id, index, *image);
                self.batch_modal = Some(modal);
            }
            BatchAction::StartAiSheetSplit {
                job_id,
                label,
                image,
            } => {
                self.dispatch_ai_sheet(job_id, label, *image);
                self.batch_modal = Some(modal);
            }
            BatchAction::RotateAndReextract {
                job_id,
                index,
                image,
            } => {
                self.textures
                    .remove(&format!("batch::{job_id}::{index}::front"));
                self.textures
                    .remove(&format!("batch::{job_id}::{index}::logo"));
                self.dispatch_batch_item(job_id, index, *image);
                self.batch_modal = Some(modal);
            }
            BatchAction::SaveSingle { index, draft } => {
                self.save_form_draft_no_dedup(*draft);
                modal.mark_saved(index, true);
                self.batch_modal = Some(modal);
            }
            BatchAction::SaveAllReady(list) => {
                let mut count = 0usize;
                for (index, draft) in list {
                    self.save_form_draft_no_dedup(draft);
                    modal.mark_saved(index, false);
                    count += 1;
                }
                self.toasts.push(
                    ToastKind::Success,
                    format!("검토 완료 명함 {count}건을 일괄 저장했습니다."),
                );
                self.batch_modal = Some(modal);
            }
            BatchAction::PreviewImage {
                title,
                front,
                back,
                side,
            } => {
                self.textures.remove("viewer::front");
                self.textures.remove("viewer::back");
                self.viewer = Some(OriginalViewerState::open_side(
                    String::new(),
                    title,
                    front.map(|b| *b),
                    back.map(|b| *b),
                    side,
                ));
                self.batch_modal = Some(modal);
            }
        }
    }

    fn render_viewer_modal(&mut self, ctx: &egui::Context, p: Palette) {
        let Some(mut viewer) = self.viewer.take() else {
            return;
        };
        match viewer.render(ctx, &mut self.textures, p) {
            ViewerAction::None => {
                self.viewer = Some(viewer);
            }
            ViewerAction::Close => {}
            ViewerAction::SaveRotated {
                card_id,
                front,
                back,
            } => {
                if let Some(f) = front {
                    if let Some(bytes) = encode_png(&f) {
                        let _ = self.repo.save_asset(&card_id, "original.png", &bytes);
                    }
                }
                if let Some(b) = back {
                    if let Some(bytes) = encode_png(&b) {
                        let _ = self.repo.save_asset(&card_id, "original_back.png", &bytes);
                    }
                }
                if let Ok(Some(mut card)) = self.repo.get_card(&card_id) {
                    card.touch("pc-windows");
                    let _ = self.repo.upsert_card(&card, true);
                }
                self.textures.invalidate_card(&card_id);
                self.textures.remove("viewer::front");
                self.textures.remove("viewer::back");
                self.reload_cards();
                self.toasts
                    .push(ToastKind::Success, "회전된 원본 이미지를 저장했습니다.");
            }
        }
    }

    fn render_top_bar(&mut self, ctx: &egui::Context, p: Palette) {
        egui::TopBottomPanel::top("veridex_top_bar")
            .frame(
                egui::Frame::new()
                    .fill(p.panel_bg)
                    .inner_margin(Margin::symmetric(18, 10))
                    .stroke(Stroke::new(1.0_f32, p.border)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(APP_NAME)
                            .family(extrabold_family())
                            .size(19.0)
                            .color(p.accent_navy),
                    );
                    ui.label(
                        RichText::new(format!("v{}", app_version()))
                            .family(bold_family())
                            .size(11.5)
                            .color(p.accent_gold),
                    );
                    if self.is_portable {
                        let badge = egui::Frame::new()
                            .fill(p.important_bg)
                            .stroke(Stroke::new(1.0_f32, p.accent_gold))
                            .corner_radius(CornerRadius::same(4))
                            .inner_margin(Margin::symmetric(6, 1))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new("PORTABLE")
                                        .family(bold_family())
                                        .size(9.5)
                                        .color(p.accent_gold),
                                );
                            });
                        badge.response.on_hover_text(format!(
                            "포터블 모드 실행 중 — 데이터 저장 위치: {}",
                            self.repo.data_dir().display()
                        ));
                    }
                    ui.add_space(10.0);

                    let new_btn = egui::Button::new(
                        RichText::new("+ 새 명함 등록")
                            .family(bold_family())
                            .size(12.5)
                            .color(Color32::WHITE),
                    )
                    .fill(p.accent_navy)
                    .stroke(Stroke::NONE)
                    .corner_radius(CornerRadius::same(6));
                    if ui
                        .add(new_btn)
                        .on_hover_text("새 명함 사진과 인적사항을 등록합니다 (Ctrl+N)")
                        .clicked()
                    {
                        self.form_draft = Some(CardFormDraft::blank());
                    }

                    if ui
                        .button("일괄 등록")
                        .on_hover_text(
                            "여러 명함 파일·폴더 또는 다중 스캔 시트(1장당 최대 12장 자동 분할) 일괄 등록",
                        )
                        .clicked()
                    {
                        let jid = self.next_batch_job_id;
                        self.next_batch_job_id += 1;
                        self.batch_modal = Some(BatchModalState::new(jid, self.batch_precision_mode));
                    }

                    ui.label(RichText::new(APP_SUBTITLE).size(11.5).color(p.text_muted));

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .button("설정")
                            .on_hover_text("OCR 모드, AI API 키, 테마 설정")
                            .clicked()
                        {
                            let sqlite_path = self.sync_settings.sqlite_file_path.trim();
                            let sqlite_pw_saved = !sqlite_path.is_empty()
                                && has_file_db_password(std::path::Path::new(sqlite_path));
                            self.settings_modal = Some(SettingsModalState::open(
                                self.ai_config.clone(),
                                has_secret(KEY_AI_API),
                                self.auto_extract_on_import,
                                self.batch_precision_mode,
                                self.sync_settings.clone(),
                                has_secret(veridex_sync::KEY_GDRIVE_REFRESH_TOKEN),
                                sqlite_pw_saved,
                                self.sync_devices.clone(),
                                self.global_overlay_enabled,
                                self.global_overlay_opacity,
                            ));
                        }
                        if ui.button(self.theme_mode.label()).clicked() {
                            self.theme_mode = self.theme_mode.toggle();
                            apply_executive_theme(ctx, self.theme_mode);
                            let mode_str = match self.theme_mode {
                                ThemeMode::Light => "light",
                                ThemeMode::Dark => "dark",
                            };
                            let _ = self.repo.set_setting("theme_mode", mode_str);
                        }

                        let sync_btn_label = match &self.sync_status {
                            SyncStatus::Syncing => "동기화 중...",
                            SyncStatus::Error(_) => "재시도",
                            _ => "동기화",
                        };
                        let sync_enabled = !self.syncing;
                        if ui
                            .add_enabled(sync_enabled, egui::Button::new(sync_btn_label))
                            .on_hover_text("클라우드 동기화 실행 (Ctrl+S)")
                            .clicked()
                        {
                            self.trigger_sync();
                        }

                        let dot_color = self.sync_status.dot_color(p);
                        let status_frame = egui::Frame::new()
                            .fill(p.surface_elevated)
                            .stroke(Stroke::new(1.0_f32, p.border))
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(Margin::symmetric(10, 4))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("●").size(10.5).color(dot_color));
                                    ui.label(
                                        RichText::new(self.sync_status.label())
                                            .size(11.5)
                                            .color(p.text_secondary),
                                    );
                                });
                            });
                        if let SyncStatus::Error(ref err) = self.sync_status {
                            status_frame.response.on_hover_text(err);
                        }
                    });
                });
            });
    }

    fn render_left_panel(&mut self, ctx: &egui::Context, p: Palette) {
        egui::SidePanel::left("veridex_master_list")
            .resizable(true)
            .default_width(320.0)
            .width_range(260.0..=440.0)
            .frame(
                egui::Frame::new()
                    .fill(p.panel_bg)
                    .inner_margin(Margin::same(12))
                    .stroke(Stroke::new(1.0_f32, p.border)),
            )
            .show(ctx, |ui| {
                let search_id = egui::Id::new("veridex_search_input");
                let search_resp = ui.add(
                    egui::TextEdit::singleline(&mut self.search_filter.query)
                        .id(search_id)
                        .hint_text("이름, 회사, 초성, 번호, 메모 검색... (Ctrl+F)")
                        .desired_width(ui.available_width() - 4.0),
                );
                if self.focus_search_pending {
                    search_resp.request_focus();
                    self.focus_search_pending = false;
                }
                let mut filter_changed = search_resp.changed();
                ui.add_space(5.0);

                // Multi-condition executive filter chips
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .toggle_value(
                            &mut self.search_filter.only_with_important_memos,
                            "★ 중요메모",
                        )
                        .changed()
                    {
                        filter_changed = true;
                    }
                    let comp_label = self
                        .search_filter
                        .company_filter
                        .as_deref()
                        .unwrap_or("전체 회사");
                    egui::ComboBox::from_id_salt("filter_company_combo")
                        .selected_text(comp_label)
                        .width(96.0)
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_value(
                                    &mut self.search_filter.company_filter,
                                    None,
                                    "전체 회사",
                                )
                                .changed()
                            {
                                filter_changed = true;
                            }
                            for comp in &self.companies {
                                if ui
                                    .selectable_value(
                                        &mut self.search_filter.company_filter,
                                        Some(comp.clone()),
                                        comp,
                                    )
                                    .changed()
                                {
                                    filter_changed = true;
                                }
                            }
                        });
                    let tag_label = self
                        .search_filter
                        .memo_tag_filter
                        .as_ref()
                        .map(|t| t.label_ko())
                        .unwrap_or("태그");
                    egui::ComboBox::from_id_salt("filter_tag_combo")
                        .selected_text(tag_label)
                        .width(72.0)
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_value(
                                    &mut self.search_filter.memo_tag_filter,
                                    None,
                                    "전체 태그",
                                )
                                .changed()
                            {
                                filter_changed = true;
                            }
                            for tag in MemoFieldTag::presets() {
                                if ui
                                    .selectable_value(
                                        &mut self.search_filter.memo_tag_filter,
                                        Some(tag.clone()),
                                        tag.label_ko(),
                                    )
                                    .changed()
                                {
                                    filter_changed = true;
                                }
                            }
                        });
                    let color_label = self
                        .search_filter
                        .color_family_filter
                        .map(|c| c.label_ko())
                        .unwrap_or("색상");
                    egui::ComboBox::from_id_salt("filter_color_combo")
                        .selected_text(color_label)
                        .width(78.0)
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_value(
                                    &mut self.search_filter.color_family_filter,
                                    None,
                                    "전체 색상",
                                )
                                .changed()
                            {
                                filter_changed = true;
                            }
                            for cf in ColorFamily::ALL {
                                if ui
                                    .selectable_value(
                                        &mut self.search_filter.color_family_filter,
                                        Some(cf),
                                        cf.label_ko(),
                                    )
                                    .changed()
                                {
                                    filter_changed = true;
                                }
                            }
                        });
                    if !self.search_filter.is_default() && ui.small_button("초기화").clicked() {
                        self.search_filter = SearchFilter::default();
                        filter_changed = true;
                    }
                });
                if filter_changed {
                    self.refresh_search();
                }
                ui.add_space(5.0);

                ui.horizontal(|ui| {
                    let count = self.search_hits.len();
                    ui.label(
                        RichText::new(format!("명함 {count}건"))
                            .family(bold_family())
                            .size(12.0)
                            .color(p.text_secondary),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        egui::ComboBox::from_id_salt("sort_order_combo")
                            .selected_text(self.sort_order.label_ko())
                            .width(120.0)
                            .show_ui(ui, |ui| {
                                for ord in SortOrder::ALL {
                                    if ui
                                        .selectable_value(&mut self.sort_order, ord, ord.label_ko())
                                        .changed()
                                    {
                                        self.reload_cards();
                                    }
                                }
                            });
                    });
                });
                ui.add_space(6.0);
                ui.separator();
                ui.add_space(6.0);

                let filtered = self.search_hits.clone();
                if filtered.is_empty() {
                    ui.add_space(24.0);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new(if self.cards.is_empty() {
                                "등록된 명함이 없습니다"
                            } else {
                                "검색 결과가 없습니다"
                            })
                            .family(bold_family())
                            .size(13.5)
                            .color(p.text_secondary),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(if self.cards.is_empty() {
                                "[+ 새 명함 등록] 또는\n[일괄 등록]으로 시작해 보세요."
                            } else {
                                "다른 키워드 또는 초성으로 검색해 보세요."
                            })
                            .size(12.0)
                            .color(p.text_muted),
                        );
                    });
                    return;
                }

                let total_rows = filtered.len();
                let row_height = 86.0_f32;
                let mut context_action: Option<ListContextAction> = None;
                ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show_rows(ui, row_height, total_rows, |ui, row_range| {
                        for row_idx in row_range {
                            let hit = &filtered[row_idx];
                            let card = &hit.card;
                            let matched_in_memo = hit.matched_in_memo;
                            let is_selected =
                                self.selected_card_id.as_deref() == Some(card.id.as_str());
                            let bar_color =
                                hex_to_color32(&card.visual_theme.primary_color, p.accent_navy);
                            let fill = if is_selected {
                                p.selection_bg_hint(self.theme_mode)
                            } else {
                                p.surface_bg
                            };
                            let border = if is_selected {
                                p.accent_navy
                            } else {
                                p.border_subtle
                            };

                            ui.push_id(&card.id, |ui| {
                                let resp = egui::Frame::new()
                                    .fill(fill)
                                    .stroke(Stroke::new(
                                        if is_selected { 1.5_f32 } else { 1.0_f32 },
                                        border,
                                    ))
                                    .corner_radius(CornerRadius::same(8))
                                    .inner_margin(Margin::symmetric(12, 8))
                                    .show(ui, |ui| {
                                        ui.set_min_width(ui.available_width());
                                        ui.set_height(64.0);
                                        let top_rect = ui.max_rect();
                                        let strip = egui::Rect::from_min_size(
                                            egui::pos2(
                                                top_rect.left() - 12.0,
                                                top_rect.top() - 8.0,
                                            ),
                                            Vec2::new(5.0, top_rect.height() + 16.0),
                                        );
                                        ui.painter().rect_filled(
                                            strip,
                                            CornerRadius::same(2),
                                            bar_color,
                                        );

                                        let logo_tex = card.assets.logo.as_deref().and_then(|f| {
                                            let path = self.repo.asset_path(&card.id, f)?;
                                            let key = card_asset_key(&card.id, f);
                                            self.textures.get_or_load_path(ctx, &key, &path)
                                        });
                                        render_dual_company_inline(
                                            ui,
                                            card,
                                            logo_tex.as_ref(),
                                            20.0,
                                            12.0,
                                            p.text_secondary,
                                        );
                                        ui.add_space(2.0);
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(card.profile.display_name())
                                                    .family(extrabold_family())
                                                    .size(14.0)
                                                    .color(p.text_primary),
                                            );
                                            if !card.profile.title.is_empty() {
                                                ui.label(
                                                    RichText::new(format!(
                                                        "| {}",
                                                        card.profile.title
                                                    ))
                                                    .size(12.0)
                                                    .color(p.text_muted),
                                                );
                                            }
                                        });
                                        ui.horizontal(|ui| {
                                            if let Some(phone) = card.profile.primary_phone() {
                                                ui.label(
                                                    RichText::new(phone)
                                                        .size(11.5)
                                                        .color(p.text_muted),
                                                );
                                            }
                                            let imp = card.important_memo_count();
                                            if imp > 0 || matched_in_memo {
                                                ui.with_layout(
                                                    egui::Layout::right_to_left(
                                                        egui::Align::Center,
                                                    ),
                                                    |ui| {
                                                        if imp > 0 {
                                                            ui.label(
                                                                RichText::new(format!(
                                                                    "★ 중요 {imp}"
                                                                ))
                                                                .family(bold_family())
                                                                .size(11.0)
                                                                .color(p.important_border),
                                                            );
                                                        }
                                                        if matched_in_memo {
                                                            ui.label(
                                                                RichText::new("메모일치")
                                                                    .family(bold_family())
                                                                    .size(10.5)
                                                                    .color(p.accent_navy),
                                                            );
                                                        }
                                                    },
                                                );
                                            }
                                        });
                                    })
                                    .response
                                    .interact(egui::Sense::click());

                                if resp.clicked() || resp.secondary_clicked() {
                                    if self.selected_card_id.as_deref() != Some(card.id.as_str()) {
                                        self.show_foreign_profile = false;
                                    }
                                    self.selected_card_id = Some(card.id.clone());
                                }

                                let has_front = card.assets.original_front.is_some();
                                let has_back = card.assets.original_back.is_some();
                                resp.context_menu(|ui| {
                                    ui.set_min_width(210.0);
                                    if ui.button("편집...").clicked() {
                                        context_action =
                                            Some(ListContextAction::Edit(Box::new(card.clone())));
                                        ui.close_menu();
                                    }
                                    if ui
                                        .add_enabled(
                                            has_front || has_back,
                                            egui::Button::new("원본 명함 크게 보기"),
                                        )
                                        .clicked()
                                    {
                                        context_action = Some(ListContextAction::OpenOriginal(
                                            Box::new(card.clone()),
                                        ));
                                        ui.close_menu();
                                    }
                                    if ui
                                        .add_enabled(
                                            has_front,
                                            egui::Button::new("영역·테마 정밀 보정"),
                                        )
                                        .clicked()
                                    {
                                        context_action = Some(ListContextAction::CropInspector(
                                            Box::new(card.clone()),
                                        ));
                                        ui.close_menu();
                                    }
                                    ui.separator();
                                    if ui
                                        .add_enabled(
                                            has_front,
                                            egui::Button::new("앞면 정보 다시 추출 (OCR/AI)"),
                                        )
                                        .clicked()
                                    {
                                        context_action = Some(ListContextAction::ReExtractFront(
                                            Box::new(card.clone()),
                                        ));
                                        ui.close_menu();
                                    }
                                    if ui
                                        .add_enabled(
                                            has_back,
                                            egui::Button::new("뒷면 외국어 다시 추출 (OCR/AI)"),
                                        )
                                        .clicked()
                                    {
                                        context_action = Some(ListContextAction::ReExtractBack(
                                            Box::new(card.clone()),
                                        ));
                                        ui.close_menu();
                                    }
                                    if ui.button("vCard (.vcf)로 추출...").clicked() {
                                        context_action = Some(ListContextAction::ExportVcard(
                                            Box::new(card.clone()),
                                        ));
                                        ui.close_menu();
                                    }
                                    if ui.button("CSV (.csv)로 추출...").clicked() {
                                        context_action = Some(ListContextAction::ExportCsv(
                                            Box::new(card.clone()),
                                        ));
                                        ui.close_menu();
                                    }
                                    if ui.button("연락처 텍스트 복사").clicked() {
                                        context_action = Some(ListContextAction::CopySummary(
                                            Box::new(card.clone()),
                                        ));
                                        ui.close_menu();
                                    }
                                    ui.separator();
                                    if ui.button("명함 출력 (인쇄)...").clicked() {
                                        context_action = Some(ListContextAction::PrintCard(
                                            Box::new(card.clone()),
                                        ));
                                        ui.close_menu();
                                    }
                                    if ui.button("출력용 문서 저장 (.html)...").clicked() {
                                        context_action =
                                            Some(ListContextAction::SavePrintableHtml(Box::new(
                                                card.clone(),
                                            )));
                                        ui.close_menu();
                                    }
                                    ui.separator();
                                    if ui
                                        .button(RichText::new("항목 삭제").color(p.danger))
                                        .clicked()
                                    {
                                        context_action =
                                            Some(ListContextAction::Delete(card.id.clone()));
                                        ui.close_menu();
                                    }
                                });
                            });
                            ui.add_space(4.0);
                        }
                    });
                if let Some(act) = context_action {
                    self.handle_list_context_action(act);
                }
            });
    }

    fn render_detail_panel(&mut self, ctx: &egui::Context, p: Palette) {
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(p.window_bg)
                    .inner_margin(Margin::same(24)),
            )
            .show(ctx, |ui| {
                let Some(selected_id) = self.selected_card_id.clone() else {
                    ui.vertical_centered(|ui| {
                        ui.add_space(90.0);
                        ui.label(
                            RichText::new(APP_NAME)
                                .family(extrabold_family())
                                .size(30.0)
                                .color(p.accent_navy),
                        );
                        ui.label(
                            RichText::new(APP_SUBTITLE_KO)
                                .family(bold_family())
                                .size(15.0)
                                .color(p.text_secondary),
                        );
                        ui.add_space(16.0);
                        ui.label(
                            RichText::new(
                                "좌측 목록에서 명함을 선택하거나 새 명함을 등록해 주세요.",
                            )
                            .size(13.0)
                            .color(p.text_muted),
                        );
                    });
                    return;
                };

                let Some(card) = self.cards.iter().find(|c| c.id == selected_id).cloned() else {
                    return;
                };

                ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let logo_tex = card.assets.logo.as_deref().and_then(|f| {
                            let path = self.repo.asset_path(&card.id, f)?;
                            let key = card_asset_key(&card.id, f);
                            self.textures.get_or_load_path(ctx, &key, &path)
                        });
                        let portrait_tex = card.assets.portrait.as_deref().and_then(|f| {
                            let path = self.repo.asset_path(&card.id, f)?;
                            let key = card_asset_key(&card.id, f);
                            self.textures.get_or_load_path(ctx, &key, &path)
                        });
                        let orig_tex = card.assets.original_front.as_deref().and_then(|f| {
                            let path = self.repo.asset_path(&card.id, f)?;
                            let key = card_asset_key(&card.id, f);
                            self.textures.get_or_load_path(ctx, &key, &path)
                        });
                        let orig_back_tex = card.assets.original_back.as_deref().and_then(|f| {
                            let path = self.repo.asset_path(&card.id, f)?;
                            let key = card_asset_key(&card.id, f);
                            self.textures.get_or_load_path(ctx, &key, &path)
                        });

                        let has_foreign = card.profile.has_foreign_profile();
                        let showing_foreign = self.show_foreign_profile && has_foreign;

                        if self.compare_original && (orig_tex.is_some() || orig_back_tex.is_some()) {
                            egui::Frame::new()
                                .fill(p.surface_bg)
                                .stroke(Stroke::new(1.5_f32, p.accent_gold))
                                .corner_radius(CornerRadius::same(14))
                                .inner_margin(Margin::same(14))
                                .show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    let avail_w = ui.available_width();
                                    if let (Some(ftex), Some(btex)) =
                                        (orig_tex.as_ref(), orig_back_tex.as_ref())
                                    {
                                        if avail_w >= 860.0 {
                                            let img_w = ((avail_w - 24.0) * 0.5).min(640.0);
                                            ui.columns(2, |cols| {
                                                cols[0].vertical_centered(|ui| {
                                                    ui.label(
                                                        RichText::new("앞면 원본 (클릭 시 확대)")
                                                            .family(bold_family())
                                                            .size(11.5)
                                                            .color(p.text_muted),
                                                    );
                                                    let resp = ui.add(
                                                        egui::Image::new(ftex)
                                                            .max_size(Vec2::new(img_w, 420.0))
                                                            .corner_radius(CornerRadius::same(8))
                                                            .sense(egui::Sense::click()),
                                                    );
                                                    if resp.clicked() {
                                                        self.open_original_viewer_side(
                                                            &card,
                                                            CardSide::Front,
                                                        );
                                                    }
                                                });
                                                cols[1].vertical_centered(|ui| {
                                                    ui.label(
                                                        RichText::new("뒷면 원본 (클릭 시 확대)")
                                                            .family(bold_family())
                                                            .size(11.5)
                                                            .color(p.text_muted),
                                                    );
                                                    let resp = ui.add(
                                                        egui::Image::new(btex)
                                                            .max_size(Vec2::new(img_w, 420.0))
                                                            .corner_radius(CornerRadius::same(8))
                                                            .sense(egui::Sense::click()),
                                                    );
                                                    if resp.clicked() {
                                                        self.open_original_viewer_side(
                                                            &card,
                                                            CardSide::Back,
                                                        );
                                                    }
                                                });
                                            });
                                        } else {
                                            let img_w = (avail_w - 16.0).min(760.0);
                                            ui.vertical_centered(|ui| {
                                                ui.label(
                                                    RichText::new("앞면 원본 (클릭 시 확대)")
                                                        .family(bold_family())
                                                        .size(11.5)
                                                        .color(p.text_muted),
                                                );
                                                if ui
                                                    .add(
                                                        egui::Image::new(ftex)
                                                            .max_size(Vec2::new(img_w, 440.0))
                                                            .corner_radius(CornerRadius::same(8))
                                                            .sense(egui::Sense::click()),
                                                    )
                                                    .clicked()
                                                {
                                                    self.open_original_viewer_side(
                                                        &card,
                                                        CardSide::Front,
                                                    );
                                                }
                                                ui.add_space(10.0);
                                                ui.label(
                                                    RichText::new("뒷면 원본 (클릭 시 확대)")
                                                        .family(bold_family())
                                                        .size(11.5)
                                                        .color(p.text_muted),
                                                );
                                                if ui
                                                    .add(
                                                        egui::Image::new(btex)
                                                            .max_size(Vec2::new(img_w, 440.0))
                                                            .corner_radius(CornerRadius::same(8))
                                                            .sense(egui::Sense::click()),
                                                    )
                                                    .clicked()
                                                {
                                                    self.open_original_viewer_side(
                                                        &card,
                                                        CardSide::Back,
                                                    );
                                                }
                                            });
                                        }
                                    } else if let Some(tex) =
                                        orig_tex.as_ref().or(orig_back_tex.as_ref())
                                    {
                                        let side = if orig_tex.is_some() {
                                            CardSide::Front
                                        } else {
                                            CardSide::Back
                                        };
                                        let img_w = (avail_w - 16.0).clamp(320.0, 920.0);
                                        ui.vertical_centered(|ui| {
                                            let resp = ui.add(
                                                egui::Image::new(tex)
                                                    .max_size(Vec2::new(img_w, 540.0))
                                                    .corner_radius(CornerRadius::same(8))
                                                    .sense(egui::Sense::click()),
                                            );
                                            if resp
                                                .on_hover_text("클릭하면 큰 창으로 확대합니다")
                                                .clicked()
                                            {
                                                self.open_original_viewer_side(&card, side);
                                            }
                                        });
                                    }
                                });
                        } else {
                            render_executive_card_header(
                                ui,
                                &card,
                                logo_tex.as_ref(),
                                portrait_tex.as_ref(),
                                self.global_overlay_enabled
                                    .then_some(self.global_overlay_opacity),
                                showing_foreign,
                                p,
                            );
                        }

                        // Compact visual theme & contrast control bar
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            egui::Frame::new()
                                .fill(p.surface_elevated)
                                .stroke(Stroke::new(1.0_f32, p.border_subtle))
                                .corner_radius(CornerRadius::same(6))
                                .inner_margin(Margin::symmetric(8, 3))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "테마 색상: {}",
                                            card.visual_theme.color_family.label_ko()
                                        ))
                                        .size(11.0)
                                        .color(p.text_muted),
                                    );
                                });
                            ui.add_space(6.0);
                            if self.global_overlay_enabled {
                                let pct = (self.global_overlay_opacity * 100.0).round() as i32;
                                ui.label(
                                    RichText::new(format!("오버레이 (전역 {pct}%)"))
                                        .size(11.0)
                                        .color(p.text_muted),
                                );
                                let changed = ui
                                    .add(
                                        egui::Slider::new(
                                            &mut self.global_overlay_opacity,
                                            0.0..=MAX_OVERLAY_OPACITY,
                                        )
                                        .show_value(false)
                                        .text(""),
                                    )
                                    .on_hover_text(
                                        "전역 오버레이 투명도 조정 (설정 → 테마 및 관리에서 해제 가능)",
                                    )
                                    .changed();
                                if changed {
                                    self.global_overlay_opacity =
                                        self.global_overlay_opacity.clamp(0.0, MAX_OVERLAY_OPACITY);
                                    let _ = self.repo.set_setting(
                                        "global_overlay_opacity",
                                        &format!("{:.3}", self.global_overlay_opacity),
                                    );
                                }
                            } else {
                                let mut op = card
                                    .visual_theme
                                    .overlay_opacity
                                    .clamp(0.0, MAX_OVERLAY_OPACITY);
                                let pct = (op * 100.0).round() as i32;
                                ui.label(
                                    RichText::new(format!("오버레이 ({pct}%)"))
                                        .size(11.0)
                                        .color(p.text_muted),
                                );
                                let slider_changed = ui
                                    .add(
                                        egui::Slider::new(&mut op, 0.0..=MAX_OVERLAY_OPACITY)
                                            .show_value(false)
                                            .text(""),
                                    )
                                    .on_hover_text(
                                        "이 명함의 배경 위 텍스트 가독성 오버레이 투명도",
                                    )
                                    .changed();
                                if slider_changed {
                                    if let Ok(Some(mut latest)) = self.repo.get_card(&card.id) {
                                        latest.visual_theme.overlay_opacity = op;
                                        latest.touch("pc-windows");
                                        let _ = self.repo.upsert_card(&latest, true);
                                        self.reload_cards();
                                    }
                                }
                            }
                            if orig_tex.is_some() || orig_back_tex.is_some() {
                                ui.toggle_value(&mut self.compare_original, "원본 명함 비교");
                            }
                        });

                        if !self.sync_devices.is_empty() {
                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new("동기화 디바이스:")
                                        .size(10.5)
                                        .color(p.text_muted),
                                );
                                for dev in &self.sync_devices {
                                    let synced = card
                                        .device_sync_flags
                                        .get(&dev.column_name)
                                        .copied()
                                        .unwrap_or(false);
                                    let badge = if synced {
                                        format!("☑ {}", dev.column_name)
                                    } else {
                                        format!("☐ {}", dev.column_name)
                                    };
                                    ui.label(
                                        RichText::new(badge).size(10.5).color(if synced {
                                            p.success
                                        } else {
                                            p.text_muted
                                        }),
                                    );
                                }
                            });
                        }

                        ui.add_space(16.0);

                        // Structured Contact Profile
                        egui::Frame::new()
                            .fill(p.surface_bg)
                            .stroke(Stroke::new(1.0_f32, p.border))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(Margin::same(18))
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(if showing_foreign {
                                            "인적사항 상세 (외국어)"
                                        } else {
                                            "인적사항 상세"
                                        })
                                        .family(bold_family())
                                        .size(14.5)
                                        .color(p.text_primary),
                                    );
                                    if has_foreign {
                                        ui.add_space(6.0);
                                        let label = if self.show_foreign_profile {
                                            "외국어 표시 중 (한국어로 전환)"
                                        } else {
                                            "외국어 신상명세 보기"
                                        };
                                        let toggle_btn = egui::Button::new(
                                            RichText::new(label)
                                                .family(bold_family())
                                                .size(11.5)
                                                .color(if self.show_foreign_profile {
                                                    Color32::WHITE
                                                } else {
                                                    p.accent_navy
                                                }),
                                        )
                                        .fill(if self.show_foreign_profile {
                                            p.accent_navy
                                        } else {
                                            p.surface_elevated
                                        })
                                        .stroke(Stroke::new(1.0_f32, p.accent_navy))
                                        .corner_radius(CornerRadius::same(12));
                                        if ui
                                            .add(toggle_btn)
                                            .on_hover_text(
                                                "기본 한국어 신상명세와 뒷면 외국어 신상명세를 전환합니다",
                                            )
                                            .clicked()
                                        {
                                            self.show_foreign_profile = !self.show_foreign_profile;
                                        }
                                    }
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui
                                                .button(RichText::new("삭제").color(p.danger))
                                                .clicked()
                                            {
                                                self.delete_confirm_id = Some(card.id.clone());
                                            }
                                            if ui
                                                .button("편집")
                                                .on_hover_text("명함 정보 편집 (Ctrl+E)")
                                                .clicked()
                                            {
                                                self.open_edit_form(&card);
                                            }
                                            if ui
                                                .button("vCard")
                                                .on_hover_text("이 명함을 .vcf 연락처 파일로 내보냅니다")
                                                .clicked()
                                            {
                                                let default_name = format!(
                                                    "{}.vcf",
                                                    card.profile.display_name().replace(' ', "_")
                                                );
                                                if let Some(path) = rfd::FileDialog::new()
                                                    .set_title("vCard 내보내기")
                                                    .set_file_name(&default_name)
                                                    .add_filter("vCard", &["vcf"])
                                                    .save_file()
                                                {
                                                    match veridex_sync::export_vcard(
                                                        std::slice::from_ref(&card),
                                                        &path,
                                                    ) {
                                                        Ok(_) => self.toasts.push(
                                                            ToastKind::Success,
                                                            format!("vCard 저장 완료: {}", path.display()),
                                                        ),
                                                        Err(err) => self.toasts.push(
                                                            ToastKind::Error,
                                                            format!("vCard 저장 실패: {err}"),
                                                        ),
                                                    }
                                                }
                                            }
                                            if card.assets.original_front.is_some()
                                                && ui
                                                    .button("영역 보정")
                                                    .on_hover_text(
                                                        "로고·인물사진 크롭, 원근 보정, 바탕색 스포이드",
                                                    )
                                                    .clicked()
                                            {
                                                self.open_crop_inspector(&card);
                                            }
                                            if (card.assets.original_front.is_some()
                                                || card.assets.original_back.is_some())
                                                && ui
                                                    .button("원본보기")
                                                    .on_hover_text(
                                                        "앞·뒷면 원본 이미지를 확대/회전하여 봅니다",
                                                    )
                                                    .clicked()
                                            {
                                                self.open_original_viewer_side(
                                                    &card,
                                                    CardSide::Front,
                                                );
                                            }
                                        },
                                    );
                                });
                                ui.add_space(8.0);
                                ui.separator();
                                ui.add_space(8.0);

                                let mut copy_req: Option<(String, String)> = None;
                                let mut open_req: Option<String> = None;
                                let mut memo_tag_req: Option<MemoFieldTag> = None;

                                let render_action_row =
                                    |ui: &mut egui::Ui,
                                     label: &str,
                                     val: &str,
                                     memo_tag: MemoFieldTag,
                                     can_open: bool,
                                     is_email: bool,
                                     copy_req: &mut Option<(String, String)>,
                                     open_req: &mut Option<String>,
                                     memo_tag_req: &mut Option<MemoFieldTag>| {
                                        ui.horizontal(|ui| {
                                            ui.add_sized(
                                                [88.0, 20.0],
                                                egui::Label::new(
                                                    RichText::new(label)
                                                        .family(bold_family())
                                                        .size(12.5)
                                                        .color(p.text_muted),
                                                ),
                                            );
                                            ui.label(
                                                RichText::new(val)
                                                    .size(13.0)
                                                    .color(p.text_primary),
                                            );
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if ui
                                                        .small_button("+메모")
                                                        .on_hover_text(format!(
                                                            "[{}] 태그로 하단 메모 작성",
                                                            memo_tag.label_ko()
                                                        ))
                                                        .clicked()
                                                    {
                                                        *memo_tag_req = Some(memo_tag);
                                                    }
                                                    if ui
                                                        .small_button("복사")
                                                        .on_hover_text("클립보드에 복사")
                                                        .clicked()
                                                    {
                                                        *copy_req = Some((
                                                            label.to_string(),
                                                            val.to_string(),
                                                        ));
                                                    }
                                                    if can_open
                                                        && ui
                                                            .small_button("열기")
                                                            .on_hover_text("브라우저/메일로 열기")
                                                            .clicked()
                                                    {
                                                        let target = if is_email {
                                                            format!("mailto:{val}")
                                                        } else {
                                                            val.to_string()
                                                        };
                                                        *open_req = Some(target);
                                                    }
                                                },
                                            );
                                        });
                                    };

                                let foreign_eff = showing_foreign
                                    .then(|| card.profile.effective_foreign_profile())
                                    .flatten();
                                let display_company_str = foreign_eff
                                    .as_ref()
                                    .map(|fp| fp.display_company(card.profile.display_company()))
                                    .unwrap_or_else(|| card.profile.display_company());
                                let display_role_str = foreign_eff
                                    .as_ref()
                                    .map(|fp| {
                                        let r = fp.role_summary();
                                        if r.is_empty() {
                                            card.profile.role_summary()
                                        } else {
                                            r
                                        }
                                    })
                                    .unwrap_or_else(|| card.profile.role_summary());
                                let display_mobiles: &[String] = foreign_eff
                                    .as_ref()
                                    .filter(|fp| !fp.mobiles.is_empty())
                                    .map(|fp| fp.mobiles.as_slice())
                                    .unwrap_or(card.profile.mobiles.as_slice());
                                let display_phones: &[String] = foreign_eff
                                    .as_ref()
                                    .filter(|fp| !fp.phones.is_empty())
                                    .map(|fp| fp.phones.as_slice())
                                    .unwrap_or(card.profile.phones.as_slice());
                                let display_faxes: &[String] = foreign_eff
                                    .as_ref()
                                    .filter(|fp| !fp.faxes.is_empty())
                                    .map(|fp| fp.faxes.as_slice())
                                    .unwrap_or(card.profile.faxes.as_slice());
                                let display_emails: &[String] = foreign_eff
                                    .as_ref()
                                    .filter(|fp| !fp.emails.is_empty())
                                    .map(|fp| fp.emails.as_slice())
                                    .unwrap_or(card.profile.emails.as_slice());
                                let display_addresses: &[String] = foreign_eff
                                    .as_ref()
                                    .filter(|fp| !fp.addresses.is_empty())
                                    .map(|fp| fp.addresses.as_slice())
                                    .unwrap_or(card.profile.addresses.as_slice());
                                let display_websites: &[String] = foreign_eff
                                    .as_ref()
                                    .filter(|fp| !fp.websites.is_empty())
                                    .map(|fp| fp.websites.as_slice())
                                    .unwrap_or(card.profile.websites.as_slice());

                                let display_direct_phones: &[String] = foreign_eff
                                    .as_ref()
                                    .filter(|fp| !fp.direct_phones.is_empty())
                                    .map(|fp| fp.direct_phones.as_slice())
                                    .unwrap_or(card.profile.direct_phones.as_slice());
                                let display_credentials: &[String] = foreign_eff
                                    .as_ref()
                                    .filter(|fp| !fp.credentials.is_empty())
                                    .map(|fp| fp.credentials.as_slice())
                                    .unwrap_or(card.profile.credentials.as_slice());
                                let display_sec_aff: &[String] = foreign_eff
                                    .as_ref()
                                    .filter(|fp| !fp.secondary_affiliations.is_empty())
                                    .map(|fp| fp.secondary_affiliations.as_slice())
                                    .unwrap_or(card.profile.secondary_affiliations.as_slice());
                                let display_postal: &str = foreign_eff
                                    .as_ref()
                                    .map(|fp| fp.postal_code.as_str())
                                    .filter(|s| !s.trim().is_empty())
                                    .unwrap_or(card.profile.postal_code.as_str());
                                let display_sns: &[String] = foreign_eff
                                    .as_ref()
                                    .filter(|fp| !fp.sns_links.is_empty())
                                    .map(|fp| fp.sns_links.as_slice())
                                    .unwrap_or(card.profile.sns_links.as_slice());
                                let display_biz: &[String] = foreign_eff
                                    .as_ref()
                                    .filter(|fp| !fp.business_areas.is_empty())
                                    .map(|fp| fp.business_areas.as_slice())
                                    .unwrap_or(card.profile.business_areas.as_slice());
                                let display_career: &[String] = foreign_eff
                                    .as_ref()
                                    .filter(|fp| !fp.career_history.is_empty())
                                    .map(|fp| fp.career_history.as_slice())
                                    .unwrap_or(card.profile.career_history.as_slice());
                                let display_slogan: &str = foreign_eff
                                    .as_ref()
                                    .map(|fp| fp.slogan.as_str())
                                    .filter(|s| !s.trim().is_empty())
                                    .unwrap_or(card.profile.slogan.as_str());

                                // Mandatory dual company row: [Logo Image] + [Company Text]
                                ui.horizontal(|ui| {
                                    ui.add_sized(
                                        [88.0, 20.0],
                                        egui::Label::new(
                                            RichText::new("회사명")
                                                .family(bold_family())
                                                .size(12.5)
                                                .color(p.text_muted),
                                        ),
                                    );
                                    render_dual_company_inline_text(
                                        ui,
                                        &card,
                                        logo_tex.as_ref(),
                                        display_company_str,
                                        20.0,
                                        13.0,
                                        p.text_primary,
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui
                                                .small_button("+메모")
                                                .on_hover_text("[회사] 태그로 하단 메모 작성")
                                                .clicked()
                                            {
                                                memo_tag_req = Some(MemoFieldTag::Company);
                                            }
                                            if ui
                                                .small_button("복사")
                                                .on_hover_text("회사명 복사")
                                                .clicked()
                                            {
                                                copy_req = Some((
                                                    "회사명".to_string(),
                                                    display_company_str.to_string(),
                                                ));
                                            }
                                        },
                                    );
                                });
                                if !showing_foreign && !card.profile.name_hanja.trim().is_empty() {
                                    render_action_row(
                                        ui,
                                        "한자 성명",
                                        &card.profile.name_hanja,
                                        MemoFieldTag::General,
                                        false,
                                        false,
                                        &mut copy_req,
                                        &mut open_req,
                                        &mut memo_tag_req,
                                    );
                                }
                                if !display_role_str.is_empty() {
                                    render_action_row(
                                        ui,
                                        "부서/직책",
                                        &display_role_str,
                                        MemoFieldTag::DepartmentTitle,
                                        false,
                                        false,
                                        &mut copy_req,
                                        &mut open_req,
                                        &mut memo_tag_req,
                                    );
                                }
                                if !display_credentials.is_empty() {
                                    render_action_row(
                                        ui,
                                        "학위·자격",
                                        &display_credentials.join(", "),
                                        MemoFieldTag::DepartmentTitle,
                                        false,
                                        false,
                                        &mut copy_req,
                                        &mut open_req,
                                        &mut memo_tag_req,
                                    );
                                }
                                for aff in display_sec_aff {
                                    render_action_row(
                                        ui,
                                        "겸임 소속",
                                        aff,
                                        MemoFieldTag::Company,
                                        false,
                                        false,
                                        &mut copy_req,
                                        &mut open_req,
                                        &mut memo_tag_req,
                                    );
                                }
                                for m in display_mobiles {
                                    render_action_row(
                                        ui,
                                        "휴대폰",
                                        m,
                                        MemoFieldTag::Phone,
                                        false,
                                        false,
                                        &mut copy_req,
                                        &mut open_req,
                                        &mut memo_tag_req,
                                    );
                                }
                                for ph in display_phones {
                                    render_action_row(
                                        ui,
                                        "유선전화",
                                        ph,
                                        MemoFieldTag::Phone,
                                        false,
                                        false,
                                        &mut copy_req,
                                        &mut open_req,
                                        &mut memo_tag_req,
                                    );
                                }
                                for dph in display_direct_phones {
                                    render_action_row(
                                        ui,
                                        "직통전화",
                                        dph,
                                        MemoFieldTag::Phone,
                                        false,
                                        false,
                                        &mut copy_req,
                                        &mut open_req,
                                        &mut memo_tag_req,
                                    );
                                }
                                for fx in display_faxes {
                                    render_action_row(
                                        ui,
                                        "팩스",
                                        fx,
                                        MemoFieldTag::Phone,
                                        false,
                                        false,
                                        &mut copy_req,
                                        &mut open_req,
                                        &mut memo_tag_req,
                                    );
                                }
                                for em in display_emails {
                                    render_action_row(
                                        ui,
                                        "이메일",
                                        em,
                                        MemoFieldTag::Email,
                                        true,
                                        true,
                                        &mut copy_req,
                                        &mut open_req,
                                        &mut memo_tag_req,
                                    );
                                }
                                if !display_postal.trim().is_empty() {
                                    render_action_row(
                                        ui,
                                        "우편번호",
                                        display_postal,
                                        MemoFieldTag::Address,
                                        false,
                                        false,
                                        &mut copy_req,
                                        &mut open_req,
                                        &mut memo_tag_req,
                                    );
                                }
                                for addr in display_addresses {
                                    render_action_row(
                                        ui,
                                        "주소",
                                        addr,
                                        MemoFieldTag::Address,
                                        false,
                                        false,
                                        &mut copy_req,
                                        &mut open_req,
                                        &mut memo_tag_req,
                                    );
                                }
                                for web in display_websites {
                                    render_action_row(
                                        ui,
                                        "웹사이트",
                                        web,
                                        MemoFieldTag::Company,
                                        true,
                                        false,
                                        &mut copy_req,
                                        &mut open_req,
                                        &mut memo_tag_req,
                                    );
                                }
                                for sns in display_sns {
                                    let is_link = sns.starts_with("http")
                                        || sns.contains(".com/")
                                        || sns.contains(".kr/");
                                    render_action_row(
                                        ui,
                                        "SNS/채널",
                                        sns,
                                        MemoFieldTag::General,
                                        is_link,
                                        false,
                                        &mut copy_req,
                                        &mut open_req,
                                        &mut memo_tag_req,
                                    );
                                }
                                if !display_biz.is_empty() {
                                    render_action_row(
                                        ui,
                                        "주요 업무",
                                        &display_biz.join(" · "),
                                        MemoFieldTag::Company,
                                        false,
                                        false,
                                        &mut copy_req,
                                        &mut open_req,
                                        &mut memo_tag_req,
                                    );
                                }
                                for ch in display_career {
                                    render_action_row(
                                        ui,
                                        "주요 경력",
                                        ch,
                                        MemoFieldTag::General,
                                        false,
                                        false,
                                        &mut copy_req,
                                        &mut open_req,
                                        &mut memo_tag_req,
                                    );
                                }
                                if !card.profile.certifications.is_empty() {
                                    render_action_row(
                                        ui,
                                        "인증·지정",
                                        &card.profile.certifications.join(", "),
                                        MemoFieldTag::Company,
                                        false,
                                        false,
                                        &mut copy_req,
                                        &mut open_req,
                                        &mut memo_tag_req,
                                    );
                                }
                                if !display_slogan.trim().is_empty() {
                                    render_action_row(
                                        ui,
                                        "슬로건",
                                        display_slogan,
                                        MemoFieldTag::Company,
                                        false,
                                        false,
                                        &mut copy_req,
                                        &mut open_req,
                                        &mut memo_tag_req,
                                    );
                                }
                                for extra in &card.profile.extra_fields {
                                    if !extra.value.trim().is_empty() {
                                        let lbl = if extra.label.trim().is_empty() {
                                            "기타"
                                        } else {
                                            extra.label.trim()
                                        };
                                        render_action_row(
                                            ui,
                                            lbl,
                                            &extra.value,
                                            MemoFieldTag::General,
                                            extra.value.starts_with("http"),
                                            false,
                                            &mut copy_req,
                                            &mut open_req,
                                            &mut memo_tag_req,
                                        );
                                    }
                                }

                                if let Some((lbl, txt)) = copy_req {
                                    self.copy_text(&lbl, &txt);
                                }
                                if let Some(url) = open_req {
                                    self.open_url(&url);
                                }
                                if let Some(tag) = memo_tag_req {
                                    self.memo_panel.focus_with_tag(tag);
                                }

                                // Side-by-side preview of stored original card images (front & back)
                                let front_thumb = card
                                    .assets
                                    .original_front
                                    .as_deref()
                                    .and_then(|f| {
                                        let path = self.repo.asset_path(&card.id, f)?;
                                        let key = card_asset_key(&card.id, f);
                                        self.textures.get_or_load_path(ctx, &key, &path)
                                    });
                                let back_thumb = card
                                    .assets
                                    .original_back
                                    .as_deref()
                                    .and_then(|f| {
                                        let path = self.repo.asset_path(&card.id, f)?;
                                        let key = card_asset_key(&card.id, f);
                                        self.textures.get_or_load_path(ctx, &key, &path)
                                    });
                                if front_thumb.is_some() || back_thumb.is_some() {
                                    ui.add_space(12.0);
                                    ui.separator();
                                    ui.add_space(8.0);
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(
                                                if front_thumb.is_some() && back_thumb.is_some() {
                                                    "저장된 명함 원본 이미지 (앞면 · 뒷면)"
                                                } else {
                                                    "저장된 명함 원본 이미지"
                                                },
                                            )
                                            .family(bold_family())
                                            .size(12.5)
                                            .color(p.text_muted),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if ui
                                                    .small_button("큰 창으로 확대/회전 보기")
                                                    .clicked()
                                                {
                                                    let side = if front_thumb.is_some() {
                                                        CardSide::Front
                                                    } else {
                                                        CardSide::Back
                                                    };
                                                    self.open_original_viewer_side(&card, side);
                                                }
                                            },
                                        );
                                    });
                                    ui.add_space(6.0);
                                    let avail_w = ui.available_width();
                                    if let (Some(ftex), Some(btex)) =
                                        (front_thumb.as_ref(), back_thumb.as_ref())
                                    {
                                        if avail_w >= 820.0 {
                                            let img_w = ((avail_w - 20.0) * 0.5).min(620.0);
                                            ui.columns(2, |cols| {
                                                cols[0].vertical(|ui| {
                                                    ui.label(
                                                        RichText::new("앞면 (클릭 시 크게 보기)")
                                                            .size(11.0)
                                                            .color(p.text_muted),
                                                    );
                                                    let resp = ui.add(
                                                        egui::Image::new(ftex)
                                                            .max_size(Vec2::new(img_w, 400.0))
                                                            .corner_radius(CornerRadius::same(8))
                                                            .sense(egui::Sense::click()),
                                                    );
                                                    if resp.clicked() {
                                                        self.open_original_viewer_side(
                                                            &card,
                                                            CardSide::Front,
                                                        );
                                                    }
                                                });
                                                cols[1].vertical(|ui| {
                                                    ui.label(
                                                        RichText::new("뒷면 (클릭 시 크게 보기)")
                                                            .size(11.0)
                                                            .color(p.text_muted),
                                                    );
                                                    let resp = ui.add(
                                                        egui::Image::new(btex)
                                                            .max_size(Vec2::new(img_w, 400.0))
                                                            .corner_radius(CornerRadius::same(8))
                                                            .sense(egui::Sense::click()),
                                                    );
                                                    if resp.clicked() {
                                                        self.open_original_viewer_side(
                                                            &card,
                                                            CardSide::Back,
                                                        );
                                                    }
                                                });
                                            });
                                        } else {
                                            let img_w = (avail_w - 8.0).min(760.0);
                                            ui.vertical(|ui| {
                                                ui.label(
                                                    RichText::new("앞면 (클릭 시 크게 보기)")
                                                        .size(11.0)
                                                        .color(p.text_muted),
                                                );
                                                if ui
                                                    .add(
                                                        egui::Image::new(ftex)
                                                            .max_size(Vec2::new(img_w, 440.0))
                                                            .corner_radius(CornerRadius::same(8))
                                                            .sense(egui::Sense::click()),
                                                    )
                                                    .clicked()
                                                {
                                                    self.open_original_viewer_side(
                                                        &card,
                                                        CardSide::Front,
                                                    );
                                                }
                                                ui.add_space(10.0);
                                                ui.label(
                                                    RichText::new("뒷면 (클릭 시 크게 보기)")
                                                        .size(11.0)
                                                        .color(p.text_muted),
                                                );
                                                if ui
                                                    .add(
                                                        egui::Image::new(btex)
                                                            .max_size(Vec2::new(img_w, 440.0))
                                                            .corner_radius(CornerRadius::same(8))
                                                            .sense(egui::Sense::click()),
                                                    )
                                                    .clicked()
                                                {
                                                    self.open_original_viewer_side(
                                                        &card,
                                                        CardSide::Back,
                                                    );
                                                }
                                            });
                                        }
                                    } else if let Some(tex) =
                                        front_thumb.as_ref().or(back_thumb.as_ref())
                                    {
                                        let side = if front_thumb.is_some() {
                                            CardSide::Front
                                        } else {
                                            CardSide::Back
                                        };
                                        let img_w = (avail_w - 8.0).clamp(320.0, 860.0);
                                        let resp = ui.add(
                                            egui::Image::new(tex)
                                                .max_size(Vec2::new(img_w, 500.0))
                                                .corner_radius(CornerRadius::same(8))
                                                .sense(egui::Sense::click()),
                                        );
                                        if resp
                                            .on_hover_text("클릭하면 큰 창으로 확대합니다")
                                            .clicked()
                                        {
                                            self.open_original_viewer_side(&card, side);
                                        }
                                    }
                                }
                            });

                        ui.add_space(16.0);

                        // Cumulative Memos Directly Underneath Profile
                        match self.memo_panel.render(ui, &card, p) {
                            MemoAction::None => {}
                            MemoAction::Add {
                                card_id,
                                tag,
                                content,
                                is_important,
                            } => {
                                if self
                                    .repo
                                    .add_memo(&card_id, tag, content, is_important, "pc-windows")
                                    .is_ok()
                                {
                                    self.reload_cards();
                                    self.toasts.push(ToastKind::Success, "메모를 추가했습니다.");
                                }
                            }
                            MemoAction::ToggleImportant {
                                card_id,
                                memo_id,
                                is_important,
                            } => {
                                if self
                                    .repo
                                    .set_memo_important(
                                        &card_id,
                                        &memo_id,
                                        is_important,
                                        "pc-windows",
                                    )
                                    .is_ok()
                                {
                                    self.reload_cards();
                                }
                            }
                            MemoAction::Update {
                                card_id,
                                memo_id,
                                tag,
                                content,
                                is_important,
                            } => {
                                if self
                                    .repo
                                    .update_memo(
                                        &card_id,
                                        &memo_id,
                                        tag,
                                        content,
                                        is_important,
                                        "pc-windows",
                                    )
                                    .is_ok()
                                {
                                    self.reload_cards();
                                    self.toasts.push(ToastKind::Success, "메모를 수정했습니다.");
                                }
                            }
                            MemoAction::Delete { card_id, memo_id } => {
                                if self
                                    .repo
                                    .delete_memo(&card_id, &memo_id, "pc-windows")
                                    .is_ok()
                                {
                                    self.reload_cards();
                                    self.toasts.push(ToastKind::Info, "메모를 삭제했습니다.");
                                }
                            }
                        }
                    });
            });
    }

    fn render_form_modal(&mut self, ctx: &egui::Context, p: Palette) {
        let Some(mut draft) = self.form_draft.take() else {
            return;
        };
        let is_edit = draft.editing_id.is_some();
        let title = if is_edit {
            "명함 정보 편집"
        } else {
            "새 명함 등록"
        };
        let mut keep_open = true;
        let mut cancel_clicked = false;
        let mut save_clicked = false;
        let mut open_draft_viewer = false;

        let mut trigger_extract_img: Option<image::DynamicImage> = None;
        let mut trigger_extract_back_img: Option<image::DynamicImage> = None;
        let (default_pos, default_size) = responsive_window_rect(ctx, 1180.0, 780.0);

        egui::Window::new(title)
            .id(egui::Id::new("veridex_card_form_modal"))
            .collapsible(false)
            .resizable(true)
            .movable(true)
            .default_pos(default_pos)
            .default_size(default_size)
            .min_size([720.0, 500.0])
            .constrain_to(ctx.screen_rect())
            .open(&mut keep_open)
            .show(ctx, |ui| {
                // Top action toolbar
                ui.horizontal_wrapped(|ui| {
                    if ui.button("앞면 불러오기 (이미지/PDF)...").clicked() {
                        if let Some(img) = pick_image_file("명함 앞면 이미지/PDF 선택") {
                            if self.auto_extract_on_import {
                                trigger_extract_img = Some(img.clone());
                            }
                            draft.front_image = Some(img);
                            draft.front_image_dirty = true;
                            draft.preview_side = CardSide::Front;
                            self.textures.remove("draft::front");
                        }
                    }
                    if ui.button("뒷면 불러오기 (이미지/PDF)...").clicked() {
                        if let Some(img) = pick_image_file("명함 뒷면 이미지/PDF 선택") {
                            if self.auto_extract_on_import {
                                trigger_extract_back_img = Some(img.clone());
                            }
                            draft.back_image = Some(img);
                            draft.back_image_dirty = true;
                            draft.preview_side = CardSide::Back;
                            self.textures.remove("draft::back");
                        }
                    }
                    if let Some(ref front) = draft.front_image {
                        if self.extracting {
                            ui.spinner();
                            ui.label(
                                RichText::new("앞면 분석 중...")
                                    .size(12.0)
                                    .color(p.accent_navy),
                            );
                        } else if ui
                            .button("앞면 자동 추출")
                            .on_hover_text("앞면에서 인적사항·로고·인물사진·배경을 추출합니다")
                            .clicked()
                        {
                            trigger_extract_img = Some(front.clone());
                        }
                    }
                    if let Some(ref back) = draft.back_image {
                        if self.extracting_back {
                            ui.spinner();
                            ui.label(
                                RichText::new("뒷면 분석 중...")
                                    .size(12.0)
                                    .color(p.accent_navy),
                            );
                        } else if ui
                            .button("뒷면 외국어 추출")
                            .on_hover_text("뒷면에서 외국어 신상명세를 OCR 추출합니다")
                            .clicked()
                        {
                            trigger_extract_back_img = Some(back.clone());
                        }
                    }
                });
                ui.add_space(6.0);
                ui.separator();
                ui.add_space(6.0);

                let has_images = draft.front_image.is_some() || draft.back_image.is_some();
                let footer_h = 54.0_f32;
                let body_h = (ui.available_height() - footer_h).max(180.0);
                let total_w = ui.available_width();
                let side_by_side = has_images && total_w >= 860.0;

                let render_preview_pane =
                    |ui: &mut egui::Ui,
                     draft: &mut CardFormDraft,
                     textures: &mut TextureCache,
                     max_h: f32,
                     open_viewer_flag: &mut bool| {
                        ui.horizontal_wrapped(|ui| {
                            if draft.front_image.is_some()
                                && ui
                                    .selectable_label(
                                        draft.preview_side == CardSide::Front,
                                        "앞면 원본",
                                    )
                                    .clicked()
                            {
                                draft.preview_side = CardSide::Front;
                            }
                            if draft.back_image.is_some()
                                && ui
                                    .selectable_label(
                                        draft.preview_side == CardSide::Back,
                                        "뒷면 원본",
                                    )
                                    .clicked()
                            {
                                draft.preview_side = CardSide::Back;
                            }
                            ui.separator();
                            if ui.selectable_label(draft.preview_fit, "맞춤").clicked() {
                                draft.preview_fit = true;
                                draft.preview_zoom = 1.0;
                            }
                            if ui
                                .add(
                                    egui::Slider::new(&mut draft.preview_zoom, 0.7..=3.0)
                                        .suffix("x"),
                                )
                                .changed()
                            {
                                draft.preview_fit = false;
                            }
                            if ui.small_button("큰 뷰어").clicked() {
                                *open_viewer_flag = true;
                            }
                        });
                        ui.add_space(4.0);

                        let active = match draft.preview_side {
                            CardSide::Front => {
                                draft.front_image.as_ref().or(draft.back_image.as_ref())
                            }
                            CardSide::Back => {
                                draft.back_image.as_ref().or(draft.front_image.as_ref())
                            }
                        };
                        let tex_key =
                            if draft.preview_side == CardSide::Back && draft.back_image.is_some() {
                                "draft::back"
                            } else {
                                "draft::front"
                            };

                        if let Some(img) = active {
                            let tex = textures.put_image(ctx, tex_key, img);
                            let iw = img.width().max(1) as f32;
                            let ih = img.height().max(1) as f32;
                            let avail_w = (ui.available_width() - 10.0).max(240.0);
                            let asset_strip_h = if draft.extracted_logo.is_some()
                                || draft.extracted_portrait.is_some()
                            {
                                78.0
                            } else {
                                0.0
                            };
                            let viewport_h = (max_h - 40.0 - asset_strip_h).max(160.0);
                            let disp = if draft.preview_fit {
                                let s = (avail_w / iw).min(viewport_h / ih);
                                Vec2::new(iw * s, ih * s)
                            } else {
                                let base_w = avail_w;
                                let base_h = ih * (base_w / iw);
                                Vec2::new(base_w * draft.preview_zoom, base_h * draft.preview_zoom)
                            };
                            ScrollArea::both()
                                .id_salt("draft_preview_scroll")
                                .max_height(viewport_h)
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.vertical_centered(|ui| {
                                        let resp = ui.add(
                                            egui::Image::new(&tex)
                                                .fit_to_exact_size(disp)
                                                .corner_radius(CornerRadius::same(8))
                                                .sense(egui::Sense::click()),
                                        );
                                        if resp.on_hover_text("클릭하면 큰 뷰어로 엽니다").clicked()
                                        {
                                            *open_viewer_flag = true;
                                        }
                                    });
                                });
                        }
                        if draft.extracted_logo.is_some() || draft.extracted_portrait.is_some() {
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                if let Some(ref logo) = draft.extracted_logo {
                                    let ltex = textures.put_image(ctx, "draft::logo", logo);
                                    ui.label(RichText::new("로고").size(10.5).color(p.text_muted));
                                    ui.add(egui::Image::new(&ltex).max_size(Vec2::new(96.0, 56.0)));
                                }
                                if let Some(ref pt) = draft.extracted_portrait {
                                    let ptex = textures.put_image(ctx, "draft::portrait", pt);
                                    ui.add_space(8.0);
                                    ui.label(RichText::new("인물").size(10.5).color(p.text_muted));
                                    ui.add(egui::Image::new(&ptex).max_size(Vec2::new(56.0, 60.0)));
                                }
                            });
                        }
                    };

                let render_fields_pane = |ui: &mut egui::Ui, draft: &mut CardFormDraft| {
                    ui.horizontal(|ui| {
                        ui.selectable_value(
                            &mut draft.editing_foreign_tab,
                            false,
                            "한국어 신상명세 (앞면)",
                        );
                        ui.selectable_value(
                            &mut draft.editing_foreign_tab,
                            true,
                            "외국어 신상명세 (뒷면/영문)",
                        );
                    });
                    ui.separator();
                    ui.add_space(6.0);

                    let input_w = (ui.available_width() - 135.0).max(200.0);
                    if !draft.editing_foreign_tab {
                        ui.label(
                            RichText::new("기본 인적사항")
                                .family(bold_family())
                                .size(12.0)
                                .color(p.accent_navy),
                        );
                        ui.add_space(4.0);
                        egui::Grid::new("card_form_grid")
                            .num_columns(2)
                            .spacing([12.0, 7.0])
                            .show(ui, |ui| {
                                form_row(ui, "성명 *", &mut draft.name, "홍길동", input_w);
                                form_row(ui, "한자 성명", &mut draft.name_hanja, "洪吉童", input_w);
                                form_row(
                                    ui,
                                    "영문/부기 성명",
                                    &mut draft.name_sub,
                                    "Hong Gil-dong",
                                    input_w,
                                );
                                form_row(
                                    ui,
                                    "회사/기관명 *",
                                    &mut draft.company,
                                    "(주)테크노베이션",
                                    input_w,
                                );
                                form_row(
                                    ui,
                                    "영문/부기 회사명",
                                    &mut draft.company_sub,
                                    "TECHNOVATION Inc.",
                                    input_w,
                                );
                                form_row(
                                    ui,
                                    "부서명",
                                    &mut draft.department,
                                    "AI솔루션본부",
                                    input_w,
                                );
                                form_row(ui, "직책/직급", &mut draft.title, "수석연구원", input_w);
                                form_row(ui, "우편번호", &mut draft.postal_code, "06234", input_w);
                                form_row(
                                    ui,
                                    "기관 슬로건",
                                    &mut draft.slogan,
                                    "미래를 여는 혁신",
                                    input_w,
                                );
                            });

                        ui.add_space(8.0);
                        render_multi_field(
                            ui,
                            "학위·자격·면허",
                            &mut draft.credentials,
                            "예: 공학박사, 변호사, 공인회계사, 기술사",
                            p,
                        );
                        ui.add_space(6.0);
                        render_multi_field(
                            ui,
                            "겸임 소속·겸직",
                            &mut draft.secondary_affiliations,
                            "예: OO대학교 특임교수, OO협회 자문위원",
                            p,
                        );

                        ui.add_space(10.0);
                        ui.separator();
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("연락처·온라인")
                                .family(bold_family())
                                .size(12.0)
                                .color(p.accent_navy),
                        );
                        ui.add_space(4.0);
                        render_multi_field(ui, "휴대폰", &mut draft.mobiles, "010-1234-5678", p);
                        ui.add_space(5.0);
                        render_multi_field(
                            ui,
                            "유선/대표전화",
                            &mut draft.phones,
                            "02-987-6543",
                            p,
                        );
                        ui.add_space(5.0);
                        render_multi_field(
                            ui,
                            "직통/내선번호",
                            &mut draft.direct_phones,
                            "02-987-6548",
                            p,
                        );
                        ui.add_space(5.0);
                        render_multi_field(ui, "팩스", &mut draft.faxes, "02-987-6544", p);
                        ui.add_space(5.0);
                        render_multi_field(ui, "이메일", &mut draft.emails, "user@company.com", p);
                        ui.add_space(5.0);
                        render_multi_field(
                            ui,
                            "주소 (본사/지사 등)",
                            &mut draft.addresses,
                            "서울특별시 강남구 테헤란로 123",
                            p,
                        );
                        ui.add_space(5.0);
                        render_multi_field(
                            ui,
                            "웹사이트",
                            &mut draft.websites,
                            "https://www.company.com",
                            p,
                        );
                        ui.add_space(5.0);
                        render_multi_field(
                            ui,
                            "SNS·유튜브·QR",
                            &mut draft.sns_links,
                            "https://instagram.com/...",
                            p,
                        );

                        ui.add_space(10.0);
                        ui.separator();
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("상세 이력·인증")
                                .family(bold_family())
                                .size(12.0)
                                .color(p.accent_navy),
                        );
                        ui.add_space(4.0);
                        render_multi_field(
                            ui,
                            "주요 업무·사업분야·진료과목",
                            &mut draft.business_areas,
                            "예: 기업자문, 설비공사, 통증클리닉",
                            p,
                        );
                        ui.add_space(5.0);
                        render_multi_field(
                            ui,
                            "주요 경력·약력",
                            &mut draft.career_history,
                            "예: (전) OO연구원 팀장",
                            p,
                        );
                        ui.add_space(5.0);
                        render_multi_field(
                            ui,
                            "인증·지정 마크",
                            &mut draft.certifications,
                            "예: ISO 9001, 여성기업",
                            p,
                        );
                        ui.add_space(5.0);
                        render_extra_fields_editor(ui, &mut draft.extra_fields, p);
                    } else {
                        egui::Grid::new("card_foreign_form_grid")
                            .num_columns(2)
                            .spacing([12.0, 7.0])
                            .show(ui, |ui| {
                                form_row(
                                    ui,
                                    "언어 표기",
                                    &mut draft.foreign.language_hint,
                                    "EN / JP / CN 등",
                                    input_w,
                                );
                                form_row(
                                    ui,
                                    "외국어 성명",
                                    &mut draft.foreign.name,
                                    "Gil-dong Hong",
                                    input_w,
                                );
                                form_row(
                                    ui,
                                    "외국어 회사명",
                                    &mut draft.foreign.company,
                                    "TECHNOVATION Inc.",
                                    input_w,
                                );
                                form_row(
                                    ui,
                                    "외국어 부서",
                                    &mut draft.foreign.department,
                                    "AI Solutions Division",
                                    input_w,
                                );
                                form_row(
                                    ui,
                                    "외국어 직책",
                                    &mut draft.foreign.title,
                                    "Principal Researcher",
                                    input_w,
                                );
                                form_row(
                                    ui,
                                    "우편번호",
                                    &mut draft.foreign.postal_code,
                                    "06234",
                                    input_w,
                                );
                                form_row(
                                    ui,
                                    "슬로건",
                                    &mut draft.foreign.slogan,
                                    "Innovating the Future",
                                    input_w,
                                );
                            });

                        ui.add_space(8.0);
                        render_multi_field(
                            ui,
                            "학위·자격 (외국어)",
                            &mut draft.foreign.credentials,
                            "Ph.D., CPA, FRM",
                            p,
                        );
                        ui.add_space(5.0);
                        render_multi_field(
                            ui,
                            "겸임 소속 (외국어)",
                            &mut draft.foreign.secondary_affiliations,
                            "Adjunct Professor",
                            p,
                        );
                        ui.add_space(8.0);
                        ui.separator();
                        ui.add_space(6.0);
                        render_multi_field(
                            ui,
                            "휴대폰 (국제)",
                            &mut draft.foreign.mobiles,
                            "+82-10-1234-5678",
                            p,
                        );
                        ui.add_space(5.0);
                        render_multi_field(
                            ui,
                            "유선전화 (국제)",
                            &mut draft.foreign.phones,
                            "+82-2-987-6543",
                            p,
                        );
                        ui.add_space(5.0);
                        render_multi_field(
                            ui,
                            "직통전화 (국제)",
                            &mut draft.foreign.direct_phones,
                            "+82-2-987-6548",
                            p,
                        );
                        ui.add_space(5.0);
                        render_multi_field(
                            ui,
                            "팩스 (국제)",
                            &mut draft.foreign.faxes,
                            "+82-2-987-6544",
                            p,
                        );
                        ui.add_space(5.0);
                        render_multi_field(
                            ui,
                            "이메일",
                            &mut draft.foreign.emails,
                            "user@company.com",
                            p,
                        );
                        ui.add_space(5.0);
                        render_multi_field(
                            ui,
                            "외국어 주소",
                            &mut draft.foreign.addresses,
                            "123 Teheran-ro, Gangnam-gu, Seoul, Korea",
                            p,
                        );
                        ui.add_space(5.0);
                        render_multi_field(
                            ui,
                            "웹사이트",
                            &mut draft.foreign.websites,
                            "https://www.company.com",
                            p,
                        );
                        ui.add_space(5.0);
                        render_multi_field(
                            ui,
                            "SNS/채널",
                            &mut draft.foreign.sns_links,
                            "https://linkedin.com/in/...",
                            p,
                        );
                        ui.add_space(5.0);
                        render_multi_field(
                            ui,
                            "주요 업무 (외국어)",
                            &mut draft.foreign.business_areas,
                            "Consulting",
                            p,
                        );
                        ui.add_space(5.0);
                        render_multi_field(
                            ui,
                            "주요 경력 (외국어)",
                            &mut draft.foreign.career_history,
                            "Former Director",
                            p,
                        );
                    }
                };

                if side_by_side {
                    let left_w = (total_w * 0.48).clamp(360.0, 720.0);
                    let right_w = (total_w - left_w - 22.0).max(360.0);
                    ui.allocate_ui_with_layout(
                        Vec2::new(total_w, body_h),
                        egui::Layout::left_to_right(egui::Align::TOP),
                        |ui| {
                            ui.allocate_ui_with_layout(
                                Vec2::new(left_w, body_h),
                                egui::Layout::top_down(egui::Align::LEFT),
                                |ui| {
                                    render_preview_pane(
                                        ui,
                                        &mut draft,
                                        &mut self.textures,
                                        body_h,
                                        &mut open_draft_viewer,
                                    );
                                },
                            );
                            ui.separator();
                            ui.allocate_ui_with_layout(
                                Vec2::new(right_w, body_h),
                                egui::Layout::top_down(egui::Align::LEFT),
                                |ui| {
                                    ScrollArea::vertical()
                                        .id_salt("card_form_fields_scroll")
                                        .auto_shrink([false, false])
                                        .show(ui, |ui| {
                                            render_fields_pane(ui, &mut draft);
                                        });
                                },
                            );
                        },
                    );
                } else {
                    ScrollArea::vertical()
                        .id_salt("card_form_stack_scroll")
                        .max_height(body_h)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if has_images {
                                render_preview_pane(
                                    ui,
                                    &mut draft,
                                    &mut self.textures,
                                    360.0,
                                    &mut open_draft_viewer,
                                );
                                ui.add_space(10.0);
                                ui.separator();
                                ui.add_space(6.0);
                            }
                            render_fields_pane(ui, &mut draft);
                        });
                }

                // Pinned bottom validation & save footer
                ui.add_space(6.0);
                ui.separator();
                ui.horizontal(|ui| {
                    let warnings = draft.validation_warnings();
                    if let Some(first_w) = warnings.first() {
                        ui.label(
                            RichText::new(format!("⚠ {first_w}"))
                                .size(11.5)
                                .color(p.important_border),
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let save_btn = egui::Button::new(
                            RichText::new("저장")
                                .family(bold_family())
                                .color(Color32::WHITE),
                        )
                        .fill(p.accent_navy);
                        if ui.add(save_btn).clicked() {
                            save_clicked = true;
                        }
                        if ui.button("취소").clicked() {
                            cancel_clicked = true;
                        }
                    });
                });
            });
        if cancel_clicked {
            keep_open = false;
        }

        if open_draft_viewer {
            self.textures.remove("viewer::front");
            self.textures.remove("viewer::back");
            self.viewer = Some(OriginalViewerState::open_side(
                String::new(),
                if draft.name.trim().is_empty() {
                    "편집 중인 명함".into()
                } else {
                    draft.name.clone()
                },
                draft.front_image.clone(),
                draft.back_image.clone(),
                draft.preview_side,
            ));
        }

        if save_clicked {
            self.save_form_draft(draft);
        } else if keep_open {
            self.form_draft = Some(draft);
            if let Some(img) = trigger_extract_img {
                self.trigger_extraction(img);
            }
            if let Some(bimg) = trigger_extract_back_img {
                self.trigger_back_extraction(bimg);
            }
        } else {
            self.textures.remove("draft::front");
            self.textures.remove("draft::back");
            self.textures.remove("draft::logo");
            self.textures.remove("draft::portrait");
        }
    }

    fn render_settings_modal(&mut self, ctx: &egui::Context, p: Palette) {
        let Some(mut modal) = self.settings_modal.take() else {
            return;
        };
        match modal.render(ctx, self.theme_mode, p) {
            SettingsAction::None => {
                self.settings_modal = Some(modal);
            }
            SettingsAction::Close => {}
            SettingsAction::OpenOnboarding => {
                self.onboarding = Some(OnboardingState::new(self.ai_config.mode));
            }
            SettingsAction::ToggleTheme => {
                self.theme_mode = self.theme_mode.toggle();
                apply_executive_theme(ctx, self.theme_mode);
                let mode_str = match self.theme_mode {
                    ThemeMode::Light => "light",
                    ThemeMode::Dark => "dark",
                };
                let _ = self.repo.set_setting("theme_mode", mode_str);
                self.settings_modal = Some(modal);
            }
            SettingsAction::SetGlobalOverlay { enabled, opacity } => {
                let clamped = opacity.clamp(0.0, MAX_OVERLAY_OPACITY);
                self.global_overlay_enabled = enabled;
                self.global_overlay_opacity = clamped;
                let _ = self.repo.set_setting(
                    "global_overlay_enabled",
                    if enabled { "true" } else { "false" },
                );
                let _ = self
                    .repo
                    .set_setting("global_overlay_opacity", &format!("{clamped:.3}"));
                self.settings_modal = Some(modal);
            }
            SettingsAction::ApplyOverlayToAllCards(opacity) => {
                let clamped = opacity.clamp(0.0, MAX_OVERLAY_OPACITY);
                let mut updated = 0usize;
                for c in self.cards.clone() {
                    if let Ok(Some(mut latest)) = self.repo.get_card(&c.id) {
                        latest.visual_theme.overlay_opacity = clamped;
                        latest.touch("pc-windows");
                        if self.repo.upsert_card(&latest, true).is_ok() {
                            updated += 1;
                        }
                    }
                }
                self.reload_cards();
                self.toasts.push(
                    ToastKind::Success,
                    format!(
                        "저장된 명함 {updated}건에 오버레이 투명도 {}%를 일괄 적용했습니다.",
                        (clamped * 100.0).round() as i32
                    ),
                );
                self.settings_modal = Some(modal);
            }
            SettingsAction::SaveApiKey(key) => {
                match store_secret(KEY_AI_API, &key) {
                    Ok(()) => self.toasts.push(
                        ToastKind::Success,
                        "API 키를 OS 보안 키체인에 저장했습니다.",
                    ),
                    Err(e) => self
                        .toasts
                        .push(ToastKind::Error, format!("키 저장 실패: {e}")),
                }
                self.settings_modal = Some(modal);
            }
            SettingsAction::DeleteApiKey => {
                let _ = delete_secret(KEY_AI_API);
                self.toasts
                    .push(ToastKind::Info, "저장된 API 키를 삭제했습니다.");
                self.settings_modal = Some(modal);
            }
            SettingsAction::TestAiConnection {
                config,
                api_key_override,
            } => {
                let api_key = api_key_override
                    .filter(|k| !k.trim().is_empty())
                    .or_else(|| load_secret(KEY_AI_API));
                modal.testing_ai_connection = true;
                modal.ai_test_report = None;
                self.async_bus
                    .send(BackgroundCommand::TestAiConnection { config, api_key });
                self.settings_modal = Some(modal);
            }
            SettingsAction::SaveAiConfig(cfg, auto_ext, batch_prec) => {
                self.ai_config = cfg.clone();
                self.auto_extract_on_import = auto_ext;
                self.batch_precision_mode = batch_prec;
                if let Ok(json) = serde_json::to_string(&cfg) {
                    let _ = self.repo.set_setting("ai_config_json", &json);
                }
                let _ = self.repo.set_setting(
                    "auto_extract_on_import",
                    if auto_ext { "true" } else { "false" },
                );
                let _ = self.repo.set_setting(
                    "batch_precision_mode",
                    if batch_prec { "true" } else { "false" },
                );
                self.toasts.push(ToastKind::Success, "설정을 저장했습니다.");
                self.settings_modal = Some(modal);
            }
            SettingsAction::SaveSyncSettings(ss) => {
                self.sync_settings = ss.clone();
                if let Ok(json) = serde_json::to_string(&ss) {
                    let _ = self.repo.set_setting("sync_settings_json", &json);
                }
                let fp = self.sync_settings.sqlite_file_path.trim();
                modal.sqlite_pw_saved =
                    !fp.is_empty() && has_file_db_password(std::path::Path::new(fp));
                self.refresh_sync_status();
                self.toasts
                    .push(ToastKind::Success, "저장 / 동기화 설정을 저장했습니다.");
                self.settings_modal = Some(modal);
            }
            SettingsAction::PromptFileDbPassword { path, mode } => {
                let pbuf = PathBuf::from(path.trim());
                let is_existing_encrypted = veridex_sync::inspect_file_db(&pbuf)
                    .map(|s| s == veridex_sync::FileDbStatus::EncryptedVault)
                    .unwrap_or(false);
                self.db_password_modal = Some(DbPasswordModalState {
                    path: pbuf,
                    mode,
                    is_existing_encrypted,
                    password: String::new(),
                    confirm: String::new(),
                    error_hint: None,
                });
                self.settings_modal = Some(modal);
            }
            SettingsAction::ClearFileDbPassword(path) => {
                let _ = delete_file_db_password(std::path::Path::new(path.trim()));
                modal.sqlite_pw_saved = false;
                self.toasts.push(
                    ToastKind::Info,
                    "저장된 경량 파일 DB 암호를 보안 키체인에서 삭제했습니다.",
                );
                self.settings_modal = Some(modal);
            }
            SettingsAction::RemoveSyncDevice(device_name) => {
                match self.repo.evict_sync_device(&device_name) {
                    Ok(()) => {
                        self.sync_devices = self.repo.list_sync_devices().unwrap_or_default();
                        modal.registered_devices = self.sync_devices.clone();
                        self.reload_cards();
                        self.toasts.push(
                            ToastKind::Info,
                            format!("동기화 디바이스 '{device_name}' 항목을 제거했습니다."),
                        );
                    }
                    Err(e) => self
                        .toasts
                        .push(ToastKind::Error, format!("디바이스 제거 실패: {e}")),
                }
                self.settings_modal = Some(modal);
            }
            SettingsAction::ConnectGoogleDrive {
                client_id,
                client_secret,
                folder_name,
            } => {
                if client_id.trim().is_empty() {
                    self.toasts
                        .push(ToastKind::Warning, "Google OAuth Client ID를 입력하세요.");
                    self.settings_modal = Some(modal);
                } else {
                    let _ = store_secret(veridex_sync::KEY_GDRIVE_CLIENT_ID, &client_id);
                    if !client_secret.trim().is_empty() {
                        let _ =
                            store_secret(veridex_sync::KEY_GDRIVE_CLIENT_SECRET, &client_secret);
                    }
                    self.sync_settings.gdrive_client_id = client_id.clone();
                    self.sync_settings.gdrive_folder_name = folder_name.clone();
                    if let Ok(json) = serde_json::to_string(&self.sync_settings) {
                        let _ = self.repo.set_setting("sync_settings_json", &json);
                    }
                    self.async_bus.send(BackgroundCommand::ConnectGoogleDrive {
                        client_id,
                        client_secret,
                        folder_name,
                    });
                    self.toasts.push(
                        ToastKind::Info,
                        "브라우저에서 Google 계정 로그인을 완료하세요...",
                    );
                    self.settings_modal = Some(modal);
                }
            }
            SettingsAction::DisconnectGoogleDrive => {
                let _ = delete_secret(veridex_sync::KEY_GDRIVE_REFRESH_TOKEN);
                self.toasts
                    .push(ToastKind::Info, "Google 계정 연결을 해제했습니다.");
                self.settings_modal = Some(modal);
            }
            SettingsAction::ExportCsv => {
                if let Some(path) = rfd::FileDialog::new()
                    .set_title("Excel 호환 CSV 내보내기")
                    .set_file_name("veridex_cards.csv")
                    .add_filter("CSV", &["csv"])
                    .save_file()
                {
                    match veridex_sync::export_csv(&self.cards, &path) {
                        Ok(n) => self.toasts.push(
                            ToastKind::Success,
                            format!("CSV 내보내기 완료 ({n}건): {}", path.display()),
                        ),
                        Err(e) => self
                            .toasts
                            .push(ToastKind::Error, format!("CSV 내보내기 실패: {e}")),
                    }
                }
                self.settings_modal = Some(modal);
            }
            SettingsAction::ExportVcardAll => {
                if let Some(path) = rfd::FileDialog::new()
                    .set_title("전체 vCard 내보내기")
                    .set_file_name("veridex_cards.vcf")
                    .add_filter("vCard", &["vcf"])
                    .save_file()
                {
                    match veridex_sync::export_vcard(&self.cards, &path) {
                        Ok(n) => self.toasts.push(
                            ToastKind::Success,
                            format!("vCard 내보내기 완료 ({n}건): {}", path.display()),
                        ),
                        Err(e) => self
                            .toasts
                            .push(ToastKind::Error, format!("vCard 내보내기 실패: {e}")),
                    }
                }
                self.settings_modal = Some(modal);
            }
            SettingsAction::BackupZip => {
                let default_name = format!(
                    "VERIDEX_backup_{}.zip",
                    chrono::Local::now().format("%Y%m%d_%H%M")
                );
                if let Some(path) = rfd::FileDialog::new()
                    .set_title("VERIDEX 전체 백업 (.zip)")
                    .set_file_name(&default_name)
                    .add_filter("ZIP 백업", &["zip"])
                    .save_file()
                {
                    match veridex_sync::export_backup_zip(&self.repo, &path) {
                        Ok(n) => self.toasts.push(
                            ToastKind::Success,
                            format!("전체 백업 완료 ({n}건): {}", path.display()),
                        ),
                        Err(e) => self
                            .toasts
                            .push(ToastKind::Error, format!("백업 실패: {e}")),
                    }
                }
                self.settings_modal = Some(modal);
            }
            SettingsAction::RestoreZip => {
                if let Some(path) = rfd::FileDialog::new()
                    .set_title("VERIDEX 백업 복원 (.zip)")
                    .add_filter("ZIP 백업", &["zip"])
                    .pick_file()
                {
                    match veridex_sync::restore_backup_zip(&mut self.repo, &path) {
                        Ok(report) => {
                            self.textures.clear();
                            self.reload_cards();
                            self.toasts.push(ToastKind::Success, report.summary_ko());
                        }
                        Err(e) => self
                            .toasts
                            .push(ToastKind::Error, format!("복원 실패: {e}")),
                    }
                }
                self.settings_modal = Some(modal);
            }
        }
    }

    fn render_onboarding(&mut self, ctx: &egui::Context, p: Palette) {
        let Some(mut wizard) = self.onboarding.take() else {
            return;
        };
        match wizard.render(ctx, p) {
            OnboardingAction::None => {
                self.onboarding = Some(wizard);
            }
            OnboardingAction::Skip => {
                let _ = self.repo.set_setting("onboarding_completed", "true");
            }
            OnboardingAction::Finish { extraction_mode } => {
                self.ai_config.mode = extraction_mode;
                if let Ok(json) = serde_json::to_string(&self.ai_config) {
                    let _ = self.repo.set_setting("ai_config_json", &json);
                }
                let _ = self.repo.set_setting("onboarding_completed", "true");
                self.toasts
                    .push(ToastKind::Success, "VERIDEX 초기 설정이 완료되었습니다.");
            }
        }
    }

    fn render_duplicate_confirm(&mut self, ctx: &egui::Context, p: Palette) {
        let Some((draft, matches)) = self.pending_duplicate.clone() else {
            return;
        };
        let Some(primary) = matches.first().cloned() else {
            self.pending_duplicate = None;
            return;
        };
        let mut choice = 0u8; // 0: keep, 1: merge, 2: save separate, 3: cancel
        egui::Window::new("중복 명함 감지")
            .collapsible(false)
            .resizable(false)
            .default_width(440.0)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("동일하거나 유사한 기존 명함이 발견되었습니다.")
                        .family(bold_family())
                        .size(13.5)
                        .color(p.text_primary),
                );
                ui.add_space(6.0);
                for m in &matches {
                    egui::Frame::new()
                        .fill(p.surface_elevated)
                        .stroke(Stroke::new(1.0_f32, p.border))
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::symmetric(10, 6))
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.label(
                                RichText::new(format!(
                                    "{} · {}",
                                    m.existing_name, m.existing_company
                                ))
                                .family(bold_family())
                                .size(12.5),
                            );
                            ui.label(
                                RichText::new(m.reasons_ko.join(", "))
                                    .size(11.5)
                                    .color(p.important_border),
                            );
                        });
                    ui.add_space(4.0);
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let merge_btn = egui::Button::new(
                        RichText::new("기존 명함에 병합")
                            .family(bold_family())
                            .color(Color32::WHITE),
                    )
                    .fill(p.accent_navy);
                    if ui.add(merge_btn).clicked() {
                        choice = 1;
                    }
                    if ui.button("별도 명함으로 저장").clicked() {
                        choice = 2;
                    }
                    if ui.button("취소").clicked() {
                        choice = 3;
                    }
                });
            });

        match choice {
            1 => {
                if let Ok(Some(existing)) = self.repo.get_card(&primary.existing_card_id) {
                    let incoming = BusinessCard::new(draft.to_profile());
                    let merged = merge_duplicate_into(&existing, &incoming, "pc-windows");
                    if self.repo.upsert_card(&merged, true).is_ok() {
                        self.textures.invalidate_card(&merged.id);
                        self.selected_card_id = Some(merged.id);
                        self.form_draft = None;
                        self.reload_cards();
                        self.toasts.push(
                            ToastKind::Success,
                            "기존 명함에 새 정보를 중복 없이 병합했습니다.",
                        );
                    }
                }
                self.pending_duplicate = None;
            }
            2 => {
                self.pending_duplicate = None;
                self.save_form_draft_no_dedup(draft);
            }
            3 => {
                self.pending_duplicate = None;
            }
            _ => {}
        }
    }

    fn render_db_password_modal(&mut self, ctx: &egui::Context, p: Palette) {
        let Some(mut state) = self.db_password_modal.take() else {
            return;
        };
        let mut keep_open = true;
        let mut submitted = false;
        let mut cancelled = false;
        let need_confirm =
            state.mode == FileDbPasswordMode::ChangePassword || !state.is_existing_encrypted;
        let title = match state.mode {
            FileDbPasswordMode::UnlockOrCreate if state.is_existing_encrypted => {
                "경량 파일 DB 암호 입력"
            }
            FileDbPasswordMode::UnlockOrCreate => "경량 파일 DB 암호 설정",
            FileDbPasswordMode::ChangePassword => "경량 파일 DB 암호 변경",
        };
        egui::Window::new(title)
            .id(egui::Id::new("veridex_file_db_password_modal"))
            .collapsible(false)
            .resizable(false)
            .default_width(420.0)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .open(&mut keep_open)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(format!("파일: {}", state.path.display()))
                        .size(11.0)
                        .color(p.text_muted),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        "암호는 Windows 자격 증명 관리자에 안전하게 저장되어 다음부터 다시 묻지 않습니다.",
                    )
                    .size(11.0)
                    .color(p.success),
                );
                if let Some(ref hint) = state.error_hint {
                    ui.add_space(4.0);
                    ui.label(RichText::new(hint).size(11.5).color(p.danger));
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.add_sized([76.0, 20.0], egui::Label::new("암호"));
                    ui.add(
                        egui::TextEdit::singleline(&mut state.password)
                            .password(true)
                            .desired_width(280.0),
                    );
                });
                if need_confirm {
                    ui.horizontal(|ui| {
                        ui.add_sized([76.0, 20.0], egui::Label::new("암호 확인"));
                        ui.add(
                            egui::TextEdit::singleline(&mut state.confirm)
                                .password(true)
                                .desired_width(280.0),
                        );
                    });
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    let ok_btn = egui::Button::new(
                        RichText::new("확인").family(bold_family()).color(Color32::WHITE),
                    )
                    .fill(p.accent_navy);
                    if ui.add(ok_btn).clicked() {
                        submitted = true;
                    }
                    if ui.button("취소").clicked() {
                        cancelled = true;
                    }
                });
            });

        if cancelled || !keep_open {
            return;
        }
        if !submitted {
            self.db_password_modal = Some(state);
            return;
        }

        let pw = state.password.trim().to_string();
        if pw.is_empty() {
            state.error_hint = Some("암호를 입력해 주세요.".into());
            self.db_password_modal = Some(state);
            return;
        }
        if need_confirm && pw != state.confirm.trim() {
            state.error_hint = Some("암호와 암호 확인이 일치하지 않습니다.".into());
            self.db_password_modal = Some(state);
            return;
        }

        match state.mode {
            FileDbPasswordMode::UnlockOrCreate => {
                let path = state.path.clone();
                if state.is_existing_encrypted {
                    match LightweightFileDb::open_or_create(&path, Some(&pw)) {
                        Ok(_) => {
                            let _ = store_file_db_password(&path, &pw);
                            if let Some(modal) = self.settings_modal.as_mut() {
                                modal.sqlite_pw_saved = true;
                            }
                            self.toasts.push(
                                ToastKind::Success,
                                "파일 DB 암호가 확인되어 보안 키체인에 저장되었습니다.",
                            );
                            if self.sync_settings.mode == SyncMode::SqliteFileDb {
                                self.trigger_sync_with_options(None, Some(pw));
                            }
                        }
                        Err(_) => {
                            state.error_hint =
                                Some("암호가 올바르지 않습니다. 다시 입력하세요.".into());
                            state.password.clear();
                            self.db_password_modal = Some(state);
                        }
                    }
                } else {
                    let _ = store_file_db_password(&path, &pw);
                    if let Some(modal) = self.settings_modal.as_mut() {
                        modal.sqlite_pw_saved = true;
                    }
                    self.toasts.push(
                        ToastKind::Success,
                        "새 암호가 보안 키체인에 저장되었습니다.",
                    );
                    if self.sync_settings.mode == SyncMode::SqliteFileDb {
                        self.trigger_sync_with_options(None, Some(pw));
                    }
                }
            }
            FileDbPasswordMode::ChangePassword => {
                let path = state.path.clone();
                let current_pw = load_file_db_password(&path);
                match LightweightFileDb::open_or_create(&path, current_pw.as_deref()) {
                    Ok(mut fdb) => match fdb.change_password(Some(pw.clone())) {
                        Ok(()) => {
                            let _ = store_file_db_password(&path, &pw);
                            if let Some(modal) = self.settings_modal.as_mut() {
                                modal.sqlite_pw_saved = true;
                            }
                            self.toasts.push(
                                ToastKind::Success,
                                "경량 파일 DB 암호를 변경하고 보안 키체인에 갱신했습니다.",
                            );
                        }
                        Err(e) => {
                            state.error_hint = Some(format!("암호 변경 실패: {e}"));
                            self.db_password_modal = Some(state);
                        }
                    },
                    Err(e) => {
                        state.error_hint = Some(format!("기존 파일 DB 열기 실패: {e}"));
                        self.db_password_modal = Some(state);
                    }
                }
            }
        }
    }

    fn render_device_limit_modal(&mut self, ctx: &egui::Context, p: Palette) {
        let Some(mut state) = self.device_limit_modal.take() else {
            return;
        };
        let mut keep_open = true;
        let mut proceed = false;
        let mut cancelled = false;
        egui::Window::new("동기화 디바이스 한도 초과 (최대 5개)")
            .id(egui::Id::new("veridex_device_limit_modal"))
            .collapsible(false)
            .resizable(false)
            .default_width(460.0)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .open(&mut keep_open)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(format!(
                        "6번째 디바이스('{}')가 동기화를 요청했습니다.",
                        state.incoming_device
                    ))
                    .family(bold_family())
                    .size(13.0)
                    .color(p.text_primary),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        "하나의 DB는 최대 5개의 디바이스 동기화 열만 관리합니다. 아래에서 삭제할 기존 디바이스를 선택하세요.",
                    )
                    .size(11.5)
                    .color(p.text_muted),
                );
                ui.add_space(8.0);
                for dev in &state.existing_devices {
                    let label = format!(
                        "{} ({}) — 최근 동기화 {}",
                        dev.name,
                        dev.column_name,
                        dev.last_synced_at
                            .with_timezone(&chrono::Local)
                            .format("%Y-%m-%d %H:%M")
                    );
                    ui.radio_value(&mut state.selected_victim, dev.name.clone(), label);
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    let ok_btn = egui::Button::new(
                        RichText::new("선택한 디바이스 삭제 후 동기화 계속")
                            .family(bold_family())
                            .color(Color32::WHITE),
                    )
                    .fill(p.danger);
                    if ui.add(ok_btn).clicked() && !state.selected_victim.is_empty() {
                        proceed = true;
                    }
                    if ui.button("취소").clicked() {
                        cancelled = true;
                    }
                });
            });

        if cancelled || !keep_open {
            return;
        }
        if proceed {
            let victim = state.selected_victim;
            self.trigger_sync_with_options(Some(victim), None);
        } else {
            self.device_limit_modal = Some(state);
        }
    }

    fn render_delete_confirm(&mut self, ctx: &egui::Context, p: Palette) {
        let Some(target_id) = self.delete_confirm_id.clone() else {
            return;
        };
        let mut confirmed = false;
        let mut cancelled = false;
        egui::Window::new("명함 삭제 확인")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label("선택한 명함과 누적 메모를 삭제하시겠습니까?");
                ui.label(
                    RichText::new("삭제된 명함은 동기화 시 다른 기기에도 반영됩니다.")
                        .size(11.5)
                        .color(p.text_muted),
                );
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(RichText::new("삭제").color(Color32::WHITE))
                                .fill(p.danger),
                        )
                        .clicked()
                    {
                        confirmed = true;
                    }
                    if ui.button("취소").clicked() {
                        cancelled = true;
                    }
                });
            });

        if confirmed {
            if self.repo.soft_delete_card(&target_id, "pc-windows").is_ok() {
                self.textures.invalidate_card(&target_id);
                self.reload_cards();
                self.toasts.push(ToastKind::Info, "명함을 삭제했습니다.");
            }
            self.delete_confirm_id = None;
        } else if cancelled {
            self.delete_confirm_id = None;
        }
    }

    fn render_toasts(&self, ctx: &egui::Context, p: Palette) {
        if self.toasts.items().is_empty() {
            return;
        }
        egui::Area::new(egui::Id::new("veridex_toasts"))
            .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-20.0, -20.0))
            .show(ctx, |ui| {
                for toast in self.toasts.items() {
                    let accent = match toast.kind {
                        ToastKind::Info => p.accent_navy,
                        ToastKind::Success => p.success,
                        ToastKind::Warning => p.important_border,
                        ToastKind::Error => p.danger,
                    };
                    egui::Frame::new()
                        .fill(p.surface_bg)
                        .stroke(Stroke::new(1.5_f32, accent))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(14, 10))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(&toast.message)
                                    .family(bold_family())
                                    .size(12.5)
                                    .color(p.text_primary),
                            );
                        });
                    ui.add_space(6.0);
                }
            });
    }
}

enum ListContextAction {
    Edit(Box<BusinessCard>),
    OpenOriginal(Box<BusinessCard>),
    CropInspector(Box<BusinessCard>),
    ReExtractFront(Box<BusinessCard>),
    ReExtractBack(Box<BusinessCard>),
    ExportVcard(Box<BusinessCard>),
    ExportCsv(Box<BusinessCard>),
    CopySummary(Box<BusinessCard>),
    PrintCard(Box<BusinessCard>),
    SavePrintableHtml(Box<BusinessCard>),
    Delete(String),
}

fn safe_export_stem(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|c| match c {
            ' ' | '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            _ => c,
        })
        .collect();
    if cleaned.is_empty() {
        "veridex_card".to_string()
    } else {
        cleaned
    }
}

fn parse_global_overlay_settings(
    enabled_raw: Option<&str>,
    opacity_raw: Option<&str>,
) -> (bool, f32) {
    let enabled = enabled_raw == Some("true");
    let opacity = opacity_raw
        .and_then(|s| s.trim().parse::<f32>().ok())
        .filter(|v| v.is_finite())
        .map(|v| v.clamp(0.0, MAX_OVERLAY_OPACITY))
        .unwrap_or(DEFAULT_GLOBAL_OVERLAY_OPACITY);
    (enabled, opacity)
}

fn format_card_clipboard_summary(card: &BusinessCard) -> String {
    let p = &card.profile;
    let mut lines = Vec::new();
    let mut title_line = p.display_name().to_string();
    if !p.name_hanja.trim().is_empty() {
        title_line.push_str(&format!(" ({})", p.name_hanja.trim()));
    }
    let role = p.role_summary();
    if !role.is_empty() {
        title_line.push_str(&format!(" | {role}"));
    }
    lines.push(title_line);
    lines.push(p.display_company().to_string());
    if !p.credentials.is_empty() {
        lines.push(format!("학위·자격: {}", p.credentials.join(", ")));
    }
    if !p.mobiles.is_empty() {
        lines.push(format!("휴대폰: {}", p.mobiles.join(" / ")));
    }
    if !p.phones.is_empty() {
        lines.push(format!("유선전화: {}", p.phones.join(" / ")));
    }
    if !p.direct_phones.is_empty() {
        lines.push(format!("직통전화: {}", p.direct_phones.join(" / ")));
    }
    if !p.faxes.is_empty() {
        lines.push(format!("팩스: {}", p.faxes.join(" / ")));
    }
    if !p.emails.is_empty() {
        lines.push(format!("이메일: {}", p.emails.join(" / ")));
    }
    if !p.addresses.is_empty() {
        let zip = if p.postal_code.trim().is_empty() {
            String::new()
        } else {
            format!("[{}] ", p.postal_code.trim())
        };
        lines.push(format!("주소: {zip}{}", p.addresses.join(" / ")));
    }
    if !p.websites.is_empty() {
        lines.push(format!("웹사이트: {}", p.websites.join(" / ")));
    }
    if !p.sns_links.is_empty() {
        lines.push(format!("SNS: {}", p.sns_links.join(" / ")));
    }
    lines.join("\n")
}

fn form_row(ui: &mut egui::Ui, label: &str, value: &mut String, hint: &str, width: f32) {
    ui.label(RichText::new(label).family(bold_family()).size(12.5));
    ui.add(
        egui::TextEdit::singleline(value)
            .hint_text(hint)
            .desired_width(width),
    );
    ui.end_row();
}

impl Palette {
    fn selection_bg_hint(self, mode: ThemeMode) -> Color32 {
        match mode {
            ThemeMode::Light => Color32::from_rgb(236, 242, 250),
            ThemeMode::Dark => Color32::from_rgb(35, 48, 68),
        }
    }
}

impl eframe::App for VeridexApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if ctx.input(|i| i.viewport().close_requested()) {
            self.async_bus.shutdown_fast();
        }
        self.frames_rendered += 1;
        self.process_events();

        if let Some(limit) = self.auto_exit_after {
            if self.started_at.elapsed() >= limit && self.frames_rendered >= 2 {
                info!(
                    frames = self.frames_rendered,
                    "VERIDEX smoke test exiting cleanly"
                );
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                ctx.request_repaint_after(Duration::from_millis(50));
            }
        }

        let p = Palette::for_mode(self.theme_mode);
        self.render_top_bar(ctx, p);
        self.render_left_panel(ctx, p);
        self.render_detail_panel(ctx, p);
        self.render_form_modal(ctx, p);
        self.render_batch_modal(ctx, p);
        self.render_viewer_modal(ctx, p);
        self.render_crop_inspector(ctx, p);
        self.render_settings_modal(ctx, p);
        self.render_db_password_modal(ctx, p);
        self.render_device_limit_modal(ctx, p);
        self.render_onboarding(ctx, p);
        self.render_duplicate_confirm(ctx, p);
        self.render_delete_confirm(ctx, p);
        self.handle_file_drop_and_paste(ctx, p);
        self.render_toasts(ctx, p);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.async_bus.shutdown_fast();
        self.textures.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_data_dir_respects_custom_env_portable_flag_and_fallback() {
        let tmp_dir =
            std::env::temp_dir().join(format!("veridex_portable_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_dir);
        std::fs::create_dir_all(&tmp_dir).unwrap();

        // 1. Custom VERIDEX_DATA_DIR always wins and is not marked portable
        let (p1, port1) = resolve_data_dir_with(Some("C:\\custom\\data"), Some(&tmp_dir), true);
        assert_eq!(p1, PathBuf::from("C:\\custom\\data"));
        assert!(!port1);

        // 2. Without portable.flag or env, uses standard OS data directory
        let (p2, port2) = resolve_data_dir_with(None, Some(&tmp_dir), false);
        assert!(!port2);
        assert!(!p2.as_os_str().is_empty());

        // 3. With portable.flag sibling file, switches to exe_dir/data
        std::fs::write(tmp_dir.join("portable.flag"), "portable").unwrap();
        let (p3, port3) = resolve_data_dir_with(None, Some(&tmp_dir), false);
        assert_eq!(p3, tmp_dir.join("data"));
        assert!(port3);

        // 4. With VERIDEX_PORTABLE=1 even without flag file
        std::fs::remove_file(tmp_dir.join("portable.flag")).unwrap();
        let (p4, port4) = resolve_data_dir_with(None, Some(&tmp_dir), true);
        assert_eq!(p4, tmp_dir.join("data"));
        assert!(port4);

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn formats_clipboard_summary_with_expanded_fields() {
        let card = BusinessCard::new(veridex_core::ContactProfile {
            name: "홍길동".into(),
            name_hanja: "洪吉童".into(),
            company: "베리덱스".into(),
            department: "전략실".into(),
            title: "실장".into(),
            credentials: vec!["공학박사".into()],
            mobiles: vec!["010-1234-5678".into()],
            direct_phones: vec!["02-111-2222".into()],
            postal_code: "06234".into(),
            addresses: vec!["서울시 강남구 테헤란로 1".into()],
            ..Default::default()
        });
        let text = format_card_clipboard_summary(&card);
        assert!(text.contains("홍길동 (洪吉童) | 전략실 / 실장"));
        assert!(text.contains("베리덱스"));
        assert!(text.contains("학위·자격: 공학박사"));
        assert!(text.contains("직통전화: 02-111-2222"));
        assert!(text.contains("[06234] 서울시 강남구 테헤란로 1"));
    }

    #[test]
    fn parses_global_overlay_settings_with_clamping_and_fallbacks() {
        assert_eq!(
            parse_global_overlay_settings(None, None),
            (false, DEFAULT_GLOBAL_OVERLAY_OPACITY)
        );
        assert_eq!(
            parse_global_overlay_settings(Some("true"), Some("0.55")),
            (true, 0.55)
        );
        assert_eq!(
            parse_global_overlay_settings(Some("false"), Some("1.9")),
            (false, MAX_OVERLAY_OPACITY)
        );
        assert_eq!(
            parse_global_overlay_settings(Some("true"), Some("-0.25")),
            (true, 0.0)
        );
        assert_eq!(
            parse_global_overlay_settings(Some("true"), Some("NaN")),
            (true, DEFAULT_GLOBAL_OVERLAY_OPACITY)
        );
        assert_eq!(
            parse_global_overlay_settings(Some("true"), Some("bad")),
            (true, DEFAULT_GLOBAL_OVERLAY_OPACITY)
        );
    }
}
