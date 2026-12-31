//! Data portability helpers: UTF-8 BOM CSV, vCard 3.0 (`.vcf`), and full `.zip` backup/restore.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::Path;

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
}
