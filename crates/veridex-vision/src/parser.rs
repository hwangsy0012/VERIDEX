//! Smart Korean & English business card text field parser.
//!
//! Converts OCR lines (with optional bounding box heights and positions for prominence scoring)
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
    "테크노파크",
    "테크",
    "시청",
    "도청",
    "군청",
    "구청",
    "특별시",
    "광역시",
    "특별자치시",
    "특별자치도",
    "경상북도",
    "경상남도",
    "충청북도",
    "충청남도",
    "전라북도",
    "전라남도",
    "경기도",
    "강원도",
    "공단",
    "공사",
    "재단법인",
    "사단법인",
    "재단",
    "연구원",
    "진흥원",
    "진홍원",
    "기술원",
    "개발원",
    "교육원",
    "정보원",
    "협회",
    "조합",
    "은행",
    "증권",
    "대학교",
    "대학",
    "병원",
    "학교",
    "건설",
    "물산",
    "엔지니어링",
    "미디어",
    "신문",
    "방송",
];

const KO_HIGHER_INST_MARKERS: &[&str] = &[
    "대학교",
    "대학",
    "특별시",
    "광역시",
    "특별자치시",
    "특별자치도",
    "경상북도",
    "경상남도",
    "충청북도",
    "충청남도",
    "전라북도",
    "전라남도",
    "경기도",
    "강원도",
    "시청",
    "도청",
    "군청",
    "구청",
    "공사",
    "공단",
    "재단법인",
    "사단법인",
    "테크노파크",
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
    "polytechnics",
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
    "부사장",
    "사장",
    "전무이사",
    "전무",
    "상무이사",
    "상무",
    "이사장",
    "이사",
    "부시장",
    "시장",
    "군수",
    "구청장",
    "본부장",
    "센터장",
    "지사장",
    "학과장",
    "실장",
    "팀장",
    "파트장",
    "국장",
    "과장",
    "단장",
    "소장",
    "처장",
    "관장",
    "원장",
    "주무관",
    "사무관",
    "서기관",
    "이사관",
    "수석연구원",
    "책임연구원",
    "선임연구원",
    "전임연구원",
    "초빙연구원",
    "객원연구원",
    "연구위원",
    "전문위원",
    "위원",
    "의원",
    "수석",
    "책임",
    "선임",
    "부장",
    "차장",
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
    "창업지도사",
    "기술사",
    "건축사",
    "부교수",
    "조교수",
    "교수",
    "아트디렉터",
    "디렉터",
    "매니저",
    "엔지니어",
    "컨설턴트",
    "이학박사",
    "공학박사",
    "행정학박사",
    "경영학박사",
    "경제학박사",
    "법학박사",
    "문학박사",
    "박사",
    "석사",
];

const KO_DEGREES: &[&str] = &[
    "이학박사",
    "공학박사",
    "행정학박사",
    "경영학박사",
    "경제학박사",
    "법학박사",
    "문학박사",
    "박사",
    "석사",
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
    "ph.d",
    "phd",
    "mba",
];

