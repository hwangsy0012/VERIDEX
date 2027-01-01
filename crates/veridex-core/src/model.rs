//! VERIDEX domain models and Schema v1 (`card.json`, `index.json`).

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Maximum number of devices tracked in a single VERIDEX sync database.
pub const MAX_SYNC_DEVICES: usize = 5;

/// Registered device slot used to track per-device sync state (`is_<Device>` columns).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncDeviceSlot {
    pub name: String,
    pub column_name: String,
    pub registered_at: DateTime<Utc>,
    pub last_synced_at: DateTime<Utc>,
}

/// Converts a user-facing device name (e.g. `"PC"`, `"Mobile"`, `"Office-PC"`) into a safe
/// SQLite/JSON sync flag column identifier prefixed with `is_`.
pub fn device_column_name(device_name: &str) -> String {
    let mut clean = String::new();
    let mut last_underscore = false;
    for ch in device_name.trim().chars() {
        if ch.is_alphanumeric() {
            clean.push(ch);
            last_underscore = false;
        } else if !last_underscore && !clean.is_empty() {
            clean.push('_');
            last_underscore = true;
        }
    }
    let clean = clean.trim_matches('_');
    if clean.is_empty() {
        "is_Device".to_string()
    } else {
        format!("is_{clean}")
    }
}

use crate::color::{classify_hex_family, recommended_text_color, ColorFamily};
use crate::SCHEMA_VERSION;

fn default_schema_version() -> u32 {
    SCHEMA_VERSION
}

fn default_revision() -> u64 {
    1
}

fn default_device() -> String {
    "pc-windows".to_string()
}

fn default_overlay_opacity() -> f32 {
    0.25
}

fn default_primary_color() -> String {
    "#1E293B".to_string()
}

fn default_secondary_color() -> String {
    "#334155".to_string()
}

fn default_accent_color() -> String {
    "#C59A3D".to_string()
}

fn default_text_color() -> String {
    "#F8FAFC".to_string()
}

fn default_gradient_angle() -> f32 {
    135.0
}

/// Generates a time-ordered UUID v7 string.
pub fn new_uuid() -> String {
    Uuid::now_v7().to_string()
}

/// Generates a memo identifier.
pub fn new_memo_id() -> String {
    format!("memo-{}", Uuid::now_v7())
}

/// Custom user-defined key/value contact field (e.g. LinkedIn, KakaoTalk ID).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ExtraField {
    pub label: String,
    pub value: String,
}

/// Structured foreign-language contact profile (typically extracted from the back side of a card).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ForeignProfile {
    pub language_hint: String,
    pub name: String,
    pub credentials: Vec<String>,
    pub company: String,
    pub department: String,
    pub title: String,
    pub secondary_affiliations: Vec<String>,
    pub mobiles: Vec<String>,
    pub phones: Vec<String>,
    pub direct_phones: Vec<String>,
    pub faxes: Vec<String>,
    pub emails: Vec<String>,
    pub postal_code: String,
    pub addresses: Vec<String>,
    pub websites: Vec<String>,
    pub sns_links: Vec<String>,
    pub business_areas: Vec<String>,
    pub career_history: Vec<String>,
    pub slogan: String,
    pub raw_ocr_text: String,
}

impl ForeignProfile {
    pub fn is_empty(&self) -> bool {
        self.name.trim().is_empty()
            && self.company.trim().is_empty()
            && self.department.trim().is_empty()
            && self.title.trim().is_empty()
            && self.postal_code.trim().is_empty()
            && self.slogan.trim().is_empty()
            && self.credentials.iter().all(|s| s.trim().is_empty())
            && self
                .secondary_affiliations
                .iter()
                .all(|s| s.trim().is_empty())
            && self.mobiles.iter().all(|s| s.trim().is_empty())
            && self.phones.iter().all(|s| s.trim().is_empty())
            && self.direct_phones.iter().all(|s| s.trim().is_empty())
            && self.faxes.iter().all(|s| s.trim().is_empty())
            && self.emails.iter().all(|s| s.trim().is_empty())
            && self.addresses.iter().all(|s| s.trim().is_empty())
            && self.websites.iter().all(|s| s.trim().is_empty())
            && self.sns_links.iter().all(|s| s.trim().is_empty())
            && self.business_areas.iter().all(|s| s.trim().is_empty())
            && self.career_history.iter().all(|s| s.trim().is_empty())
    }

