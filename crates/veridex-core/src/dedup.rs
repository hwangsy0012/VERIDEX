//! Duplicate business card detection and non-destructive merge helpers.

use std::collections::BTreeSet;

use crate::model::{BusinessCard, CardMemo};
use crate::search::normalize_phone_digits;

/// Summary of an existing card that likely duplicates a newly entered card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplicateMatch {
    pub existing_card_id: String,
    pub existing_name: String,
    pub existing_company: String,
    pub reasons_ko: Vec<String>,
}

/// Finds existing active cards matching `candidate` by phone digits (>= 8),
/// email (case-insensitive), or exact trimmed name + company.
pub fn find_duplicates(candidate: &BusinessCard, existing: &[BusinessCard]) -> Vec<DuplicateMatch> {
    let cand_phones: BTreeSet<String> = candidate
        .profile
        .mobiles
        .iter()
        .chain(candidate.profile.phones.iter())
        .chain(candidate.profile.direct_phones.iter())
        .map(|s| normalize_phone_digits(s))
        .filter(|d| d.len() >= 8)
        .collect();

    let cand_emails: BTreeSet<String> = candidate
        .profile
        .emails
        .iter()
        .map(|e| e.trim().to_lowercase())
        .filter(|e| !e.is_empty())
        .collect();

    let cand_name = candidate.profile.name.trim().to_lowercase();
    let cand_company = candidate.profile.company.trim().to_lowercase();

    let mut matches = Vec::new();
    for card in existing {
        if card.is_deleted || card.id == candidate.id {
            continue;
        }
        let mut reasons = Vec::new();

        // 1. Phone digit match (>= 8 digits)
        for phone in card
            .profile
            .mobiles
            .iter()
            .chain(card.profile.phones.iter())
            .chain(card.profile.direct_phones.iter())
        {
            let digits = normalize_phone_digits(phone);
            if digits.len() >= 8 && cand_phones.contains(&digits) {
                reasons.push(format!("동일 전화번호 ({})", phone.trim()));
                break;
            }
        }

        // 2. Email match
        for email in &card.profile.emails {
            let norm = email.trim().to_lowercase();
            if !norm.is_empty() && cand_emails.contains(&norm) {
                reasons.push(format!("동일 이메일 ({})", email.trim()));
                break;
            }
        }

        // 3. Exact name + company match
        let ex_name = card.profile.name.trim().to_lowercase();
        let ex_company = card.profile.company.trim().to_lowercase();
        if !cand_name.is_empty()
            && !cand_company.is_empty()
            && cand_name == ex_name
            && cand_company == ex_company
        {
            reasons.push("동일 성명 및 회사명".to_string());
        }

        if !reasons.is_empty() {
            matches.push(DuplicateMatch {
                existing_card_id: card.id.clone(),
                existing_name: card.profile.name.clone(),
                existing_company: card.profile.company.clone(),
                reasons_ko: reasons,
            });
        }
    }
    matches
}

/// Non-destructively merges `incoming` into `existing`, keeping `existing.id`,
/// filling blank fields, deduplicating multi-value contacts, and preserving all memos.
pub fn merge_duplicate_into(
    existing: &BusinessCard,
    incoming: &BusinessCard,
    device: &str,
) -> BusinessCard {
    let mut merged = existing.clone();
    let ep = &mut merged.profile;
    let ip = &incoming.profile;

    if ep.name.trim().is_empty() && !ip.name.trim().is_empty() {
        ep.name = ip.name.clone();
    }
    if ep.name_hanja.trim().is_empty() && !ip.name_hanja.trim().is_empty() {
        ep.name_hanja = ip.name_hanja.clone();
    }
    if ep.name_sub.trim().is_empty() && !ip.name_sub.trim().is_empty() {
        ep.name_sub = ip.name_sub.clone();
    }
    if ep.company.trim().is_empty() && !ip.company.trim().is_empty() {
        ep.company = ip.company.clone();
    }
    if ep.company_sub.trim().is_empty() && !ip.company_sub.trim().is_empty() {
        ep.company_sub = ip.company_sub.clone();
    }
    if ep.department.trim().is_empty() && !ip.department.trim().is_empty() {
        ep.department = ip.department.clone();
    }
    if ep.title.trim().is_empty() && !ip.title.trim().is_empty() {
        ep.title = ip.title.clone();
    }
    if ep.postal_code.trim().is_empty() && !ip.postal_code.trim().is_empty() {
        ep.postal_code = ip.postal_code.clone();
    }
    if ep.slogan.trim().is_empty() && !ip.slogan.trim().is_empty() {
        ep.slogan = ip.slogan.clone();
    }
    if ep.raw_ocr_text.trim().is_empty() && !ip.raw_ocr_text.trim().is_empty() {
        ep.raw_ocr_text = ip.raw_ocr_text.clone();
    }
    if ep.foreign_profile.as_ref().is_none_or(|f| f.is_empty()) {
        if let Some(ref incoming_fp) = ip.foreign_profile {
            if !incoming_fp.is_empty() {
                ep.foreign_profile = Some(incoming_fp.clone());
            }
        }
    }

    append_unique_strings(&mut ep.credentials, &ip.credentials, false);
    append_unique_strings(
        &mut ep.secondary_affiliations,
        &ip.secondary_affiliations,
        false,
    );
    append_unique_strings(&mut ep.mobiles, &ip.mobiles, true);
    append_unique_strings(&mut ep.phones, &ip.phones, true);
    append_unique_strings(&mut ep.direct_phones, &ip.direct_phones, true);
    append_unique_strings(&mut ep.faxes, &ip.faxes, true);
    append_unique_strings(&mut ep.emails, &ip.emails, false);
    append_unique_strings(&mut ep.addresses, &ip.addresses, false);
    append_unique_strings(&mut ep.websites, &ip.websites, false);
    append_unique_strings(&mut ep.sns_links, &ip.sns_links, false);
    append_unique_strings(&mut ep.business_areas, &ip.business_areas, false);
    append_unique_strings(&mut ep.career_history, &ip.career_history, false);
    append_unique_strings(&mut ep.certifications, &ip.certifications, false);

    for extra in &ip.extra_fields {
        let exists = ep.extra_fields.iter().any(|e| {
            e.label.trim().eq_ignore_ascii_case(extra.label.trim())
                && e.value.trim().eq_ignore_ascii_case(extra.value.trim())
        });
        if !exists {
            ep.extra_fields.push(extra.clone());
        }
    }

    // Preserve all memos from both cards
    let mut existing_ids: BTreeSet<String> = merged.memos.iter().map(|m| m.id.clone()).collect();
    for memo in &incoming.memos {
        if existing_ids.insert(memo.id.clone()) {
            merged.memos.push(memo.clone());
        } else if let Some(target) = merged.memos.iter_mut().find(|m| m.id == memo.id) {
            merge_single_memo(target, memo);
        }
    }

    // Fill missing assets without clobbering existing ones
    if merged.assets.original_front.is_none() {
        merged.assets.original_front = incoming.assets.original_front.clone();
    }
    if merged.assets.original_back.is_none() {
        merged.assets.original_back = incoming.assets.original_back.clone();
    }
    if merged.assets.logo.is_none() {
        merged.assets.logo = incoming.assets.logo.clone();
    }
    if merged.assets.portrait.is_none() {
        merged.assets.portrait = incoming.assets.portrait.clone();
    }
    if merged.assets.background.is_none() {
        merged.assets.background = incoming.assets.background.clone();
    }

    merged.touch(device);
    merged
}