const KO_DEPT_SUFFIXES: &[&str] = &[
    "본부",
    "부문",
    "사업부",
    "그룹",
    "센터",
    "연구소",
    "위원회",
    "캠퍼스",
    "영업소",
    "지점",
    "지사",
    "분원",
    "추진단",
    "정책관",
    "단",
    "처",
    "국",
    "관",
    "실",
    "팀",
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

const KO_SLOGAN_MARKERS: &[&str] = &[
    "청렴",
    "청탁",
    "대한민국",
    "위대한",
    "내일",
    "지방시대",
    "선도하는",
    "플랫폼",
    "창의",
    "융합",
    "자유와",
    "활력이",
    "평생 기술",
    "즐겨라",
    "새로운",
];

const EN_SLOGAN_MARKERS: &[&str] = &[
    "youtube",
    "shorts",
    "no!",
    "powerful",
    "invest in",
    "facebook",
    "instagram",
    "linkedin",
    "kakao",
];

const NON_ORG_LATIN_WORDS: &[&str] = &[
    "korea",
    "seoul",
    "busan",
    "daegu",
    "incheon",
    "gwangju",
    "daejeon",
    "ulsan",
    "pohang",
    "gumi",
    "andong",
    "gyeongbuk",
    "gyeongnam",
    "powerful",
    "dynamic",
    "creative",
    "global",
    "energy",
    "economics",
    "research",
    "institute",
    "polytechnics",
    "national",
    "university",
    "innovation",
    "platform",
    "future",
    "invest",
    "smart",
    "digital",
    "green",
];

/// Parses OCR lines (with layout height and position hints) into a structured `ContactProfile`.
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

    let mut remaining: Vec<(String, f32, f32)> = Vec::new();

    // Pass 1: Extract structured contact channels (emails, websites, phones, faxes, addresses)
    for line in lines {
        let raw_trimmed = line.text.trim();
        if raw_trimmed.is_empty() {
            continue;
        }
        let cleaned_line = preprocess_contact_line(raw_trimmed);
        let h = line.rect.h;
        let y = line.rect.y;
        let mut consumed = false;

        // Extract emails embedded anywhere in the line
        for token in split_contact_tokens(&cleaned_line) {
            let cleaned = strip_contact_label(&token);
            if is_email(&cleaned) {
                push_unique(&mut profile.emails, cleaned);
                consumed = true;
            }
        }

        // Extract phone / fax / mobile / direct numbers left-to-right across the entire line
        let addr_like = is_address_line(&cleaned_line);
        let extracted_nums = extract_labeled_numbers(&cleaned_line, addr_like);
        if !extracted_nums.is_empty() {
            for (kind, num) in extracted_nums {
                match kind {
                    NumberKind::Mobile => push_unique(&mut profile.mobiles, num),
                    NumberKind::Direct => push_unique(&mut profile.direct_phones, num),
                    NumberKind::Fax => push_unique(&mut profile.faxes, num),
                    NumberKind::Phone => push_unique(&mut profile.phones, num),
                }
            }
            consumed = true;
        }

        // Extract SNS channels (Facebook, Instagram, LinkedIn, YouTube, Kakao, Naver blog)
        for token in split_contact_tokens(&cleaned_line) {
            let cleaned = strip_contact_label(&token);
            if !is_email(&cleaned) && is_sns_link(&cleaned) {
                push_unique(&mut profile.sns_links, normalize_website(&cleaned));
                consumed = true;
            }
        }

        // Extract websites
        let lower_line = cleaned_line.to_lowercase();
        if !consumed
            || lower_line.contains("www.")
            || lower_line.contains("://")
            || lower_line.contains(".go.kr")
            || lower_line.contains(".or.kr")
            || lower_line.contains(".co.kr")
            || lower_line.contains(".re.kr")
            || lower_line.contains(".ac.kr")
        {
            for token in split_contact_tokens(&cleaned_line) {
                let cleaned = strip_contact_label(&token);
                if !is_email(&cleaned) && !is_sns_link(&cleaned) && is_website(&cleaned) {
                    push_unique(&mut profile.websites, normalize_website(&cleaned));
                    consumed = true;
                }
            }
        }

        // Capture parenthesized/bracketed/leading 5-digit Korean postal code
        if profile.postal_code.is_empty() {
            if let Some(zip) = extract_postal_code(&cleaned_line) {
                profile.postal_code = zip;
            }
        }

        // Extract addresses (stripping any trailing phone/fax/email suffix)
        if addr_like {
            let addr = strip_trailing_contact_suffix(&strip_address_label(&cleaned_line));
            if !addr.is_empty() {
                push_unique(&mut profile.addresses, addr);
            }
            continue;
        }

        // Extract Hanja name inside parentheses if present (e.g. "홍길동(洪吉童)")
        if profile.name_hanja.is_empty() {
            if let Some(hanja) = extract_parenthesized_hanja(raw_trimmed) {
                profile.name_hanja = hanja;
            }
        }

        if !consumed {
            // Normalize lone OCR pipe confusion " I " between Korean segments
            let norm_text = normalize_ocr_separator(raw_trimmed);
            remaining.push((norm_text, h, y));
        }
    }

    // Pass 2A: Classify explicit companies, compound lines, titles, departments, and names
    let mut name_candidates: Vec<(String, f32)> = Vec::new();
    let mut unmatched_latin_names: Vec<String> = Vec::new();
    let mut ko_company_candidates: Vec<(String, f32, bool)> = Vec::new(); // (text, y, is_higher)
    let mut en_company_candidates: Vec<String> = Vec::new();
    let mut fallback_company_lines: Vec<(String, f32, bool)> = Vec::new(); // (text, y, has_hangul)

    for (text, h, y) in &remaining {
        if is_garbled_ocr_line(text) || is_slogan_or_noise(text) {
            continue;
        }
        let lower = text.to_lowercase();

        // 1) Compound "Org + Dept" on one line (e.g., "대구광역시 미래혁신정책관")
        if let Some((org, dept)) = try_split_org_and_dept(text) {
            ko_company_candidates.push((org, *y, true));
            append_department(&mut profile.department, &dept);
            continue;
        }

        // 2) Compound "Dept/Title + Name" or "Name + Dept/Title" or "Title + Name(Hanja)"
        if let Some((name_opt, dept_opt, title_opt)) = try_split_person_compound(text) {
            if let Some(d) = dept_opt {
                append_department(&mut profile.department, &d);
            }
            if let Some(t) = title_opt {
                append_title(&mut profile.title, &t);
            }
            if let Some(n) = name_opt {
                name_candidates.push((n, *h + 0.05));
            }
            continue;
        }

        // 3) Compound "Dept / Sub-dept", "Title / Degree", "Dept / Title / Title"
        if let Some((dept_opt, title_opt)) = try_split_dept_and_title(text) {
            if let Some(d) = dept_opt {
                append_department(&mut profile.department, &d);
            }
            if let Some(t) = title_opt {
                append_title(&mut profile.title, &t);
            }
            continue;
        }

        // 4) Explicit company/institution line
        if looks_like_company(text, &lower) {
            if has_hangul(text) {
                let is_higher = is_higher_institution(text);
                ko_company_candidates.push((text.clone(), *y, is_higher));
            } else {
                en_company_candidates.push(text.clone());
            }
            continue;
        }

        // 5) Simple "Name | Title" or "Name Title"
        if let Some((n, t)) = try_split_name_and_title(text) {
            append_title(&mut profile.title, &t);
            name_candidates.push((n, *h + 0.05));
            continue;
        }

        // 6) Standalone title or degree line
        if looks_like_title(text, &lower) {
            append_title(&mut profile.title, text);
            continue;
        }

        // Skip ALL-CAPS multi-word headers (e.g. "KOREA NATIONAL LAB") so they don't pollute `department`
        let upper_words: Vec<&str> = text.split_whitespace().collect();
        if upper_words.len() >= 2
            && !has_hangul(text)
            && upper_words
                .iter()
                .all(|w| w.chars().all(|c| c.is_ascii_uppercase() || c == '-'))
        {
            fallback_company_lines.push((text.clone(), *y, false));
            continue;
        }

        // 7) Standalone department line
        if looks_like_department(text, &lower) {
            append_department(&mut profile.department, text);
            continue;
        }

        // 8) Korean person name (with optional parenthesized Hanja stripped)
        let stripped_hanja = strip_parenthesized_hanja(text);
        if let Some(norm_ko_name) = normalize_korean_person_name(&stripped_hanja) {
            name_candidates.push((norm_ko_name, *h));
            continue;
        }

        // 9) Latin person name
        if looks_like_latin_person_name(text) {
            unmatched_latin_names.push(text.clone());
            continue;
        }

        // 10) Save clean unmatched lines for Pass 2B company fallback
        let char_len = text.chars().count();
        if (2..=36).contains(&char_len) && !text.chars().all(|c| c.is_ascii_digit()) {
            fallback_company_lines.push((text.clone(), *y, has_hangul(text)));
        }
    }

    // Assign primary Korean company, folding secondary sub-units into department
    if !ko_company_candidates.is_empty() {
        // Prefer higher-level institution (e.g., 대학교 / 광역시 / 테크노파크) before sub-unit (연구원)
        let primary_idx = ko_company_candidates.iter().position(|c| c.2).unwrap_or(0);
        profile.company = ko_company_candidates[primary_idx].0.clone();
        for (idx, (other, _, _)) in ko_company_candidates.into_iter().enumerate() {
            if idx != primary_idx && !other.eq_ignore_ascii_case(&profile.company) {
                if is_sub_unit_institution(&other) {
                    append_department(&mut profile.department, &other);
                } else if profile.company_sub.is_empty() {
                    profile.company_sub = other;
                }
            }
        }
    }
    if let Some(en_co) = en_company_candidates.into_iter().next() {
        if profile.company.is_empty() {
            profile.company = en_co;
        } else if profile.company_sub.is_empty() {
            profile.company_sub = en_co;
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

    // Pass 2B: Company fallback when no explicit marker matched
    if profile.company.is_empty() {
        if let Some(inferred) = infer_korean_public_institution(&profile) {
            profile.company = inferred;
        }
    }
    if profile.company.is_empty() {
        // Prefer clean Hangul lines near the top (y < 0.45)
        fallback_company_lines.sort_by(|a, b| {
            let a_top = a.1 < 0.45;
            let b_top = b.1 < 0.45;
            b.2.cmp(&a.2)
                .then_with(|| b_top.cmp(&a_top))
                .then_with(|| a.1.total_cmp(&b.1))
        });
        if let Some((cand, _, _)) = fallback_company_lines.into_iter().next() {
            profile.company = cand;
        }
    }

    // If only company_sub was populated, promote it to company
    if profile.company.is_empty() && !profile.company_sub.is_empty() {
        profile.company = std::mem::take(&mut profile.company_sub);
    }

    // Harvest academic degrees & professional licenses into `credentials`
    for deg_or_lic in [
        "이학박사",
        "공학박사",
        "행정학박사",
        "경영학박사",
        "경제학박사",
        "법학박사",
        "의학박사",
        "농학박사",
        "도시공학박사",
        "언론학박사",
        "교통공학박사",
        "건축학박사",
        "문학박사",
        "공인회계사",
        "세무사",
        "변리사",
        "변호사",
        "노무사",
        "창업지도사",
        "기술사",
        "건축사",
        "투자자산운용사",
        "산업보건지도사",
        "Ph.D",
        "FRM",
        "CVS",
        "P.E.",
    ] {
        if profile.title.contains(deg_or_lic) || profile.raw_ocr_text.contains(deg_or_lic) {
            push_unique(&mut profile.credentials, deg_or_lic.to_string());
        }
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
    Direct,
    Fax,
}

fn preprocess_contact_line(line: &str) -> String {
    let mut s = line
        .replace(['—', '–', '―'], "-")
        .replace("•.", " ")
        .replace(['•', '·'], " ")
        .replace("E-maiI", "E-mail")
        .replace("E-maii", "E-mail")
        .replace("EmaiI", "Email")
        .replace("M0bile", "Mobile")
        .replace("M0biIe", "Mobile")
        .replace("MobiIe", "Mobile")
        .replace("Moblle", "Mobile")
        .replace("Moble", "Mobile")
        .replace("TeI", "Tel");

    // Normalize underscore between digits (e.g., 010_1234_5678 -> 010-1234-5678)
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    for i in 0..chars.len() {
        let c = chars[i];
        let prev_d = i > 0 && chars[i - 1].is_ascii_digit();
        let next_d = i + 1 < chars.len() && chars[i + 1].is_ascii_digit();
        if c == '_' && (prev_d || next_d) {
            out.push('-');
        } else if (c == 'O' || c == 'o') && (prev_d || next_d) {
            out.push('0');
        } else {
            out.push(c);
        }
    }
    s = out;

    // Fix strict Korean mobile OCR typo "이0-dddd-dddd" -> "010-dddd-dddd"
    if s.contains("이0") {
        s = replace_korean_mobile_ocr_typo(&s);
    }

    // Collapse spaces around dots inside email domains (e.g., "user@foo . or . kr")
    if s.contains('@') {
        s = collapse_spaced_email(&s);
    }

    // Normalize OCR "www domain.kr" -> "www.domain.kr"
    if s.to_lowercase().contains("www ") {
        s = normalize_spaced_www(&s);
    }

    s
}

fn normalize_spaced_www(line: &str) -> String {
    let tokens: Vec<&str> = line.split_whitespace().collect();
    if tokens.len() < 2 {
        return line.to_string();
    }
    let mut out = Vec::with_capacity(tokens.len());
    let mut i = 0;
    while i < tokens.len() {
        if tokens[i].eq_ignore_ascii_case("www") && i + 1 < tokens.len() {
            let next_l = tokens[i + 1].to_lowercase();
            let looks_domain = tokens[i + 1].is_ascii()
                && !next_l.contains('@')
                && (next_l.contains(".kr")
                    || next_l.contains(".com")
                    || next_l.contains(".org")
                    || next_l.contains(".net"));
            if looks_domain {
                out.push(format!("www.{}", tokens[i + 1]));
                i += 2;
                continue;
            }
        }
        out.push(tokens[i].to_string());
        i += 1;
    }
    out.join(" ")
}

fn replace_korean_mobile_ocr_typo(line: &str) -> String {
    let mut result = line.to_string();
    for sep in ['-', '.', ' '] {
        let pat = format!("이0{sep}");
        if let Some(idx) = result.find(&pat) {
            let after = &result[idx + pat.len()..];
            let digits_after = after
                .chars()
                .take(10)
                .filter(|c| c.is_ascii_digit())
                .count();
            if digits_after >= 7 {
                result.replace_range(idx..idx + "이0".len(), "010");
            }
        }
    }
    result
}

fn collapse_spaced_email(line: &str) -> String {
    let mut s = line.to_string();
    // Collapse " . " / ". " / " ." around domain segments only after '@'
    if let Some(at_pos) = s.find('@') {
        let prefix = s[..at_pos + 1].to_string();
        let mut suffix = s[at_pos + 1..].to_string();
        while suffix.contains(" .") || suffix.contains(". ") {
            let next = suffix.replace(" .", ".").replace(". ", ".");
            if next == suffix {
                break;
            }
            suffix = next;
        }
        // Only apply if first token after '@' looks like a valid domain now
        let domain = suffix.split_whitespace().next().unwrap_or("");
        if domain.contains('.') && domain.is_ascii() {
            s = format!("{prefix}{suffix}");
        }
    }
    s
}

fn extract_labeled_numbers(line: &str, addr_like: bool) -> Vec<(NumberKind, String)> {
    let mut out = Vec::new();
    let chars: Vec<char> = line.chars().collect();
    let n = chars.len();
    let mut i = 0usize;
    let mut current_label: Option<NumberKind> = None;

    while i < n {
        // 1) Check if a contact label starts here (only when at a word boundary)
        let at_boundary = i == 0 || !chars[i - 1].is_ascii_alphabetic();
        if at_boundary {
            if let Some((kind, advance)) = match_contact_label(&chars[i..]) {
                current_label = Some(kind);
                i += advance;
                continue;
            }
        }

        // 2) Try to read a phone number span starting at '+' or ASCII digit
        if chars[i] == '+' || chars[i].is_ascii_digit() {
            let (raw_span, consumed) = read_phone_span(&chars[i..]);
            let digits: String = raw_span.chars().filter(|c| c.is_ascii_digit()).collect();
            let digit_len = digits.len();

            if (7..=14).contains(&digit_len)
                && is_plausible_phone_digits(&digits, addr_like, current_label)
            {
                let norm = normalize_phone_format(&raw_span);
                let kind = classify_phone_with_label(&digits, current_label);
                out.push((kind, norm));
                // Avoid carrying an explicit Fax label accidentally onto a following unlabeled number
                if current_label == Some(NumberKind::Fax) {
                    current_label = None;
                }
                i += consumed;
                continue;
            } else {
                // Skip past the digit run so we don't rescan inside a postal code or street number
                i += consumed.max(1);
                continue;
            }
        }

        i += 1;
    }

    out
}

fn match_contact_label(slice: &[char]) -> Option<(NumberKind, usize)> {
    let max_probe = slice.len().min(10);
    let probe: String = slice[..max_probe].iter().collect();
    let lower = probe.to_lowercase();

    // Multi-char Korean labels
    for (lbl, kind) in [
        ("직통번호", NumberKind::Direct),
        ("직통전화", NumberKind::Direct),
        ("직통", NumberKind::Direct),
        ("대표번호", NumberKind::Phone),
        ("전화번호", NumberKind::Phone),
        ("전화", NumberKind::Phone),
        ("팩스번호", NumberKind::Fax),
        ("팩스", NumberKind::Fax),
        ("휴대전화", NumberKind::Mobile),
        ("휴대폰", NumberKind::Mobile),
        ("핸드폰", NumberKind::Mobile),
    ] {
        if probe.starts_with(lbl) {
            return Some((kind, lbl.chars().count()));
        }
    }

    // Multi-char ASCII labels
    for (lbl, kind) in [
        ("mobile", NumberKind::Mobile),
        ("direct", NumberKind::Direct),
        ("phone", NumberKind::Phone),
        ("tel", NumberKind::Phone),
        ("fax", NumberKind::Fax),
        ("c.p", NumberKind::Mobile),
        ("h.p", NumberKind::Mobile),
        ("cp", NumberKind::Mobile),
        ("hp", NumberKind::Mobile),
    ] {
        if lower.starts_with(lbl) {
            let len = lbl.len();
            let next_ok = slice
                .get(len)
                .map(|c| !c.is_ascii_alphabetic())
                .unwrap_or(true);
            if next_ok {
                return Some((kind, len));
            }
        }
    }

    // Single-letter labels: T/F/M/D followed by '.', ':', or whitespace then digit/'+'
    if slice.len() >= 2 {
        let ch = slice[0].to_ascii_lowercase();
        let kind = match ch {
            't' => Some(NumberKind::Phone),
            'd' => Some(NumberKind::Direct),
            'f' => Some(NumberKind::Fax),
            'm' => Some(NumberKind::Mobile),
            _ => None,
        };
        if let Some(k) = kind {
            let sep = slice[1];
            if sep == '.' || sep == ':' {
                return Some((k, 2));
            }
            if sep == ' '
                && slice
                    .get(2)
                    .is_some_and(|c| c.is_ascii_digit() || *c == '+')
            {
                return Some((k, 2));
            }
        }
    }

    None
}

fn read_phone_span(slice: &[char]) -> (String, usize) {
    let mut span = String::new();
    let mut i = 0usize;
    let mut group_digits = 0usize;

    while i < slice.len() {
        let c = slice[i];
        if c.is_ascii_digit() {
            span.push(c);
            group_digits += 1;
            i += 1;
            continue;
        }
        if c == '+' && span.is_empty() {
            span.push(c);
            i += 1;
            continue;
        }
        if matches!(c, '-' | '.' | ')') {
            // Keep separator only if followed (possibly after spaces) by a digit
            let mut j = i + 1;
            while j < slice.len() && slice[j] == ' ' {
                j += 1;
            }
            if j < slice.len() && slice[j].is_ascii_digit() {
                span.push(c);
                group_digits = 0;
                i += 1;
                continue;
            }
            break;
        }
        if c == ' ' {
            // Stop when a space precedes a Korean/English label or a full new phone prefix
            let mut j = i + 1;
            while j < slice.len() && slice[j] == ' ' {
                j += 1;
            }
            if j >= slice.len() || (!slice[j].is_ascii_digit() && slice[j] != '+') {
                break;
            }
            let cur_digits = span.chars().filter(|ch| ch.is_ascii_digit()).count();
            let is_intl = span.starts_with('+') || span.starts_with("82");
            let max_group = if is_intl && cur_digits < 10 { 8 } else { 4 };
            // Already have a complete 9..=11 digit Korean phone number -> break before next number!
            if (is_intl && cur_digits >= 11)
                || (!is_intl && cur_digits >= 9)
                || group_digits >= max_group
            {
                break;
            }
            // Also break if next token starts with a brand-new phone prefix like "010" or "054" after >= 7 digits
            if !is_intl && cur_digits >= 7 {
                break;
            }
            span.push(' ');
            group_digits = 0;
            i = j;
            continue;
        }
        break;
    }

    (span, i)
}

fn is_plausible_phone_digits(digits: &str, addr_like: bool, label: Option<NumberKind>) -> bool {
    let valid_kr_prefix = digits.starts_with("010")
        || digits.starts_with("011")
        || digits.starts_with("016")
        || digits.starts_with("017")
        || digits.starts_with("018")
        || digits.starts_with("019")
        || digits.starts_with("02")
        || digits.starts_with("031")
        || digits.starts_with("032")
        || digits.starts_with("033")
        || digits.starts_with("041")
        || digits.starts_with("042")
        || digits.starts_with("043")
        || digits.starts_with("044")
        || digits.starts_with("051")
        || digits.starts_with("052")
        || digits.starts_with("053")
        || digits.starts_with("054")
        || digits.starts_with("055")
        || digits.starts_with("061")
        || digits.starts_with("062")
        || digits.starts_with("063")
        || digits.starts_with("064")
        || digits.starts_with("070")
        || digits.starts_with("050")
        || digits.starts_with("82")
        || digits.starts_with("15")
        || digits.starts_with("16")
        || digits.starts_with("18");

    if addr_like && label.is_none() {
        return valid_kr_prefix && digits.len() >= 9;
    }
    if label.is_some() {
        return digits.len() >= 7;
    }
    valid_kr_prefix && digits.len() >= 8
}

fn classify_phone_with_label(digits: &str, label: Option<NumberKind>) -> NumberKind {
    if digits.starts_with("010")
        || digits.starts_with("011")
        || digits.starts_with("016")
        || digits.starts_with("017")
        || digits.starts_with("018")
        || digits.starts_with("019")
        || digits.starts_with("8210")
    {
        if label == Some(NumberKind::Fax) {
            return NumberKind::Fax;
        }
        return NumberKind::Mobile;
    }
    label.unwrap_or(NumberKind::Phone)
}

fn normalize_phone_format(raw: &str) -> String {
    let mut s = raw
        .trim()
        .replace([')', '.'], "-")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-");
    while s.contains("--") {
        s = s.replace("--", "-");
    }
    s.trim_matches('-').to_string()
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
        "E-mail.",
        "Email.",
        "E:",
        "E.",
        "M:",
        "W:",
        "Web:",
        "WEB:",
        "Web.",
        "URL:",
        "url:",
        "홈페이지:",
    ] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest.trim();
        }
    }
    s.trim_matches(|c| {
        matches!(
            c,
            ':' | '.' | ',' | ';' | '|' | '(' | ')' | '•' | '·' | '\'' | '"'
        )
    })
    .to_string()
}