    pub fn role_summary(&self) -> String {
        match (self.department.trim(), self.title.trim()) {
            ("", "") => String::new(),
            (d, "") => d.to_string(),
            ("", t) => t.to_string(),
            (d, t) => format!("{d} / {t}"),
        }
    }

    pub fn display_name<'a>(&'a self, fallback: &'a str) -> &'a str {
        if !self.name.trim().is_empty() {
            self.name.trim()
        } else {
            fallback
        }
    }

    pub fn display_company<'a>(&'a self, fallback: &'a str) -> &'a str {
        if !self.company.trim().is_empty() {
            self.company.trim()
        } else {
            fallback
        }
    }

    pub fn from_contact_profile(p: &ContactProfile) -> Self {
        Self {
            language_hint: "EN/Foreign".to_string(),
            name: if !p.name.trim().is_empty() {
                p.name.trim().to_string()
            } else {
                p.name_sub.trim().to_string()
            },
            credentials: p.credentials.clone(),
            company: if !p.company.trim().is_empty() {
                p.company.trim().to_string()
            } else {
                p.company_sub.trim().to_string()
            },
            department: p.department.trim().to_string(),
            title: p.title.trim().to_string(),
            secondary_affiliations: p.secondary_affiliations.clone(),
            mobiles: p.mobiles.clone(),
            phones: p.phones.clone(),
            direct_phones: p.direct_phones.clone(),
            faxes: p.faxes.clone(),
            emails: p.emails.clone(),
            postal_code: p.postal_code.trim().to_string(),
            addresses: p.addresses.clone(),
            websites: p.websites.clone(),
            sns_links: p.sns_links.clone(),
            business_areas: p.business_areas.clone(),
            career_history: p.career_history.clone(),
            slogan: p.slogan.trim().to_string(),
            raw_ocr_text: p.raw_ocr_text.trim().to_string(),
        }
    }
}

/// Structured personal and corporate contact details extracted from a business card.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ContactProfile {
    pub name: String,
    pub name_hanja: String,
    pub name_sub: String,
    pub credentials: Vec<String>,
    pub company: String,
    pub company_sub: String,
    pub department: String,
    pub title: String,
    pub secondary_affiliations: Vec<String>,
    pub mobiles: Vec<String>,
    pub phones: Vec<String>,
    pub direct_phones: Vec<String>,
    pub faxes: Vec<String>,
    pub emails: Vec<String>,
    pub postal_code: String,
    pub addresses: Vec<String>,
    pub websites: Vec<String>,
    pub sns_links: Vec<String>,
    pub business_areas: Vec<String>,
    pub career_history: Vec<String>,
    pub certifications: Vec<String>,
    pub slogan: String,
    pub extra_fields: Vec<ExtraField>,
    pub raw_ocr_text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub foreign_profile: Option<ForeignProfile>,
}

impl ContactProfile {
    /// Returns `true` when this card has a dedicated back-side foreign profile or sub-names.
    pub fn has_foreign_profile(&self) -> bool {
        self.foreign_profile
            .as_ref()
            .is_some_and(|fp| !fp.is_empty())
            || !self.name_sub.trim().is_empty()
            || !self.company_sub.trim().is_empty()
    }

