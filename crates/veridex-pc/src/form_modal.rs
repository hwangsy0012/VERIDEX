//! Dynamic multi-value contact form draft, validation, and OS file picker helpers.

use egui::{Color32, RichText};
use image::DynamicImage;
use veridex_core::{BusinessCard, ContactProfile, ExtraField, ForeignProfile, VisualTheme};

use crate::fonts::bold_family;
use crate::theme::Palette;
use crate::viewer_modal::CardSide;

/// Editable form draft backing both new-card registration and existing-card editing.
#[derive(Clone, Default)]
pub struct CardFormDraft {
    /// `None` when registering a new card, `Some(id)` when editing an existing one.
    pub editing_id: Option<String>,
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
    pub foreign: ForeignProfile,
    pub editing_foreign_tab: bool,
    pub front_image: Option<DynamicImage>,
    pub front_image_dirty: bool,
    pub back_image: Option<DynamicImage>,
    pub back_image_dirty: bool,
    pub extracted_logo: Option<DynamicImage>,
    pub logo_dirty: bool,
    pub extracted_portrait: Option<DynamicImage>,
    pub portrait_dirty: bool,
    pub extracted_background: Option<DynamicImage>,
    pub logo_bbox: Option<[f32; 4]>,
    pub portrait_bbox: Option<[f32; 4]>,
    pub visual_theme: VisualTheme,
    pub preview_side: CardSide,
    pub preview_fit: bool,
    pub preview_zoom: f32,
}

impl CardFormDraft {
    pub fn blank() -> Self {
        Self {
            mobiles: vec![String::new()],
            emails: vec![String::new()],
            foreign: ForeignProfile {
                language_hint: "EN/Foreign".to_string(),
                mobiles: vec![String::new()],
                emails: vec![String::new()],
                ..Default::default()
            },
            preview_fit: true,
            preview_zoom: 1.0,
            ..Default::default()
        }
    }

    pub fn from_card(card: &BusinessCard) -> Self {
        let mut foreign = card
            .profile
            .foreign_profile
            .clone()
            .unwrap_or_else(|| ForeignProfile {
                language_hint: "EN/Foreign".to_string(),
                name: card.profile.name_sub.clone(),
                company: card.profile.company_sub.clone(),
                ..Default::default()
            });
        foreign.mobiles = ensure_nonempty(foreign.mobiles);
        foreign.emails = ensure_nonempty(foreign.emails);
        Self {
            editing_id: Some(card.id.clone()),
            name: card.profile.name.clone(),
            name_hanja: card.profile.name_hanja.clone(),
            name_sub: card.profile.name_sub.clone(),
            credentials: card.profile.credentials.clone(),
            company: card.profile.company.clone(),
            company_sub: card.profile.company_sub.clone(),
            department: card.profile.department.clone(),
            title: card.profile.title.clone(),
            secondary_affiliations: card.profile.secondary_affiliations.clone(),
            mobiles: ensure_nonempty(card.profile.mobiles.clone()),
            phones: card.profile.phones.clone(),
            direct_phones: card.profile.direct_phones.clone(),
            faxes: card.profile.faxes.clone(),
            emails: ensure_nonempty(card.profile.emails.clone()),
            postal_code: card.profile.postal_code.clone(),
            addresses: card.profile.addresses.clone(),
            websites: card.profile.websites.clone(),
            sns_links: card.profile.sns_links.clone(),
            business_areas: card.profile.business_areas.clone(),
            career_history: card.profile.career_history.clone(),
            certifications: card.profile.certifications.clone(),
            slogan: card.profile.slogan.clone(),
            extra_fields: card.profile.extra_fields.clone(),
            raw_ocr_text: card.profile.raw_ocr_text.clone(),
            foreign,
            editing_foreign_tab: false,
            front_image: None,
            front_image_dirty: false,
            back_image: None,
            back_image_dirty: false,
            extracted_logo: None,
            logo_dirty: false,
            extracted_portrait: None,
            portrait_dirty: false,
            extracted_background: None,
            logo_bbox: card.assets.crop_regions.logo_bbox,
            portrait_bbox: card.assets.crop_regions.portrait_bbox,
            visual_theme: card.visual_theme.clone(),
            preview_side: CardSide::Front,
            preview_fit: true,
            preview_zoom: 1.0,
        }
    }