fn is_email(token: &str) -> bool {
    if let Some((local, domain)) = token.split_once('@') {
        !local.is_empty()
            && local.is_ascii()
            && domain.contains('.')
            && !domain.starts_with('.')
            && !domain.ends_with('.')
            && !token.contains(' ')
            && domain.is_ascii()
            && domain
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
    } else {
        false
    }
}

fn is_sns_link(token: &str) -> bool {
    if token.contains('@') {
        return false;
    }
    let lower = token.to_lowercase();
    [
        "facebook.com/",
        "instagram.com/",
        "linkedin.com/",
        "youtube.com/",
        "youtu.be/",
        "blog.naver.com/",
        "open.kakao.com/",
        "pf.kakao.com/",
    ]
    .iter()
    .any(|m| lower.contains(m))
}

fn extract_postal_code(line: &str) -> Option<String> {
    let trimmed = line.trim();
    // Explicit Korean label: 우)39253, 우편번호 42601
    for marker in ["우편번호", "우)", "우."] {
        if let Some(pos) = trimmed.find(marker) {
            let after = trimmed[pos + marker.len()..].trim_start();
            let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
            if digits.len() == 5 {
                return Some(digits);
            }
        }
    }
    // Parenthesized/bracketed 5-digit code like (30149) or [39257]
    let chars: Vec<char> = trimmed.chars().collect();
    for i in 0..chars.len() {
        if matches!(chars[i], '(' | '[') && i + 6 < chars.len() {
            let mid: String = chars[i + 1..i + 6].iter().collect();
            if mid.chars().all(|c| c.is_ascii_digit()) && matches!(chars[i + 6], ')' | ']') {
                return Some(mid);
            }
        }
    }
    // Leading 5 digits on an address line
    if is_address_line(trimmed) && trimmed.len() >= 6 {
        let first5: String = trimmed.chars().take(5).collect();
        if first5.chars().all(|c| c.is_ascii_digit())
            && trimmed.chars().nth(5).is_some_and(|c| c.is_whitespace())
        {
            return Some(first5);
        }
    }
    None
}