    /// Returns the explicit `foreign_profile` if non-empty, otherwise synthesizes one from `name_sub`/`company_sub`.
    pub fn effective_foreign_profile(&self) -> Option<ForeignProfile> {
        if let Some(ref fp) = self.foreign_profile {
            if !fp.is_empty() {
                return Some(fp.clone());
            }
        }
        if !self.name_sub.trim().is_empty() || !self.company_sub.trim().is_empty() {
            return Some(ForeignProfile {
                language_hint: "EN/Foreign".to_string(),
                name: self.name_sub.trim().to_string(),
                company: self.company_sub.trim().to_string(),
                ..Default::default()
            });
        }
        None
    }
    /// Returns the primary phone number to display in compact card rows.
    pub fn primary_phone(&self) -> Option<&str> {
        self.mobiles
            .first()
            .or_else(|| self.direct_phones.first())
            .or_else(|| self.phones.first())
            .map(|s| s.as_str())
    }

    /// Returns a formatted `department / title` summary string.
    pub fn role_summary(&self) -> String {
        match (self.department.trim(), self.title.trim()) {
            ("", "") => String::new(),
            (d, "") => d.to_string(),
            ("", t) => t.to_string(),
            (d, t) => format!("{d} / {t}"),
        }
    }

    /// Returns company display text falling back to sub-name when primary is empty.
    pub fn display_company(&self) -> &str {
        if !self.company.trim().is_empty() {
            self.company.trim()
        } else if !self.company_sub.trim().is_empty() {
            self.company_sub.trim()
        } else {
            "(회사명 미입력)"
        }
    }

    /// Returns person display name falling back to sub-name or placeholder.
    pub fn display_name(&self) -> &str {
        if !self.name.trim().is_empty() {
            self.name.trim()
        } else if !self.name_sub.trim().is_empty() {
            self.name_sub.trim()
        } else {
            "(성명 미입력)"
        }
    }

    /// Generates up to 2-character monogram initials for a missing logo badge.
    pub fn company_initials(&self) -> String {
        let src = self.display_company();
        let cleaned = src
            .replace("(주)", "")
            .replace("주식회사", "")
            .replace('㈜', "")
            .replace("법무법인", "")
            .replace("회계법인", "");
        let chars: Vec<char> = cleaned
            .trim()
            .chars()
            .filter(|c| c.is_alphanumeric())
            .take(2)
            .collect();
        if chars.is_empty() {
            "VX".to_string()
        } else {
            chars.into_iter().collect::<String>().to_uppercase()
        }
    }
}

/// Normalized bounding box `[x, y, width, height]` in `0.0..=1.0` coordinates.
pub type NormBbox = [f32; 4];

/// Relative crop locations recorded inside the rectified front card image.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CropRegions {
    pub logo_bbox: Option<NormBbox>,
    pub portrait_bbox: Option<NormBbox>,
}

/// Relative asset filenames stored alongside `card.json`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CardAssets {
    pub original_front: Option<String>,
    pub original_back: Option<String>,
    pub logo: Option<String>,
    pub portrait: Option<String>,
    pub background: Option<String>,
    pub crop_regions: CropRegions,
}

impl CardAssets {
    pub fn all_filenames(&self) -> Vec<&str> {
        let mut out = Vec::new();
        for opt in [
            &self.original_front,
            &self.original_back,
            &self.logo,
            &self.portrait,
            &self.background,
        ] {
            if let Some(name) = opt.as_deref() {
                if !name.is_empty() {
                    out.push(name);
                }
            }
        }
        out
    }
}

/// Classification of the extracted card background style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackgroundType {
    #[default]
    Solid,
    Gradient,
    Pattern,
    Texture,
}

impl BackgroundType {
    pub fn label_ko(self) -> &'static str {
        match self {
            Self::Solid => "단색",
            Self::Gradient => "그라데이션",
            Self::Pattern => "패턴·무늬",
            Self::Texture => "질감·텍스처",
        }
    }
}

