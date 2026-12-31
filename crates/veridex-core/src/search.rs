//! Korean Hangul Choseong decomposition and phone digit search normalization.

use crate::model::BusinessCard;

const CHOSEONG: [char; 19] = [
    'ㄱ', 'ㄲ', 'ㄴ', 'ㄷ', 'ㄸ', 'ㄹ', 'ㅁ', 'ㅂ', 'ㅃ', 'ㅅ', 'ㅆ', 'ㅇ', 'ㅈ', 'ㅉ', 'ㅊ', 'ㅋ',
    'ㅌ', 'ㅍ', 'ㅎ',
];

/// Converts Hangul syllables (`가`..=`힣`) to their leading Choseong jamo,
/// keeping spaces and ASCII characters lowercased for mixed matching.
pub fn extract_choseong(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        let code = ch as u32;
        if (0xAC00..=0xD7A3).contains(&code) {
            let idx = ((code - 0xAC00) / (21 * 28)) as usize;
            if let Some(&cho) = CHOSEONG.get(idx) {
                out.push(cho);
            }
        } else if is_choseong_jamo(ch) {
            out.push(ch);
        } else if ch.is_alphanumeric() {
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
        } else if ch.is_whitespace() {
            out.push(' ');
        }
    }
    out
}

/// Returns `true` if `ch` is one of the 19 Korean Choseong compatibility jamo.
pub fn is_choseong_jamo(ch: char) -> bool {
    CHOSEONG.contains(&ch)
}

/// Returns `true` when every non-whitespace character in `query` is a Hangul Choseong jamo.
pub fn is_choseong_query(query: &str) -> bool {
    let mut has_any = false;
    for ch in query.chars() {
        if ch.is_whitespace() {
            continue;
        }
        if !is_choseong_jamo(ch) {
            return false;
        }
        has_any = true;
    }
    has_any
}

/// Strips non-ASCII-digit characters from phone numbers for normalized lookup.
pub fn normalize_phone_digits(raw: &str) -> String {
    raw.chars().filter(|c| c.is_ascii_digit()).collect()
}

/// Produces a searchable compact Choseong blob covering key card identity fields and memos.
pub fn card_choseong_blob(card: &BusinessCard) -> String {
    let p = &card.profile;
    let mut parts = vec![
        extract_choseong(&p.name),
        extract_choseong(&p.company),
        extract_choseong(&p.department),
        extract_choseong(&p.title),
        extract_choseong(&p.slogan),
    ];
    for item in p
        .credentials
        .iter()
        .chain(p.secondary_affiliations.iter())
        .chain(p.business_areas.iter())
        .chain(p.career_history.iter())
        .chain(p.certifications.iter())
    {
        parts.push(extract_choseong(item));
    }
    for memo in card.active_memos() {
        parts.push(extract_choseong(&memo.content));
    }
    parts.join(" ")
}

/// Produces a space-separated string of all normalized phone digits across mobiles, phones, direct phones, and faxes.
pub fn card_phone_digits_blob(card: &BusinessCard) -> String {
    let p = &card.profile;
    let fp = p.foreign_profile.as_ref();
    p.mobiles
        .iter()
        .chain(p.phones.iter())
        .chain(p.direct_phones.iter())
        .chain(p.faxes.iter())
        .chain(fp.into_iter().flat_map(|f| {
            f.mobiles
                .iter()
                .chain(f.phones.iter())
                .chain(f.direct_phones.iter())
                .chain(f.faxes.iter())
        }))
        .map(|s| normalize_phone_digits(s))
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ContactProfile, MemoFieldTag};

    #[test]
    fn decomposes_hangul_to_choseong_accurately() {
        assert_eq!(extract_choseong("홍길동"), "ㅎㄱㄷ");
        assert_eq!(extract_choseong("(주)테크노베이션"), "ㅈㅌㅋㄴㅂㅇㅅ");
        assert_eq!(extract_choseong("AI솔루션본부"), "aiㅅㄹㅅㅂㅂ");
    }

    #[test]
    fn detects_choseong_only_queries() {
        assert!(is_choseong_query("ㅎㄱㄷ"));
        assert!(is_choseong_query("ㅌㅋㄴ"));
        assert!(!is_choseong_query("홍길동"));
        assert!(!is_choseong_query("ㅎㄱ동"));
        assert!(!is_choseong_query("   "));
    }

    #[test]
    fn normalizes_phone_numbers_and_builds_card_blobs() {
        assert_eq!(normalize_phone_digits("+82 10-1234-5678"), "821012345678");
        let mut card = BusinessCard::new(ContactProfile {
            name: "홍길동".into(),
            company: "테크노베이션".into(),
            mobiles: vec!["010-1234-5678".into()],
            phones: vec!["02-987-6543".into()],
            ..Default::default()
        });
        card.add_memo(MemoFieldTag::Meeting, "전략 미팅", false, "pc-windows");
        let cho = card_choseong_blob(&card);
        assert!(cho.contains("ㅎㄱㄷ"));
        assert!(cho.contains("ㅌㅋㄴㅂㅇㅅ"));
        assert!(cho.contains("ㅈㄹ ㅁㅌ"));
        let dig = card_phone_digits_blob(&card);
        assert!(dig.contains("01012345678"));
        assert!(dig.contains("029876543"));
    }
}
