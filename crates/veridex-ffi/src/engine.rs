//! Platform-independent JSON command engine powering VERIDEX Android (and future iOS).

use std::collections::HashMap;
use std::io::Cursor;
use std::path::{Path, PathBuf};

use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use image::{DynamicImage, ImageFormat};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use veridex_core::{
    find_duplicates, merge_duplicate_into, parse_hex_rgb, BackgroundType, BusinessCard,
    ColorFamily, MemoFieldTag, SearchFilter, SortOrder, SyncDeviceSlot,
};
use veridex_sync::{
    export_backup_zip, export_csv, export_vcard, file_db_password_account, inspect_file_db,
    render_printable_card_html, restore_backup_zip, sync_with_remote_for_device, FileDbStatus,
    GoogleDriveClient, LightweightFileDb, LocalFolderRemoteStorage, LocalRepository, RemoteBackend,
    SyncError, SyncReport,
};
use veridex_vision::{
    analyze_visual_theme, auto_rectify, crop_norm_rect, detect_sheet_cards, extract_business_card,
    extract_sheet_with_ai, extract_with_external_ocr_lines, load_image_bytes,
    make_transparent_logo, rotate_90, test_ai_connection, AiConnectionTestReport, AiProviderConfig,
    ExtractionResult, NormRect, OcrLine, OcrWord, MAX_CARDS_PER_SHEET,
};

#[derive(Debug, Serialize)]
struct OkEnvelope<T: Serialize> {
    ok: bool,
    data: T,
}

#[derive(Debug, Serialize)]
struct ErrEnvelope {
    ok: bool,
    error_code: String,
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    extra: Option<Value>,
}

fn ok_json<T: Serialize>(data: T) -> String {
    serde_json::to_string(&OkEnvelope { ok: true, data })
        .unwrap_or_else(|e| err_json("SERIALIZE_ERROR", e.to_string(), None))
}