/// Visual identity extracted from the physical card to theme the viewing UI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VisualTheme {
    pub background_type: BackgroundType,
    pub primary_color: String,
    pub secondary_color: String,
    pub accent_color: String,
    pub recommended_text_color: String,
    pub gradient_angle_deg: f32,
    pub overlay_opacity: f32,
    pub color_family: ColorFamily,
}

impl Default for VisualTheme {
    fn default() -> Self {
        Self {
            background_type: BackgroundType::Solid,
            primary_color: default_primary_color(),
            secondary_color: default_secondary_color(),
            accent_color: default_accent_color(),
            recommended_text_color: default_text_color(),
            gradient_angle_deg: default_gradient_angle(),
            overlay_opacity: default_overlay_opacity(),
            color_family: ColorFamily::NavyBlue,
        }
    }
}

impl VisualTheme {
    /// Recomputes `recommended_text_color` and `color_family` from `primary_color`.
    pub fn refresh_derived(&mut self) {
        self.recommended_text_color = recommended_text_color(&self.primary_color);
        self.color_family = classify_hex_family(&self.primary_color);
        self.overlay_opacity = self.overlay_opacity.clamp(0.0, 0.85);
    }
}

/// Associated contact field tag for a cumulative memo entry.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoFieldTag {
    #[default]
    General,
    Company,
    DepartmentTitle,
    Phone,
    Email,
    Address,
    Meeting,
    Custom(String),
}

impl MemoFieldTag {
    pub fn presets() -> [Self; 7] {
        [
            Self::General,
            Self::Company,
            Self::DepartmentTitle,
            Self::Phone,
            Self::Email,
            Self::Address,
            Self::Meeting,
        ]
    }

    pub fn label_ko(&self) -> &str {
        match self {
            Self::General => "일반",
            Self::Company => "회사",
            Self::DepartmentTitle => "부서/직책",
            Self::Phone => "연락처",
            Self::Email => "이메일",
            Self::Address => "주소",
            Self::Meeting => "미팅",
            Self::Custom(s) => s.as_str(),
        }
    }

    pub fn from_korean_or_key(s: &str) -> Self {
        match s.trim() {
            "일반" | "general" => Self::General,
            "회사" | "company" => Self::Company,
            "부서/직책" | "department_title" | "부서" | "직책" => Self::DepartmentTitle,
            "연락처" | "phone" | "전화" | "휴대폰" => Self::Phone,
            "이메일" | "email" => Self::Email,
            "주소" | "address" => Self::Address,
            "미팅" | "미팅/일정" | "meeting" => Self::Meeting,
            other => Self::Custom(other.to_string()),
        }
    }
}

/// A single cumulative memo attached below the card's profile section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardMemo {
    pub id: String,
    #[serde(default)]
    pub field_tag: MemoFieldTag,
    pub content: String,
    #[serde(default)]
    pub is_important: bool,
    #[serde(default)]
    pub is_deleted: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl CardMemo {
    pub fn new(field_tag: MemoFieldTag, content: impl Into<String>, is_important: bool) -> Self {
        let now = Utc::now();
        Self {
            id: new_memo_id(),
            field_tag,
            content: content.into().trim().to_string(),
            is_important,
            is_deleted: false,
            created_at: now,
            updated_at: now,
        }
    }

    pub fn is_edited(&self) -> bool {
        (self.updated_at - self.created_at).num_seconds() > 2
    }
}

/// Root business card record serialized as `cards/<uuid>/card.json`.
///
/// Forward-compatible: unknown future JSON keys are silently ignored by default.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BusinessCard {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub id: String,
    #[serde(default = "default_revision")]
    pub revision: u64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    #[serde(default = "default_device")]
    pub last_modified_device: String,
    #[serde(default)]
    pub is_deleted: bool,
    #[serde(default)]
    pub profile: ContactProfile,
    #[serde(default)]
    pub assets: CardAssets,
    #[serde(default)]
    pub visual_theme: VisualTheme,
    #[serde(default)]
    pub memos: Vec<CardMemo>,
    #[serde(default)]
    pub device_sync_flags: BTreeMap<String, bool>,
}