    pub fn to_profile(&self) -> ContactProfile {
        ContactProfile {
            name: self.name.trim().to_string(),
            name_hanja: self.name_hanja.trim().to_string(),
            name_sub: self.name_sub.trim().to_string(),
            credentials: clean_list(&self.credentials),
            company: self.company.trim().to_string(),
            company_sub: self.company_sub.trim().to_string(),
            department: self.department.trim().to_string(),
            title: self.title.trim().to_string(),
            secondary_affiliations: clean_list(&self.secondary_affiliations),
            mobiles: clean_list(&self.mobiles),
            phones: clean_list(&self.phones),
            direct_phones: clean_list(&self.direct_phones),
            faxes: clean_list(&self.faxes),
            emails: clean_list(&self.emails),
            postal_code: self.postal_code.trim().to_string(),
            addresses: clean_list(&self.addresses),
            websites: clean_list(&self.websites),
            sns_links: clean_list(&self.sns_links),
            business_areas: clean_list(&self.business_areas),
            career_history: clean_list(&self.career_history),
            certifications: clean_list(&self.certifications),
            slogan: self.slogan.trim().to_string(),
            extra_fields: self
                .extra_fields
                .iter()
                .filter(|f| !f.label.trim().is_empty() || !f.value.trim().is_empty())
                .map(|f| ExtraField {
                    label: f.label.trim().to_string(),
                    value: f.value.trim().to_string(),
                })
                .collect(),
            raw_ocr_text: self.raw_ocr_text.trim().to_string(),
            foreign_profile: {
                let cleaned = ForeignProfile {
                    language_hint: if self.foreign.language_hint.trim().is_empty() {
                        "EN/Foreign".to_string()
                    } else {
                        self.foreign.language_hint.trim().to_string()
                    },
                    name: self.foreign.name.trim().to_string(),
                    credentials: clean_list(&self.foreign.credentials),
                    company: self.foreign.company.trim().to_string(),
                    department: self.foreign.department.trim().to_string(),
                    title: self.foreign.title.trim().to_string(),
                    secondary_affiliations: clean_list(&self.foreign.secondary_affiliations),
                    mobiles: clean_list(&self.foreign.mobiles),
                    phones: clean_list(&self.foreign.phones),
                    direct_phones: clean_list(&self.foreign.direct_phones),
                    faxes: clean_list(&self.foreign.faxes),
                    emails: clean_list(&self.foreign.emails),
                    postal_code: self.foreign.postal_code.trim().to_string(),
                    addresses: clean_list(&self.foreign.addresses),
                    websites: clean_list(&self.foreign.websites),
                    sns_links: clean_list(&self.foreign.sns_links),
                    business_areas: clean_list(&self.foreign.business_areas),
                    career_history: clean_list(&self.foreign.career_history),
                    slogan: self.foreign.slogan.trim().to_string(),
                    raw_ocr_text: self.foreign.raw_ocr_text.trim().to_string(),
                };
                (!cleaned.is_empty()).then_some(cleaned)
            },
        }
    }

    /// Copies all recognized profile fields from an extraction result into this draft.
    pub fn apply_extracted_profile(&mut self, profile: ContactProfile) {
        if !profile.name.is_empty() {
            self.name = profile.name;
        }
        if !profile.name_hanja.is_empty() {
            self.name_hanja = profile.name_hanja;
        }
        if !profile.name_sub.is_empty() {
            self.name_sub = profile.name_sub;
        }
        if !profile.credentials.is_empty() {
            self.credentials = profile.credentials;
        }
        if !profile.company.is_empty() {
            self.company = profile.company;
        }
        if !profile.company_sub.is_empty() {
            self.company_sub = profile.company_sub;
        }
        if !profile.department.is_empty() {
            self.department = profile.department;
        }
        if !profile.title.is_empty() {
            self.title = profile.title;
        }
        if !profile.secondary_affiliations.is_empty() {
            self.secondary_affiliations = profile.secondary_affiliations;
        }
        if !profile.mobiles.is_empty() {
            self.mobiles = profile.mobiles;
        }
        if !profile.phones.is_empty() {
            self.phones = profile.phones;
        }
        if !profile.direct_phones.is_empty() {
            self.direct_phones = profile.direct_phones;
        }
        if !profile.faxes.is_empty() {
            self.faxes = profile.faxes;
        }
        if !profile.emails.is_empty() {
            self.emails = profile.emails;
        }
        if !profile.postal_code.is_empty() {
            self.postal_code = profile.postal_code;
        }
        if !profile.addresses.is_empty() {
            self.addresses = profile.addresses;
        }
        if !profile.websites.is_empty() {
            self.websites = profile.websites;
        }
        if !profile.sns_links.is_empty() {
            self.sns_links = profile.sns_links;
        }
        if !profile.business_areas.is_empty() {
            self.business_areas = profile.business_areas;
        }
        if !profile.career_history.is_empty() {
            self.career_history = profile.career_history;
        }
        if !profile.certifications.is_empty() {
            self.certifications = profile.certifications;
        }
        if !profile.slogan.is_empty() {
            self.slogan = profile.slogan;
        }
        if !profile.extra_fields.is_empty() {
            self.extra_fields = profile.extra_fields;
        }
        if !profile.raw_ocr_text.is_empty() {
            self.raw_ocr_text = profile.raw_ocr_text;
        }
        if let Some(fp) = profile.foreign_profile {
            if !fp.is_empty() {
                let mut f = fp;
                f.mobiles = ensure_nonempty(f.mobiles);
                f.emails = ensure_nonempty(f.emails);
                self.foreign = f;
            }
        }
    }

