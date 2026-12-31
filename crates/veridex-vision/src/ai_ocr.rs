//! Multimodal AI Vision extractor (Google Gemini Helium & OpenAI-compatible) with hybrid local fallback.

use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use image::{codecs::jpeg::JpegEncoder, imageops::FilterType, DynamicImage};
use serde::Deserialize;
use serde_json::{json, Value};
use tracing::warn;
use veridex_core::{
    classify_hex_family, recommended_text_color, BackgroundType, ContactProfile, ExtraField,
    ForeignProfile, VisualTheme,
};

use crate::assets::{crop_norm_rect, detect_and_extract_assets};
use crate::local_ocr::extract_local;
use crate::ocr::{
    AiProviderConfig, AiProviderKind, AiUsageStats, ExtractionMode, ExtractionResult,
};
use crate::preprocess::{auto_rectify, rotate_90};
use crate::sheet::MAX_CARDS_PER_SHEET;
use crate::theme::analyze_visual_theme;
use crate::types::{NormRect, Result, VisionError};

const SINGLE_CARD_MAX_DIM: u32 = 1600;
const SINGLE_CARD_JPEG_QUALITY: u8 = 90;
const SHEET_MAX_DIM: u32 = 2200;
const SHEET_JPEG_QUALITY: u8 = 88;
const HTTP_TIMEOUT_SECS: u64 = 90;
const CONNECTION_TEST_TIMEOUT_SECS: u64 = 15;
const MAX_RETRY_ATTEMPTS: usize = 3;

const EXTRACTION_PROMPT: &str = r##"Analyze this business card image carefully and return STRICT JSON only (no markdown fences).
Rules:
- Transcribe ALL printed text EXACTLY as visible, including stylized, brush calligraphy, low-contrast, vertical, or gradient-background Korean/English text. Do NOT drop any printed item.
- Do NOT fabricate or guess digits/letters clipped off at the scan edge; transcribe only what is visibly printed.
- Put Hangul name in "name", Hanja name (without parentheses) in "name_hanja", and English/Romanized subtitle in "name_sub".
- Extract academic degrees, professional licenses, and certifications tied to the person into "credentials" (e.g., "공학박사", "이학박사", "변호사", "공인회계사", "세무사", "기술사", "건축사", "창업지도사", "Ph.D.", "FRM", "CVS").
- Classify primary organization (including provinces, cities, ministries, public agencies, institutes, universities, corporations) into "company", division/team/office into "department", and primary rank/position into "title".
- Put concurrent/secondary affiliations, dual roles, or external committee positions into "secondary_affiliations".
- Put 010/011/01x/+82-10 numbers in "mobiles", main/office/representative numbers in "phones", direct/extension numbers explicitly labeled 직통/직)/D./Direct in "direct_phones", and fax numbers in "faxes". Keep helpful labels when multiple offices exist (e.g., "서울본사 02-...", "대표 054-...").
- Extract 5-digit Korean postal code into "postal_code" when printed. Keep all distinct addresses (본사, 지사, 공장, 연구소, 서울사무소, English address) in "addresses" with their labels if shown.
- Put main websites in "websites" and social/media channels (YouTube, Shorts, Facebook, Instagram, LinkedIn, KakaoTalk, blog, QR-linked URLs) in "sns_links".
- Extract printed business/clinical/service areas into "business_areas", career/previous/committee history bullets into "career_history", organization certification/award marks (ISO 9001/14001/45001/37001, 여성기업, UNESCO 등) into "certifications", and organization slogans/mottos into "slogan".
- Put any remaining labeled printed info into "extra_fields" as {"label": "...", "value": "..."}.
- If the SAME card face also prints a substantial bilingual/English version of name/company/department/title/address, populate "foreign_profile" (otherwise null).
- Carefully verify email addresses and website URLs character-by-character (distinguish l/1/i and o/0).
- Bounding boxes use [ymin, xmin, ymax, xmax] normalized in 0..1000 integers. Set logo_bbox or portrait_bbox to null if absent.

Schema:
{
  "name": "",
  "name_hanja": "",
  "name_sub": "",
  "credentials": [],
  "company": "",
  "company_sub": "",
  "department": "",
  "title": "",
  "secondary_affiliations": [],
  "mobiles": [],
  "phones": [],
  "direct_phones": [],
  "faxes": [],
  "emails": [],
  "postal_code": "",
  "addresses": [],
  "websites": [],
  "sns_links": [],
  "business_areas": [],
  "career_history": [],
  "certifications": [],
  "slogan": "",
  "extra_fields": [],
  "foreign_profile": null,
  "raw_ocr_text": "",
  "logo_bbox": null,
  "portrait_bbox": null,
  "text_bboxes": [],
  "background_type": "solid|gradient|pattern|texture",
  "primary_color": "#RRGGBB",
  "secondary_color": "#RRGGBB",
  "accent_color": "#RRGGBB"
}"##;