impl BusinessCard {
    pub fn new(profile: ContactProfile) -> Self {
        let now = Utc::now();
        Self {
            schema_version: SCHEMA_VERSION,
            id: new_uuid(),
            revision: 1,
            created_at: now,
            updated_at: now,
            last_modified_device: default_device(),
            is_deleted: false,
            profile,
            assets: CardAssets::default(),
            visual_theme: VisualTheme::default(),
            memos: Vec::new(),
            device_sync_flags: BTreeMap::new(),
        }
    }

    /// Marks the card as updated locally, incrementing revision.
    pub fn touch(&mut self, device: &str) {
        self.revision = self.revision.saturating_add(1);
        self.updated_at = Utc::now();
        self.last_modified_device = device.to_string();
    }

    /// Returns active (non-deleted) memos.
    pub fn active_memos(&self) -> impl Iterator<Item = &CardMemo> {
        self.memos.iter().filter(|m| !m.is_deleted)
    }

    /// Returns count of active important memos.
    pub fn important_memo_count(&self) -> usize {
        self.active_memos().filter(|m| m.is_important).count()
    }

    /// Returns total count of active memos.
    pub fn active_memo_count(&self) -> usize {
        self.active_memos().count()
    }

    /// Adds a new memo and bumps card metadata.
    pub fn add_memo(
        &mut self,
        field_tag: MemoFieldTag,
        content: impl Into<String>,
        is_important: bool,
        device: &str,
    ) -> String {
        let memo = CardMemo::new(field_tag, content, is_important);
        let id = memo.id.clone();
        self.memos.push(memo);
        self.touch(device);
        id
    }
}

/// Summary entry inside `index.json` for fast delta synchronization.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexEntry {
    pub id: String,
    pub revision: u64,
    pub updated_at: DateTime<Utc>,
    #[serde(default)]
    pub is_deleted: bool,
    #[serde(default)]
    pub content_hash: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub company: String,
    #[serde(default)]
    pub device_sync_flags: BTreeMap<String, bool>,
}

/// Cloud manifest stored at `<TargetFolder>/index.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudIndex {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub updated_at: DateTime<Utc>,
    #[serde(default)]
    pub devices: Vec<SyncDeviceSlot>,
    #[serde(default)]
    pub entries: Vec<IndexEntry>,
}

impl Default for CloudIndex {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            updated_at: Utc::now(),
            devices: Vec::new(),
            entries: Vec::new(),
        }
    }
}

impl CloudIndex {
    pub fn upsert_entry(&mut self, entry: IndexEntry) {
        if let Some(existing) = self.entries.iter_mut().find(|e| e.id == entry.id) {
            *existing = entry;
        } else {
            self.entries.push(entry);
        }
        self.entries.sort_by(|a, b| a.id.cmp(&b.id));
        self.updated_at = Utc::now();
    }

    pub fn find(&self, id: &str) -> Option<&IndexEntry> {
        self.entries.iter().find(|e| e.id == id)
    }
}

/// Multi-condition filter applied to card queries.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SearchFilter {
    pub query: String,
    pub only_with_important_memos: bool,
    pub company_filter: Option<String>,
    pub memo_tag_filter: Option<MemoFieldTag>,
    pub color_family_filter: Option<ColorFamily>,
}

impl SearchFilter {
    pub fn is_default(&self) -> bool {
        self.query.trim().is_empty()
            && !self.only_with_important_memos
            && self.company_filter.is_none()
            && self.memo_tag_filter.is_none()
            && self.color_family_filter.is_none()
    }
}

/// Sort order for displaying cards in the list pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortOrder {
    #[default]
    UpdatedDesc,
    CreatedDesc,
    NameAsc,
    CompanyAsc,
}