fn extract_parenthesized_hanja(text: &str) -> Option<String> {
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '(' || c == '（' {
            let mut inside = String::new();
            let mut closed = false;
            for ic in chars.by_ref() {
                if ic == ')' || ic == '）' {
                    closed = true;
                    break;
                }
                inside.push(ic);
            }
            let has_hanja = inside.chars().any(is_hanja);
            let only_hanja = inside
                .chars()
                .all(|ch| is_hanja(ch) || ch.is_whitespace() || ch == '·');
            if closed && has_hanja && only_hanja {
                let compact: String = inside.chars().filter(|ch| !ch.is_whitespace()).collect();
                if (2..=5).contains(&compact.chars().count()) {
                    return Some(compact);
                }
            }
        }
    }
    None
}

fn is_website(token: &str) -> bool {
    if token.contains('@') {
        return false;
    }
    let lower = token.to_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("www.") {
        return lower.contains('.') && token.is_ascii();
    }
    for tld in [
        ".go.kr", ".or.kr", ".co.kr", ".re.kr", ".ac.kr", ".kr", ".com", ".net", ".io", ".ai",
        ".law", ".org",
    ] {
        if lower.ends_with(tld) && token.len() > tld.len() + 2 && token.is_ascii() {
            return true;
        }
    }
    false
}

fn normalize_website(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    let lower = s.to_lowercase();
    // Fix OCR missing dot after "www" (e.g., "wwwgb.go.kr" -> "www.gb.go.kr")
    if lower.starts_with("www") && !lower.starts_with("www.") && s.len() > 6 {
        let has_kr_tld = lower.ends_with(".go.kr")
            || lower.ends_with(".or.kr")
            || lower.ends_with(".co.kr")
            || lower.ends_with(".ac.kr")
            || lower.ends_with(".re.kr");
        if has_kr_tld {
            s = format!("www.{}", &s[3..]);
        }
    }
    if s.starts_with("http://") || s.starts_with("https://") {
        s
    } else {
        format!("https://{s}")
    }
}

