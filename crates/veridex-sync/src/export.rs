//! Data portability helpers: UTF-8 BOM CSV, vCard 3.0 (`.vcf`), and full `.zip` backup/restore.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::{Read, Write};
use std::path::Path;

use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use veridex_core::{merge_cards, BusinessCard, CloudIndex, IndexEntry, SortOrder, APP_NAME};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::assets::validate_asset_filename;
use crate::error::{Result, SyncError};
use crate::local_db::LocalRepository;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupManifest {
    pub app: String,
    pub format_version: u32,
    pub created_at: String,
    pub card_count: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RestoreReport {
    pub imported: usize,
    pub merged: usize,
    pub assets_restored: usize,
}

impl RestoreReport {
    pub fn summary_ko(&self) -> String {
        format!(
            "백업 복원 완료: 신규 {}건, 병합 {}건, 이미지 {}개",
            self.imported, self.merged, self.assets_restored
        )
    }
}

/// Exports cards to an Excel-friendly UTF-8 BOM CSV file (RFC 4180 escaping).
pub fn export_csv(cards: &[BusinessCard], path: &Path) -> Result<usize> {
    let mut out = String::from("\u{FEFF}");
    out.push_str(
        "성명,한자성명,영문/보조성명,학위/자격,회사명,영문회사명,부서,직책,겸임소속,휴대폰,유선전화,직통전화,팩스,이메일,우편번호,주소,웹사이트,SNS/채널,주요업무/사업분야,주요경력,인증/지정,슬로건,기타항목,중요메모,전체메모,수정일시\r\n",
    );

    for card in cards {
        let p = &card.profile;
        let extras: Vec<String> = p
            .extra_fields
            .iter()
            .filter(|e| !e.label.trim().is_empty() || !e.value.trim().is_empty())
            .map(|e| format!("{}: {}", e.label.trim(), e.value.trim()))
            .collect();
        let important_memos: Vec<String> = card
            .active_memos()
            .filter(|m| m.is_important)
            .map(|m| format!("[{}] {}", m.field_tag.label_ko(), m.content))
            .collect();
        let all_memos: Vec<String> = card
            .active_memos()
            .map(|m| {
                let star = if m.is_important { "★ " } else { "" };
                format!("{star}[{}] {}", m.field_tag.label_ko(), m.content)
            })
            .collect();
        let row = [
            p.name.as_str(),
            p.name_hanja.as_str(),
            p.name_sub.as_str(),
            &p.credentials.join(" / "),
            p.company.as_str(),
            p.company_sub.as_str(),
            p.department.as_str(),
            p.title.as_str(),
            &p.secondary_affiliations.join(" / "),
            &p.mobiles.join(" / "),
            &p.phones.join(" / "),
            &p.direct_phones.join(" / "),
            &p.faxes.join(" / "),
            &p.emails.join(" / "),
            p.postal_code.as_str(),
            &p.addresses.join(" / "),
            &p.websites.join(" / "),
            &p.sns_links.join(" / "),
            &p.business_areas.join(" / "),
            &p.career_history.join(" | "),
            &p.certifications.join(" / "),
            p.slogan.as_str(),
            &extras.join(" | "),
            &important_memos.join(" | "),
            &all_memos.join(" | "),
            &card.updated_at.to_rfc3339(),
        ];
        let line = row
            .iter()
            .map(|cell| csv_escape(cell))
            .collect::<Vec<_>>()
            .join(",");
        out.push_str(&line);
        out.push_str("\r\n");
    }

    std::fs::write(path, out.as_bytes())?;
    Ok(cards.len())
}

fn csv_escape(field: &str) -> String {
    if field.contains(',') || field.contains('"') || field.contains('\n') || field.contains('\r') {
        let escaped = field.replace('"', "\"\"");
        format!("\"{escaped}\"")
    } else {
        field.to_string()
    }
}

/// Exports one or more cards to standard vCard 3.0 (`.vcf`) format with CRLF line endings.
pub fn export_vcard(cards: &[BusinessCard], path: &Path) -> Result<usize> {
    let mut out = String::new();
    for card in cards {
        let p = &card.profile;
        let display_name = p.display_name();
        out.push_str("BEGIN:VCARD\r\n");
        out.push_str("VERSION:3.0\r\n");
        out.push_str(&format!("FN:{}\r\n", vcard_escape(display_name)));
        out.push_str(&format!("N:{};;;;\r\n", vcard_escape(display_name)));
        if !p.company.is_empty() || !p.department.is_empty() {
            if p.department.is_empty() {
                out.push_str(&format!("ORG:{}\r\n", vcard_escape(&p.company)));
            } else {
                out.push_str(&format!(
                    "ORG:{};{}\r\n",
                    vcard_escape(&p.company),
                    vcard_escape(&p.department)
                ));
            }
        }
        if !p.title.is_empty() {
            out.push_str(&format!("TITLE:{}\r\n", vcard_escape(&p.title)));
        }
        for mob in &p.mobiles {
            out.push_str(&format!("TEL;TYPE=CELL:{}\r\n", vcard_escape(mob)));
        }
        for tel in &p.phones {
            out.push_str(&format!("TEL;TYPE=WORK:{}\r\n", vcard_escape(tel)));
        }
        for dtel in &p.direct_phones {
            out.push_str(&format!("TEL;TYPE=WORK,VOICE:{}\r\n", vcard_escape(dtel)));
        }
        for fax in &p.faxes {
            out.push_str(&format!("TEL;TYPE=FAX:{}\r\n", vcard_escape(fax)));
        }
        for email in &p.emails {
            out.push_str(&format!("EMAIL;TYPE=WORK:{}\r\n", vcard_escape(email)));
        }
        for addr in &p.addresses {
            out.push_str(&format!(
                "ADR;TYPE=WORK:;;{};;;{};\r\n",
                vcard_escape(addr),
                vcard_escape(&p.postal_code)
            ));
        }
        for url in &p.websites {
            out.push_str(&format!("URL:{}\r\n", vcard_escape(url)));
        }
        for sns in &p.sns_links {
            out.push_str(&format!("X-SNS:{}\r\n", vcard_escape(sns)));
        }
        let mut notes: Vec<String> = Vec::new();
        if !p.name_hanja.trim().is_empty() {
            notes.push(format!("한자: {}", p.name_hanja.trim()));
        }
        if !p.credentials.is_empty() {
            notes.push(format!("학위/자격: {}", p.credentials.join(", ")));
        }
        if !p.secondary_affiliations.is_empty() {
            notes.push(format!(
                "겸임소속: {}",
                p.secondary_affiliations.join(" / ")
            ));
        }
        if !p.business_areas.is_empty() {
            notes.push(format!("주요업무: {}", p.business_areas.join(", ")));
        }
        if !p.career_history.is_empty() {
            notes.push(format!("주요경력: {}", p.career_history.join(" | ")));
        }
        if !p.certifications.is_empty() {
            notes.push(format!("인증/지정: {}", p.certifications.join(", ")));
        }
        if !p.slogan.trim().is_empty() {
            notes.push(format!("슬로건: {}", p.slogan.trim()));
        }
        for m in card.active_memos() {
            let star = if m.is_important { "[중요] " } else { "" };
            notes.push(format!("{star}[{}] {}", m.field_tag.label_ko(), m.content));
        }
        if !notes.is_empty() {
            out.push_str(&format!("NOTE:{}\r\n", vcard_escape(&notes.join("\n"))));
        }
        out.push_str("END:VCARD\r\n");
    }

    std::fs::write(path, out.as_bytes())?;
    Ok(cards.len())
}

fn vcard_escape(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('\r', "")
        .replace('\n', "\\n")
        .replace(';', "\\;")
        .replace(',', "\\,")
}

/// Creates a full Deflate-compressed `.zip` backup containing `manifest.json`, `index.json`,
/// and every active card's `card.json` and image assets.
pub fn export_backup_zip(repo: &LocalRepository, path: &Path) -> Result<usize> {
    let cards = repo.list_cards(SortOrder::UpdatedDesc)?;
    let file = std::fs::File::create(path)?;
    let mut zip = ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    let manifest = BackupManifest {
        app: APP_NAME.to_string(),
        format_version: 1,
        created_at: Utc::now().to_rfc3339(),
        card_count: cards.len(),
    };
    zip.start_file("manifest.json", opts)
        .map_err(|e| SyncError::Remote(format!("zip write error: {e}")))?;
    zip.write_all(serde_json::to_string_pretty(&manifest)?.as_bytes())?;

    let mut index = CloudIndex::default();
    for card in &cards {
        let json_bytes = serde_json::to_vec_pretty(card)?;
        let hash = crate::assets::sha256_hex(&json_bytes);
        zip.start_file(format!("cards/{}/card.json", card.id), opts)
            .map_err(|e| SyncError::Remote(format!("zip write error: {e}")))?;
        zip.write_all(&json_bytes)?;

        for filename in card.assets.all_filenames() {
            if let Some(bytes) = repo.assets().read_asset_bytes(&card.id, filename)? {
                zip.start_file(format!("cards/{}/{}", card.id, filename), opts)
                    .map_err(|e| SyncError::Remote(format!("zip write error: {e}")))?;
                zip.write_all(&bytes)?;
            }
        }

        index.upsert_entry(IndexEntry {
            id: card.id.clone(),
            revision: card.revision,
            updated_at: card.updated_at,
            is_deleted: card.is_deleted,
            content_hash: hash,
            name: card.profile.name.clone(),
            company: card.profile.company.clone(),
            device_sync_flags: card.device_sync_flags.clone(),
        });
    }

    zip.start_file("index.json", opts)
        .map_err(|e| SyncError::Remote(format!("zip write error: {e}")))?;
    zip.write_all(serde_json::to_string_pretty(&index)?.as_bytes())?;

    zip.finish()
        .map_err(|e| SyncError::Remote(format!("zip finalize error: {e}")))?;
    Ok(cards.len())
}

/// Restores a `.zip` backup into `repo`, safely rejecting path traversal and merging
/// colliding cards losslessly via `merge_cards`.
pub fn restore_backup_zip(repo: &mut LocalRepository, path: &Path) -> Result<RestoreReport> {
    let file = std::fs::File::open(path)?;
    let mut archive =
        ZipArchive::new(file).map_err(|e| SyncError::Remote(format!("zip open error: {e}")))?;

    let mut report = RestoreReport::default();
    let mut cards_in_zip: BTreeMap<String, BusinessCard> = BTreeMap::new();
    let mut assets_in_zip: Vec<(String, String, Vec<u8>)> = Vec::new();

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| SyncError::Remote(format!("zip entry error: {e}")))?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().replace('\\', "/");
        if name.contains("..") || name.starts_with('/') {
            return Err(SyncError::InvalidAssetName(name));
        }

        let Some(rest) = name.strip_prefix("cards/") else {
            continue;
        };
        let Some((card_id, filename)) = rest.split_once('/') else {
            continue;
        };
        if card_id.is_empty() || filename.is_empty() || filename.contains('/') {
            continue;
        }
        validate_asset_filename(filename)?;

        let mut buf = Vec::new();
        entry.read_to_end(&mut buf)?;
        if filename == "card.json" {
            let card: BusinessCard = serde_json::from_slice(&buf)?;
            cards_in_zip.insert(card.id.clone(), card);
        } else {
            assets_in_zip.push((card_id.to_string(), filename.to_string(), buf));
        }
    }

    for (card_id, incoming) in cards_in_zip {
        if let Some(existing) = repo.get_card(&card_id)? {
            let merged = merge_cards(&existing, &incoming).card;
            repo.upsert_card(&merged, true)?;
            report.merged += 1;
        } else {
            repo.upsert_card(&incoming, true)?;
            report.imported += 1;
        }
    }

    for (card_id, filename, bytes) in assets_in_zip {
        repo.save_asset(&card_id, &filename, &bytes)?;
        report.assets_restored += 1;
    }

    Ok(report)
}

