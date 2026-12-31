//! Smart Korean & English business card text field parser.
//!
//! Converts OCR lines (with optional bounding box heights for prominence scoring)
//! into a structured `ContactProfile` without external regex dependencies.

use veridex_core::ContactProfile;

use crate::ocr::OcrLine;

const KO_COMPANY_MARKERS: &[&str] = &[
    "(주)",
    "주식회사",
    "㈜",
    "법무법인",
    "회계법인",
    "세무법인",
    "특허법인",
    "유한회사",
    "노무법인",
    "컨설팅",
    "스튜디오",
    "엔터프라이즈",
    "네트웍스",
    "바이오",
    "테크",
];

const EN_COMPANY_MARKERS: &[&str] = &[
    "inc.",
    "inc",
    "corp.",
    "corporation",
    "ltd.",
    "co., ltd",
    "llc",
    "llp",
    "group",
    "studio",
    "partners",
    "institute",
    "university",
    "law",
    "holdings",
    "solutions",
];

const KO_TITLES: &[&str] = &[
    "대표이사",
    "대표변호사",
    "공동대표",
    "대표",
    "부회장",
    "회장",
    "사장",
    "부사장",
    "전무이사",
    "전무",
    "상무이사",
    "상무",
    "이사",
    "본부장",
    "센터장",
    "실장",
    "팀장",
    "파트장",
    "수석연구원",
    "책임연구원",
    "선임연구원",
    "연구원",
    "수석",
    "책임",
    "선임",
    "부장",
    "차장",
    "과장",
    "대리",
    "주임",
    "사원",
    "파트너",
    "공인회계사",
    "회계사",
    "세무사",
    "변리사",
    "변호사",
    "노무사",
    "교수",
    "원장",
    "아트디렉터",
    "디렉터",
    "매니저",
    "엔지니어",
    "컨설턴트",
    "이사장",
];

const EN_TITLES: &[&str] = &[
    "ceo",
    "cto",
    "cfo",
    "coo",
    "cmo",
    "managing partner",
    "senior partner",
    "partner",
    "president",
    "vice president",
    "executive director",
    "managing director",
    "art director",
    "director",
    "vp",
    "head of",
    "principal",
    "senior manager",
    "manager",
    "team lead",
    "lead",
    "senior engineer",
    "software engineer",
    "engineer",
    "researcher",
    "attorney",
    "counsel",
    "cpa",
    "professor",
    "consultant",
    "architect",
    "designer",
];

const KO_DEPT_SUFFIXES: &[&str] = &[
    "본부",
    "부문",
    "사업부",
    "그룹",
    "팀",
    "실",
    "센터",
    "연구소",
    "랩",
    "부",
    "과",
];

const EN_DEPT_MARKERS: &[&str] = &[
    "division",
    "department",
    "dept.",
    "dept",
    "team",
    "lab",
    "center",
    "group",
    "office",
    "practice",
];