fn is_address_line(line: &str) -> bool {
    let ko_provinces = [
        "서울",
        "부산",
        "대구",
        "인천",
        "광주",
        "대전",
        "울산",
        "세종",
        "경기",
        "경기도",
        "강원",
        "강원도",
        "강원특별자치도",
        "충북",
        "충청북도",
        "충남",
        "충청남도",
        "전북",
        "전라북도",
        "전북특별자치도",
        "전남",
        "전라남도",
        "경북",
        "경상북도",
        "경남",
        "경상남도",
        "제주",
        "제주특별자치도",
        "특별시",
        "광역시",
        "특별자치시",
        "특별자치도",
        "테헤란로",
    ];
    let has_ko_region = ko_provinces.iter().any(|m| line.contains(m));
    let has_ko_road_token = line
        .split(|c: char| c.is_whitespace() || matches!(c, ',' | '(' | ')'))
        .any(|tok| {
            let t = tok.trim();
            let chars = t.chars().count();
            (chars >= 2
                && (t.ends_with('구')
                    || t.ends_with('로')
                    || t.ends_with('길')
                    || t.ends_with('동')
                    || t.ends_with('읍')
                    || t.ends_with('면')))
                || t.contains("청사")
                || t.contains("대로")
                || t.contains("로") && t.chars().any(|c| c.is_ascii_digit())
        });
    let has_ko_road = has_ko_road_token
        || line
            .split(|c: char| c.is_whitespace() || c == ',')
            .any(|tok| tok.ends_with('시') || tok.ends_with('군'));

    if has_ko_region && has_ko_road_token {
        return true;
    }

    // 5-digit Korean postal code followed by road/admin markers
    let trimmed = line.trim();
    if trimmed.len() > 6
        && trimmed.chars().take(5).all(|c| c.is_ascii_digit())
        && trimmed.chars().nth(5).is_some_and(|c| c.is_whitespace())
        && has_ko_road
    {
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
    for prefix in [
        "주소:", "주소", "Address:", "Address", "Addr:", "ADD:", "A.",
    ] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest.trim();
        }
    }
    s.to_string()
}

fn strip_trailing_contact_suffix(addr: &str) -> String {
    let lower = addr.to_lowercase();
    let mut cut = addr.len();
    for marker in [
        " tel", " fax", " mobile", " e-mail", " email", " web", " c.p", " h.p", " t.", " f.", " m.",
    ] {
        if let Some(pos) = lower.find(marker) {
            if pos >= 8 && pos < cut {
                cut = pos;
            }
        }
    }
    addr[..cut]
        .trim()
        .trim_end_matches([',', '|', '/'])
        .trim()
        .to_string()
}

fn normalize_ocr_separator(text: &str) -> String {
    // Common OCR confusion: vertical bar '|' between Korean segments recognized as " I "
    let mut out = text.replace(" I ", " | ");
    if out.contains(" 1 ") {
        let parts: Vec<&str> = out.split(" 1 ").collect();
        if parts.len() == 2 && has_hangul(parts[0]) && has_hangul(parts[1]) {
            let r = parts[1].trim();
            if looks_like_title(r, &r.to_lowercase()) || KO_DEGREES.iter().any(|d| r.contains(d)) {
                out = format!("{} | {}", parts[0].trim(), r);
            }
        }
    }
    out
}

fn strip_parenthesized_hanja(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '(' || c == '（' {
            let mut inside = String::new();
            let mut closed = false;
            for ic in chars.by_ref() {
                if ic == ')' || ic == '）' {
                    closed = true;
                    break;
                }
                inside.push(ic);
            }
            let has_hanja = inside.chars().any(is_hanja);
            let is_only_hanja_or_space = inside
                .chars()
                .all(|ch| is_hanja(ch) || ch.is_whitespace() || ch == '·');
            if !(closed && has_hanja && is_only_hanja_or_space) {
                out.push(c);
                out.push_str(&inside);
                if closed {
                    out.push(')');
                }
            }
        } else {
            out.push(c);
        }
    }
    out.trim().to_string()
}

fn looks_like_company(text: &str, lower: &str) -> bool {
    if text.len() > 64 {
        return false;
    }
    if KO_COMPANY_MARKERS.iter().any(|m| text.contains(m)) {
        return true;
    }
    // "산업" only counts as a company marker when NOT a department/title suffix like "산업입지과" or "산업국장"
    if text.contains("산업")
        && !KO_DEPT_SUFFIXES.iter().any(|s| text.ends_with(s))
        && !KO_TITLES.iter().any(|t| text.ends_with(t))
    {
        return true;
    }
    // "센터" counts as company only if >= 5 non-space chars and NOT a title like "센터장"
    if text.contains("센터")
        && !text.ends_with("센터장")
        && text.chars().filter(|c| !c.is_whitespace()).count() >= 5
    {
        return true;
    }
    EN_COMPANY_MARKERS.iter().any(|m| lower.contains(m))
}

fn is_higher_institution(text: &str) -> bool {
    KO_HIGHER_INST_MARKERS.iter().any(|m| text.contains(m))
}

fn is_sub_unit_institution(text: &str) -> bool {
    text.ends_with("연구원") || text.ends_with("추진단") || text.ends_with("센터")
}

fn looks_like_title(text: &str, lower: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.len() > 48 {
        return false;
    }
    // Bare "연구원" is only a title when standalone; institute names like "산업연구원" are companies!
    if trimmed == "연구원" {
        return true;
    }
    if KO_TITLES
        .iter()
        .any(|t| trimmed == *t || trimmed.ends_with(t))
    {
        return true;
    }
    EN_TITLES
        .iter()
        .any(|t| lower == *t || lower.starts_with(t) || lower.ends_with(t))
}

fn looks_like_department(text: &str, lower: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.len() > 40 {
        return false;
    }
    if looks_like_company(trimmed, lower) {
        return false;
    }
    KO_DEPT_SUFFIXES
        .iter()
        .any(|s| trimmed.ends_with(s) && trimmed.chars().count() >= 2)
        || EN_DEPT_MARKERS.iter().any(|m| lower.contains(m))
}

fn is_garbled_ocr_line(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return true;
    }
    let compact: Vec<char> = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
    if compact.len() <= 1 {
        return true;
    }
    let upper = trimmed.to_uppercase();
    if upper.contains("KAB-")
        || upper.contains("KABOC")
        || upper.contains("ISO9001")
        || upper.contains("ISO14001")
        || upper.contains("ISO45001")
        || upper.contains("HRMS")
        || upper.contains("KOSRE")
    {
        return true;
    }

    let hangul_cnt = compact.iter().filter(|&&c| is_hangul_syllable(c)).count();
    let hanja_cnt = compact.iter().filter(|&&c| is_hanja(c)).count();
    let ascii_alpha_cnt = compact.iter().filter(|&&c| c.is_ascii_alphabetic()).count();
    let digit_cnt = compact.iter().filter(|&&c| c.is_ascii_digit()).count();
    let other_cnt = compact.len() - (hangul_cnt + hanja_cnt + ascii_alpha_cnt + digit_cnt);

    // Symbol-heavy noise
    if other_cnt as f32 / compact.len() as f32 > 0.35 {
        return true;
    }
    // Standalone Hanja fragments without Hangul or Latin
    if hanja_cnt > 0 && hangul_cnt == 0 && ascii_alpha_cnt == 0 {
        return true;
    }
    // Weird mixed gibberish like "90h님8념", "万뿦하1叢운"
    if hanja_cnt > 0 && (digit_cnt > 0 || ascii_alpha_cnt > 0) && !trimmed.contains('(') {
        return true;
    }
    if hangul_cnt > 0
        && digit_cnt > 0
        && ascii_alpha_cnt > 0
        && !trimmed.contains("RISE")
        && !trimmed.contains("AI")
        && !trimmed.contains("IT")
        && !trimmed.contains("3D")
    {
        return true;
    }
    false
}