fn html_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn sanitize_hex_color(raw: &str, fallback: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() == 7
        && trimmed.starts_with('#')
        && trimmed[1..].chars().all(|c| c.is_ascii_hexdigit())
    {
        trimmed.to_uppercase()
    } else {
        fallback.to_string()
    }
}

fn asset_data_uri(repo: &LocalRepository, card_id: &str, filename: Option<&str>) -> Option<String> {
    let name = filename?;
    let bytes = repo.assets().read_asset_bytes(card_id, name).ok()??;
    if bytes.is_empty() {
        return None;
    }
    let mime = match Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        _ => "image/png",
    };
    Some(format!("data:{mime};base64,{}", BASE64.encode(bytes)))
}

fn push_html_row(rows: &mut String, label: &str, value: &str) {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return;
    }
    let _ = writeln!(
        rows,
        "<tr><th>{}</th><td>{}</td></tr>",
        html_escape(label),
        html_escape(trimmed)
    );
}

/// Renders a self-contained A4 print-optimized HTML sheet for a single business card.
pub fn render_printable_card_html(
    repo: &LocalRepository,
    card: &BusinessCard,
    auto_print: bool,
) -> String {
    let p = &card.profile;
    let primary = sanitize_hex_color(&card.visual_theme.primary_color, "#1E293B");
    let on_primary = sanitize_hex_color(&card.visual_theme.recommended_text_color, "#F8FAFC");
    let logo_uri = asset_data_uri(repo, &card.id, card.assets.logo.as_deref());
    let portrait_uri = asset_data_uri(repo, &card.id, card.assets.portrait.as_deref());
    let front_uri = asset_data_uri(repo, &card.id, card.assets.original_front.as_deref());
    let back_uri = asset_data_uri(repo, &card.id, card.assets.original_back.as_deref());

    let mut rows = String::new();
    push_html_row(&mut rows, "회사/기관명", p.display_company());
    push_html_row(&mut rows, "영문/부기 회사명", &p.company_sub);
    push_html_row(&mut rows, "한자 성명", &p.name_hanja);
    push_html_row(&mut rows, "영문/부기 성명", &p.name_sub);
    push_html_row(&mut rows, "부서/직책", &p.role_summary());
    push_html_row(&mut rows, "학위·자격", &p.credentials.join(", "));
    push_html_row(
        &mut rows,
        "겸임 소속",
        &p.secondary_affiliations.join(" / "),
    );
    push_html_row(&mut rows, "휴대폰", &p.mobiles.join(" / "));
    push_html_row(&mut rows, "유선전화", &p.phones.join(" / "));
    push_html_row(&mut rows, "직통전화", &p.direct_phones.join(" / "));
    push_html_row(&mut rows, "팩스", &p.faxes.join(" / "));
    push_html_row(&mut rows, "이메일", &p.emails.join(" / "));
    push_html_row(&mut rows, "우편번호", &p.postal_code);
    push_html_row(&mut rows, "주소", &p.addresses.join(" / "));
    push_html_row(&mut rows, "웹사이트", &p.websites.join(" / "));
    push_html_row(&mut rows, "SNS/채널", &p.sns_links.join(" / "));
    push_html_row(&mut rows, "주요 업무", &p.business_areas.join(" · "));
    push_html_row(&mut rows, "주요 경력", &p.career_history.join(" | "));
    push_html_row(&mut rows, "인증·지정", &p.certifications.join(", "));
    push_html_row(&mut rows, "슬로건", &p.slogan);
    for extra in &p.extra_fields {
        if !extra.value.trim().is_empty() {
            let lbl = if extra.label.trim().is_empty() {
                "기타"
            } else {
                extra.label.trim()
            };
            push_html_row(&mut rows, lbl, &extra.value);
        }
    }

    let mut foreign_section = String::new();
    if let Some(fp) = p.effective_foreign_profile() {
        let mut frows = String::new();
        push_html_row(&mut frows, "성명", &fp.name);
        push_html_row(&mut frows, "회사/기관명", &fp.company);
        push_html_row(&mut frows, "부서/직책", &fp.role_summary());
        push_html_row(&mut frows, "학위·자격", &fp.credentials.join(", "));
        push_html_row(
            &mut frows,
            "겸임 소속",
            &fp.secondary_affiliations.join(" / "),
        );
        push_html_row(&mut frows, "휴대폰", &fp.mobiles.join(" / "));
        push_html_row(&mut frows, "유선전화", &fp.phones.join(" / "));
        push_html_row(&mut frows, "직통전화", &fp.direct_phones.join(" / "));
        push_html_row(&mut frows, "팩스", &fp.faxes.join(" / "));
        push_html_row(&mut frows, "이메일", &fp.emails.join(" / "));
        push_html_row(&mut frows, "우편번호", &fp.postal_code);
        push_html_row(&mut frows, "주소", &fp.addresses.join(" / "));
        push_html_row(&mut frows, "웹사이트", &fp.websites.join(" / "));
        push_html_row(&mut frows, "SNS/채널", &fp.sns_links.join(" / "));
        push_html_row(&mut frows, "주요 업무", &fp.business_areas.join(" · "));
        push_html_row(&mut frows, "주요 경력", &fp.career_history.join(" | "));
        push_html_row(&mut frows, "슬로건", &fp.slogan);
        if !frows.is_empty() {
            let lang = if fp.language_hint.trim().is_empty() {
                "Foreign"
            } else {
                fp.language_hint.trim()
            };
            let _ = write!(
                foreign_section,
                "<section class=\"panel\"><h2>외국어 신상명세 ({})</h2><table>{frows}</table></section>",
                html_escape(lang)
            );
        }
    }

    let mut originals_html = String::new();
    if front_uri.is_some() || back_uri.is_some() {
        originals_html.push_str(
            "<section class=\"panel\"><h2>원본 명함 이미지</h2><div class=\"originals\">",
        );
        if let Some(uri) = front_uri {
            let _ = write!(
                originals_html,
                "<figure><figcaption>앞면 원본</figcaption><img src=\"{uri}\" alt=\"앞면 원본\"></figure>"
            );
        }
        if let Some(uri) = back_uri {
            let _ = write!(
                originals_html,
                "<figure><figcaption>뒷면 원본</figcaption><img src=\"{uri}\" alt=\"뒷면 원본\"></figure>"
            );
        }
        originals_html.push_str("</div></section>");
    }

    let mut memos_html = String::new();
    let active_memos: Vec<_> = card.active_memos().collect();
    if !active_memos.is_empty() {
        memos_html.push_str("<section class=\"panel\"><h2>누적 메모</h2><ul class=\"memos\">");
        for m in active_memos {
            let cls = if m.is_important {
                "memo important"
            } else {
                "memo"
            };
            let star = if m.is_important { "★ [중요] " } else { "" };
            let _ = write!(
                memos_html,
                "<li class=\"{cls}\"><span class=\"tag\">[{}]</span> {star}{} <span class=\"date\">{}</span></li>",
                html_escape(m.field_tag.label_ko()),
                html_escape(&m.content),
                html_escape(&m.created_at.format("%Y-%m-%d").to_string())
            );
        }
        memos_html.push_str("</ul></section>");
    }

    let logo_img = logo_uri
        .map(|u| format!("<img class=\"logo\" src=\"{u}\" alt=\"로고\">"))
        .unwrap_or_default();
    let portrait_img = portrait_uri
        .map(|u| format!("<img class=\"portrait\" src=\"{u}\" alt=\"인물 사진\">"))
        .unwrap_or_default();
    let auto_print_script = if auto_print {
        "<script>window.addEventListener('load',function(){setTimeout(function(){window.print();},250);});</script>"
    } else {
        ""
    };
    let display_name = html_escape(p.display_name());
    let display_company = html_escape(p.display_company());
    let display_role = html_escape(&p.role_summary());

    format!(
        r#"<!DOCTYPE html>
<html lang="ko">
<head>
<meta charset="utf-8">
<title>{display_name} — {display_company} ({APP_NAME})</title>
<style>
  @page {{ size: A4; margin: 14mm; }}
  body {{ font-family: 'Malgun Gothic', 'Apple SD Gothic Neo', 'Segoe UI', sans-serif; color: #0f172a; margin: 0; padding: 20px; background: #f8fafc; }}
  .sheet {{ max-width: 820px; margin: 0 auto; background: #fff; border: 1px solid #cbd5e1; border-radius: 12px; padding: 24px; box-shadow: 0 4px 16px rgba(15,23,42,.08); }}
  .toolbar {{ display: flex; justify-content: flex-end; gap: 8px; margin-bottom: 14px; }}
  .toolbar button {{ background: #1e293b; color: #fff; border: none; border-radius: 6px; padding: 8px 16px; font-weight: 700; cursor: pointer; }}
  .hero {{ display: flex; justify-content: space-between; align-items: center; gap: 18px; background: {primary}; color: {on_primary}; border-radius: 10px; padding: 22px 26px; margin-bottom: 18px; -webkit-print-color-adjust: exact; print-color-adjust: exact; }}
  .company-line {{ display: flex; align-items: center; gap: 10px; font-size: 14px; font-weight: 700; opacity: .94; margin-bottom: 8px; }}
  .logo {{ max-height: 30px; max-width: 110px; background: rgba(255,255,255,.9); padding: 3px 6px; border-radius: 4px; }}
  .portrait {{ width: 84px; height: 104px; object-fit: cover; border-radius: 8px; border: 2px solid rgba(255,255,255,.65); }}
  .name {{ font-size: 28px; font-weight: 800; margin: 0; }}
  .role {{ font-size: 14px; opacity: .9; margin-top: 6px; }}
  .panel {{ margin-top: 16px; border: 1px solid #e2e8f0; border-radius: 8px; padding: 14px 16px; page-break-inside: avoid; }}
  .panel h2 {{ font-size: 13.5px; margin: 0 0 10px 0; color: #334155; border-bottom: 1px solid #e2e8f0; padding-bottom: 6px; }}
  table {{ width: 100%; border-collapse: collapse; font-size: 13px; }}
  th {{ width: 130px; text-align: left; color: #475569; padding: 5px 8px 5px 0; vertical-align: top; }}
  td {{ padding: 5px 0; word-break: break-word; }}
  .originals {{ display: flex; flex-wrap: wrap; gap: 14px; }}
  .originals figure {{ margin: 0; flex: 1 1 320px; }}
  .originals figcaption {{ font-size: 11.5px; color: #64748b; margin-bottom: 4px; }}
  .originals img {{ width: 100%; max-height: 280px; object-fit: contain; border: 1px solid #cbd5e1; border-radius: 6px; background: #f8fafc; }}
  .memos {{ list-style: none; padding: 0; margin: 0; }}
  .memo {{ padding: 8px 10px; border-left: 3px solid #cbd5e1; background: #f8fafc; margin-bottom: 6px; font-size: 12.5px; border-radius: 0 6px 6px 0; }}
  .memo.important {{ font-weight: 700; background: #fffbeb; border-left-color: #d97706; -webkit-print-color-adjust: exact; print-color-adjust: exact; }}
  .memo .tag {{ color: #1e293b; font-weight: 700; }}
  .memo .date {{ float: right; color: #64748b; font-size: 11px; font-weight: 400; }}
  .footer {{ margin-top: 16px; text-align: right; font-size: 11px; color: #94a3b8; }}
  @media print {{ body {{ background: #fff; padding: 0; }} .sheet {{ border: none; box-shadow: none; padding: 0; max-width: none; }} .no-print {{ display: none !important; }} }}
</style>
</head>
<body>
<div class="sheet">
  <div class="toolbar no-print">
    <button onclick="window.print()">인쇄하기 (Ctrl+P)</button>
  </div>
  <header class="hero">
    <div>
      <div class="company-line">{logo_img}<span>{display_company}</span></div>
      <h1 class="name">{display_name}</h1>
      <div class="role">{display_role}</div>
    </div>
    {portrait_img}
  </header>
  <section class="panel">
    <h2>인적사항 상세</h2>
    <table>{rows}</table>
  </section>
  {foreign_section}
  {originals_html}
  {memos_html}
  <div class="footer">{APP_NAME} · 출력일시 {}</div>
</div>
{auto_print_script}
</body>
</html>"#,
        chrono::Local::now().format("%Y-%m-%d %H:%M")
    )
}

/// Writes a self-contained printable HTML document for `card` to `path`.
pub fn export_printable_card_html(
    repo: &LocalRepository,
    card: &BusinessCard,
    path: &Path,
    auto_print: bool,
) -> Result<()> {
    let html = render_printable_card_html(repo, card, auto_print);
    std::fs::write(path, html.as_bytes())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;
    use veridex_core::{ContactProfile, MemoFieldTag};

    use super::*;

    #[test]
    fn csv_has_utf8_bom_and_proper_rfc4180_escaping() {
        let tmp = TempDir::new().unwrap();
        let csv_path = tmp.path().join("cards.csv");

        let mut card = BusinessCard::new(ContactProfile {
            name: "홍길동".into(),
            company: "태평양, 파트너스".into(),
            title: "변호사 \"Partner\"".into(),
            mobiles: vec!["010-1234-5678".into()],
            emails: vec!["gdhong@example.com".into()],
            ..Default::default()
        });
        card.add_memo(MemoFieldTag::Meeting, "VIP 미팅", true, "pc-windows");

        let count = export_csv(&[card], &csv_path).unwrap();
        assert_eq!(count, 1);

        let bytes = std::fs::read(&csv_path).unwrap();
        assert!(
            bytes.starts_with(&[0xEF, 0xBB, 0xBF]),
            "must start with UTF-8 BOM"
        );
        let text = String::from_utf8(bytes[3..].to_vec()).unwrap();
        assert!(text.contains("\"태평양, 파트너스\""));
        assert!(text.contains("\"변호사 \"\"Partner\"\"\""));
        assert!(text.contains("VIP 미팅"));
    }

    #[test]
    fn vcard_exports_valid_3_0_fields() {
        let tmp = TempDir::new().unwrap();
        let vcf_path = tmp.path().join("cards.vcf");

        let mut card = BusinessCard::new(ContactProfile {
            name: "김지민".into(),
            company: "베리덱스".into(),
            department: "전략본부".into(),
            title: "대표이사".into(),
            mobiles: vec!["010-9999-8888".into()],
            emails: vec!["jm@veridex.kr".into()],
            ..Default::default()
        });
        card.add_memo(MemoFieldTag::General, "소개로 알게 됨", true, "pc-windows");

        let count = export_vcard(&[card], &vcf_path).unwrap();
        assert_eq!(count, 1);
        let text = std::fs::read_to_string(&vcf_path).unwrap();
        assert!(text.contains("BEGIN:VCARD\r\nVERSION:3.0\r\n"));
        assert!(text.contains("FN:김지민\r\n"));
        assert!(text.contains("ORG:베리덱스;전략본부\r\n"));
        assert!(text.contains("TEL;TYPE=CELL:010-9999-8888\r\n"));
        assert!(text.contains("EMAIL;TYPE=WORK:jm@veridex.kr\r\n"));
        assert!(text.contains("NOTE:[중요] [일반] 소개로 알게 됨\r\n"));
        assert!(text.ends_with("END:VCARD\r\n"));
    }

    #[test]
    fn csv_and_vcard_include_expanded_fields() {
        let tmp = TempDir::new().unwrap();
        let csv_path = tmp.path().join("expanded.csv");
        let vcf_path = tmp.path().join("expanded.vcf");
        let card = BusinessCard::new(ContactProfile {
            name: "홍길동".into(),
            name_hanja: "洪吉童".into(),
            credentials: vec!["공학박사".into()],
            company: "샘플연구소".into(),
            secondary_affiliations: vec!["한국협회 자문위원".into()],
            direct_phones: vec!["02-111-2222".into()],
            postal_code: "06234".into(),
            addresses: vec!["서울시 강남구 테헤란로 1".into()],
            sns_links: vec!["https://instagram.com/sample".into()],
            business_areas: vec!["데이터 분석".into()],
            career_history: vec!["(전) OO팀장".into()],
            certifications: vec!["ISO 9001".into()],
            slogan: "신뢰와 혁신".into(),
            ..Default::default()
        });
        export_csv(std::slice::from_ref(&card), &csv_path).unwrap();
        let csv_text = std::fs::read_to_string(&csv_path).unwrap();
        for needle in [
            "한자성명",
            "학위/자격",
            "겸임소속",
            "직통전화",
            "우편번호",
            "洪吉童",
            "공학박사",
            "02-111-2222",
            "06234",
            "ISO 9001",
            "신뢰와 혁신",
        ] {
            assert!(csv_text.contains(needle), "CSV missing {needle}");
        }

        export_vcard(&[card], &vcf_path).unwrap();
        let vcf_text = std::fs::read_to_string(&vcf_path).unwrap();
        assert!(vcf_text.contains("TEL;TYPE=WORK,VOICE:02-111-2222\r\n"));
        assert!(vcf_text.contains("ADR;TYPE=WORK:;;서울시 강남구 테헤란로 1;;;06234;\r\n"));
        assert!(vcf_text.contains("X-SNS:https://instagram.com/sample\r\n"));
        assert!(vcf_text.contains("학위/자격: 공학박사"));
    }

    #[test]
    fn backup_zip_roundtrip_preserves_cards_memos_and_binary_assets() {
        let src_dir = TempDir::new().unwrap();
        let dst_dir = TempDir::new().unwrap();
        let zip_path = src_dir.path().join("backup.zip");

        let mut src_repo = LocalRepository::open(src_dir.path()).unwrap();
        let mut card = BusinessCard::new(ContactProfile {
            name: "박서준".into(),
            company: "한결자산운용".into(),
            ..Default::default()
        });
        card.assets.logo = Some("logo.png".into());
        card.assets.background = Some("background.png".into());
        let id = card.id.clone();
        card.add_memo(
            MemoFieldTag::Meeting,
            "연말 리밸런싱 논의",
            true,
            "pc-windows",
        );

        src_repo.save_asset(&id, "logo.png", b"LOGO-BIN").unwrap();
        src_repo
            .save_asset(&id, "background.png", b"BG-BIN-123")
            .unwrap();
        src_repo.upsert_card(&card, true).unwrap();

        let backed_up = export_backup_zip(&src_repo, &zip_path).unwrap();
        assert_eq!(backed_up, 1);

        let mut dst_repo = LocalRepository::open(dst_dir.path()).unwrap();
        let report = restore_backup_zip(&mut dst_repo, &zip_path).unwrap();
        assert_eq!(report.imported, 1);
        assert_eq!(report.merged, 0);
        assert_eq!(report.assets_restored, 2);

        let restored = dst_repo.get_card(&id).unwrap().unwrap();
        assert_eq!(restored.profile.name, "박서준");
        assert_eq!(restored.important_memo_count(), 1);
        assert_eq!(
            dst_repo
                .assets()
                .read_asset_bytes(&id, "logo.png")
                .unwrap()
                .as_deref(),
            Some(&b"LOGO-BIN"[..])
        );
        assert_eq!(
            dst_repo
                .assets()
                .read_asset_bytes(&id, "background.png")
                .unwrap()
                .as_deref(),
            Some(&b"BG-BIN-123"[..])
        );
        assert_eq!(dst_repo.dirty_card_count().unwrap(), 1);
    }

    #[test]
    fn printable_html_escapes_markup_embeds_assets_and_marks_important_memos() {
        let dir = TempDir::new().unwrap();
        let mut repo = LocalRepository::open(dir.path()).unwrap();
        let mut card = BusinessCard::new(ContactProfile {
            name: "홍길동 <script>alert(1)</script>".into(),
            company: "베리덱스 & 파트너스".into(),
            department: "전략실".into(),
            title: "실장".into(),
            direct_phones: vec!["02-123-4568".into()],
            postal_code: "06234".into(),
            ..Default::default()
        });
        card.assets.original_front = Some("original.png".into());
        card.add_memo(MemoFieldTag::Meeting, "핵심 계약 확인", true, "pc-windows");
        repo.save_asset(&card.id, "original.png", b"FAKEPNG")
            .unwrap();
        repo.upsert_card(&card, true).unwrap();

        let html_print = render_printable_card_html(&repo, &card, true);
        assert!(!html_print.contains("<script>alert(1)</script>"));
        assert!(html_print.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
        assert!(html_print.contains("베리덱스 &amp; 파트너스"));
        assert!(html_print.contains("data:image/png;base64,"));
        assert!(html_print.contains("02-123-4568"));
        assert!(html_print.contains("06234"));
        assert!(html_print.contains("memo important"));
        assert!(html_print.contains("window.print()"));

        let html_static = render_printable_card_html(&repo, &card, false);
        assert!(!html_static.contains("addEventListener('load'"));

        let out = dir.path().join("card.html");
        export_printable_card_html(&repo, &card, &out, false).unwrap();
        assert!(std::fs::metadata(&out).unwrap().len() > 200);
    }
}