/// Parses OCR lines (with layout height hints) into a structured `ContactProfile`.
pub fn parse_ocr_lines(lines: &[OcrLine]) -> ContactProfile {
    let mut profile = ContactProfile {
        raw_ocr_text: lines
            .iter()
            .map(|l| l.text.trim())
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
        ..Default::default()
    };

    let mut remaining: Vec<(String, f32)> = Vec::new();

    // Pass 1: Extract structured contact channels (emails, websites, phones, faxes, addresses)
    for line in lines {
        let trimmed = line.text.trim();
        if trimmed.is_empty() {
            continue;
        }
        let h = line.rect.h;
        let mut consumed = false;

        // Extract emails embedded anywhere in the line
        for token in split_contact_tokens(trimmed) {
            let cleaned = strip_contact_label(&token);
            if is_email(&cleaned) {
                push_unique(&mut profile.emails, cleaned);
                consumed = true;
            }
        }

        // Extract phone / fax / mobile numbers
        let extracted_nums = extract_labeled_numbers(trimmed);
        if !extracted_nums.is_empty() {
            for (kind, num) in extracted_nums {
                match kind {
                    NumberKind::Mobile => push_unique(&mut profile.mobiles, num),
                    NumberKind::Fax => push_unique(&mut profile.faxes, num),
                    NumberKind::Phone => push_unique(&mut profile.phones, num),
                }
            }
            consumed = true;
        }

        // Extract websites
        if !consumed || trimmed.to_lowercase().contains("www.") || trimmed.contains("://") {
            for token in split_contact_tokens(trimmed) {
                let cleaned = strip_contact_label(&token);
                if !is_email(&cleaned) && is_website(&cleaned) {
                    push_unique(&mut profile.websites, normalize_website(&cleaned));
                    consumed = true;
                }
            }
        }

        // Extract addresses
        if is_address_line(trimmed) {
            let addr = strip_address_label(trimmed);
            push_unique(&mut profile.addresses, addr);
            continue;
        }

        if !consumed {
            remaining.push((trimmed.to_string(), h));
        }
    }

    // Pass 2: Extract company, department, title, and name candidates
    let mut name_candidates: Vec<(String, f32, bool)> = Vec::new();
    let mut unmatched_latin_names: Vec<String> = Vec::new();

    for (text, h) in &remaining {
        let lower = text.to_lowercase();

        if looks_like_company(text, &lower) {
            if profile.company.is_empty() && has_hangul(text) {
                profile.company = text.clone();
                continue;
            } else if profile.company_sub.is_empty() && !has_hangul(text) {
                profile.company_sub = text.clone();
                continue;
            } else if profile.company.is_empty() {
                profile.company = text.clone();
                continue;
            }
        }

        // Split combined "부서 / 직책" or "부서 직책" lines
        if let Some((dept, title)) = try_split_dept_and_title(text) {
            if profile.department.is_empty() && !dept.is_empty() {
                profile.department = dept;
            }
            if profile.title.is_empty() && !title.is_empty() {
                profile.title = title;
            }
            continue;
        }

        // Handle "홍길동 | 수석연구원" or "홍길동 수석연구원"
        if let Some((n, t)) = try_split_name_and_title(text) {
            if profile.title.is_empty() && !t.is_empty() {
                profile.title = t;
            }
            name_candidates.push((n, *h + 0.05, true));
            continue;
        }

        if looks_like_title(text, &lower) {
            if profile.title.is_empty() {
                profile.title = text.clone();
            } else if profile.department.is_empty() {
                profile.department = text.clone();
            }
            continue;
        }

        if looks_like_department(text, &lower) {
            if profile.department.is_empty() {
                profile.department = text.clone();
            }
            continue;
        }

        if let Some(norm_ko_name) = normalize_korean_person_name(text) {
            name_candidates.push((norm_ko_name, *h, true));
        } else if looks_like_latin_person_name(text) {
            unmatched_latin_names.push(text.clone());
        } else if profile.company.is_empty() && text.len() <= 40 {
            // Secondary fallback for company names without explicit suffix
            if has_hangul(text) && !text.chars().all(|c| c.is_ascii_digit()) {
                profile.company = text.clone();
            }
        }
    }

    // Choose best Korean name candidate (prefers largest bbox height)
    if !name_candidates.is_empty() {
        name_candidates.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        profile.name = name_candidates.remove(0).0;
    }

    // Pair English sub-name or promote to primary if no Hangul name was found
    if let Some(en_name) = unmatched_latin_names.into_iter().next() {
        if profile.name.is_empty() {
            profile.name = en_name;
        } else if profile.name_sub.is_empty() {
            profile.name_sub = en_name;
        }
    }

    // If only company_sub was populated, promote it to company
    if profile.company.is_empty() && !profile.company_sub.is_empty() {
        profile.company = std::mem::take(&mut profile.company_sub);
    }

    profile
}