pub fn err_json(code: &str, message: impl Into<String>, extra: Option<Value>) -> String {
    serde_json::to_string(&ErrEnvelope {
        ok: false,
        error_code: code.to_string(),
        message: message.into(),
        extra,
    })
    .unwrap_or_else(|_| r#"{"ok":false,"error_code":"INTERNAL","message":"json error"}"#.into())
}

fn encode_png_b64(img: &DynamicImage) -> Result<String, String> {
    let mut buf = Vec::new();
    img.write_to(&mut Cursor::new(&mut buf), ImageFormat::Png)
        .map_err(|e| format!("PNG encode failed: {e}"))?;
    Ok(BASE64.encode(buf))
}

fn decode_image_b64(b64: &str) -> Result<DynamicImage, String> {
    let raw = BASE64
        .decode(b64.trim())
        .map_err(|e| format!("invalid base64 image: {e}"))?;
    load_image_bytes(&raw).map_err(|e| format!("image decode failed: {e}"))
}

fn map_sync_err(err: SyncError) -> String {
    match err {
        SyncError::PasswordRequired(path) => err_json(
            "PASSWORD_REQUIRED",
            "암호화된 경량 파일 DB의 암호를 입력해 주세요.",
            Some(json!({ "path": path })),
        ),
        SyncError::InvalidPassword => err_json(
            "INVALID_PASSWORD",
            "암호가 올바르지 않거나 파일이 손상되었습니다.",
            None,
        ),
        SyncError::DeviceLimitReached {
            incoming_device,
            existing_devices,
        } => err_json(
            "DEVICE_LIMIT_REACHED",
            format!("동기화 디바이스가 최대 5개에 도달했습니다 ('{incoming_device}')."),
            Some(json!({
                "incoming_device": incoming_device,
                "existing_devices": existing_devices,
            })),
        ),
        SyncError::NotFound(id) => {
            err_json("NOT_FOUND", format!("항목을 찾을 수 없습니다: {id}"), None)
        }
        other => err_json("SYNC_ERROR", other.to_string(), None),
    }
}

#[derive(Debug, Serialize)]
struct SyncReportDto {
    pushed: usize,
    pulled: usize,
    merged: usize,
    skipped: usize,
    profile_conflicts: usize,
    memos_added_from_remote: usize,
    index_updated: bool,
    summary_ko: String,
}

impl From<SyncReport> for SyncReportDto {
    fn from(r: SyncReport) -> Self {
        let summary_ko = r.summary_ko();
        Self {
            pushed: r.pushed,
            pulled: r.pulled,
            merged: r.merged,
            skipped: r.skipped,
            profile_conflicts: r.profile_conflicts,
            memos_added_from_remote: r.memos_added_from_remote,
            index_updated: r.index_updated,
            summary_ko,
        }
    }
}

#[derive(Debug, Serialize)]
struct SearchHitDto {
    card: BusinessCard,
    matched_in_memo: bool,
}

#[derive(Debug, Serialize)]
struct DuplicateMatchDto {
    existing_card_id: String,
    existing_name: String,
    existing_company: String,
    reasons_ko: Vec<String>,
}

#[derive(Debug, Serialize)]
struct MobileExtractionDto {
    rectified_png_b64: String,
    profile: veridex_core::ContactProfile,
    visual_theme: veridex_core::VisualTheme,
    logo_png_b64: Option<String>,
    logo_bbox: Option<[f32; 4]>,
    portrait_png_b64: Option<String>,
    portrait_bbox: Option<[f32; 4]>,
    used_ai: bool,
    fallback_notice: Option<String>,
    ai_usage: Option<veridex_vision::AiUsageStats>,
}

impl MobileExtractionDto {
    fn from_result(res: ExtractionResult) -> Result<Self, String> {
        Ok(Self {
            rectified_png_b64: encode_png_b64(&res.rectified_image)?,
            profile: res.profile,
            visual_theme: res.visual_theme,
            logo_png_b64: res.logo.as_ref().map(encode_png_b64).transpose()?,
            logo_bbox: res.logo_bbox.map(|r| r.to_bbox()),
            portrait_png_b64: res.portrait.as_ref().map(encode_png_b64).transpose()?,
            portrait_bbox: res.portrait_bbox.map(|r| r.to_bbox()),
            used_ai: res.used_ai,
            fallback_notice: res.fallback_notice,
            ai_usage: res.ai_usage,
        })
    }
}

#[derive(Debug, Serialize)]
struct AiConnectionReportDto {
    ok: bool,
    provider: String,
    model: String,
    endpoint: String,
    status_code: Option<u16>,
    latency_ms: u64,
    summary_ko: String,
    detail_ko: String,
}

impl From<AiConnectionTestReport> for AiConnectionReportDto {
    fn from(r: AiConnectionTestReport) -> Self {
        Self {
            ok: r.ok,
            provider: match r.provider {
                veridex_vision::AiProviderKind::Gemini => "gemini".into(),
                veridex_vision::AiProviderKind::OpenAiCompatible => "openai_compatible".into(),
            },
            model: r.model,
            endpoint: r.endpoint,
            status_code: r.status_code,
            latency_ms: r.latency_ms,
            summary_ko: r.summary_ko,
            detail_ko: r.detail_ko,
        }
    }
}

#[derive(Debug, Deserialize)]
struct ExternalOcrLineDto {
    text: String,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

fn parse_sort_order(raw: Option<&str>) -> SortOrder {
    match raw.unwrap_or("updated_desc") {
        "created_desc" => SortOrder::CreatedDesc,
        "name_asc" => SortOrder::NameAsc,
        "company_asc" => SortOrder::CompanyAsc,
        _ => SortOrder::UpdatedDesc,
    }
}

fn parse_color_family(raw: Option<&str>) -> Option<ColorFamily> {
    match raw?.trim().to_lowercase().as_str() {
        "" => None,
        "navy_blue" | "navy" | "blue" => Some(ColorFamily::NavyBlue),
        "green_teal" | "green" | "teal" => Some(ColorFamily::GreenTeal),
        "red_burgundy" | "red" | "burgundy" => Some(ColorFamily::RedBurgundy),
        "gold_warm" | "gold" | "warm" => Some(ColorFamily::GoldWarm),
        "purple" => Some(ColorFamily::Purple),
        "monochrome" => Some(ColorFamily::Monochrome),
        _ => None,
    }
}

fn format_card_summary(card: &BusinessCard) -> String {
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

/// Thread-safe mobile engine backed by `LocalRepository` and a lightweight Tokio runtime.
pub struct VeridexMobileEngine {
    data_dir: PathBuf,
    runtime: Option<tokio::runtime::Runtime>,
}

impl VeridexMobileEngine {
    /// Initializes the engine against `data_dir`, ensuring SQLite schema exists.
    pub fn new(data_dir: impl Into<PathBuf>) -> Result<Self, String> {
        let data_dir = data_dir.into();
        let _repo = LocalRepository::open(&data_dir).map_err(|e| e.to_string())?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .thread_name("veridex-mobile")
            .build()
            .map_err(|e| format!("failed to start Tokio runtime: {e}"))?;
        Ok(Self {
            data_dir,
            runtime: Some(runtime),
        })
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    fn open_repo(&self) -> Result<LocalRepository, String> {
        LocalRepository::open(&self.data_dir).map_err(|e| e.to_string())
    }

    fn rt(&self) -> Result<&tokio::runtime::Runtime, String> {
        self.runtime
            .as_ref()
            .ok_or_else(|| "engine runtime shut down".to_string())
    }

    /// Reads raw asset bytes (`original.png`, `original_back.png`, `logo.png`, `portrait.png`).
    pub fn read_asset_bytes(
        &self,
        card_id: &str,
        filename: &str,
    ) -> Result<Option<Vec<u8>>, String> {
        let repo = self.open_repo()?;
        repo.assets()
            .read_asset_bytes(card_id, filename)
            .map_err(|e| e.to_string())
    }

    /// Saves raw asset bytes directly into `<data_dir>/cards/<card_id>/<filename>`.
    pub fn save_asset_bytes(
        &self,
        card_id: &str,
        filename: &str,
        bytes: &[u8],
    ) -> Result<String, String> {
        let repo = self.open_repo()?;
        repo.save_asset(card_id, filename, bytes)
            .map_err(|e| e.to_string())
    }

    /// Dispatches a JSON command action and returns a uniform JSON envelope string.
    pub fn dispatch(&self, action: &str, payload_json: &str) -> String {
        let payload: Value = if payload_json.trim().is_empty() {
            json!({})
        } else {
            match serde_json::from_str(payload_json) {
                Ok(v) => v,
                Err(e) => {
                    return err_json("INVALID_INPUT", format!("invalid JSON payload: {e}"), None)
                }
            }
        };

        match action {
            "list_cards" => self.handle_list_cards(&payload),
            "search_cards" => self.handle_search_cards(&payload),
            "get_card" => self.handle_get_card(&payload),
            "upsert_card" => self.handle_upsert_card(&payload),
            "check_duplicates" => self.handle_check_duplicates(&payload),
            "merge_duplicate" => self.handle_merge_duplicate(&payload),
            "soft_delete_card" => self.handle_soft_delete_card(&payload),
            "list_companies" => self.handle_list_companies(),
            "get_dirty_count" => self.handle_get_dirty_count(),
            "add_memo" => self.handle_add_memo(&payload),
            "update_memo" => self.handle_update_memo(&payload),
            "set_memo_important" => self.handle_set_memo_important(&payload),
            "delete_memo" => self.handle_delete_memo(&payload),
            "get_setting" => self.handle_get_setting(&payload),
            "set_setting" => self.handle_set_setting(&payload),
            "get_all_settings" => self.handle_get_all_settings(),
            "apply_overlay_to_all_cards" => self.handle_apply_overlay_to_all_cards(&payload),
            "auto_rectify_image" => self.handle_auto_rectify_image(&payload),
            "rotate_image" => self.handle_rotate_image(&payload),
            "extract_card_with_ai" => self.handle_extract_card_with_ai(&payload),
            "extract_card_with_external_ocr" => {
                self.handle_extract_card_with_external_ocr(&payload)
            }
            "detect_sheet_cards_local" => self.handle_detect_sheet_cards_local(&payload),
            "extract_sheet_cards_ai" => self.handle_extract_sheet_cards_ai(&payload),
            "crop_and_reextract_visual" => self.handle_crop_and_reextract_visual(&payload),
            "test_ai_connection" => self.handle_test_ai_connection(&payload),
            "export_csv" => self.handle_export_csv(&payload),
            "export_vcard" => self.handle_export_vcard(&payload),
            "render_printable_html" => self.handle_render_printable_html(&payload),
            "export_backup_zip" => self.handle_export_backup_zip(&payload),
            "restore_backup_zip" => self.handle_restore_backup_zip(&payload),
            "format_clipboard_summary" => self.handle_format_clipboard_summary(&payload),
            "list_sync_devices" => self.handle_list_sync_devices(),
            "evict_sync_device" => self.handle_evict_sync_device(&payload),
            "file_db_password_account" => self.handle_file_db_password_account(&payload),
            "inspect_file_db" => self.handle_inspect_file_db(&payload),
            "sync_file_db" => self.handle_sync_file_db(&payload),
            "change_file_db_password" => self.handle_change_file_db_password(&payload),
            "sync_folder" => self.handle_sync_folder(&payload),
            "sync_google_drive" => self.handle_sync_google_drive(&payload),
            other => err_json("UNKNOWN_ACTION", format!("unknown action: {other}"), None),
        }
    }

    fn handle_list_cards(&self, payload: &Value) -> String {
        let sort = parse_sort_order(payload["sort_order"].as_str());
        match self
            .open_repo()
            .and_then(|r| r.list_cards(sort).map_err(|e| e.to_string()))
        {
            Ok(cards) => ok_json(cards),
            Err(e) => err_json("DB_ERROR", e, None),
        }
    }

    fn handle_search_cards(&self, payload: &Value) -> String {
        let filter = SearchFilter {
            query: payload["query"].as_str().unwrap_or("").to_string(),
            only_with_important_memos: payload["only_with_important_memos"]
                .as_bool()
                .unwrap_or(false),
            company_filter: payload["company_filter"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .map(str::to_string),
            memo_tag_filter: payload["memo_tag_filter"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .map(MemoFieldTag::from_korean_or_key),
            color_family_filter: parse_color_family(payload["color_family_filter"].as_str()),
        };
        let sort = parse_sort_order(payload["sort_order"].as_str());
        let repo = match self.open_repo() {
            Ok(r) => r,
            Err(e) => return err_json("DB_ERROR", e, None),
        };
        match repo.search_cards(&filter, sort) {
            Ok(hits) => ok_json(
                hits.into_iter()
                    .map(|h| SearchHitDto {
                        card: h.card,
                        matched_in_memo: h.matched_in_memo,
                    })
                    .collect::<Vec<_>>(),
            ),
            Err(e) => err_json("DB_ERROR", e.to_string(), None),
        }
    }

    fn handle_get_card(&self, payload: &Value) -> String {
        let Some(id) = payload["id"].as_str() else {
            return err_json("INVALID_INPUT", "missing id", None);
        };
        match self
            .open_repo()
            .and_then(|r| r.get_card(id).map_err(|e| e.to_string()))
        {
            Ok(card) => ok_json(card),
            Err(e) => err_json("DB_ERROR", e, None),
        }
    }

    fn save_optional_b64_asset(
        repo: &LocalRepository,
        card_id: &str,
        filename: &str,
        b64_opt: Option<&str>,
    ) -> Result<bool, String> {
        let Some(b64) = b64_opt.filter(|s| !s.trim().is_empty()) else {
            return Ok(false);
        };
        let bytes = BASE64
            .decode(b64.trim())
            .map_err(|e| format!("invalid base64 for {filename}: {e}"))?;
        repo.save_asset(card_id, filename, &bytes)
            .map_err(|e| e.to_string())?;
        Ok(true)
    }

    fn handle_upsert_card(&self, payload: &Value) -> String {
        let mut card: BusinessCard = match serde_json::from_value(payload["card"].clone()) {
            Ok(c) => c,
            Err(e) => return err_json("INVALID_INPUT", format!("invalid card JSON: {e}"), None),
        };
        if card.id.trim().is_empty() {
            card.id = veridex_core::new_uuid();
        }
        let mark_dirty = payload["mark_dirty"].as_bool().unwrap_or(true);
        let check_dupes = payload["check_duplicates"].as_bool().unwrap_or(false);

        let mut repo = match self.open_repo() {
            Ok(r) => r,
            Err(e) => return err_json("DB_ERROR", e, None),
        };
        if check_dupes {
            if let Ok(existing) = repo.list_cards(SortOrder::UpdatedDesc) {
                let dupes = find_duplicates(&card, &existing);
                if !dupes.is_empty() {
                    let dtos: Vec<DuplicateMatchDto> = dupes
                        .into_iter()
                        .map(|d| DuplicateMatchDto {
                            existing_card_id: d.existing_card_id,
                            existing_name: d.existing_name,
                            existing_company: d.existing_company,
                            reasons_ko: d.reasons_ko,
                        })
                        .collect();
                    return err_json(
                        "DUPLICATE_DETECTED",
                        "동일하거나 유사한 기존 명함이 발견되었습니다.",
                        Some(json!({ "matches": dtos })),
                    );
                }
            }
        }

        if let Err(e) = Self::save_optional_b64_asset(
            &repo,
            &card.id,
            "original.png",
            payload["front_png_b64"].as_str(),
        ) {
            return err_json("ASSET_ERROR", e, None);
        }
        if payload["front_png_b64"]
            .as_str()
            .is_some_and(|s| !s.trim().is_empty())
        {
            card.assets.original_front = Some("original.png".into());
        }
        if let Err(e) = Self::save_optional_b64_asset(
            &repo,
            &card.id,
            "original_back.png",
            payload["back_png_b64"].as_str(),
        ) {
            return err_json("ASSET_ERROR", e, None);
        }
        if payload["back_png_b64"]
            .as_str()
            .is_some_and(|s| !s.trim().is_empty())
        {
            card.assets.original_back = Some("original_back.png".into());
        }
        if payload["remove_logo"].as_bool().unwrap_or(false) {
            let _ = repo.assets().remove_asset(&card.id, "logo.png");
            card.assets.logo = None;
        } else if let Ok(true) = Self::save_optional_b64_asset(
            &repo,
            &card.id,
            "logo.png",
            payload["logo_png_b64"].as_str(),
        ) {
            card.assets.logo = Some("logo.png".into());
        }
        if payload["remove_portrait"].as_bool().unwrap_or(false) {
            let _ = repo.assets().remove_asset(&card.id, "portrait.png");
            card.assets.portrait = None;
        } else if let Ok(true) = Self::save_optional_b64_asset(
            &repo,
            &card.id,
            "portrait.png",
            payload["portrait_png_b64"].as_str(),
        ) {
            card.assets.portrait = Some("portrait.png".into());
        }

        card.visual_theme.refresh_derived();
        match repo.upsert_card(&card, mark_dirty) {
            Ok(_) => ok_json(json!({ "card": card })),
            Err(e) => err_json("DB_ERROR", e.to_string(), None),
        }
    }

    fn handle_check_duplicates(&self, payload: &Value) -> String {
        let card: BusinessCard = match serde_json::from_value(payload["card"].clone()) {
            Ok(c) => c,
            Err(e) => return err_json("INVALID_INPUT", format!("invalid card JSON: {e}"), None),
        };
        let repo = match self.open_repo() {
            Ok(r) => r,
            Err(e) => return err_json("DB_ERROR", e, None),
        };
        let existing = repo.list_cards(SortOrder::UpdatedDesc).unwrap_or_default();
        let dupes: Vec<DuplicateMatchDto> = find_duplicates(&card, &existing)
            .into_iter()
            .map(|d| DuplicateMatchDto {
                existing_card_id: d.existing_card_id,
                existing_name: d.existing_name,
                existing_company: d.existing_company,
                reasons_ko: d.reasons_ko,
            })
            .collect();
        ok_json(dupes)
    }

    fn handle_merge_duplicate(&self, payload: &Value) -> String {
        let Some(existing_id) = payload["existing_card_id"].as_str() else {
            return err_json("INVALID_INPUT", "missing existing_card_id", None);
        };
        let incoming: BusinessCard = match serde_json::from_value(payload["incoming_card"].clone())
        {
            Ok(c) => c,
            Err(e) => {
                return err_json("INVALID_INPUT", format!("invalid incoming_card: {e}"), None)
            }
        };
        let device = payload["device"].as_str().unwrap_or("mobile-android");
        let mut repo = match self.open_repo() {
            Ok(r) => r,
            Err(e) => return err_json("DB_ERROR", e, None),
        };
        let Some(existing) = repo.get_card(existing_id).ok().flatten() else {
            return err_json("NOT_FOUND", "기존 명함을 찾을 수 없습니다.", None);
        };
        let merged = merge_duplicate_into(&existing, &incoming, device);
        match repo.upsert_card(&merged, true) {
            Ok(_) => ok_json(json!({ "card": merged })),
            Err(e) => err_json("DB_ERROR", e.to_string(), None),
        }
    }

    fn handle_soft_delete_card(&self, payload: &Value) -> String {
        let Some(id) = payload["id"].as_str() else {
            return err_json("INVALID_INPUT", "missing id", None);
        };
        let device = payload["device"].as_str().unwrap_or("mobile-android");
        match self
            .open_repo()
            .and_then(|mut r| r.soft_delete_card(id, device).map_err(|e| e.to_string()))
        {
            Ok(_) => ok_json(json!({ "deleted": true })),
            Err(e) => err_json("DB_ERROR", e, None),
        }
    }

    fn handle_list_companies(&self) -> String {
        match self
            .open_repo()
            .and_then(|r| r.list_companies().map_err(|e| e.to_string()))
        {
            Ok(list) => ok_json(list),
            Err(e) => err_json("DB_ERROR", e, None),
        }
    }

    fn handle_get_dirty_count(&self) -> String {
        match self
            .open_repo()
            .and_then(|r| r.dirty_card_count().map_err(|e| e.to_string()))
        {
            Ok(count) => ok_json(json!({ "count": count })),
            Err(e) => err_json("DB_ERROR", e, None),
        }
    }

    fn handle_add_memo(&self, payload: &Value) -> String {
        let Some(card_id) = payload["card_id"].as_str() else {
            return err_json("INVALID_INPUT", "missing card_id", None);
        };
        let tag = MemoFieldTag::from_korean_or_key(payload["field_tag"].as_str().unwrap_or("일반"));
        let content = payload["content"].as_str().unwrap_or("").to_string();
        let is_important = payload["is_important"].as_bool().unwrap_or(false);
        let device = payload["device"].as_str().unwrap_or("mobile-android");
        match self.open_repo().and_then(|mut r| {
            r.add_memo(card_id, tag, content, is_important, device)
                .map_err(|e| e.to_string())
        }) {
            Ok(memo) => ok_json(memo),
            Err(e) => err_json("DB_ERROR", e, None),
        }
    }

    fn handle_update_memo(&self, payload: &Value) -> String {
        let (Some(card_id), Some(memo_id)) =
            (payload["card_id"].as_str(), payload["memo_id"].as_str())
        else {
            return err_json("INVALID_INPUT", "missing card_id or memo_id", None);
        };
        let tag = MemoFieldTag::from_korean_or_key(payload["field_tag"].as_str().unwrap_or("일반"));
        let content = payload["content"].as_str().unwrap_or("").to_string();
        let is_important = payload["is_important"].as_bool().unwrap_or(false);
        let device = payload["device"].as_str().unwrap_or("mobile-android");
        match self.open_repo().and_then(|mut r| {
            r.update_memo(card_id, memo_id, tag, content, is_important, device)
                .map_err(|e| e.to_string())
        }) {
            Ok(_) => ok_json(json!({ "updated": true })),
            Err(e) => err_json("DB_ERROR", e, None),
        }
    }

    fn handle_set_memo_important(&self, payload: &Value) -> String {
        let (Some(card_id), Some(memo_id)) =
            (payload["card_id"].as_str(), payload["memo_id"].as_str())
        else {
            return err_json("INVALID_INPUT", "missing card_id or memo_id", None);
        };
        let is_important = payload["is_important"].as_bool().unwrap_or(false);
        let device = payload["device"].as_str().unwrap_or("mobile-android");
        match self.open_repo().and_then(|mut r| {
            r.set_memo_important(card_id, memo_id, is_important, device)
                .map_err(|e| e.to_string())
        }) {
            Ok(_) => ok_json(json!({ "updated": true })),
            Err(e) => err_json("DB_ERROR", e, None),
        }
    }

    fn handle_delete_memo(&self, payload: &Value) -> String {
        let (Some(card_id), Some(memo_id)) =
            (payload["card_id"].as_str(), payload["memo_id"].as_str())
        else {
            return err_json("INVALID_INPUT", "missing card_id or memo_id", None);
        };
        let device = payload["device"].as_str().unwrap_or("mobile-android");
        match self.open_repo().and_then(|mut r| {
            r.delete_memo(card_id, memo_id, device)
                .map_err(|e| e.to_string())
        }) {
            Ok(_) => ok_json(json!({ "deleted": true })),
            Err(e) => err_json("DB_ERROR", e, None),
        }
    }

    fn handle_get_setting(&self, payload: &Value) -> String {
        let Some(key) = payload["key"].as_str() else {
            return err_json("INVALID_INPUT", "missing key", None);
        };
        match self
            .open_repo()
            .and_then(|r| r.get_setting(key).map_err(|e| e.to_string()))
        {
            Ok(value) => ok_json(json!({ "value": value })),
            Err(e) => err_json("DB_ERROR", e, None),
        }
    }

    fn handle_set_setting(&self, payload: &Value) -> String {
        let (Some(key), Some(value)) = (payload["key"].as_str(), payload["value"].as_str()) else {
            return err_json("INVALID_INPUT", "missing key or value", None);
        };
        match self
            .open_repo()
            .and_then(|r| r.set_setting(key, value).map_err(|e| e.to_string()))
        {
            Ok(()) => ok_json(json!({ "saved": true })),
            Err(e) => err_json("DB_ERROR", e, None),
        }
    }

    fn handle_get_all_settings(&self) -> String {
        let keys = [
            "theme_mode",
            "ai_config_json",
            "sync_settings_json",
            "auto_extract_on_import",
            "batch_precision_mode",
            "global_overlay_enabled",
            "global_overlay_opacity",
            "onboarding_completed",
        ];
        let repo = match self.open_repo() {
            Ok(r) => r,
            Err(e) => return err_json("DB_ERROR", e, None),
        };
        let mut map = HashMap::new();
        for k in keys {
            if let Ok(Some(v)) = repo.get_setting(k) {
                map.insert(k.to_string(), v);
            }
        }
        ok_json(map)
    }

    fn handle_apply_overlay_to_all_cards(&self, payload: &Value) -> String {
        let opacity = payload["opacity"]
            .as_f64()
            .map(|v| (v as f32).clamp(0.0, 0.85))
            .unwrap_or(0.25);
        let device = payload["device"].as_str().unwrap_or("mobile-android");
        let mut repo = match self.open_repo() {
            Ok(r) => r,
            Err(e) => return err_json("DB_ERROR", e, None),
        };
        let cards = repo.list_cards(SortOrder::UpdatedDesc).unwrap_or_default();
        let mut updated = 0usize;
        for c in cards {
            if let Ok(Some(mut latest)) = repo.get_card(&c.id) {
                latest.visual_theme.overlay_opacity = opacity;
                latest.touch(device);
                if repo.upsert_card(&latest, true).is_ok() {
                    updated += 1;
                }
            }
        }
        ok_json(json!({ "updated": updated }))
    }

    fn handle_auto_rectify_image(&self, payload: &Value) -> String {
        let Some(b64) = payload["image_b64"].as_str() else {
            return err_json("INVALID_INPUT", "missing image_b64", None);
        };
        let img = match decode_image_b64(b64) {
            Ok(i) => i,
            Err(e) => return err_json("VISION_ERROR", e, None),
        };
        let (rectified, quad) = auto_rectify(&img);
        let quad_pts: [[f32; 2]; 4] = quad.map(|pt| [pt.x, pt.y]);
        match encode_png_b64(&rectified) {
            Ok(out_b64) => ok_json(json!({
                "image_b64": out_b64,
                "width": rectified.width(),
                "height": rectified.height(),
                "quad": quad_pts,
            })),
            Err(e) => err_json("VISION_ERROR", e, None),
        }
    }

    fn handle_rotate_image(&self, payload: &Value) -> String {
        let Some(b64) = payload["image_b64"].as_str() else {
            return err_json("INVALID_INPUT", "missing image_b64", None);
        };
        let turns = payload["turns_cw"].as_u64().unwrap_or(1) as u32;
        let img = match decode_image_b64(b64) {
            Ok(i) => i,
            Err(e) => return err_json("VISION_ERROR", e, None),
        };
        let rotated = rotate_90(&img, (turns % 4) as i32);
        match encode_png_b64(&rotated) {
            Ok(out_b64) => ok_json(json!({
                "image_b64": out_b64,
                "width": rotated.width(),
                "height": rotated.height(),
            })),
            Err(e) => err_json("VISION_ERROR", e, None),
        }
    }

    fn handle_extract_card_with_ai(&self, payload: &Value) -> String {
        let Some(b64) = payload["image_b64"].as_str() else {
            return err_json("INVALID_INPUT", "missing image_b64", None);
        };
        let img = match decode_image_b64(b64) {
            Ok(i) => i,
            Err(e) => return err_json("VISION_ERROR", e, None),
        };
        let config: AiProviderConfig =
            serde_json::from_value(payload["config"].clone()).unwrap_or_default();
        let api_key = payload["api_key"].as_str().filter(|s| !s.trim().is_empty());
        let rt = match self.rt() {
            Ok(r) => r,
            Err(e) => return err_json("INTERNAL", e, None),
        };
        let res = rt.block_on(extract_business_card(&img, &config, api_key));
        match MobileExtractionDto::from_result(res) {
            Ok(dto) => ok_json(dto),
            Err(e) => err_json("VISION_ERROR", e, None),
        }
    }

    fn handle_extract_card_with_external_ocr(&self, payload: &Value) -> String {
        let Some(b64) = payload["image_b64"].as_str() else {
            return err_json("INVALID_INPUT", "missing image_b64", None);
        };
        let img = match decode_image_b64(b64) {
            Ok(i) => i,
            Err(e) => return err_json("VISION_ERROR", e, None),
        };
        let raw_lines: Vec<ExternalOcrLineDto> =
            serde_json::from_value(payload["ocr_lines"].clone()).unwrap_or_default();
        let lines: Vec<OcrLine> = raw_lines
            .into_iter()
            .filter(|l| !l.text.trim().is_empty())
            .map(|l| OcrLine {
                text: l.text,
                rect: NormRect::new(l.x, l.y, l.w, l.h),
                words: Vec::<OcrWord>::new(),
            })
            .collect();
        let res = extract_with_external_ocr_lines(&img, lines);
        match MobileExtractionDto::from_result(res) {
            Ok(dto) => ok_json(dto),
            Err(e) => err_json("VISION_ERROR", e, None),
        }
    }

    fn handle_detect_sheet_cards_local(&self, payload: &Value) -> String {
        let Some(b64) = payload["image_b64"].as_str() else {
            return err_json("INVALID_INPUT", "missing image_b64", None);
        };
        let img = match decode_image_b64(b64) {
            Ok(i) => i,
            Err(e) => return err_json("VISION_ERROR", e, None),
        };
        let max_cards = payload["max_cards"]
            .as_u64()
            .map(|n| (n as usize).clamp(1, MAX_CARDS_PER_SHEET))
            .unwrap_or(MAX_CARDS_PER_SHEET);
        let sheet = detect_sheet_cards(&img, max_cards);
        let mut cards = Vec::new();
        for c in sheet.cards {
            let Ok(img_b64) = encode_png_b64(&c.image) else {
                continue;
            };
            cards.push(json!({
                "index": c.index,
                "bounds": c.bounds,
                "confidence": c.confidence,
                "image_b64": img_b64,
            }));
        }
        ok_json(json!({
            "source_width": sheet.source_width,
            "source_height": sheet.source_height,
            "cards": cards,
        }))
    }

    fn handle_extract_sheet_cards_ai(&self, payload: &Value) -> String {
        let Some(b64) = payload["image_b64"].as_str() else {
            return err_json("INVALID_INPUT", "missing image_b64", None);
        };
        let api_key = payload["api_key"].as_str().unwrap_or("").trim();
        if api_key.is_empty() {
            return err_json("INVALID_INPUT", "AI API 키가 설정되어 있지 않습니다.", None);
        }
        let img = match decode_image_b64(b64) {
            Ok(i) => i,
            Err(e) => return err_json("VISION_ERROR", e, None),
        };
        let max_cards = payload["max_cards"]
            .as_u64()
            .map(|n| (n as usize).clamp(1, MAX_CARDS_PER_SHEET))
            .unwrap_or(MAX_CARDS_PER_SHEET);
        let config: AiProviderConfig =
            serde_json::from_value(payload["config"].clone()).unwrap_or_default();
        let rt = match self.rt() {
            Ok(r) => r,
            Err(e) => return err_json("INTERNAL", e, None),
        };
        match rt.block_on(extract_sheet_with_ai(&img, max_cards, &config, api_key)) {
            Ok(sheet_res) => {
                let mut cards = Vec::new();
                for c in sheet_res.cards {
                    if let Ok(dto) = MobileExtractionDto::from_result(c.extraction) {
                        cards.push(json!({
                            "index": c.index,
                            "bounds": c.bounds,
                            "rotation_deg": c.rotation_deg,
                            "extraction": dto,
                        }));
                    }
                }
                ok_json(json!({
                    "source_width": sheet_res.source_width,
                    "source_height": sheet_res.source_height,
                    "ai_usage": sheet_res.ai_usage,
                    "cards": cards,
                }))
            }
            Err(e) => err_json("AI_ERROR", e.to_string(), None),
        }
    }

    fn handle_crop_and_reextract_visual(&self, payload: &Value) -> String {
        let Some(orig_b64) = payload["original_b64"].as_str() else {
            return err_json("INVALID_INPUT", "missing original_b64", None);
        };
        let original = match decode_image_b64(orig_b64) {
            Ok(i) => i,
            Err(e) => return err_json("VISION_ERROR", e, None),
        };
        let transparent_logo = payload["transparent_logo"].as_bool().unwrap_or(true);
        let logo_bbox = serde_json::from_value::<Option<[f32; 4]>>(payload["logo_bbox"].clone())
            .ok()
            .flatten()
            .map(NormRect::from_bbox);
        let portrait_bbox =
            serde_json::from_value::<Option<[f32; 4]>>(payload["portrait_bbox"].clone())
                .ok()
                .flatten()
                .map(NormRect::from_bbox);

        let mut excl = Vec::new();
        if let Some(r) = logo_bbox {
            excl.push(r);
        }
        if let Some(r) = portrait_bbox {
            excl.push(r);
        }
        let mut theme = analyze_visual_theme(&original, &excl);
        if let Some(hex) = payload["eyedropper_hex"]
            .as_str()
            .filter(|s| s.starts_with('#') && s.len() == 7)
        {
            theme.primary_color = hex.to_uppercase();
            theme.refresh_derived();
        }
        if let Some(bt) = payload["background_type"].as_str() {
            theme.background_type = match bt {
                "gradient" => BackgroundType::Gradient,
                _ => BackgroundType::Solid,
            };
        }

        let bg_rgb = parse_hex_rgb(&theme.primary_color).unwrap_or((255, 255, 255));
        let logo_b64 = match logo_bbox {
            Some(r) if r.w >= 0.02 && r.h >= 0.02 => {
                let cropped = crop_norm_rect(&original, r);
                let processed = if transparent_logo {
                    make_transparent_logo(&cropped, bg_rgb)
                } else {
                    cropped
                };
                encode_png_b64(&processed).ok()
            }
            _ => None,
        };
        let portrait_b64 = match portrait_bbox {
            Some(r) if r.w >= 0.02 && r.h >= 0.02 => {
                let cropped = crop_norm_rect(&original, r);
                encode_png_b64(&cropped).ok()
            }
            _ => None,
        };

        ok_json(json!({
            "logo_png_b64": logo_b64,
            "portrait_png_b64": portrait_b64,
            "logo_bbox": logo_bbox.map(|r| r.to_bbox()),
            "portrait_bbox": portrait_bbox.map(|r| r.to_bbox()),
            "theme": theme,
        }))
    }

    fn handle_test_ai_connection(&self, payload: &Value) -> String {
        let config: AiProviderConfig =
            serde_json::from_value(payload["config"].clone()).unwrap_or_default();
        let api_key = payload["api_key"].as_str();
        let rt = match self.rt() {
            Ok(r) => r,
            Err(e) => return err_json("INTERNAL", e, None),
        };
        let report = rt.block_on(test_ai_connection(&config, api_key));
        ok_json(AiConnectionReportDto::from(report))
    }

    fn resolve_cards_for_export(
        &self,
        repo: &LocalRepository,
        payload: &Value,
    ) -> Result<Vec<BusinessCard>, String> {
        let all = repo
            .list_cards(SortOrder::UpdatedDesc)
            .map_err(|e| e.to_string())?;
        if let Some(ids) = payload["card_ids"].as_array() {
            let wanted: Vec<&str> = ids.iter().filter_map(Value::as_str).collect();
            if !wanted.is_empty() {
                return Ok(all
                    .into_iter()
                    .filter(|c| wanted.contains(&c.id.as_str()))
                    .collect());
            }
        }
        Ok(all)
    }

    fn handle_export_csv(&self, payload: &Value) -> String {
        let Some(out_path) = payload["out_path"].as_str() else {
            return err_json("INVALID_INPUT", "missing out_path", None);
        };
        let repo = match self.open_repo() {
            Ok(r) => r,
            Err(e) => return err_json("DB_ERROR", e, None),
        };
        let cards = match self.resolve_cards_for_export(&repo, payload) {
            Ok(c) => c,
            Err(e) => return err_json("DB_ERROR", e, None),
        };
        match export_csv(&cards, Path::new(out_path)) {
            Ok(count) => ok_json(json!({ "count": count, "path": out_path })),
            Err(e) => err_json("EXPORT_ERROR", e.to_string(), None),
        }
    }

    fn handle_export_vcard(&self, payload: &Value) -> String {
        let Some(out_path) = payload["out_path"].as_str() else {
            return err_json("INVALID_INPUT", "missing out_path", None);
        };
        let repo = match self.open_repo() {
            Ok(r) => r,
            Err(e) => return err_json("DB_ERROR", e, None),
        };
        let cards = match self.resolve_cards_for_export(&repo, payload) {
            Ok(c) => c,
            Err(e) => return err_json("DB_ERROR", e, None),
        };
        match export_vcard(&cards, Path::new(out_path)) {
            Ok(count) => ok_json(json!({ "count": count, "path": out_path })),
            Err(e) => err_json("EXPORT_ERROR", e.to_string(), None),
        }
    }

    fn handle_render_printable_html(&self, payload: &Value) -> String {
        let Some(card_id) = payload["card_id"].as_str() else {
            return err_json("INVALID_INPUT", "missing card_id", None);
        };
        let auto_print = payload["auto_print"].as_bool().unwrap_or(false);
        let repo = match self.open_repo() {
            Ok(r) => r,
            Err(e) => return err_json("DB_ERROR", e, None),
        };
        let Some(card) = repo.get_card(card_id).ok().flatten() else {
            return err_json("NOT_FOUND", "명함을 찾을 수 없습니다.", None);
        };
        let html = render_printable_card_html(&repo, &card, auto_print);
        ok_json(json!({ "html": html }))
    }

    fn handle_export_backup_zip(&self, payload: &Value) -> String {
        let Some(out_path) = payload["out_path"].as_str() else {
            return err_json("INVALID_INPUT", "missing out_path", None);
        };
        let repo = match self.open_repo() {
            Ok(r) => r,
            Err(e) => return err_json("DB_ERROR", e, None),
        };
        match export_backup_zip(&repo, Path::new(out_path)) {
            Ok(count) => ok_json(json!({ "count": count, "path": out_path })),
            Err(e) => err_json("EXPORT_ERROR", e.to_string(), None),
        }
    }

    fn handle_restore_backup_zip(&self, payload: &Value) -> String {
        let Some(zip_path) = payload["zip_path"].as_str() else {
            return err_json("INVALID_INPUT", "missing zip_path", None);
        };
        let mut repo = match self.open_repo() {
            Ok(r) => r,
            Err(e) => return err_json("DB_ERROR", e, None),
        };
        match restore_backup_zip(&mut repo, Path::new(zip_path)) {
            Ok(rep) => ok_json(json!({
                "imported": rep.imported,
                "merged": rep.merged,
                "assets_restored": rep.assets_restored,
                "summary_ko": rep.summary_ko(),
            })),
            Err(e) => err_json("EXPORT_ERROR", e.to_string(), None),
        }
    }

    fn handle_format_clipboard_summary(&self, payload: &Value) -> String {
        let Some(card_id) = payload["card_id"].as_str() else {
            return err_json("INVALID_INPUT", "missing card_id", None);
        };
        let repo = match self.open_repo() {
            Ok(r) => r,
            Err(e) => return err_json("DB_ERROR", e, None),
        };
        let Some(card) = repo.get_card(card_id).ok().flatten() else {
            return err_json("NOT_FOUND", "명함을 찾을 수 없습니다.", None);
        };
        ok_json(json!({ "text": format_card_summary(&card) }))
    }

    fn handle_list_sync_devices(&self) -> String {
        match self
            .open_repo()
            .and_then(|r| r.list_sync_devices().map_err(|e| e.to_string()))
        {
            Ok(devices) => ok_json(devices),
            Err(e) => err_json("DB_ERROR", e, None),
        }
    }

    fn handle_evict_sync_device(&self, payload: &Value) -> String {
        let Some(device_name) = payload["device_name"].as_str() else {
            return err_json("INVALID_INPUT", "missing device_name", None);
        };
        let mut repo = match self.open_repo() {
            Ok(r) => r,
            Err(e) => return err_json("DB_ERROR", e, None),
        };
        if let Err(e) = repo.evict_sync_device(device_name) {
            return err_json("DB_ERROR", e.to_string(), None);
        }
        let devices: Vec<SyncDeviceSlot> = repo.list_sync_devices().unwrap_or_default();
        ok_json(json!({ "devices": devices }))
    }

    fn handle_file_db_password_account(&self, payload: &Value) -> String {
        let Some(path) = payload["path"].as_str() else {
            return err_json("INVALID_INPUT", "missing path", None);
        };
        let account = file_db_password_account(Path::new(path));
        ok_json(json!({ "account": account }))
    }

    fn handle_inspect_file_db(&self, payload: &Value) -> String {
        let Some(path) = payload["path"].as_str() else {
            return err_json("INVALID_INPUT", "missing path", None);
        };
        match inspect_file_db(Path::new(path)) {
            Ok(status) => {
                let s = match status {
                    FileDbStatus::NotFound => "not_found",
                    FileDbStatus::PlainSqlite => "plain_sqlite",
                    FileDbStatus::EncryptedVault => "encrypted_vault",
                    FileDbStatus::InvalidFormat => "invalid_format",
                };
                ok_json(json!({ "status": s }))
            }
            Err(e) => map_sync_err(e),
        }
    }

    fn handle_sync_file_db(&self, payload: &Value) -> String {
        let Some(file_path) = payload["file_path"].as_str() else {
            return err_json("INVALID_INPUT", "missing file_path", None);
        };
        let password = payload["password"]
            .as_str()
            .filter(|s| !s.trim().is_empty());
        let device_name = payload["device_name"].as_str().unwrap_or("S23Ultra");
        let evict_device = payload["evict_device"]
            .as_str()
            .filter(|s| !s.trim().is_empty());
        let mut repo = match self.open_repo() {
            Ok(r) => r,
            Err(e) => return err_json("DB_ERROR", e, None),
        };
        let mut fdb = match LightweightFileDb::open_or_create(file_path, password) {
            Ok(d) => d,
            Err(e) => return map_sync_err(e),
        };
        match fdb.sync_with_local_repo(&mut repo, device_name, evict_device) {
            Ok(rep) => ok_json(SyncReportDto::from(rep)),
            Err(e) => map_sync_err(e),
        }
    }

    fn handle_change_file_db_password(&self, payload: &Value) -> String {
        let Some(file_path) = payload["file_path"].as_str() else {
            return err_json("INVALID_INPUT", "missing file_path", None);
        };
        let current_pw = payload["current_password"]
            .as_str()
            .filter(|s| !s.trim().is_empty());
        let new_pw = payload["new_password"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let mut fdb = match LightweightFileDb::open_or_create(file_path, current_pw) {
            Ok(d) => d,
            Err(e) => return map_sync_err(e),
        };
        match fdb.change_password(new_pw) {
            Ok(()) => ok_json(json!({ "changed": true })),
            Err(e) => map_sync_err(e),
        }
    }

    fn handle_sync_folder(&self, payload: &Value) -> String {
        let Some(folder_path) = payload["folder_path"].as_str() else {
            return err_json("INVALID_INPUT", "missing folder_path", None);
        };
        let device_name = payload["device_name"].as_str().unwrap_or("S23Ultra");
        let evict_device = payload["evict_device"]
            .as_str()
            .filter(|s| !s.trim().is_empty());
        let mut repo = match self.open_repo() {
            Ok(r) => r,
            Err(e) => return err_json("DB_ERROR", e, None),
        };
        let storage = match LocalFolderRemoteStorage::new(folder_path) {
            Ok(s) => s,
            Err(e) => return map_sync_err(e),
        };
        let backend = RemoteBackend::LocalFolder(storage);
        let rt = match self.rt() {
            Ok(r) => r,
            Err(e) => return err_json("INTERNAL", e, None),
        };
        match rt.block_on(sync_with_remote_for_device(
            &mut repo,
            &backend,
            device_name,
            evict_device,
        )) {
            Ok(rep) => ok_json(SyncReportDto::from(rep)),
            Err(e) => map_sync_err(e),
        }
    }

    fn handle_sync_google_drive(&self, payload: &Value) -> String {
        let Some(access_token) = payload["access_token"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
        else {
            return err_json(
                "INVALID_INPUT",
                "Google Drive 액세스 토큰이 없습니다.",
                None,
            );
        };
        let folder_path = payload["folder_path"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("Veridex");
        let device_name = payload["device_name"].as_str().unwrap_or("S23Ultra");
        let evict_device = payload["evict_device"]
            .as_str()
            .filter(|s| !s.trim().is_empty());
        let mut repo = match self.open_repo() {
            Ok(r) => r,
            Err(e) => return err_json("DB_ERROR", e, None),
        };
        let rt = match self.rt() {
            Ok(r) => r,
            Err(e) => return err_json("INTERNAL", e, None),
        };
        let client = match GoogleDriveClient::new(access_token.trim()) {
            Ok(c) => c,
            Err(e) => return map_sync_err(e),
        };
        let folder = match rt.block_on(client.resolve_or_create_folder_path(folder_path)) {
            Ok(f) => f,
            Err(e) => return map_sync_err(e),
        };
        let backend = RemoteBackend::GoogleDrive {
            client,
            root_folder_id: folder.id.clone(),
        };
        match rt.block_on(sync_with_remote_for_device(
            &mut repo,
            &backend,
            device_name,
            evict_device,
        )) {
            Ok(rep) => ok_json(json!({
                "report": SyncReportDto::from(rep),
                "folder_id": folder.id,
                "folder_name": folder.name,
            })),
            Err(e) => map_sync_err(e),
        }
    }
}

impl Drop for VeridexMobileEngine {
    fn drop(&mut self) {
        if let Some(rt) = self.runtime.take() {
            rt.shutdown_background();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};
    use tempfile::TempDir;

    fn call(engine: &VeridexMobileEngine, action: &str, payload: Value) -> Value {
        let raw = engine.dispatch(action, &payload.to_string());
        serde_json::from_str(&raw).expect("valid JSON envelope")
    }

    #[test]
    fn mobile_engine_crud_memo_search_and_overlay_work() {
        let dir = TempDir::new().unwrap();
        let engine = VeridexMobileEngine::new(dir.path()).unwrap();

        let card_json = json!({
            "id": "",
            "created_at": "2027-01-01T00:00:00Z",
            "updated_at": "2027-01-01T00:00:00Z",
            "profile": {
                "name": "홍길동",
                "name_hanja": "洪吉童",
                "company": "베리덱스",
                "department": "모바일팀",
                "title": "팀장",
                "mobiles": ["010-1234-5678"],
                "emails": ["hong@veridex.kr"]
            }
        });

        let up = call(&engine, "upsert_card", json!({ "card": card_json }));
        assert_eq!(up["ok"], true);
        let card_id = up["data"]["card"]["id"].as_str().unwrap().to_string();

        // Add important memo
        let memo_res = call(
            &engine,
            "add_memo",
            json!({
                "card_id": card_id,
                "field_tag": "미팅",
                "content": "갤럭시 S23 Ultra 연동 미팅",
                "is_important": true,
                "device": "S23Ultra"
            }),
        );
        assert_eq!(memo_res["ok"], true);

        // Choseong search
        let s1 = call(&engine, "search_cards", json!({ "query": "ㅎㄱㄷ" }));
        assert_eq!(s1["data"].as_array().unwrap().len(), 1);

        // Phone digit search
        let s2 = call(&engine, "search_cards", json!({ "query": "01012345678" }));
        assert_eq!(s2["data"].as_array().unwrap().len(), 1);

        // Memo keyword search
        let s3 = call(&engine, "search_cards", json!({ "query": "연동" }));
        assert_eq!(s3["data"].as_array().unwrap().len(), 1);
        assert_eq!(s3["data"][0]["matched_in_memo"], true);

        // Global overlay bulk apply
        let ov = call(
            &engine,
            "apply_overlay_to_all_cards",
            json!({ "opacity": 0.45 }),
        );
        assert_eq!(ov["data"]["updated"], 1);

        // Printable HTML
        let html_res = call(
            &engine,
            "render_printable_html",
            json!({ "card_id": card_id }),
        );
        assert_eq!(html_res["ok"], true);
        assert!(html_res["data"]["html"]
            .as_str()
            .unwrap()
            .contains("홍길동"));
    }

    #[test]
    fn mobile_engine_external_ocr_and_encrypted_file_db_5_device_flow() {
        let pc_dir = TempDir::new().unwrap();
        let mob_dir = TempDir::new().unwrap();
        let db_dir = TempDir::new().unwrap();
        let db_path = db_dir.path().join("shared.vdxdb");

        let pc = VeridexMobileEngine::new(pc_dir.path()).unwrap();
        let mob = VeridexMobileEngine::new(mob_dir.path()).unwrap();

        // Create synthetic card image & run external OCR pipeline (simulating ML Kit)
        let img =
            DynamicImage::ImageRgba8(RgbaImage::from_pixel(900, 500, Rgba([24, 44, 78, 255])));
        let img_b64 = encode_png_b64(&img).unwrap();
        let ext = call(
            &pc,
            "extract_card_with_external_ocr",
            json!({
                "image_b64": img_b64,
                "ocr_lines": [
                    { "text": "(주)한국모바일", "x": 0.08, "y": 0.12, "w": 0.35, "h": 0.08 },
                    { "text": "김영수", "x": 0.08, "y": 0.35, "w": 0.25, "h": 0.12 },
                    { "text": "010-9876-5432", "x": 0.08, "y": 0.65, "w": 0.32, "h": 0.06 }
                ]
            }),
        );
        assert_eq!(ext["ok"], true);
        assert_eq!(ext["data"]["profile"]["name"], "김영수");

        // Save card on PC
        let card_obj = json!({
            "id": "",
            "created_at": "2027-01-01T00:00:00Z",
            "updated_at": "2027-01-01T00:00:00Z",
            "profile": ext["data"]["profile"],
            "visual_theme": ext["data"]["visual_theme"],
        });
        let saved = call(
            &pc,
            "upsert_card",
            json!({ "card": card_obj, "front_png_b64": img_b64 }),
        );
        assert_eq!(saved["ok"], true);

        // Sync 5 devices into encrypted .vdxdb
        for dev in ["PC", "S23Ultra", "Laptop", "Tablet", "HomePC"] {
            let r = call(
                &pc,
                "sync_file_db",
                json!({
                    "file_path": db_path.to_string_lossy(),
                    "password": "secret-password-99",
                    "device_name": dev
                }),
            );
            assert_eq!(r["ok"], true, "sync failed for {dev}: {r}");
        }

        // Wrong password rejected cleanly
        let bad = call(
            &mob,
            "sync_file_db",
            json!({
                "file_path": db_path.to_string_lossy(),
                "password": "wrong",
                "device_name": "S23Ultra"
            }),
        );
        assert_eq!(bad["ok"], false);
        assert_eq!(bad["error_code"], "INVALID_PASSWORD");

        // 6th device triggers DEVICE_LIMIT_REACHED with 5 existing devices
        let lim = call(
            &mob,
            "sync_file_db",
            json!({
                "file_path": db_path.to_string_lossy(),
                "password": "secret-password-99",
                "device_name": "WorkPhone"
            }),
        );
        assert_eq!(lim["ok"], false);
        assert_eq!(lim["error_code"], "DEVICE_LIMIT_REACHED");
        assert_eq!(
            lim["extra"]["existing_devices"].as_array().unwrap().len(),
            5
        );

        // Evicting Tablet succeeds and hydrates mobile DB with original.png!
        let ev = call(
            &mob,
            "sync_file_db",
            json!({
                "file_path": db_path.to_string_lossy(),
                "password": "secret-password-99",
                "device_name": "WorkPhone",
                "evict_device": "Tablet"
            }),
        );
        assert_eq!(ev["ok"], true);
        let cards = call(&mob, "list_cards", json!({}));
        assert_eq!(cards["data"].as_array().unwrap().len(), 1);
        let card_id = cards["data"][0]["id"].as_str().unwrap();
        assert!(mob
            .read_asset_bytes(card_id, "original.png")
            .unwrap()
            .is_some());
    }
}
