//! Dynamic multi-value contact form draft, validation, and OS file picker helpers.

use egui::{Color32, RichText};
use image::DynamicImage;
use veridex_core::{BusinessCard, ContactProfile, ExtraField, ForeignProfile, VisualTheme};

use crate::fonts::bold_family;
use crate::theme::Palette;

/// Editable form draft backing both new-card registration and existing-card editing.
#[derive(Clone, Default)]
pub struct CardFormDraft {
    /// `None` when registering a new card, `Some(id)` when editing an existing one.
    pub editing_id: Option<String>,
    pub name: String,
    pub name_sub: String,
    pub company: String,
    pub company_sub: String,
    pub department: String,
    pub title: String,
    pub mobiles: Vec<String>,
    pub phones: Vec<String>,
    pub faxes: Vec<String>,
    pub emails: Vec<String>,
    pub addresses: Vec<String>,
    pub websites: Vec<String>,
    pub extra_fields: Vec<ExtraField>,
    pub raw_ocr_text: String,
    pub foreign: ForeignProfile,
    pub editing_foreign_tab: bool,
    pub front_image: Option<DynamicImage>,
    pub back_image: Option<DynamicImage>,
    pub extracted_logo: Option<DynamicImage>,
    pub extracted_portrait: Option<DynamicImage>,
    pub extracted_background: Option<DynamicImage>,
    pub logo_bbox: Option<[f32; 4]>,
    pub portrait_bbox: Option<[f32; 4]>,
    pub visual_theme: VisualTheme,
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
            name_sub: card.profile.name_sub.clone(),
            company: card.profile.company.clone(),
            company_sub: card.profile.company_sub.clone(),
            department: card.profile.department.clone(),
            title: card.profile.title.clone(),
            mobiles: ensure_nonempty(card.profile.mobiles.clone()),
            phones: card.profile.phones.clone(),
            faxes: card.profile.faxes.clone(),
            emails: ensure_nonempty(card.profile.emails.clone()),
            addresses: card.profile.addresses.clone(),
            websites: card.profile.websites.clone(),
            extra_fields: card.profile.extra_fields.clone(),
            raw_ocr_text: card.profile.raw_ocr_text.clone(),
            foreign,
            editing_foreign_tab: false,
            front_image: None,
            back_image: None,
            extracted_logo: None,
            extracted_portrait: None,
            extracted_background: None,
            logo_bbox: card.assets.crop_regions.logo_bbox,
            portrait_bbox: card.assets.crop_regions.portrait_bbox,
            visual_theme: card.visual_theme.clone(),
        }
    }

    pub fn to_profile(&self) -> ContactProfile {
        ContactProfile {
            name: self.name.trim().to_string(),
            name_sub: self.name_sub.trim().to_string(),
            company: self.company.trim().to_string(),
            company_sub: self.company_sub.trim().to_string(),
            department: self.department.trim().to_string(),
            title: self.title.trim().to_string(),
            mobiles: clean_list(&self.mobiles),
            phones: clean_list(&self.phones),
            faxes: clean_list(&self.faxes),
            emails: clean_list(&self.emails),
            addresses: clean_list(&self.addresses),
            websites: clean_list(&self.websites),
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
                    company: self.foreign.company.trim().to_string(),
                    department: self.foreign.department.trim().to_string(),
                    title: self.foreign.title.trim().to_string(),
                    mobiles: clean_list(&self.foreign.mobiles),
                    phones: clean_list(&self.foreign.phones),
                    faxes: clean_list(&self.foreign.faxes),
                    emails: clean_list(&self.foreign.emails),
                    addresses: clean_list(&self.foreign.addresses),
                    websites: clean_list(&self.foreign.websites),
                    raw_ocr_text: self.foreign.raw_ocr_text.trim().to_string(),
                };
                (!cleaned.is_empty()).then_some(cleaned)
            },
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
            ui.add(
                egui::TextEdit::singleline(val)
                    .hint_text(hint)
                    .desired_width(370.0),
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
            ui.add(
                egui::TextEdit::singleline(&mut field.label)
                    .hint_text("구분 (예: LinkedIn)")
                    .desired_width(130.0),
            );
            ui.add(
                egui::TextEdit::singleline(&mut field.value)
                    .hint_text("ID 또는 URL")
                    .desired_width(232.0),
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

/// Opens a native OS file picker for business card images.
pub fn pick_image_file(title: &str) -> Option<DynamicImage> {
    let path = rfd::FileDialog::new()
        .set_title(title)
        .add_filter(
            "이미지 파일",
            &["png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff"],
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