/// Convenience helper parsing raw newline-delimited text without bounding box heights.
pub fn parse_raw_text(raw: &str) -> ContactProfile {
    let lines: Vec<OcrLine> = raw
        .lines()
        .map(|l| OcrLine {
            text: l.to_string(),
            rect: Default::default(),
            words: Vec::new(),
        })
        .collect();
    parse_ocr_lines(&lines)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NumberKind {
    Mobile,
    Phone,
    Fax,
}

fn extract_labeled_numbers(line: &str) -> Vec<(NumberKind, String)> {
    let mut out = Vec::new();
    let lower = line.to_lowercase();

    // Split multiple numbers on a single line separated by `/`, `|`, `,`, `;`
    let segments: Vec<&str> = if line.contains('|') || line.contains('/') || line.contains(';') {
        line.split(['|', '/', ';']).collect()
    } else {
        vec![line]
    };

    for seg in &segments {
        let seg_lower = seg.trim().to_lowercase();
        let kind_hint = if seg_lower.contains("fax")
            || seg_lower.starts_with('f')
                && seg_lower
                    .chars()
                    .nth(1)
                    .is_some_and(|c| c == '.' || c == ':' || c == ' ')
            || seg.contains("팩스")
        {
            Some(NumberKind::Fax)
        } else if seg_lower.contains("mobile")
            || seg_lower.contains("h.p")
            || seg_lower.contains("hp")
            || seg_lower.contains("c.p")
            || seg_lower.starts_with('m')
                && seg_lower
                    .chars()
                    .nth(1)
                    .is_some_and(|c| c == '.' || c == ':' || c == ' ')
            || seg.contains("휴대")
            || seg.contains("핸드폰")
        {
            Some(NumberKind::Mobile)
        } else if seg_lower.contains("tel")
            || seg_lower.starts_with('t')
                && seg_lower
                    .chars()
                    .nth(1)
                    .is_some_and(|c| c == '.' || c == ':' || c == ' ')
            || seg.contains("전화")
        {
            Some(NumberKind::Phone)
        } else if lower.contains("fax") && segments.len() == 1 {
            Some(NumberKind::Fax)
        } else {
            None
        };

        if let Some(num) = extract_phone_number(seg) {
            let kind = match kind_hint {
                Some(k) => k,
                None => classify_phone_number(&num),
            };
            out.push((kind, num));
        }
    }
    out
}

fn extract_phone_number(seg: &str) -> Option<String> {
    let mut best = String::new();
    let mut cur = String::new();

    for ch in seg.chars() {
        if ch.is_ascii_digit() || matches!(ch, '+' | '-' | '.' | '(' | ')' | ' ') {
            cur.push(ch);
        } else {
            let digits = cur.chars().filter(|c| c.is_ascii_digit()).count();
            if digits >= 7 && digits > best.chars().filter(|c| c.is_ascii_digit()).count() {
                best = cur.clone();
            }
            cur.clear();
        }
    }
    let digits = cur.chars().filter(|c| c.is_ascii_digit()).count();
    if digits >= 7 && digits > best.chars().filter(|c| c.is_ascii_digit()).count() {
        best = cur;
    }

    let trimmed = best
        .trim()
        .trim_matches(|c| c == '-' || c == '.' || c == ' ');
    let digit_count = trimmed.chars().filter(|c| c.is_ascii_digit()).count();
    if !(7..=15).contains(&digit_count) {
        return None;
    }
    // Reject Korean postal-code + street numbers mistakenly caught as phones
    if seg.contains('로') || seg.contains('길') || seg.contains('구') {
        if !trimmed.starts_with("010")
            && !trimmed.starts_with("02")
            && !trimmed.starts_with("+82")
            && !trimmed.contains('-')
        {
            return None;
        }
        // Only allow real Korean area code patterns on address-like lines
        let d: String = trimmed.chars().filter(|c| c.is_ascii_digit()).collect();
        if !d.starts_with("010")
            && !d.starts_with("02")
            && !d.starts_with("82")
            && !d.starts_with("070")
        {
            return None;
        }
    }
    // Clean whitespace and dots into crisp hyphens for readability
    let normalized = trimmed
        .replace('.', "-")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-");
    let normalized = normalized.replace("--", "-");
    Some(normalized)
}

fn classify_phone_number(num: &str) -> NumberKind {
    let digits: String = num.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.starts_with("010")
        || digits.starts_with("011")
        || digits.starts_with("016")
        || digits.starts_with("017")
        || digits.starts_with("018")
        || digits.starts_with("019")
        || digits.starts_with("8210")
    {
        NumberKind::Mobile
    } else {
        NumberKind::Phone
    }
}

fn split_contact_tokens(line: &str) -> Vec<String> {
    line.split([' ', '\t', '|', ',', ';'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}

fn strip_contact_label(token: &str) -> String {
    let mut s = token.trim();
    for prefix in [
        "E-mail:",
        "Email:",
        "E-MAIL:",
        "EMAIL:",
        "e-mail:",
        "email:",
        "E:",
        "E.",
        "M:",
        "W:",
        "Web:",
        "WEB:",
        "URL:",
        "url:",
        "홈페이지:",
    ] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest.trim();
        }
    }
    s.trim_matches(|c| c == ',' || c == ';' || c == '|' || c == '(' || c == ')')
        .to_string()
}

fn is_email(token: &str) -> bool {
    if let Some((local, domain)) = token.split_once('@') {
        !local.is_empty()
            && domain.contains('.')
            && !domain.starts_with('.')
            && !domain.ends_with('.')
            && !token.contains(' ')
            && domain.is_ascii()
    } else {
        false
    }
}

fn is_website(token: &str) -> bool {
    let lower = token.to_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("www.") {
        return lower.contains('.');
    }
    for tld in [
        ".co.kr", ".or.kr", ".kr", ".com", ".net", ".io", ".ai", ".law", ".org",
    ] {
        if lower.ends_with(tld) && token.len() > tld.len() + 2 && token.is_ascii() {
            return true;
        }
    }
    false
}

fn normalize_website(raw: &str) -> String {
    if raw.starts_with("http://") || raw.starts_with("https://") {
        raw.to_string()
    } else {
        format!("https://{raw}")
    }
}

fn is_address_line(line: &str) -> bool {
    let ko_markers = [
        "서울",
        "부산",
        "대구",
        "인천",
        "광주",
        "대전",
        "울산",
        "세종",
        "경기",
        "강원",
        "충북",
        "충남",
        "전북",
        "전남",
        "경북",
        "경남",
        "제주",
        "특별시",
        "광역시",
        "테헤란로",
    ];
    let has_ko_city = ko_markers.iter().any(|m| line.contains(m));
    let has_ko_road =
        line.contains('구') || line.contains('로') || line.contains('길') || line.contains('동');
    if has_ko_city && has_ko_road {
        return true;
    }
    let lower = line.to_lowercase();
    let en_markers = [
        "street",
        "st.",
        "avenue",
        "ave.",
        "boulevard",
        "blvd",
        "road",
        "floor",
        "suite",
        "gangnam-gu",
        "seoul",
    ];
    en_markers.iter().filter(|m| lower.contains(**m)).count() >= 2
}

fn strip_address_label(line: &str) -> String {
    let mut s = line.trim();
    for prefix in ["주소:", "주소", "Address:", "Addr:", "ADD:", "A."] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest.trim();
        }
    }
    s.to_string()
}