impl SortOrder {
    pub const ALL: [Self; 4] = [
        Self::UpdatedDesc,
        Self::CreatedDesc,
        Self::NameAsc,
        Self::CompanyAsc,
    ];

    pub fn label_ko(self) -> &'static str {
        match self {
            Self::UpdatedDesc => "최근 수정순",
            Self::CreatedDesc => "최근 등록순",
            Self::NameAsc => "이름 가나다순",
            Self::CompanyAsc => "회사명 가나다순",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_json_v1_roundtrip_and_forward_compat() {
        let mut card = BusinessCard::new(ContactProfile {
            name: "홍길동".into(),
            name_sub: "Hong Gil-dong".into(),
            company: "(주)테크노베이션".into(),
            company_sub: "TECHNOVATION Inc.".into(),
            department: "AI솔루션본부".into(),
            title: "수석연구원".into(),
            mobiles: vec!["010-1234-5678".into()],
            phones: vec!["02-987-6543".into()],
            emails: vec!["gildong@technovation.co.kr".into()],
            addresses: vec!["서울특별시 강남구 테헤란로 123".into()],
            ..Default::default()
        });
        card.assets.logo = Some("logo.png".into());
        card.assets.background = Some("background.png".into());
        card.visual_theme.background_type = BackgroundType::Pattern;
        card.add_memo(
            MemoFieldTag::Phone,
            "오후 2시 이후 연락 선호",
            true,
            "pc-windows",
        );

        let json = serde_json::to_string_pretty(&card).unwrap();
        let parsed: BusinessCard = serde_json::from_str(&json).unwrap();
        assert_eq!(card, parsed);
        assert_eq!(parsed.important_memo_count(), 1);
        assert_eq!(parsed.active_memo_count(), 1);

        // Simulate future mobile client adding unknown field
        let mut val: serde_json::Value = serde_json::from_str(&json).unwrap();
        val["future_mobile_field"] = serde_json::json!({"nfc_tag": "xyz"});
        let forward_parsed: BusinessCard = serde_json::from_value(val).unwrap();
        assert_eq!(forward_parsed.profile.name, "홍길동");
        assert_eq!(forward_parsed.profile.company_initials(), "테크");
    }

    #[test]
    fn foreign_profile_roundtrip_and_legacy_fallback() {
        // Legacy card with only name_sub/company_sub still exposes effective_foreign_profile
        let legacy = ContactProfile {
            name: "김철수".into(),
            name_sub: "Chulsoo Kim".into(),
            company: "한빛".into(),
            company_sub: "HANBIT Corp.".into(),
            ..Default::default()
        };
        assert!(legacy.has_foreign_profile());
        let synth = legacy.effective_foreign_profile().unwrap();
        assert_eq!(synth.name, "Chulsoo Kim");
        assert_eq!(synth.company, "HANBIT Corp.");

        // Card without any foreign details returns false/None
        let ko_only = ContactProfile {
            name: "박영희".into(),
            company: "한국".into(),
            ..Default::default()
        };
        assert!(!ko_only.has_foreign_profile());
        assert!(ko_only.effective_foreign_profile().is_none());

        // Full back-side foreign profile roundtrips cleanly in JSON
        let card = BusinessCard::new(ContactProfile {
            name: "홍길동".into(),
            company: "(주)테크".into(),
            foreign_profile: Some(ForeignProfile {
                language_hint: "EN".into(),
                name: "Gil-dong Hong".into(),
                company: "TECH Inc.".into(),
                department: "AI Division".into(),
                title: "VP of Engineering".into(),
                addresses: vec!["123 Teheran-ro, Gangnam-gu, Seoul".into()],
                ..Default::default()
            }),
            ..Default::default()
        });
        let json = serde_json::to_string_pretty(&card).unwrap();
        let parsed: BusinessCard = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.profile.foreign_profile, card.profile.foreign_profile);
        let eff = parsed.profile.effective_foreign_profile().unwrap();
        assert_eq!(eff.role_summary(), "AI Division / VP of Engineering");
    }