fn append_unique_strings(target: &mut Vec<String>, incoming: &[String], phone_norm: bool) {
    for val in incoming {
        let trimmed = val.trim();
        if trimmed.is_empty() {
            continue;
        }
        let dup = target.iter().any(|cur| {
            if phone_norm {
                let d1 = normalize_phone_digits(cur);
                let d2 = normalize_phone_digits(trimmed);
                (!d1.is_empty() && d1 == d2) || cur.trim() == trimmed
            } else {
                cur.trim().eq_ignore_ascii_case(trimmed)
            }
        });
        if !dup {
            target.push(trimmed.to_string());
        }
    }
}

fn merge_single_memo(target: &mut CardMemo, other: &CardMemo) {
    if other.updated_at > target.updated_at {
        *target = other.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ContactProfile, MemoFieldTag};

    #[test]
    fn detects_duplicates_by_phone_email_and_name_company() {
        let existing = vec![
            BusinessCard::new(ContactProfile {
                name: "이수민".into(),
                company: "에이스컨설팅".into(),
                mobiles: vec!["010-2222-3333".into()],
                emails: vec!["sm.lee@ace.co.kr".into()],
                ..Default::default()
            }),
            BusinessCard::new(ContactProfile {
                name: "박도현".into(),
                company: "넥스트랩".into(),
                ..Default::default()
            }),
        ];

        // Match by normalized phone digits
        let c1 = BusinessCard::new(ContactProfile {
            name: "이수민(영문)".into(),
            mobiles: vec!["01022223333".into()],
            ..Default::default()
        });
        assert_eq!(find_duplicates(&c1, &existing).len(), 1);

        // Match by case-insensitive email
        let c2 = BusinessCard::new(ContactProfile {
            emails: vec!["SM.LEE@ACE.CO.KR".into()],
            ..Default::default()
        });
        assert_eq!(find_duplicates(&c2, &existing).len(), 1);

        // Match by name + company
        let c3 = BusinessCard::new(ContactProfile {
            name: "박도현".into(),
            company: "넥스트랩".into(),
            ..Default::default()
        });
        assert_eq!(find_duplicates(&c3, &existing).len(), 1);

        // Non-match
        let c4 = BusinessCard::new(ContactProfile {
            name: "최영진".into(),
            company: "다른회사".into(),
            mobiles: vec!["010-7777-8888".into()],
            ..Default::default()
        });
        assert!(find_duplicates(&c4, &existing).is_empty());
    }

    #[test]
    fn merge_duplicate_preserves_existing_id_and_appends_unique_values() {
        let mut existing = BusinessCard::new(ContactProfile {
            name: "정민서".into(),
            company: "하나법률".into(),
            mobiles: vec!["010-1111-2222".into()],
            emails: vec!["ms@hana.kr".into()],
            ..Default::default()
        });
        existing.add_memo(MemoFieldTag::Meeting, "기존 미팅 메모", true, "pc-windows");

        let mut incoming = BusinessCard::new(ContactProfile {
            name: "정민서".into(),
            company: "하나법률".into(),
            department: "M&A팀".into(),
            title: "변호사".into(),
            mobiles: vec!["01011112222".into(), "010-3333-4444".into()],
            emails: vec!["MS@HANA.KR".into(), "partner@hana.kr".into()],
            ..Default::default()
        });
        incoming.add_memo(MemoFieldTag::General, "추가 메모", false, "pc-windows");

        let merged = merge_duplicate_into(&existing, &incoming, "pc-windows");
        assert_eq!(merged.id, existing.id);
        assert_eq!(merged.profile.department, "M&A팀");
        assert_eq!(merged.profile.title, "변호사");
        assert_eq!(merged.profile.mobiles.len(), 2);
        assert_eq!(merged.profile.emails.len(), 2);
        assert_eq!(merged.memos.len(), 2);
        assert_eq!(merged.important_memo_count(), 1);
    }
}