fn looks_like_company(text: &str, lower: &str) -> bool {
    KO_COMPANY_MARKERS.iter().any(|m| text.contains(m))
        || EN_COMPANY_MARKERS.iter().any(|m| lower.contains(m))
}

fn looks_like_title(text: &str, lower: &str) -> bool {
    if text.len() > 48 {
        return false;
    }
    KO_TITLES.iter().any(|t| text == *t || text.ends_with(t))
        || EN_TITLES
            .iter()
            .any(|t| lower == *t || lower.starts_with(t) || lower.ends_with(t))
}

fn looks_like_department(text: &str, lower: &str) -> bool {
    if text.len() > 40 {
        return false;
    }
    KO_DEPT_SUFFIXES
        .iter()
        .any(|s| text.ends_with(s) && text.chars().count() >= 2)
        || EN_DEPT_MARKERS.iter().any(|m| lower.contains(m))
}

fn try_split_dept_and_title(text: &str) -> Option<(String, String)> {
    for sep in ['/', '|', '·'] {
        if let Some((left, right)) = text.split_once(sep) {
            let l = left.trim();
            let r = right.trim();
            if (looks_like_department(l, &l.to_lowercase())
                || looks_like_title(r, &r.to_lowercase()))
                && !looks_like_person_or_spaced_ko(l)
            {
                return Some((l.to_string(), r.to_string()));
            }
        }
    }
    // Space-separated "AI솔루션본부 수석연구원"
    let parts: Vec<&str> = text.split_whitespace().collect();
    if parts.len() == 2 {
        let (l, r) = (parts[0], parts[1]);
        if looks_like_department(l, &l.to_lowercase()) && looks_like_title(r, &r.to_lowercase()) {
            return Some((l.to_string(), r.to_string()));
        }
    }
    None
}