fn is_slogan_or_noise(text: &str) -> bool {
    let lower = text.to_lowercase();
    if EN_SLOGAN_MARKERS.iter().any(|m| lower.contains(m)) {
        return true;
    }
    KO_SLOGAN_MARKERS.iter().any(|m| text.contains(m))
}

fn try_split_org_and_dept(text: &str) -> Option<(String, String)> {
    let parts: Vec<&str> = text.split_whitespace().collect();
    if parts.len() < 2 {
        return None;
    }
    let first = parts[0];
    let rest = parts[1..].join(" ");
    if looks_like_company(first, &first.to_lowercase())
        && looks_like_department(&rest, &rest.to_lowercase())
    {
        return Some((first.to_string(), rest));
    }
    None
}

fn try_split_dept_and_title(text: &str) -> Option<(Option<String>, Option<String>)> {
    let slash_parts: Vec<&str> = text
        .split(['/', '|'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if slash_parts.len() >= 2 {
        let mut depts = Vec::new();
        let mut titles = Vec::new();
        let mut all_classified = true;
        for part in &slash_parts {
            let lower = part.to_lowercase();
            if looks_like_title(part, &lower) || KO_DEGREES.iter().any(|d| part.contains(d)) {
                titles.push((*part).to_string());
            } else if looks_like_department(part, &lower) {
                depts.push((*part).to_string());
            } else {
                all_classified = false;
                break;
            }
        }
        if all_classified {
            let d = if depts.is_empty() {
                None
            } else {
                Some(depts.join(" / "))
            };
            let t = if titles.is_empty() {
                None
            } else {
                Some(titles.join(" / "))
            };
            return Some((d, t));
        }
    }

    // Space-separated "AI솔루션본부 수석연구원" or "기업자문그룹 대표변호사"
    let parts: Vec<&str> = text.split_whitespace().collect();
    if parts.len() == 2 {
        let (l, r) = (parts[0], parts[1]);
        if looks_like_department(l, &l.to_lowercase()) && looks_like_title(r, &r.to_lowercase()) {
            return Some((Some(l.to_string()), Some(r.to_string())));
        }
    }
    if parts.len() >= 3 {
        let last = parts[parts.len() - 1];
        let head = parts[..parts.len() - 1].join(" ");
        if looks_like_department(&head, &head.to_lowercase())
            && looks_like_title(last, &last.to_lowercase())
        {
            return Some((Some(head), Some(last.to_string())));
        }
    }
    None
}

/// Decomposes compound Korean person lines:
/// - "부서/직책 성명" (`수소특화단지추진단/단장 최 용 호`)
/// - "성명 부서/직책" (`김 승 만 투자기업지원과/기업지원팀장`)
/// - "직책 성명" or glued "직책성명(한자)" (`분산에너지팀장 황 진 웅`, `원장권 혁 수(權 赫 秀)`)
/// - "부서 성명" (`산업입지과 권 태 수`)
fn try_split_person_compound(
    text: &str,
) -> Option<(Option<String>, Option<String>, Option<String>)> {
    let clean = strip_parenthesized_hanja(text);
    let tokens: Vec<&str> = clean.split_whitespace().collect();
    if tokens.is_empty() {
        return None;
    }

    // Pattern A: Glued leading title + Korean name (e.g., "원장권 혁 수" -> "원장" + "권혁수")
    if tokens.len() >= 2 {
        let first = tokens[0];
        let tail = tokens[1..].join("");
        for &title in KO_TITLES {
            if let Some(surname) = first.strip_prefix(title) {
                if !surname.is_empty()
                    && surname.chars().count() == 1
                    && is_hangul_syllable(surname.chars().next().unwrap_or(' '))
                {
                    let candidate = format!("{surname}{tail}");
                    if let Some(name) = normalize_korean_person_name(&candidate) {
                        return Some((Some(name), None, Some(title.to_string())));
                    }
                }
            }
        }
    }

    // Pattern B: Trailing Korean name (2..=4 chars or 2..=3 single-syllable spaced tokens)
    if let Some((head, name)) = split_trailing_korean_name(&tokens) {
        if let Some((d, t)) = try_split_dept_and_title(&head) {
            return Some((Some(name), d, t));
        }
        let head_lower = head.to_lowercase();
        if looks_like_title(&head, &head_lower) {
            return Some((Some(name), None, Some(head)));
        }
        if looks_like_department(&head, &head_lower) {
            return Some((Some(name), Some(head), None));
        }
    }

    // Pattern C: Leading Korean name (1 token 2..4 chars or 2..3 single-syllable spaced tokens)
    if let Some((name, tail)) = split_leading_korean_name(&tokens) {
        if let Some((d, t)) = try_split_dept_and_title(&tail) {
            return Some((Some(name), d, t));
        }
        let tail_lower = tail.to_lowercase();
        if looks_like_department(&tail, &tail_lower) && tail.contains('/') {
            return Some((Some(name), Some(tail), None));
        }
    }

    None
}

fn split_trailing_korean_name(tokens: &[&str]) -> Option<(String, String)> {
    // Case 1: last 3 single-syllable Hangul tokens ("최 용 호")
    if tokens.len() >= 4
        && tokens[tokens.len() - 3..]
            .iter()
            .all(|t| t.chars().count() == 1 && has_hangul(t))
    {
        let head = tokens[..tokens.len() - 3].join(" ");
        let raw_name = tokens[tokens.len() - 3..].join(" ");
        if let Some(name) = normalize_korean_person_name(&raw_name) {
            return Some((head, name));
        }
    }
    // Case 2: last 2 single-syllable Hangul tokens ("김 신")
    if tokens.len() >= 3
        && tokens[tokens.len() - 2..]
            .iter()
            .all(|t| t.chars().count() == 1 && has_hangul(t))
    {
        let head = tokens[..tokens.len() - 2].join(" ");
        let raw_name = tokens[tokens.len() - 2..].join(" ");
        if let Some(name) = normalize_korean_person_name(&raw_name) {
            return Some((head, name));
        }
    }
    // Case 3: single compact last token ("최용호")
    if tokens.len() >= 2 {
        let last = tokens[tokens.len() - 1];
        if let Some(name) = normalize_korean_person_name(last) {
            let head = tokens[..tokens.len() - 1].join(" ");
            return Some((head, name));
        }
    }
    None
}

fn split_leading_korean_name(tokens: &[&str]) -> Option<(String, String)> {
    // Case 1: first 3 single-syllable Hangul tokens ("김 승 만 투자기업지원과/기업지원팀장")
    if tokens.len() >= 4
        && tokens[..3]
            .iter()
            .all(|t| t.chars().count() == 1 && has_hangul(t))
    {
        let raw_name = tokens[..3].join(" ");
        let tail = tokens[3..].join(" ");
        if let Some(name) = normalize_korean_person_name(&raw_name) {
            return Some((name, tail));
        }
    }
    // Case 2: first 2 single-syllable Hangul tokens
    if tokens.len() >= 3
        && tokens[..2]
            .iter()
            .all(|t| t.chars().count() == 1 && has_hangul(t))
    {
        let raw_name = tokens[..2].join(" ");
        let tail = tokens[2..].join(" ");
        if let Some(name) = normalize_korean_person_name(&raw_name) {
            return Some((name, tail));
        }
    }
    // Case 3: single compact first token ("김승만 투자기업지원과/기업지원팀장")
    if tokens.len() >= 2 {
        if let Some(name) = normalize_korean_person_name(tokens[0]) {
            let tail = tokens[1..].join(" ");
            return Some((name, tail));
        }
    }
    None
}

fn try_split_name_and_title(text: &str) -> Option<(String, String)> {
    for sep in ['|', '/', '·', ','] {
        if let Some((left, right)) = text.split_once(sep) {
            let l = strip_parenthesized_hanja(left.trim());
            let r = right.trim();
            if let Some(name) = normalize_korean_person_name(&l) {
                if looks_like_title(r, &r.to_lowercase()) {
                    return Some((name, r.to_string()));
                }
            }
        }
    }
    let clean = strip_parenthesized_hanja(text);
    let parts: Vec<&str> = clean.split_whitespace().collect();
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

/// Recognizes 2-to-4 syllable Korean names including spaced typesetting (`홍 길 동` → `홍길동`).
fn normalize_korean_person_name(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_lowercase();
    if is_slogan_or_noise(trimmed)
        || looks_like_title(trimmed, &lower)
        || looks_like_company(trimmed, &lower)
        || looks_like_department(trimmed, &lower)
        || KO_DEGREES.iter().any(|d| trimmed.contains(d))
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
        || is_slogan_or_noise(text)
    {
        return false;
    }
    // Reject brand/place/header words
    if words
        .iter()
        .any(|w| NON_ORG_LATIN_WORDS.contains(&w.trim_matches('-').to_lowercase().as_str()))
    {
        return false;
    }
    // Reject ALL-CAPS multi-word headers when any word is >= 6 chars (e.g., "KOREA POLYTECHNICS")
    let all_caps = words
        .iter()
        .all(|w| w.chars().all(|c| c.is_ascii_uppercase() || c == '-'));
    if all_caps && words.iter().any(|w| w.len() >= 6) {
        return false;
    }

    words.iter().all(|w| {
        let clean = w.trim_matches('-');
        clean.len() >= 2
            && clean.chars().next().is_some_and(|c| c.is_ascii_uppercase())
            && clean.chars().all(|c| c.is_ascii_alphabetic() || c == '-')
    })
}

/// General institutional inference for stylized Korean government/municipal logos where OCR
/// drops the graphic emblem text, using explicit hall tokens or `.go.kr`/`@korea.kr` addresses.
fn infer_korean_public_institution(profile: &ContactProfile) -> Option<String> {
    let addr_blob = profile.addresses.join(" ");
    if addr_blob.is_empty() {
        return None;
    }

    // Check explicit government/municipal hall tokens inside the address text
    for raw_tok in addr_blob.split(|c: char| c.is_whitespace() || c == ',' || c == '(' || c == ')')
    {
        let tok = raw_tok.trim();
        if tok.chars().count() < 3 {
            continue;
        }
        if let Some(prefix) = tok.strip_suffix("시청") {
            if !prefix.is_empty() && prefix.chars().all(is_hangul_syllable) {
                return Some(format!("{prefix}시"));
            }
        }
        if let Some(prefix) = tok.strip_suffix("군청") {
            if !prefix.is_empty() && prefix.chars().all(is_hangul_syllable) {
                return Some(format!("{prefix}군"));
            }
        }
        if let Some(prefix) = tok.strip_suffix("구청") {
            if !prefix.is_empty() && prefix.chars().all(is_hangul_syllable) {
                return Some(format!("{prefix}구"));
            }
        }
        if let Some(prefix) = tok.strip_suffix("도청") {
            if !prefix.is_empty() && prefix.chars().all(is_hangul_syllable) {
                return Some(format!("{prefix}도"));
            }
        }
        if tok.ends_with("도청대로") {
            // Provincial hall address -> look for full province name earlier in the address
            for prov in [
                "경상북도",
                "경상남도",
                "충청북도",
                "충청남도",
                "전라북도",
                "전라남도",
                "경기도",
                "강원도",
            ] {
                if addr_blob.contains(prov) {
                    return Some(prov.to_string());
                }
            }
        }
    }

    // Provincial branch office indicator (e.g., "... 경상북도 동부청사")
    for prov in [
        "경상북도",
        "경상남도",
        "충청북도",
        "충청남도",
        "전라북도",
        "전라남도",
        "경기도",
        "강원특별자치도",
        "전북특별자치도",
        "제주특별자치도",
    ] {
        if addr_blob.contains(&format!("{prov} 동부청사"))
            || addr_blob.contains(&format!("{prov} 북부청사"))
            || addr_blob.contains(&format!("{prov} 서부청사"))
            || addr_blob.contains(&format!("{prov} 청사"))
        {
            return Some(prov.to_string());
        }
    }

    // Fallback when card clearly belongs to Korean public sector (.go.kr or @korea.kr)
    let is_gov_web = profile
        .websites
        .iter()
        .any(|w| w.to_lowercase().contains(".go.kr"));
    let is_gov_email = profile
        .emails
        .iter()
        .any(|e| e.to_lowercase().ends_with("@korea.kr"));

    if is_gov_web || is_gov_email {
        let web_lower = profile.websites.join(" ").to_lowercase();
        let province_web = web_lower.contains("gb.go.kr")
            || web_lower.contains("gn.go.kr")
            || web_lower.contains("cb.go.kr")
            || web_lower.contains("cn.go.kr")
            || web_lower.contains("jb.go.kr")
            || web_lower.contains("jn.go.kr")
            || web_lower.contains("gg.go.kr")
            || web_lower.contains("gwd.go.kr");

        if province_web || addr_blob.contains("도청") || addr_blob.contains("동부청사") {
            for prov in [
                "경상북도",
                "경상남도",
                "충청북도",
                "충청남도",
                "전라북도",
                "전라남도",
                "경기도",
                "강원도",
            ] {
                if addr_blob.contains(prov) {
                    return Some(prov.to_string());
                }
            }
        }

        // City / metropolitan government name from address
        for raw_tok in addr_blob.split(|c: char| c.is_whitespace() || c == ',') {
            let tok = raw_tok.trim();
            if (tok.ends_with("특별시")
                || tok.ends_with("광역시")
                || tok.ends_with("특별자치시")
                || tok.ends_with("시")
                || tok.ends_with("군"))
                && tok.chars().all(is_hangul_syllable)
                && tok.chars().count() >= 3
            {
                return Some(tok.to_string());
            }
        }
    }

    None
}

fn append_department(target: &mut String, dept: &str) {
    let trimmed = dept.trim();
    if trimmed.is_empty() {
        return;
    }
    if target.is_empty() {
        *target = trimmed.to_string();
    } else if !target.contains(trimmed) {
        target.push(' ');
        target.push_str(trimmed);
    }
}

fn append_title(target: &mut String, title: &str) {
    let trimmed = title.trim();
    if trimmed.is_empty() {
        return;
    }
    if target.is_empty() {
        *target = trimmed.to_string();
    } else if !target.contains(trimmed) {
        target.push_str(" / ");
        target.push_str(trimmed);
    }
}

fn is_hangul_syllable(c: char) -> bool {
    ('\u{AC00}'..='\u{D7A3}').contains(&c)
}

fn is_hanja(c: char) -> bool {
    ('\u{4E00}'..='\u{9FFF}').contains(&c)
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

    #[test]
    fn extracts_space_separated_tel_fax_mobile_numbers() {
        let raw = r#"
한강테크노파크
미래전략팀 / 팀장 이 민 수
37668 경상북도 포항시 남구 지곡로 100
Tel 054-200-1111 Fax 054-200-1112 CP 010-9999-8888
E-mail minsu@sampletp.or.kr www.sampletp.or.kr
"#;
        let p = parse_raw_text(raw);
        assert_eq!(p.company, "한강테크노파크");
        assert_eq!(p.department, "미래전략팀");
        assert_eq!(p.title, "팀장");
        assert_eq!(p.name, "이민수");
        assert_eq!(p.phones, vec!["054-200-1111"]);
        assert_eq!(p.faxes, vec!["054-200-1112"]);
        assert_eq!(p.mobiles, vec!["010-9999-8888"]);
        assert_eq!(p.emails, vec!["minsu@sampletp.or.kr"]);
        assert_eq!(p.websites, vec!["https://www.sampletp.or.kr"]);
    }

    #[test]
    fn separates_research_institute_company_from_title_and_hanja() {
        let raw = r#"
원장박 지 훈(朴 智 勳)
동해안산업연구원
36000 경상북도 안동시 풍천면 중앙로 12
Tel. 054) 555-1000 Fax. 054) 555-1009 010-7777-6666
E-mail. jhpark@example.re.kr
"#;
        let p = parse_raw_text(raw);
        assert_eq!(p.company, "동해안산업연구원");
        assert_eq!(p.title, "원장");
        assert_eq!(p.name, "박지훈");
        assert_eq!(p.phones, vec!["054-555-1000"]);
        assert_eq!(p.faxes, vec!["054-555-1009"]);
        assert_eq!(p.mobiles, vec!["010-7777-6666"]);
        assert_eq!(p.emails, vec!["jhpark@example.re.kr"]);
    }

    #[test]
    fn handles_name_dept_title_and_dept_subdept_lines() {
        let raw1 = r#"
가상광역시
김 도 윤 투자지원과/기업협력팀장
010-1234-9999
dykim@example.go.kr
"#;
        let p1 = parse_raw_text(raw1);
        assert_eq!(p1.company, "가상광역시");
        assert_eq!(p1.name, "김도윤");
        assert_eq!(p1.department, "투자지원과");
        assert_eq!(p1.title, "기업협력팀장");

        let raw2 = r#"
신에너지과/그린자원팀
서 민 재
37000 경상북도 안동시 도청대로 10
"#;
        let p2 = parse_raw_text(raw2);
        assert_eq!(p2.department, "신에너지과 / 그린자원팀");
        assert_eq!(p2.title, "");
        assert_eq!(p2.name, "서민재");
    }

    #[test]
    fn rejects_slogans_degrees_and_garbled_lines() {
        let raw = r#"
90h님8념
위대한
청렴은
대한민국
내일
부시장
이학박사
정 수 현 (鄭 秀 賢)
39000 경상북도 구미시 시청로 55, 구미시청 4층
Tel. 054-400-1234
E-mail :shjung@korea.kr
Web. www.gumi.go.kr
"#;
        let p = parse_raw_text(raw);
        assert_eq!(p.name, "정수현");
        assert_eq!(p.company, "구미시");
        assert!(p.title.contains("부시장"));
        assert!(p.title.contains("이학박사"));
        assert_eq!(p.emails, vec!["shjung@korea.kr"]);
    }

    #[test]
    fn splits_metropolitan_org_and_policy_dept() {
        let raw = r#"
대구광역시 미래전략정책관
KOREA NATIONAL LAB
박 서 진
41542 대구광역시 북구 연암로 40
T 053.803.1111 F 053.220.1112 M 010.3333.4444
E sj@korea.kr
"#;
        let p = parse_raw_text(raw);
        assert_eq!(p.company, "대구광역시");
        assert_eq!(p.department, "미래전략정책관");
        assert_eq!(p.name, "박서진");
        assert_eq!(p.name_sub, "");
        assert_eq!(p.phones, vec!["053-803-1111"]);
        assert_eq!(p.faxes, vec!["053-220-1112"]);
        assert_eq!(p.mobiles, vec!["010-3333-4444"]);
    }

    #[test]
    fn handles_spaced_email_and_leading_punctuation_and_ocr_mobile_typo() {
        let raw = r#"
지역산업진흥원
산업육성실 / 실장 / 수석연구원
최 현 우
C.P 이0-2543-4084
E—mail : •.hwchoi@sample . or . kr
"#;
        let p = parse_raw_text(raw);
        assert_eq!(p.company, "지역산업진흥원");
        assert_eq!(p.department, "산업육성실");
        assert_eq!(p.title, "실장 / 수석연구원");
        assert_eq!(p.name, "최현우");
        assert_eq!(p.mobiles, vec!["010-2543-4084"]);
        assert_eq!(p.emails, vec!["hwchoi@sample.or.kr"]);
    }

    #[test]
    fn keeps_degree_compound_in_title_and_handles_dept_name_line() {
        let raw = r#"
남부테크노파크
정책기획단
단장 / 경제학 박사
산업입지과 강 태 민
M 010_5653_0522
"#;
        let p = parse_raw_text(raw);
        assert_eq!(p.company, "남부테크노파크");
        assert!(p.department.contains("정책기획단"));
        assert!(p.department.contains("산업입지과"));
        assert_eq!(p.title, "단장 / 경제학 박사");
        assert_eq!(p.name, "강태민");
        assert_eq!(p.mobiles, vec!["010-5653-0522"]);
    }

    #[test]
    fn strips_trailing_contact_suffix_from_address() {
        let raw = r#"
서울특별시 강남구 테헤란로 500, 10층 Tel. 02-555-7777 Fax. 02-555-7778
"#;
        let p = parse_raw_text(raw);
        assert_eq!(p.addresses, vec!["서울특별시 강남구 테헤란로 500, 10층"]);
        assert_eq!(p.phones, vec!["02-555-7777"]);
        assert_eq!(p.faxes, vec!["02-555-7778"]);
    }

    #[test]
    fn infers_province_company_from_branch_hall_address() {
        let raw = r#"
万뿦하1叢운대한민국
에너지정책과/철강자원팀
강 민 우
37563 경상북도 포항시 북구 흥해읍 동부청사로2, 경상북도 동부청사
Tel. 054-880-7672
E-mail mw@korea.kr
"#;
        let p = parse_raw_text(raw);
        assert_eq!(p.company, "경상북도");
        assert_eq!(p.name, "강민우");
        assert_eq!(p.department, "에너지정책과 / 철강자원팀");
    }

    #[test]
    fn normalizes_www_without_dot_and_excludes_broken_email_from_websites() {
        let raw = r#"
@broken.or.kr
wwwgb.go.kr
www sample.co.kr
"#;
        let p = parse_raw_text(raw);
        assert!(!p.websites.iter().any(|w| w.contains('@')));
        assert!(p.websites.contains(&"https://www.gb.go.kr".to_string()));
        assert!(p.websites.contains(&"https://www.sample.co.kr".to_string()));
    }

    #[test]
    fn extracts_hanja_credentials_postal_direct_and_sns() {
        let raw = r#"
가상연구원
홍 길 동 (洪 吉 童)
공학박사 / 기술사
T. 02-100-2000 직통 02-100-2001 M. 010-1234-5678
(06234) 서울특별시 강남구 테헤란로 123
facebook.com/sample_org instagram.com/sample_org
"#;
        let p = parse_raw_text(raw);
        assert_eq!(p.name, "홍길동");
        assert_eq!(p.name_hanja, "洪吉童");
        assert!(p.credentials.contains(&"공학박사".to_string()));
        assert!(p.credentials.contains(&"기술사".to_string()));
        assert_eq!(p.direct_phones, vec!["02-100-2001"]);
        assert_eq!(p.postal_code, "06234");
        assert!(p
            .sns_links
            .contains(&"https://facebook.com/sample_org".to_string()));
        assert!(p
            .sns_links
            .contains(&"https://instagram.com/sample_org".to_string()));
    }
}
