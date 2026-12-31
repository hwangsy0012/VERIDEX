//! Realistic executive sample cards + procedural logo/pattern/portrait artwork.

use veridex_core::{
    BackgroundType, BusinessCard, ColorFamily, ContactProfile, ForeignProfile, MemoFieldTag,
    VisualTheme,
};
use veridex_vision::generate_sample_artwork;

use crate::textures::encode_png;

pub struct GeneratedSample {
    pub card: BusinessCard,
    pub original_png: Option<Vec<u8>>,
    pub original_back_png: Option<Vec<u8>>,
    pub logo_png: Option<Vec<u8>>,
    pub portrait_png: Option<Vec<u8>>,
    pub background_png: Option<Vec<u8>>,
}

/// Creates 3 diverse executive business cards with real procedural logos, backgrounds, and a portrait.
pub fn build_sample_cards() -> Vec<GeneratedSample> {
    let mut c1 = BusinessCard::new(ContactProfile {
        name: "홍길동".into(),
        name_sub: "Hong Gil-dong".into(),
        company: "(주)테크노베이션".into(),
        company_sub: "TECHNOVATION Inc.".into(),
        department: "AI솔루션본부".into(),
        title: "수석연구원".into(),
        mobiles: vec!["010-1234-5678".into()],
        phones: vec!["02-987-6543".into()],
        faxes: vec!["02-987-6544".into()],
        emails: vec!["gildong@technovation.co.kr".into()],
        addresses: vec!["서울특별시 강남구 테헤란로 123, 14층".into()],
        websites: vec!["https://www.technovation.co.kr".into()],
        raw_ocr_text: "(주)테크노베이션 AI솔루션본부 수석연구원 홍길동 010-1234-5678".into(),
        foreign_profile: Some(ForeignProfile {
            language_hint: "EN".into(),
            name: "Gil-dong Hong".into(),
            company: "TECHNOVATION Inc.".into(),
            department: "AI Solutions Division".into(),
            title: "Principal Researcher".into(),
            mobiles: vec!["+82-10-1234-5678".into()],
            phones: vec!["+82-2-987-6543".into()],
            faxes: vec!["+82-2-987-6544".into()],
            emails: vec!["gildong@technovation.co.kr".into()],
            addresses: vec!["14F, 123 Teheran-ro, Gangnam-gu, Seoul 06133, Korea".into()],
            websites: vec!["https://www.technovation.co.kr".into()],
            raw_ocr_text: "TECHNOVATION Inc. Gil-dong Hong Principal Researcher".into(),
        }),
        ..Default::default()
    });
    c1.visual_theme = VisualTheme {
        background_type: BackgroundType::Pattern,
        primary_color: "#1B2E4B".into(),
        secondary_color: "#2C4872".into(),
        accent_color: "#C59A3D".into(),
        recommended_text_color: "#F8FAFC".into(),
        gradient_angle_deg: 135.0,
        overlay_opacity: 0.22,
        color_family: ColorFamily::NavyBlue,
    };
    c1.add_memo(
        MemoFieldTag::Phone,
        "직통 번호보다 오후 2시 이후 휴대폰 연락 선호",
        true,
        "pc-windows",
    );
    c1.add_memo(
        MemoFieldTag::Meeting,
        "2027년 1분기 신규 프로젝트 기술 미팅 진행 예정",
        false,
        "pc-windows",
    );
    c1.add_memo(
        MemoFieldTag::DepartmentTitle,
        "내년 상반기 본부장 승진 내정 참고",
        true,
        "pc-windows",
    );

    let mut c2 = BusinessCard::new(ContactProfile {
        name: "김서연".into(),
        name_sub: "Seoyeon Kim".into(),
        company: "한빛디자인스튜디오".into(),
        company_sub: "HANBIT DESIGN STUDIO".into(),
        department: "브랜드경험실".into(),
        title: "아트디렉터".into(),
        mobiles: vec!["010-9876-5432".into()],
        phones: vec!["02-345-6789".into()],
        emails: vec!["sy.kim@hanbitdesign.kr".into()],
        addresses: vec!["서울특별시 성동구 연무장길 45".into()],
        websites: vec!["https://hanbitdesign.kr".into()],
        raw_ocr_text: "한빛디자인스튜디오 브랜드경험실 아트디렉터 김서연".into(),
        ..Default::default()
    });
    c2.visual_theme = VisualTheme {
        background_type: BackgroundType::Pattern,
        primary_color: "#F5F1E9".into(),
        secondary_color: "#E4DCCB".into(),
        accent_color: "#8B5E34".into(),
        recommended_text_color: "#0F172A".into(),
        gradient_angle_deg: 120.0,
        overlay_opacity: 0.28,
        color_family: ColorFamily::GoldWarm,
    };
    c2.add_memo(
        MemoFieldTag::Company,
        "CI 리뉴얼 및 패키지 그래픽 분야 포트폴리오 우수",
        true,
        "pc-windows",
    );

    let mut c3 = BusinessCard::new(ContactProfile {
        name: "이정우".into(),
        name_sub: "Jungwoo Lee".into(),
        company: "법무법인 세종아크".into(),
        company_sub: "SEJONG ARC LAW".into(),
        department: "기업자문그룹".into(),
        title: "대표변호사".into(),
        mobiles: vec!["010-2244-8899".into()],
        phones: vec!["02-770-1004".into()],
        faxes: vec!["02-770-1009".into()],
        emails: vec!["jw.lee@sejongarc.law".into()],
        addresses: vec!["서울특별시 종로구 종로 33, 타워 B 22층".into()],
        websites: vec!["https://sejongarc.law".into()],
        raw_ocr_text: "법무법인 세종아크 대표변호사 이정우 기업자문그룹".into(),
        ..Default::default()
    });
    c3.visual_theme = VisualTheme {
        background_type: BackgroundType::Gradient,
        primary_color: "#14423C".into(),
        secondary_color: "#0F2925".into(),
        accent_color: "#D4AF37".into(),
        recommended_text_color: "#F8FAFC".into(),
        gradient_angle_deg: 145.0,
        overlay_opacity: 0.20,
        color_family: ColorFamily::GreenTeal,
    };
    c3.add_memo(
        MemoFieldTag::Email,
        "계약서 검토 요청 시 반드시 PDF + Word 병행 첨부",
        true,
        "pc-windows",
    );

    [c1, c2, c3]
        .into_iter()
        .enumerate()
        .map(|(idx, mut card)| {
            let art = generate_sample_artwork(idx);
            let original_png = encode_png(&art.original);
            let original_back_png = if idx == 0 {
                // Create a distinct clean back-side preview card for sample #1
                let back_img = art.background.clone();
                encode_png(&back_img)
            } else {
                None
            };
            let logo_png = encode_png(&art.logo);
            let portrait_png = art.portrait.as_ref().and_then(encode_png);
            let background_png = encode_png(&art.background);
            if original_png.is_some() {
                card.assets.original_front = Some("original.png".into());
            }
            if original_back_png.is_some() {
                card.assets.original_back = Some("original_back.png".into());
            }
            if logo_png.is_some() {
                card.assets.logo = Some("logo.png".into());
            }
            if portrait_png.is_some() {
                card.assets.portrait = Some("portrait.png".into());
            }
            if background_png.is_some() {
                card.assets.background = Some("background.png".into());
            }
            GeneratedSample {
                card,
                original_png,
                original_back_png,
                logo_png,
                portrait_png,
                background_png,
            }
        })
        .collect()
}