fn try_split_name_and_title(text: &str) -> Option<(String, String)> {
    for sep in ['|', '/', '·', ','] {
        if let Some((left, right)) = text.split_once(sep) {
            let l = left.trim();
            let r = right.trim();
            if let Some(name) = normalize_korean_person_name(l) {
                if looks_like_title(r, &r.to_lowercase()) {
                    return Some((name, r.to_string()));
                }
            }
        }
    }
    let parts: Vec<&str> = text.split_whitespace().collect();
    if parts.len() >= 2 {
        let last = parts[parts.len() - 1];
        if looks_like_title(last, &last.to_lowercase()) {
            let head = parts[..parts.len() - 1].join(" ");
            if let Some(name) = normalize_korean_person_name(&head) {
                return Some((name, last.to_string()));
            }
        }
    }
    None
}

fn looks_like_person_or_spaced_ko(text: &str) -> bool {
    normalize_korean_person_name(text).is_some()
}

/// Recognizes 2-to-4 syllable Korean names including spaced typesetting (`홍 길 동` → `홍길동`).
fn normalize_korean_person_name(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Exclude titles/departments
    let lower = trimmed.to_lowercase();
    if looks_like_title(trimmed, &lower)
        || looks_like_company(trimmed, &lower)
        || looks_like_department(trimmed, &lower)
    {
        return None;
    }
    let compact: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
    let count = compact.chars().count();
    if (2..=4).contains(&count) && compact.chars().all(is_hangul_syllable) {
        return Some(compact);
    }
    None
}

fn looks_like_latin_person_name(text: &str) -> bool {
    let words: Vec<&str> = text.split_whitespace().collect();
    if !(2..=3).contains(&words.len()) {
        return false;
    }
    let lower = text.to_lowercase();
    if looks_like_company(text, &lower)
        || looks_like_title(text, &lower)
        || looks_like_department(text, &lower)
    {
        return false;
    }
    words.iter().all(|w| {
        let clean = w.trim_matches('-');
        clean.len() >= 2
            && clean.chars().next().is_some_and(|c| c.is_ascii_uppercase())
            && clean.chars().all(|c| c.is_ascii_alphabetic() || c == '-')
    })
}

fn is_hangul_syllable(c: char) -> bool {
    ('\u{AC00}'..='\u{D7A3}').contains(&c)
}

fn has_hangul(text: &str) -> bool {
    text.chars().any(is_hangul_syllable)
}