    pub fn is_valid(&self) -> bool {
        !self.name.trim().is_empty() || !self.company.trim().is_empty() || !self.foreign.is_empty()
    }

    /// Returns human-readable validation hints for malformed email fields.
    pub fn validation_warnings(&self) -> Vec<String> {
        let mut warnings = Vec::new();
        if !self.is_valid() {
            warnings.push("성명 또는 회사명 중 하나 이상 입력해야 합니다.".into());
        }
        for email in clean_list(&self.emails) {
            if !is_plausible_email(&email) {
                warnings.push(format!("이메일 형식 확인 필요: {email}"));
            }
        }
        warnings
    }
}

fn ensure_nonempty(mut list: Vec<String>) -> Vec<String> {
    if list.is_empty() {
        list.push(String::new());
    }
    list
}

fn clean_list(list: &[String]) -> Vec<String> {
    list.iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

pub fn is_plausible_email(email: &str) -> bool {
    let trimmed = email.trim();
    if let Some((local, domain)) = trimmed.split_once('@') {
        !local.is_empty()
            && !domain.is_empty()
            && domain.contains('.')
            && !trimmed.contains(char::is_whitespace)
    } else {
        false
    }
}

/// Renders a dynamic multi-value string list editor with add/remove buttons.
pub fn render_multi_field(
    ui: &mut egui::Ui,
    label: &str,
    values: &mut Vec<String>,
    hint: &str,
    p: Palette,
) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).family(bold_family()).size(12.5));
        if ui
            .small_button("+ 추가")
            .on_hover_text(format!("{label} 항목을 하나 더 추가합니다"))
            .clicked()
        {
            values.push(String::new());
        }
    });
    let mut remove_idx = None;
    for (idx, val) in values.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            let w = (ui.available_width() - 34.0).max(160.0);
            ui.add(
                egui::TextEdit::singleline(val)
                    .hint_text(hint)
                    .desired_width(w),
            );
            if ui
                .small_button(RichText::new("×").color(p.danger))
                .on_hover_text("항목 제거")
                .clicked()
            {
                remove_idx = Some(idx);
            }
        });
    }
    if let Some(idx) = remove_idx {
        values.remove(idx);
    }
    if values.is_empty() {
        ui.label(
            RichText::new("(없음 — [+ 추가]로 입력)")
                .size(11.0)
                .color(p.text_muted),
        );
    }
}

/// Renders a dynamic custom key/value contact field editor.
pub fn render_extra_fields_editor(ui: &mut egui::Ui, fields: &mut Vec<ExtraField>, p: Palette) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("기타 연락처/SNS")
                .family(bold_family())
                .size(12.5),
        );
        if ui.small_button("+ 항목 추가").clicked() {
            fields.push(ExtraField::default());
        }
    });
    let mut remove_idx = None;
    for (idx, field) in fields.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            let avail = (ui.available_width() - 42.0).max(200.0);
            let label_w = (avail * 0.34).clamp(96.0, 160.0);
            let val_w = (avail - label_w - 8.0).max(100.0);
            ui.add(
                egui::TextEdit::singleline(&mut field.label)
                    .hint_text("구분 (예: LinkedIn)")
                    .desired_width(label_w),
            );
            ui.add(
                egui::TextEdit::singleline(&mut field.value)
                    .hint_text("ID 또는 URL")
                    .desired_width(val_w),
            );
            if ui
                .small_button(RichText::new("×").color(p.danger))
                .on_hover_text("항목 제거")
                .clicked()
            {
                remove_idx = Some(idx);
            }
        });
    }
    if let Some(idx) = remove_idx {
        fields.remove(idx);
    }
    if fields.iter().any(|f| !f.label.trim().is_empty()) {
        let _ = Color32::TRANSPARENT;
    }
}

/// Opens a native OS file picker for business card images and PDF scans.
pub fn pick_image_file(title: &str) -> Option<DynamicImage> {
    let path = rfd::FileDialog::new()
        .set_title(title)
        .add_filter(
            "이미지 및 PDF",
            &["png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff", "pdf"],
        )
        .pick_file()?;
    veridex_vision::load_image_file(&path).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_email_plausibility() {
        assert!(is_plausible_email("gildong@technovation.co.kr"));
        assert!(!is_plausible_email("missing-at.com"));
        assert!(!is_plausible_email("user@nodot"));
        assert!(!is_plausible_email("bad space@example.com"));
    }
}