    #[test]
    fn memo_tag_korean_parsing() {
        assert_eq!(
            MemoFieldTag::from_korean_or_key("연락처"),
            MemoFieldTag::Phone
        );
        assert_eq!(
            MemoFieldTag::from_korean_or_key("미팅"),
            MemoFieldTag::Meeting
        );
        assert_eq!(
            MemoFieldTag::from_korean_or_key("부서/직책"),
            MemoFieldTag::DepartmentTitle
        );
        assert_eq!(
            MemoFieldTag::from_korean_or_key("특이사항"),
            MemoFieldTag::Custom("특이사항".into())
        );
    }

    #[test]
    fn expanded_fields_roundtrip_and_backward_compat_with_v121() {
        let mut card = BusinessCard::new(ContactProfile {
            name: "홍길동".into(),
            name_hanja: "洪吉童".into(),
            name_sub: "Gil-dong Hong".into(),
            credentials: vec!["공학박사".into(), "기술사".into()],
            company: "(주)베리덱스".into(),
            department: "전략기획실".into(),
            title: "실장".into(),
            secondary_affiliations: vec!["한국산학협회 자문위원".into()],
            mobiles: vec!["010-1234-5678".into()],
            phones: vec!["02-123-4567".into()],
            direct_phones: vec!["02-123-4568".into()],
            postal_code: "06234".into(),
            addresses: vec!["서울특별시 강남구 테헤란로 1".into()],
            websites: vec!["https://example.com".into()],
            sns_links: vec!["https://instagram.com/example".into()],
            business_areas: vec!["시스템 설계".into(), "컨설팅".into()],
            career_history: vec!["(전) OO연구원 책임연구원".into()],
            certifications: vec!["ISO 9001".into()],
            slogan: "미래를 여는 혁신".into(),
            ..Default::default()
        });
        card.profile.foreign_profile = Some(ForeignProfile {
            language_hint: "EN".into(),
            name: "Gil-dong Hong".into(),
            credentials: vec!["Ph.D.".into()],
            company: "VERIDEX Co., Ltd.".into(),
            direct_phones: vec!["+82-2-123-4568".into()],
            postal_code: "06234".into(),
            sns_links: vec!["https://linkedin.com/in/example".into()],
            slogan: "Innovating the Future".into(),
            ..Default::default()
        });

        let json = serde_json::to_string(&card).unwrap();
        let back: BusinessCard = serde_json::from_str(&json).unwrap();
        assert_eq!(back.profile, card.profile);

        // Older v1.2.1 JSON missing all new keys deserializes cleanly
        let legacy_json = serde_json::json!({
            "schema_version": 1,
            "id": "legacy-id",
            "revision": 2,
            "created_at": "2026-01-01T00:00:00Z",
            "updated_at": "2026-01-01T00:00:00Z",
            "profile": {
                "name": "홍길동",
                "company": "기존회사",
                "mobiles": ["010-0000-0000"]
            }
        });
        let legacy_card: BusinessCard = serde_json::from_value(legacy_json).unwrap();
        assert_eq!(legacy_card.profile.name, "홍길동");
        assert!(legacy_card.profile.name_hanja.is_empty());
        assert!(legacy_card.profile.credentials.is_empty());
        assert!(legacy_card.profile.direct_phones.is_empty());
        assert!(legacy_card.profile.career_history.is_empty());
        assert!(legacy_card.device_sync_flags.is_empty());
    }

    #[test]
    fn device_column_name_sanitizes_and_prefixes_with_is() {
        assert_eq!(device_column_name("PC"), "is_PC");
        assert_eq!(device_column_name("Mobile"), "is_Mobile");
        assert_eq!(device_column_name("  Office-PC #1  "), "is_Office_PC_1");
        assert_eq!(device_column_name("업무노트북"), "is_업무노트북");
        assert_eq!(device_column_name("   ---   "), "is_Device");
    }
}