fn build_sheet_prompt(max_cards: usize) -> String {
    format!(
        r##"Detect EVERY distinct business card visible on this flatbed scan sheet (up to {max_cards} cards).
Include white-on-white cards with faint borders, rounded-corner cards, tilted cards, vertically oriented / 90-degree rotated cards, and cards partially clipped at the scan edge. Ignore empty scanner margins, faint dust, or tiny smudges.

For EACH detected card, return:
- "card_bbox": [ymin, xmin, ymax, xmax] in 0..1000 integers on the FULL scan sheet image.
- "rotation_deg": 0, 90, 180, or 270 (clockwise degrees needed to rotate that card so its printed text reads upright left-to-right horizontally; e.g., if text runs bottom-to-top, rotation_deg is 90; if top-to-bottom, 270).
- "logo_bbox" and "portrait_bbox": [ymin, xmin, ymax, xmax] in 0..1000 integers relative to that UPRIGHT individual card (or null if absent).
- Transcribe ALL visible Korean/Hanja/English text EXACTLY (including calligraphy names, degrees, certifications, career bullets, business/clinical areas, SNS handles, and slogans). Do NOT fabricate digits/text cut off at the scan edge.
- Put Hangul name in "name", Hanja name (without parentheses) in "name_hanja", English subtitle in "name_sub".
- Populate ALL relevant fields: "credentials", "company", "company_sub", "department", "title", "secondary_affiliations", "mobiles", "phones", "direct_phones", "faxes", "emails", "postal_code", "addresses", "websites", "sns_links", "business_areas", "career_history", "certifications", "slogan", "extra_fields" (each item MUST be an object {{"label": "...", "value": "..."}}), and optional "foreign_profile" (only if substantial bilingual fields appear on this card face, else null).
- Include empty arrays/strings where a field is absent, matching the valid JSON schema below.

Return STRICT JSON only (no markdown fences) matching:
{{
  "cards": [
    {{
      "card_bbox": [0, 0, 100, 100],
      "rotation_deg": 0,
      "name": "",
      "name_hanja": "",
      "name_sub": "",
      "credentials": [],
      "company": "",
      "company_sub": "",
      "department": "",
      "title": "",
      "secondary_affiliations": [],
      "mobiles": [],
      "phones": [],
      "direct_phones": [],
      "faxes": [],
      "emails": [],
      "postal_code": "",
      "addresses": [],
      "websites": [],
      "sns_links": [],
      "business_areas": [],
      "career_history": [],
      "certifications": [],
      "slogan": "",
      "extra_fields": [{{"label": "", "value": ""}}],
      "foreign_profile": null,
      "raw_ocr_text": "",
      "logo_bbox": null,
      "portrait_bbox": null,
      "text_bboxes": [],
      "background_type": "solid|gradient|pattern|texture",
      "primary_color": "#RRGGBB",
      "secondary_color": "#RRGGBB",
      "accent_color": "#RRGGBB"
    }}
  ]
}}"##
    )
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum AiExtraFieldPayload {
    Object {
        #[serde(default)]
        label: String,
        #[serde(default)]
        value: String,
    },
    Text(String),
}

impl AiExtraFieldPayload {
    fn into_extra_field(self) -> Option<ExtraField> {
        match self {
            Self::Object { label, value } => {
                let l = label.trim().to_string();
                let v = value.trim().to_string();
                (!l.is_empty() || !v.is_empty()).then_some(ExtraField { label: l, value: v })
            }
            Self::Text(raw) => {
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    return None;
                }
                if let Some((k, v)) = trimmed.split_once(':') {
                    let l = k.trim().to_string();
                    let val = v.trim().to_string();
                    if !l.is_empty() && !val.is_empty() && l.chars().count() <= 18 {
                        return Some(ExtraField {
                            label: l,
                            value: val,
                        });
                    }
                }
                Some(ExtraField {
                    label: "기타".to_string(),
                    value: trimmed.to_string(),
                })
            }
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct AiForeignProfilePayload {
    language_hint: String,
    name: String,
    credentials: Vec<String>,
    company: String,
    department: String,
    title: String,
    secondary_affiliations: Vec<String>,
    mobiles: Vec<String>,
    phones: Vec<String>,
    direct_phones: Vec<String>,
    faxes: Vec<String>,
    emails: Vec<String>,
    postal_code: String,
    addresses: Vec<String>,
    websites: Vec<String>,
    sns_links: Vec<String>,
    business_areas: Vec<String>,
    career_history: Vec<String>,
    slogan: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct AiExtractionPayload {
    name: String,
    name_hanja: String,
    name_sub: String,
    credentials: Vec<String>,
    company: String,
    company_sub: String,
    department: String,
    title: String,
    secondary_affiliations: Vec<String>,
    mobiles: Vec<String>,
    phones: Vec<String>,
    direct_phones: Vec<String>,
    faxes: Vec<String>,
    emails: Vec<String>,
    postal_code: String,
    addresses: Vec<String>,
    websites: Vec<String>,
    sns_links: Vec<String>,
    business_areas: Vec<String>,
    career_history: Vec<String>,
    certifications: Vec<String>,
    slogan: String,
    extra_fields: Vec<AiExtraFieldPayload>,
    foreign_profile: Option<AiForeignProfilePayload>,
    raw_ocr_text: String,
    logo_bbox: Option<[f32; 4]>,
    portrait_bbox: Option<[f32; 4]>,
    text_bboxes: Vec<[f32; 4]>,
    background_type: Option<String>,
    primary_color: Option<String>,
    secondary_color: Option<String>,
    accent_color: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct AiSheetCardPayload {
    card_bbox: Option<[f32; 4]>,
    rotation_deg: u16,
    #[serde(flatten)]
    card: AiExtractionPayload,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct AiSheetPayload {
    cards: Vec<AiSheetCardPayload>,
}

/// A single business card detected and extracted from a multi-card scan sheet via AI Vision.
#[derive(Debug, Clone)]
pub struct SheetAiCardResult {
    /// 1-based reading-order index inside the sheet.
    pub index: usize,
    /// Normalized axis-aligned bounds `[x, y, width, height]` in `0.0..=1.0` on the source sheet.
    pub bounds: [f32; 4],
    /// Clockwise rotation in degrees applied to orient this card upright (`0`, `90`, `180`, `270`).
    pub rotation_deg: u16,
    /// Full extraction result for this card (cropped at full resolution from the source sheet).
    pub extraction: ExtractionResult,
}

/// Output produced by [`extract_sheet_with_ai`].
#[derive(Debug, Clone)]
pub struct SheetAiExtractionResult {
    pub cards: Vec<SheetAiCardResult>,
    pub source_width: u32,
    pub source_height: u32,
    pub ai_usage: Option<AiUsageStats>,
}

/// Converts either `[ymin, xmin, ymax, xmax]` (0..1000) or `[ymin, xmin, ymax, xmax]` (0.0..1.0)
/// into a safe normalized `NormRect`.
pub fn parse_ai_bbox(raw: [f32; 4]) -> Option<NormRect> {
    let scale = if raw.iter().any(|&v| v > 1.5) {
        1000.0
    } else {
        1.0
    };
    let y0 = (raw[0] / scale).clamp(0.0, 1.0);
    let x0 = (raw[1] / scale).clamp(0.0, 1.0);
    let y1 = (raw[2] / scale).clamp(0.0, 1.0);
    let x1 = (raw[3] / scale).clamp(0.0, 1.0);
    let w = x1 - x0;
    let h = y1 - y0;
    if w <= 0.01 || h <= 0.01 {
        return None;
    }
    Some(NormRect::new(x0, y0, w, h))
}

/// Strips optional ```json ... ``` markdown fences from an LLM response string.
pub fn strip_markdown_fences(raw: &str) -> &str {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("```json") {
        rest.trim().strip_suffix("```").unwrap_or(rest).trim()
    } else if let Some(rest) = trimmed.strip_prefix("```") {
        rest.trim().strip_suffix("```").unwrap_or(rest).trim()
    } else {
        trimmed
    }
}

/// Extracts the final non-thought text part and token usage metadata from a Gemini JSON response.
pub fn extract_gemini_text_and_usage(val: &Value) -> Result<(String, Option<AiUsageStats>)> {
    let parts = val["candidates"][0]["content"]["parts"]
        .as_array()
        .ok_or_else(|| VisionError::InvalidAiResponse("missing Gemini candidate parts".into()))?;

    let mut chosen: Option<&str> = None;
    for part in parts {
        let is_thought = part.get("thought").and_then(Value::as_bool) == Some(true);
        if is_thought {
            continue;
        }
        if let Some(text) = part.get("text").and_then(Value::as_str) {
            if !text.trim().is_empty() {
                chosen = Some(text);
            }
        }
    }

    let text = chosen
        .ok_or_else(|| VisionError::InvalidAiResponse("missing Gemini non-thought text".into()))?
        .to_string();

    let usage = val.get("usageMetadata").map(|u| AiUsageStats {
        prompt_tokens: u["promptTokenCount"].as_u64().unwrap_or(0),
        candidates_tokens: u["candidatesTokenCount"].as_u64().unwrap_or(0),
        thoughts_tokens: u["thoughtsTokenCount"].as_u64().unwrap_or(0),
        total_tokens: u["totalTokenCount"].as_u64().unwrap_or(0),
    });

    Ok((text, usage))
}

/// Builds the Gemini `generateContent` JSON request body for a single business card image (JPEG).
pub fn build_gemini_request_body(image_base64: &str) -> Value {
    json!({
        "contents": [{
            "parts": [
                { "text": EXTRACTION_PROMPT },
                {
                    "inline_data": {
                        "mime_type": "image/jpeg",
                        "data": image_base64
                    }
                }
            ]
        }],
        "generationConfig": {
            "temperature": 0.1,
            "responseMimeType": "application/json",
            "maxOutputTokens": 16384,
            "thinkingConfig": {
                "thinkingBudget": 1024
            }
        }
    })
}

/// Builds the Gemini `generateContent` JSON request body for a multi-card flatbed scan sheet.
pub fn build_gemini_sheet_request_body(image_base64: &str, max_cards: usize) -> Value {
    let cap = max_cards.clamp(1, MAX_CARDS_PER_SHEET);
    json!({
        "contents": [{
            "parts": [
                { "text": build_sheet_prompt(cap) },
                {
                    "inline_data": {
                        "mime_type": "image/jpeg",
                        "data": image_base64
                    }
                }
            ]
        }],
        "generationConfig": {
            "temperature": 0.1,
            "responseMimeType": "application/json",
            "maxOutputTokens": 49152,
            "thinkingConfig": {
                "thinkingBudget": 2048
            }
        }
    })
}

/// Builds an OpenAI-compatible Vision chat completions JSON request body.
pub fn build_openai_request_body(model: &str, image_base64: &str) -> Value {
    json!({
        "model": model,
        "temperature": 0.1,
        "messages": [{
            "role": "user",
            "content": [
                { "type": "text", "text": EXTRACTION_PROMPT },
                {
                    "type": "image_url",
                    "image_url": {
                        "url": format!("data:image/jpeg;base64,{image_base64}")
                    }
                }
            ]
        }]
    })
}

fn build_openai_sheet_request_body(model: &str, image_base64: &str, max_cards: usize) -> Value {
    let cap = max_cards.clamp(1, MAX_CARDS_PER_SHEET);
    json!({
        "model": model,
        "temperature": 0.1,
        "messages": [{
            "role": "user",
            "content": [
                { "type": "text", "text": build_sheet_prompt(cap) },
                {
                    "type": "image_url",
                    "image_url": {
                        "url": format!("data:image/jpeg;base64,{image_base64}")
                    }
                }
            ]
        }]
    })
}

fn payload_to_extraction_result(
    rectified: &DynamicImage,
    payload: AiExtractionPayload,
    ai_usage: Option<AiUsageStats>,
) -> ExtractionResult {
    let logo_bbox = payload.logo_bbox.and_then(parse_ai_bbox);
    let portrait_bbox = payload.portrait_bbox.and_then(parse_ai_bbox);
    let text_rects: Vec<NormRect> = payload
        .text_bboxes
        .into_iter()
        .filter_map(parse_ai_bbox)
        .collect();

    let mut local_theme = analyze_visual_theme(rectified, &text_rects);
    if let Some(bt) = payload.background_type.as_deref() {
        local_theme.background_type = match bt.trim().to_lowercase().as_str() {
            "gradient" => BackgroundType::Gradient,
            "pattern" => BackgroundType::Pattern,
            "texture" => BackgroundType::Texture,
            "solid" => BackgroundType::Solid,
            _ => local_theme.background_type,
        };
    }
    if let Some(hex) = payload
        .primary_color
        .filter(|s| s.starts_with('#') && s.len() == 7)
    {
        local_theme.primary_color = hex.to_uppercase();
    }
    if let Some(hex) = payload
        .secondary_color
        .filter(|s| s.starts_with('#') && s.len() == 7)
    {
        local_theme.secondary_color = hex.to_uppercase();
    }
    if let Some(hex) = payload
        .accent_color
        .filter(|s| s.starts_with('#') && s.len() == 7)
    {
        local_theme.accent_color = hex.to_uppercase();
    }
    local_theme.recommended_text_color = recommended_text_color(&local_theme.primary_color);
    local_theme.color_family = classify_hex_family(&local_theme.primary_color);

    let visual_assets = detect_and_extract_assets(rectified, &text_rects, logo_bbox, portrait_bbox);

    let clean_vec = |items: Vec<String>| -> Vec<String> {
        items
            .into_iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect()
    };

    let foreign_profile = payload.foreign_profile.and_then(|fp| {
        let converted = ForeignProfile {
            language_hint: if fp.language_hint.trim().is_empty() {
                "EN/Foreign".to_string()
            } else {
                fp.language_hint.trim().to_string()
            },
            name: fp.name.trim().to_string(),
            credentials: clean_vec(fp.credentials),
            company: fp.company.trim().to_string(),
            department: fp.department.trim().to_string(),
            title: fp.title.trim().to_string(),
            secondary_affiliations: clean_vec(fp.secondary_affiliations),
            mobiles: clean_vec(fp.mobiles),
            phones: clean_vec(fp.phones),
            direct_phones: clean_vec(fp.direct_phones),
            faxes: clean_vec(fp.faxes),
            emails: clean_vec(fp.emails),
            postal_code: fp.postal_code.trim().to_string(),
            addresses: clean_vec(fp.addresses),
            websites: clean_vec(fp.websites),
            sns_links: clean_vec(fp.sns_links),
            business_areas: clean_vec(fp.business_areas),
            career_history: clean_vec(fp.career_history),
            slogan: fp.slogan.trim().to_string(),
            raw_ocr_text: String::new(),
        };
        (!converted.is_empty()).then_some(converted)
    });

    let extra_fields: Vec<ExtraField> = payload
        .extra_fields
        .into_iter()
        .filter_map(AiExtraFieldPayload::into_extra_field)
        .collect();

    let profile = ContactProfile {
        name: payload.name.trim().to_string(),
        name_hanja: payload.name_hanja.trim().to_string(),
        name_sub: payload.name_sub.trim().to_string(),
        credentials: clean_vec(payload.credentials),
        company: payload.company.trim().to_string(),
        company_sub: payload.company_sub.trim().to_string(),
        department: payload.department.trim().to_string(),
        title: payload.title.trim().to_string(),
        secondary_affiliations: clean_vec(payload.secondary_affiliations),
        mobiles: clean_vec(payload.mobiles),
        phones: clean_vec(payload.phones),
        direct_phones: clean_vec(payload.direct_phones),
        faxes: clean_vec(payload.faxes),
        emails: clean_vec(payload.emails),
        postal_code: payload.postal_code.trim().to_string(),
        addresses: clean_vec(payload.addresses),
        websites: clean_vec(payload.websites),
        sns_links: clean_vec(payload.sns_links),
        business_areas: clean_vec(payload.business_areas),
        career_history: clean_vec(payload.career_history),
        certifications: clean_vec(payload.certifications),
        slogan: payload.slogan.trim().to_string(),
        extra_fields,
        raw_ocr_text: payload.raw_ocr_text,
        foreign_profile,
    };

    let _ = VisualTheme::default();
    ExtractionResult {
        rectified_image: rectified.clone(),
        profile,
        visual_theme: local_theme,
        logo: visual_assets.logo,
        logo_bbox: visual_assets.logo_bbox,
        portrait: visual_assets.portrait,
        portrait_bbox: visual_assets.portrait_bbox,
        background: visual_assets.background,
        ocr_lines: Vec::new(),
        used_ai: true,
        fallback_notice: None,
        ai_usage,
    }
}

/// Parses structured JSON text returned by either Gemini or OpenAI into a hybrid `ExtractionResult`.
pub fn parse_ai_json_into_result(
    rectified: &DynamicImage,
    json_text: &str,
) -> Result<ExtractionResult> {
    let cleaned = strip_markdown_fences(json_text);
    let payload: AiExtractionPayload = serde_json::from_str(cleaned)
        .map_err(|e| VisionError::InvalidAiResponse(format!("{e}")))?;
    Ok(payload_to_extraction_result(rectified, payload, None))
}

fn normalize_rotation_deg(raw: u16) -> u16 {
    match raw {
        45..=134 => 90,
        135..=224 => 180,
        225..=314 => 270,
        _ => 0,
    }
}

/// Parses a full-sheet AI Vision JSON response, crops each card at full resolution, applies
/// upright rotation, and extracts local visual assets (logo, portrait, background, theme).
pub fn parse_ai_sheet_json_into_result(
    sheet_image: &DynamicImage,
    json_text: &str,
    max_cards: usize,
    ai_usage: Option<AiUsageStats>,
) -> Result<SheetAiExtractionResult> {
    let cleaned = strip_markdown_fences(json_text);
    let payload: AiSheetPayload = serde_json::from_str(cleaned)
        .map_err(|e| VisionError::InvalidAiResponse(format!("{e}")))?;

    let cap = max_cards.clamp(1, MAX_CARDS_PER_SHEET);
    let mut valid_items: Vec<(NormRect, u16, AiExtractionPayload)> = payload
        .cards
        .into_iter()
        .filter_map(|c| {
            let rect = c.card_bbox.and_then(parse_ai_bbox)?;
            if rect.area() < 0.008 || rect.area() > 0.92 {
                return None;
            }
            Some((rect, normalize_rotation_deg(c.rotation_deg), c.card))
        })
        .collect();

    valid_items.truncate(cap);

    // Sort in reading order (top-to-bottom rows, left-to-right)
    if valid_items.len() > 1 {
        let mut heights: Vec<f32> = valid_items.iter().map(|(r, _, _)| r.h).collect();
        heights.sort_by(|a, b| a.total_cmp(b));
        let row_tol = heights[heights.len() / 2] * 0.45;
        valid_items.sort_by(|(a, _, _), (b, _, _)| {
            let acy = a.y + a.h * 0.5;
            let bcy = b.y + b.h * 0.5;
            acy.total_cmp(&bcy)
        });
        let mut start = 0usize;
        while start < valid_items.len() {
            let anchor_y = valid_items[start].0.y + valid_items[start].0.h * 0.5;
            let mut end = start + 1;
            while end < valid_items.len() {
                let cy = valid_items[end].0.y + valid_items[end].0.h * 0.5;
                if (cy - anchor_y).abs() <= row_tol {
                    end += 1;
                } else {
                    break;
                }
            }
            valid_items[start..end].sort_by(|(a, _, _), (b, _, _)| a.x.total_cmp(&b.x));
            start = end;
        }
    }

    let cards = valid_items
        .into_iter()
        .enumerate()
        .map(|(idx, (rect, rot, card_payload))| {
            let cropped = crop_norm_rect(sheet_image, rect);
            let turns = match rot {
                90 => 1,
                180 => 2,
                270 => 3,
                _ => 0,
            };
            let upright = if turns == 0 {
                cropped
            } else {
                rotate_90(&cropped, turns)
            };
            let extraction = payload_to_extraction_result(&upright, card_payload, None);
            SheetAiCardResult {
                index: idx + 1,
                bounds: rect.to_bbox(),
                rotation_deg: rot,
                extraction,
            }
        })
        .collect();

    Ok(SheetAiExtractionResult {
        cards,
        source_width: sheet_image.width(),
        source_height: sheet_image.height(),
        ai_usage,
    })
}

fn encode_jpeg_base64(img: &DynamicImage, max_dim: u32, quality: u8) -> Result<String> {
    let working = if img.width() > max_dim || img.height() > max_dim {
        img.resize(max_dim, max_dim, FilterType::Triangle)
    } else {
        img.clone()
    };
    let rgb = working.to_rgb8();
    let mut buf = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut buf, quality);
    encoder
        .encode_image(&rgb)
        .map_err(|e| VisionError::Image(e.to_string()))?;
    Ok(BASE64.encode(buf))
}

fn build_http_client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(HTTP_TIMEOUT_SECS))
        .build()
        .map_err(|e| VisionError::AiApi(e.to_string()))
}

fn is_retryable_status(status: reqwest::StatusCode) -> bool {
    matches!(status.as_u16(), 429 | 500 | 502 | 503 | 504)
}

async fn post_json_with_retry(
    client: &reqwest::Client,
    url: &str,
    auth_header: (&'static str, String),
    body: &Value,
) -> Result<Value> {
    let delays_ms = [1500u64, 3500u64];
    let mut last_err = String::new();

    for attempt in 0..MAX_RETRY_ATTEMPTS {
        let resp_res = client
            .post(url)
            .header(auth_header.0, auth_header.1.as_str())
            .json(body)
            .send()
            .await;

        match resp_res {
            Ok(resp) => {
                let status = resp.status();
                if status.is_success() {
                    return resp
                        .json()
                        .await
                        .map_err(|e| VisionError::AiApi(format!("응답 JSON 수신 실패: {e}")));
                }
                let detail = resp.text().await.unwrap_or_default();
                let snippet: String = detail.chars().take(180).collect();
                last_err = format!("HTTP {status}: {snippet}");
                if !is_retryable_status(status) || attempt + 1 >= MAX_RETRY_ATTEMPTS {
                    return Err(VisionError::AiApi(last_err));
                }
            }
            Err(err) => {
                last_err = format!("네트워크 오류: {err}");
                if attempt + 1 >= MAX_RETRY_ATTEMPTS {
                    return Err(VisionError::AiApi(last_err));
                }
            }
        }

        tokio::time::sleep(std::time::Duration::from_millis(
            delays_ms[attempt.min(delays_ms.len() - 1)],
        ))
        .await;
    }

    Err(VisionError::AiApi(last_err))
}

async fn call_vision_api(
    config: &AiProviderConfig,
    api_key: &str,
    gemini_body: &Value,
    openai_body: &Value,
) -> Result<(String, Option<AiUsageStats>)> {
    if api_key.trim().is_empty() {
        return Err(VisionError::AiApi("API 키가 설정되지 않았습니다.".into()));
    }
    let client = build_http_client()?;
    let endpoint = config.endpoint.trim_end_matches('/');
    let model = if config.model.trim().is_empty() {
        config.provider.default_model()
    } else {
        config.model.trim()
    };

    match config.provider {
        AiProviderKind::Gemini => {
            let url = format!("{endpoint}/models/{model}:generateContent");
            let val = post_json_with_retry(
                &client,
                &url,
                ("x-goog-api-key", api_key.trim().to_string()),
                gemini_body,
            )
            .await?;
            extract_gemini_text_and_usage(&val)
        }
        AiProviderKind::OpenAiCompatible => {
            let url = format!("{endpoint}/chat/completions");
            let val = post_json_with_retry(
                &client,
                &url,
                ("Authorization", format!("Bearer {}", api_key.trim())),
                openai_body,
            )
            .await?;
            let text = val["choices"][0]["message"]["content"]
                .as_str()
                .ok_or_else(|| VisionError::InvalidAiResponse("missing OpenAI choice text".into()))?
                .to_string();
            Ok((text, None))
        }
    }
}

/// Calls the configured AI Vision API on a single card image and fuses its JSON + bounding boxes
/// with local high-res logo/portrait/background extraction.
pub async fn extract_with_ai(
    rectified: &DynamicImage,
    config: &AiProviderConfig,
    api_key: &str,
) -> Result<ExtractionResult> {
    let img_b64 = encode_jpeg_base64(rectified, SINGLE_CARD_MAX_DIM, SINGLE_CARD_JPEG_QUALITY)?;
    let model = if config.model.trim().is_empty() {
        config.provider.default_model()
    } else {
        config.model.trim()
    };
    let gemini_body = build_gemini_request_body(&img_b64);
    let openai_body = build_openai_request_body(model, &img_b64);
    let (text_json, usage) = call_vision_api(config, api_key, &gemini_body, &openai_body).await?;
    let mut res = parse_ai_json_into_result(rectified, &text_json)?;
    res.ai_usage = usage;
    Ok(res)
}

/// Detects and extracts up to `max_cards` (capped at `MAX_CARDS_PER_SHEET` = 12) business cards
/// from a full flatbed scan sheet in a single multimodal AI Vision call.
pub async fn extract_sheet_with_ai(
    sheet_image: &DynamicImage,
    max_cards: usize,
    config: &AiProviderConfig,
    api_key: &str,
) -> Result<SheetAiExtractionResult> {
    let img_b64 = encode_jpeg_base64(sheet_image, SHEET_MAX_DIM, SHEET_JPEG_QUALITY)?;
    let model = if config.model.trim().is_empty() {
        config.provider.default_model()
    } else {
        config.model.trim()
    };
    let gemini_body = build_gemini_sheet_request_body(&img_b64, max_cards);
    let openai_body = build_openai_sheet_request_body(model, &img_b64, max_cards);
    let (text_json, usage) = call_vision_api(config, api_key, &gemini_body, &openai_body).await?;
    parse_ai_sheet_json_into_result(sheet_image, &text_json, max_cards, usage)
}

/// Structured diagnostic result produced by [`test_ai_connection`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiConnectionTestReport {
    pub ok: bool,
    pub provider: AiProviderKind,
    pub model: String,
    pub endpoint: String,
    pub status_code: Option<u16>,
    pub latency_ms: u64,
    pub summary_ko: String,
    pub detail_ko: String,
}

fn scrub_secret(text: &str, secret: &str) -> String {
    let trimmed = secret.trim();
    if trimmed.is_empty() {
        return text.to_string();
    }
    text.replace(trimmed, "***")
}

/// Maps an HTTP error status from an external AI endpoint to a clear Korean diagnostic pair
/// `(summary_ko, detail_ko)`. Never includes API keys.
pub fn classify_connection_http_error(
    status: u16,
    provider: AiProviderKind,
    model: &str,
    body_snippet: &str,
) -> (String, String) {
    let clean_snippet: String = body_snippet
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(180)
        .collect();
    let suffix = if clean_snippet.is_empty() {
        String::new()
    } else {
        format!("\n서버 응답: {clean_snippet}")
    };

    match status {
        402 => (
            "결제·크레딧 소진 (HTTP 402)".to_string(),
            format!(
                "선불 크레딧 또는 결제 한도가 소진되었습니다. 결제 상태를 확인하세요 (Google AI Studio: aistudio.google.com/billing).{suffix}"
            ),
        ),
        401 | 403 => (
            format!("인증 실패 (HTTP {status})"),
            format!(
                "API 키가 유효하지 않거나 해당 모델/API에 접근 권한이 없습니다. 키 값과 권한 설정을 확인하세요.{suffix}"
            ),
        ),
        404 => (
            "모델 또는 엔드포인트 오류 (HTTP 404)".to_string(),
            format!(
                "{}에서 모델('{model}') 또는 엔드포인트 경로를 찾을 수 없습니다. 모델명과 엔드포인트 URL을 확인하세요.{suffix}",
                provider.label_ko()
            ),
        ),
        429 => (
            "호출 한도 초과 (HTTP 429)".to_string(),
            format!(
                "요청 속도 제한(Rate Limit) 또는 할당량을 초과했습니다. 잠시 후 다시 시도하거나 할당량을 확인하세요.{suffix}"
            ),
        ),
        500..=599 => (
            format!("AI 서버 오류 (HTTP {status})"),
            format!(
                "외부 AI 제공자 서버에 일시적인 오류가 발생했습니다. 잠시 후 다시 시도하세요.{suffix}"
            ),
        ),
        _ => (
            format!("연결 실패 (HTTP {status})"),
            format!("외부 AI 요청이 거부되었습니다.{suffix}"),
        ),
    }
}

/// Sends a lightweight, single-shot (15s timeout, no retry) request to verify external AI
/// connectivity, authentication, model availability, and billing status.
pub async fn test_ai_connection(
    config: &AiProviderConfig,
    api_key: Option<&str>,
) -> AiConnectionTestReport {
    let model = if config.model.trim().is_empty() {
        config.provider.default_model().to_string()
    } else {
        config.model.trim().to_string()
    };
    let endpoint = if config.endpoint.trim().is_empty() {
        config.provider.default_endpoint().to_string()
    } else {
        config.endpoint.trim().trim_end_matches('/').to_string()
    };

    if !(endpoint.starts_with("http://") || endpoint.starts_with("https://")) {
        return AiConnectionTestReport {
            ok: false,
            provider: config.provider,
            model,
            endpoint,
            status_code: None,
            latency_ms: 0,
            summary_ko: "엔드포인트 URL 형식 오류".to_string(),
            detail_ko: "엔드포인트는 http:// 또는 https:// 로 시작하는 전체 URL이어야 합니다."
                .to_string(),
        };
    }

    let key = api_key.unwrap_or("").trim();
    if key.is_empty() {
        return AiConnectionTestReport {
            ok: false,
            provider: config.provider,
            model,
            endpoint,
            status_code: None,
            latency_ms: 0,
            summary_ko: "API 키 미등록".to_string(),
            detail_ko: "API 키를 입력하거나 OS 보안 키체인에 저장한 뒤 다시 확인하세요."
                .to_string(),
        };
    }

    let client = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(CONNECTION_TEST_TIMEOUT_SECS))
        .build()
    {
        Ok(c) => c,
        Err(err) => {
            return AiConnectionTestReport {
                ok: false,
                provider: config.provider,
                model,
                endpoint,
                status_code: None,
                latency_ms: 0,
                summary_ko: "HTTP 클라이언트 초기화 실패".to_string(),
                detail_ko: scrub_secret(&err.to_string(), key),
            };
        }
    };

    let (url, auth_header, body) = match config.provider {
        AiProviderKind::Gemini => (
            format!("{endpoint}/models/{model}:generateContent"),
            ("x-goog-api-key", key.to_string()),
            json!({
                "contents": [{
                    "parts": [{ "text": "Reply with {\"ok\":true} only." }]
                }],
                "generationConfig": {
                    "temperature": 0.0,
                    "responseMimeType": "application/json",
                    "maxOutputTokens": 512
                }
            }),
        ),
        AiProviderKind::OpenAiCompatible => (
            format!("{endpoint}/chat/completions"),
            ("Authorization", format!("Bearer {key}")),
            json!({
                "model": model,
                "temperature": 0.0,
                "max_tokens": 16,
                "messages": [{
                    "role": "user",
                    "content": "Reply with OK only."
                }]
            }),
        ),
    };

    let started = std::time::Instant::now();
    let resp_res = client
        .post(&url)
        .header(auth_header.0, auth_header.1.as_str())
        .json(&body)
        .send()
        .await;
    let latency_ms = started.elapsed().as_millis() as u64;

    match resp_res {
        Ok(resp) => {
            let status = resp.status();
            let code = status.as_u16();
            if status.is_success() {
                AiConnectionTestReport {
                    ok: true,
                    provider: config.provider,
                    model: model.clone(),
                    endpoint,
                    status_code: Some(code),
                    latency_ms,
                    summary_ko: format!("연결 성공 (HTTP {code}, {latency_ms} ms)"),
                    detail_ko: format!(
                        "{} 모델('{model}') 응답이 정상적으로 확인되었습니다.",
                        config.provider.label_ko()
                    ),
                }
            } else {
                let raw_body = resp.text().await.unwrap_or_default();
                let safe_body = scrub_secret(&raw_body, key);
                let (summary_ko, detail_ko) =
                    classify_connection_http_error(code, config.provider, &model, &safe_body);
                AiConnectionTestReport {
                    ok: false,
                    provider: config.provider,
                    model,
                    endpoint,
                    status_code: Some(code),
                    latency_ms,
                    summary_ko,
                    detail_ko,
                }
            }
        }
        Err(err) => {
            let safe_err = scrub_secret(&err.to_string(), key);
            let (summary_ko, detail_ko) = if err.is_timeout() {
                (
                    format!("연결 시간 초과 ({CONNECTION_TEST_TIMEOUT_SECS}초)"),
                    format!(
                        "지정한 엔드포인트에서 {CONNECTION_TEST_TIMEOUT_SECS}초 안에 응답이 없었습니다. 네트워크 상태를 확인하세요.\n오류: {safe_err}"
                    ),
                )
            } else {
                (
                    "네트워크 연결 실패".to_string(),
                    format!("외부 AI 서버에 접속할 수 없습니다. 인터넷 연결과 방화벽/프록시 설정을 확인하세요.\n오류: {safe_err}"),
                )
            };
            AiConnectionTestReport {
                ok: false,
                provider: config.provider,
                model,
                endpoint,
                status_code: None,
                latency_ms,
                summary_ko,
                detail_ko,
            }
        }
    }
}

/// Unified dual-mode extraction orchestrator with automatic fallback to Local OCR/Vision.
pub async fn extract_business_card(
    raw_image: &DynamicImage,
    config: &AiProviderConfig,
    api_key: Option<&str>,
) -> ExtractionResult {
    if config.mode == ExtractionMode::AiWithLocalFallback {
        if let Some(key) = api_key.filter(|k| !k.trim().is_empty()) {
            let (rectified, _) = auto_rectify(raw_image);
            match extract_with_ai(&rectified, config, key).await {
                Ok(res) => return res,
                Err(err) => {
                    warn!(error = %err, "AI Vision extraction failed; falling back to local mode");
                    let mut local = extract_local(raw_image);
                    local.fallback_notice =
                        Some(format!("AI 추출 실패로 로컬 모드로 자동 전환됨: {err}"));
                    return local;
                }
            }
        }
        let mut local = extract_local(raw_image);
        local.fallback_notice = Some("AI API 키가 없어 로컬 모드로 자동 추출했습니다.".to_string());
        return local;
    }
    extract_local(raw_image)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::generate_sample_artwork;

    #[test]
    fn default_config_uses_gemini_helium_with_local_fallback() {
        let cfg = AiProviderConfig::default();
        assert_eq!(cfg.mode, ExtractionMode::AiWithLocalFallback);
        assert_eq!(cfg.provider, AiProviderKind::Gemini);
        assert_eq!(cfg.model, "gemini-helium");
    }

    #[test]
    fn parses_gemini_1000_scale_bbox_and_markdown_fence() {
        let art = generate_sample_artwork(0);
        let raw = r##"```json
{
  "name": "홍길동",
  "name_sub": "Hong Gil-dong",
  "company": "(주)테크노베이션",
  "company_sub": "TECHNOVATION Inc.",
  "department": "AI솔루션본부",
  "title": "수석연구원",
  "mobiles": ["010-1234-5678"],
  "emails": ["gildong@technovation.co.kr"],
  "logo_bbox": [80, 50, 260, 220],
  "portrait_bbox": null,
  "text_bboxes": [[300, 100, 420, 600]],
  "background_type": "pattern",
  "primary_color": "#1B2E4B",
  "secondary_color": "#2C4872",
  "accent_color": "#C59A3D"
}
```"##;
        let res = parse_ai_json_into_result(&art.original, raw).unwrap();
        assert!(res.used_ai);
        assert_eq!(res.profile.name, "홍길동");
        assert_eq!(res.profile.company, "(주)테크노베이션");
        assert_eq!(res.visual_theme.background_type, BackgroundType::Pattern);
        assert_eq!(res.visual_theme.primary_color, "#1B2E4B");
        assert!(res.logo.is_some());
        assert!(res.portrait.is_none());
        let lb = res.logo_bbox.unwrap();
        assert!((lb.x - 0.05).abs() < 0.01 && (lb.y - 0.08).abs() < 0.01);
    }

    #[test]
    fn extract_gemini_text_skips_thought_parts() {
        let val = json!({
            "candidates": [{
                "content": {
                    "parts": [
                        { "text": "Let me analyze the image carefully...", "thought": true },
                        { "text": "{\"name\":\"김철수\",\"company\":\"테스트\"}" }
                    ]
                }
            }],
            "usageMetadata": {
                "promptTokenCount": 512,
                "candidatesTokenCount": 88,
                "thoughtsTokenCount": 140,
                "totalTokenCount": 740
            }
        });
        let (text, usage) = extract_gemini_text_and_usage(&val).expect("extract text and usage");
        assert_eq!(text, "{\"name\":\"김철수\",\"company\":\"테스트\"}");
        let u = usage.expect("usage present");
        assert_eq!(u.prompt_tokens, 512);
        assert_eq!(u.candidates_tokens, 88);
        assert_eq!(u.thoughts_tokens, 140);
        assert_eq!(u.total_tokens, 740);
    }

    #[test]
    fn parses_multi_card_sheet_ai_json_and_rotates_sideways_card() {
        let sheet = DynamicImage::new_rgba8(1000, 1000);
        let raw = r##"{
  "cards": [
    {
      "card_bbox": [50, 520, 450, 740],
      "rotation_deg": 90,
      "name": "이영희",
      "company": "샘플테크",
      "mobiles": ["010-2222-3333"]
    },
    {
      "card_bbox": [50, 40, 260, 460],
      "rotation_deg": 0,
      "name": "박민수",
      "company": "테스트랩",
      "mobiles": ["010-1111-2222"]
    }
  ]
}"##;
        let res = parse_ai_sheet_json_into_result(&sheet, raw, MAX_CARDS_PER_SHEET, None)
            .expect("parse sheet json");
        assert_eq!(res.cards.len(), 2);
        // Reading order: left card (박민수) first, right card (이영희) second
        assert_eq!(res.cards[0].index, 1);
        assert_eq!(res.cards[0].extraction.profile.name, "박민수");
        assert_eq!(res.cards[1].index, 2);
        assert_eq!(res.cards[1].extraction.profile.name, "이영희");
        assert_eq!(res.cards[1].rotation_deg, 90);
        // Sideways 220x400 card rotated 90 deg becomes 400x220 landscape
        assert_eq!(res.cards[1].extraction.rectified_image.width(), 400);
        assert_eq!(res.cards[1].extraction.rectified_image.height(), 220);
    }

    #[test]
    fn parses_expanded_ai_card_fields() {
        let art = generate_sample_artwork(0);
        let raw = r##"{
  "name": "홍길동",
  "name_hanja": "洪吉童",
  "name_sub": "Gil-dong Hong",
  "credentials": ["공학박사", "기술사"],
  "company": "샘플기술원",
  "department": "전략본부",
  "title": "본부장",
  "secondary_affiliations": ["한국산학협회 자문위원"],
  "mobiles": ["010-1234-5678"],
  "phones": ["02-100-2000"],
  "direct_phones": ["02-100-2001"],
  "postal_code": "06234",
  "addresses": ["서울특별시 강남구 테헤란로 1"],
  "websites": ["https://example.org"],
  "sns_links": ["https://instagram.com/sample"],
  "business_areas": ["시스템 컨설팅", "데이터 분석"],
  "career_history": ["(전) OO연구원 책임연구원"],
  "certifications": ["ISO 9001"],
  "slogan": "미래를 여는 기술",
  "extra_fields": [
    {"label": "QR", "value": "https://example.org/qr"},
    "대표번호: 1588-0000",
    "기타 안내 문구"
  ],
  "foreign_profile": {
    "language_hint": "EN",
    "name": "Gil-dong Hong",
    "company": "Sample Institute",
    "credentials": ["Ph.D."]
  }
}"##;
        let res = parse_ai_json_into_result(&art.original, raw).unwrap();
        let p = &res.profile;
        assert_eq!(p.name_hanja, "洪吉童");
        assert_eq!(p.credentials, vec!["공학박사", "기술사"]);
        assert_eq!(p.secondary_affiliations, vec!["한국산학협회 자문위원"]);
        assert_eq!(p.direct_phones, vec!["02-100-2001"]);
        assert_eq!(p.postal_code, "06234");
        assert_eq!(p.sns_links, vec!["https://instagram.com/sample"]);
        assert_eq!(p.business_areas, vec!["시스템 컨설팅", "데이터 분석"]);
        assert_eq!(p.career_history, vec!["(전) OO연구원 책임연구원"]);
        assert_eq!(p.certifications, vec!["ISO 9001"]);
        assert_eq!(p.slogan, "미래를 여는 기술");
        assert_eq!(p.extra_fields.len(), 3);
        assert_eq!(p.extra_fields[0].label, "QR");
        assert_eq!(p.extra_fields[1].label, "대표번호");
        assert_eq!(p.extra_fields[1].value, "1588-0000");
        assert_eq!(p.extra_fields[2].label, "기타");
        assert_eq!(p.extra_fields[2].value, "기타 안내 문구");
        let fp = p.foreign_profile.as_ref().expect("foreign profile parsed");
        assert_eq!(fp.credentials, vec!["Ph.D."]);
    }

    #[test]
    fn builds_valid_provider_payloads() {
        let g = build_gemini_request_body("ABCD");
        assert_eq!(
            g["generationConfig"]["responseMimeType"],
            "application/json"
        );
        assert_eq!(
            g["contents"][0]["parts"][1]["inline_data"]["mime_type"],
            "image/jpeg"
        );
        let gs = build_gemini_sheet_request_body("ABCD", 12);
        assert_eq!(gs["generationConfig"]["maxOutputTokens"], 49152);
        assert_eq!(
            gs["generationConfig"]["thinkingConfig"]["thinkingBudget"],
            2048
        );
        let o = build_openai_request_body("gpt-4o-mini", "ABCD");
        assert_eq!(o["model"], "gpt-4o-mini");
    }

    #[test]
    fn classifies_connection_http_errors_with_clear_korean_guidance() {
        let (s402, d402) = classify_connection_http_error(
            402,
            AiProviderKind::Gemini,
            "gemini-helium",
            "Your prepayment credits are depleted.",
        );
        assert!(s402.contains("402"));
        assert!(d402.contains("aistudio.google.com/billing"));
        assert!(d402.contains("크레딧"));

        let (s401, _) =
            classify_connection_http_error(401, AiProviderKind::OpenAiCompatible, "gpt-4o", "bad");
        assert!(s401.contains("401"));
        assert!(s401.contains("인증"));

        let (s403, _) =
            classify_connection_http_error(403, AiProviderKind::Gemini, "gemini-helium", "denied");
        assert!(s403.contains("403"));
        assert!(s403.contains("인증"));

        let (s404, d404) =
            classify_connection_http_error(404, AiProviderKind::Gemini, "missing-model", "nope");
        assert!(s404.contains("404"));
        assert!(d404.contains("missing-model"));

        let (s429, _) =
            classify_connection_http_error(429, AiProviderKind::Gemini, "gemini-helium", "quota");
        assert!(s429.contains("429"));
        assert!(s429.contains("한도"));

        let (s500, _) =
            classify_connection_http_error(503, AiProviderKind::Gemini, "gemini-helium", "down");
        assert!(s500.contains("503"));
    }

    #[tokio::test]
    async fn test_ai_connection_validates_missing_key_and_bad_endpoint() {
        let cfg = AiProviderConfig::default();
        let r_missing = test_ai_connection(&cfg, Some("   ")).await;
        assert!(!r_missing.ok);
        assert!(r_missing.summary_ko.contains("API 키"));

        let bad_cfg = AiProviderConfig {
            endpoint: "ftp://invalid.local".to_string(),
            ..Default::default()
        };
        let r_bad_url = test_ai_connection(&bad_cfg, Some("dummy-key")).await;
        assert!(!r_bad_url.ok);
        assert!(r_bad_url.summary_ko.contains("URL"));
        assert!(!r_bad_url.detail_ko.contains("dummy-key"));
    }
}
