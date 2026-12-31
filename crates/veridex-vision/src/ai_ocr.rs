//! Multimodal AI Vision extractor (Gemini Vision & OpenAI-compatible) with hybrid local fallback.

use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use image::DynamicImage;
use serde::Deserialize;
use serde_json::{json, Value};
use tracing::warn;
use veridex_core::{
    classify_hex_family, recommended_text_color, BackgroundType, ContactProfile, VisualTheme,
};

use crate::assets::detect_and_extract_assets;
use crate::local_ocr::extract_local;
use crate::ocr::{AiProviderConfig, AiProviderKind, ExtractionMode, ExtractionResult};
use crate::preprocess::auto_rectify;
use crate::theme::analyze_visual_theme;
use crate::types::{NormRect, Result, VisionError};

const EXTRACTION_PROMPT: &str = r##"Analyze this business card image and return STRICT JSON only (no markdown fences).
Schema:
{
  "name": "",
  "name_sub": "",
  "company": "",
  "company_sub": "",
  "department": "",
  "title": "",
  "mobiles": [],
  "phones": [],
  "faxes": [],
  "emails": [],
  "addresses": [],
  "websites": [],
  "raw_ocr_text": "",
  "logo_bbox": null,
  "portrait_bbox": null,
  "text_bboxes": [],
  "background_type": "solid|gradient|pattern|texture",
  "primary_color": "#RRGGBB",
  "secondary_color": "#RRGGBB",
  "accent_color": "#RRGGBB"
}
Bounding boxes use [ymin, xmin, ymax, xmax] normalized in 0..1000 integers."##;

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct AiExtractionPayload {
    name: String,
    name_sub: String,
    company: String,
    company_sub: String,
    department: String,
    title: String,
    mobiles: Vec<String>,
    phones: Vec<String>,
    faxes: Vec<String>,
    emails: Vec<String>,
    addresses: Vec<String>,
    websites: Vec<String>,
    raw_ocr_text: String,
    logo_bbox: Option<[f32; 4]>,
    portrait_bbox: Option<[f32; 4]>,
    text_bboxes: Vec<[f32; 4]>,
    background_type: Option<String>,
    primary_color: Option<String>,
    secondary_color: Option<String>,
    accent_color: Option<String>,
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

/// Builds the Gemini `generateContent` JSON request body.
pub fn build_gemini_request_body(image_base64: &str) -> Value {
    json!({
        "contents": [{
            "parts": [
                { "text": EXTRACTION_PROMPT },
                {
                    "inline_data": {
                        "mime_type": "image/png",
                        "data": image_base64
                    }
                }
            ]
        }],
        "generationConfig": {
            "temperature": 0.1,
            "responseMimeType": "application/json"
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
                        "url": format!("data:image/png;base64,{image_base64}")
                    }
                }
            ]
        }]
    })
}

/// Parses structured JSON text returned by either Gemini or OpenAI into a hybrid `ExtractionResult`.
pub fn parse_ai_json_into_result(
    rectified: &DynamicImage,
    json_text: &str,
) -> Result<ExtractionResult> {
    let cleaned = strip_markdown_fences(json_text);
    let payload: AiExtractionPayload = serde_json::from_str(cleaned)
        .map_err(|e| VisionError::InvalidAiResponse(format!("{e}")))?;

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

    let profile = ContactProfile {
        name: payload.name.trim().to_string(),
        name_sub: payload.name_sub.trim().to_string(),
        company: payload.company.trim().to_string(),
        company_sub: payload.company_sub.trim().to_string(),
        department: payload.department.trim().to_string(),
        title: payload.title.trim().to_string(),
        mobiles: payload.mobiles,
        phones: payload.phones,
        faxes: payload.faxes,
        emails: payload.emails,
        addresses: payload.addresses,
        websites: payload.websites,
        extra_fields: Vec::new(),
        raw_ocr_text: payload.raw_ocr_text,
        foreign_profile: None,
    };

    let _ = VisualTheme::default();
    Ok(ExtractionResult {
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
    })
}

fn encode_png_base64(img: &DynamicImage) -> Result<String> {
    let mut cursor = std::io::Cursor::new(Vec::new());
    img.write_to(&mut cursor, image::ImageFormat::Png)
        .map_err(|e| VisionError::Image(e.to_string()))?;
    Ok(BASE64.encode(cursor.into_inner()))
}

/// Calls the configured AI Vision API and fuses its JSON + bounding boxes with local high-res cropping.
pub async fn extract_with_ai(
    rectified: &DynamicImage,
    config: &AiProviderConfig,
    api_key: &str,
) -> Result<ExtractionResult> {
    if api_key.trim().is_empty() {
        return Err(VisionError::AiApi("API 키가 설정되지 않았습니다.".into()));
    }
    let img_b64 = encode_png_base64(rectified)?;
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(|e| VisionError::AiApi(e.to_string()))?;

    let endpoint = config.endpoint.trim_end_matches('/');
    let model = if config.model.trim().is_empty() {
        config.provider.default_model()
    } else {
        config.model.trim()
    };

    let text_json = match config.provider {
        AiProviderKind::Gemini => {
            let url = format!("{endpoint}/models/{model}:generateContent");
            let body = build_gemini_request_body(&img_b64);
            let resp = client
                .post(&url)
                .query(&[("key", api_key.trim())])
                .json(&body)
                .send()
                .await
                .map_err(|e| VisionError::AiApi(e.to_string()))?;
            let status = resp.status();
            let val: Value = resp
                .json()
                .await
                .map_err(|e| VisionError::AiApi(e.to_string()))?;
            if !status.is_success() {
                return Err(VisionError::AiApi(format!("HTTP {status}")));
            }
            val["candidates"][0]["content"]["parts"][0]["text"]
                .as_str()
                .ok_or_else(|| {
                    VisionError::InvalidAiResponse("missing Gemini candidate text".into())
                })?
                .to_string()
        }
        AiProviderKind::OpenAiCompatible => {
            let url = format!("{endpoint}/chat/completions");
            let body = build_openai_request_body(model, &img_b64);
            let resp = client
                .post(&url)
                .bearer_auth(api_key.trim())
                .json(&body)
                .send()
                .await
                .map_err(|e| VisionError::AiApi(e.to_string()))?;
            let status = resp.status();
            let val: Value = resp
                .json()
                .await
                .map_err(|e| VisionError::AiApi(e.to_string()))?;
            if !status.is_success() {
                return Err(VisionError::AiApi(format!("HTTP {status}")));
            }
            val["choices"][0]["message"]["content"]
                .as_str()
                .ok_or_else(|| VisionError::InvalidAiResponse("missing OpenAI choice text".into()))?
                .to_string()
        }
    };

    parse_ai_json_into_result(rectified, &text_json)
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
    fn builds_valid_provider_payloads() {
        let g = build_gemini_request_body("ABCD");
        assert_eq!(
            g["generationConfig"]["responseMimeType"],
            "application/json"
        );
        let o = build_openai_request_body("gpt-4o-mini", "ABCD");
        assert_eq!(o["model"], "gpt-4o-mini");
    }
}