fn push_unique(list: &mut Vec<String>, item: String) {
    if !item.is_empty()
        && !list
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(&item))
    {
        list.push(item);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::NormRect;

    #[test]
    fn parses_korean_corporate_card() {
        let raw = r#"
(주)테크노베이션
AI솔루션본부 / 수석연구원
홍 길 동
Hong Gil-dong
M. 010-1234-5678
T. 02-987-6543 | F. 02-987-6544
E. gildong@technovation.co.kr
서울특별시 강남구 테헤란로 123, 14층
www.technovation.co.kr
"#;
        let p = parse_raw_text(raw);
        assert_eq!(p.company, "(주)테크노베이션");
        assert_eq!(p.department, "AI솔루션본부");
        assert_eq!(p.title, "수석연구원");
        assert_eq!(p.name, "홍길동");
        assert_eq!(p.name_sub, "Hong Gil-dong");
        assert_eq!(p.mobiles, vec!["010-1234-5678"]);
        assert_eq!(p.phones, vec!["02-987-6543"]);
        assert_eq!(p.faxes, vec!["02-987-6544"]);
        assert_eq!(p.emails, vec!["gildong@technovation.co.kr"]);
        assert_eq!(p.addresses, vec!["서울특별시 강남구 테헤란로 123, 14층"]);
        assert_eq!(p.websites, vec!["https://www.technovation.co.kr"]);
    }

    #[test]
    fn parses_law_firm_card() {
        let raw = r#"
법무법인 세종아크
기업자문그룹 대표변호사
이정우
010-2244-8899
Tel: 02-770-1004
Fax: 02-770-1009
jw.lee@sejongarc.law
서울특별시 종로구 종로 33
"#;
        let p = parse_raw_text(raw);
        assert_eq!(p.company, "법무법인 세종아크");
        assert_eq!(p.department, "기업자문그룹");
        assert_eq!(p.title, "대표변호사");
        assert_eq!(p.name, "이정우");
        assert_eq!(p.emails, vec!["jw.lee@sejongarc.law"]);
    }

    #[test]
    fn parses_english_global_executive_card() {
        let raw = r#"
VERIDEX Global Inc.
Michael Carter
Managing Partner
+82 10 5555 8888
m.carter@veridex.ai
https://veridex.ai
123 Teheran-ro, Gangnam-gu, Seoul
"#;
        let p = parse_raw_text(raw);
        assert_eq!(p.company, "VERIDEX Global Inc.");
        assert_eq!(p.name, "Michael Carter");
        assert_eq!(p.title, "Managing Partner");
        assert_eq!(p.mobiles, vec!["+82-10-5555-8888"]);
        assert_eq!(p.emails, vec!["m.carter@veridex.ai"]);
        assert_eq!(p.websites, vec!["https://veridex.ai"]);
    }

    #[test]
    fn splits_name_and_title_on_same_line() {
        let raw = r#"
한빛디자인스튜디오
김서연 | 아트디렉터
010-9876-5432
sy.kim@hanbitdesign.kr
"#;
        let p = parse_raw_text(raw);
        assert_eq!(p.company, "한빛디자인스튜디오");
        assert_eq!(p.name, "김서연");
        assert_eq!(p.title, "아트디렉터");
    }

    #[test]
    fn prefers_larger_font_height_for_korean_name() {
        let lines = vec![
            OcrLine {
                text: "박준호".into(),
                rect: NormRect::new(0.1, 0.3, 0.3, 0.14),
                words: vec![],
            },
            OcrLine {
                text: "자문역".into(),
                rect: NormRect::new(0.1, 0.45, 0.15, 0.05),
                words: vec![],
            },
        ];
        let p = parse_ocr_lines(&lines);
        assert_eq!(p.name, "박준호");
    }

    #[test]
    fn handles_multiple_phones_and_emails() {
        let raw = r#"
김민수
010-1111-2222
010-3333-4444
minsu@company.kr
sales@company.kr
"#;
        let p = parse_raw_text(raw);
        assert_eq!(p.mobiles.len(), 2);
        assert_eq!(p.emails.len(), 2);
    }

    #[test]
    fn handles_accounting_firm_and_cpa_title() {
        let raw = r#"
정우회계법인
세무자문본부
정우진 공인회계사
02-555-1234
wj@jungwoo.co.kr
"#;
        let p = parse_raw_text(raw);
        assert_eq!(p.company, "정우회계법인");
        assert_eq!(p.department, "세무자문본부");
        assert_eq!(p.name, "정우진");
        assert_eq!(p.title, "공인회계사");
        assert_eq!(p.phones, vec!["02-555-1234"]);
    }

    #[test]
    fn ignores_empty_and_preserves_raw_text() {
        let p = parse_raw_text("   \n  ");
        assert!(p.name.is_empty());
        assert!(p.raw_ocr_text.is_empty());
    }
}
