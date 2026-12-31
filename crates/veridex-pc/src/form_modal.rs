//! Draft state and dialog widgets for creating and editing business cards.

use image::DynamicImage;
use veridex_core::{BusinessCard, ContactProfile, VisualTheme};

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
    pub mobiles_text: String,
    pub phones_text: String,
    pub faxes_text: String,
    pub emails_text: String,
    pub addresses_text: String,
    pub websites_text: String,
    pub raw_ocr_text: String,
    pub front_image: Option<DynamicImage>,
    pub back_image: Option<DynamicImage>,
    pub visual_theme: VisualTheme,
}

impl CardFormDraft {
    pub fn from_card(card: &BusinessCard) -> Self {
        Self {
            editing_id: Some(card.id.clone()),
            name: card.profile.name.clone(),
            name_sub: card.profile.name_sub.clone(),
            company: card.profile.company.clone(),
            company_sub: card.profile.company_sub.clone(),
            department: card.profile.department.clone(),
            title: card.profile.title.clone(),
            mobiles_text: card.profile.mobiles.join("\n"),
            phones_text: card.profile.phones.join("\n"),
            faxes_text: card.profile.faxes.join("\n"),
            emails_text: card.profile.emails.join("\n"),
            addresses_text: card.profile.addresses.join("\n"),
            websites_text: card.profile.websites.join("\n"),
            raw_ocr_text: card.profile.raw_ocr_text.clone(),
            front_image: None,
            back_image: None,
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
            mobiles: split_lines(&self.mobiles_text),
            phones: split_lines(&self.phones_text),
            faxes: split_lines(&self.faxes_text),
            emails: split_lines(&self.emails_text),
            addresses: split_lines(&self.addresses_text),
            websites: split_lines(&self.websites_text),
            extra_fields: Vec::new(),
            raw_ocr_text: self.raw_ocr_text.trim().to_string(),
        }
    }

    pub fn is_valid(&self) -> bool {
        !self.name.trim().is_empty() || !self.company.trim().is_empty()
    }
}

fn split_lines(raw: &str) -> Vec<String> {
    raw.lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}

/// Opens a native OS file picker for business card images.
pub fn pick_image_file(title: &str) -> Option<DynamicImage> {
    let path = rfd::FileDialog::new()
        .set_title(title)
        .add_filter("이미지 파일", &["png", "jpg", "jpeg", "webp", "bmp"])
        .pick_file()?;
    image::open(path).ok()
}
