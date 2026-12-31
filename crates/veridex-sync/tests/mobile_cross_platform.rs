//! Cross-platform mobile compatibility integration test.
//!
//! Simulates an external mobile app (iOS/Android) reading and writing the shared
//! `Veridex/` cloud folder layout directly (`index.json` + `cards/<uuid>/`),
//! including forward-compatible unknown fields that future mobile versions may add.

use chrono::{Duration, Utc};
use serde_json::{json, Value};
use tempfile::TempDir;
use veridex_core::MemoFieldTag;
use veridex_sync::{
    sha256_hex, sync_with_remote, LocalFolderRemoteStorage, LocalRepository, RemoteBackend,
};

#[tokio::test]
async fn mobile_json_v1_forward_compat_and_full_roundtrip() {
    let cloud_dir = TempDir::new().unwrap();
    let pc_dir = TempDir::new().unwrap();
    let mobile_dir = TempDir::new().unwrap();

    let card_id = "c1a2b3c4-d5e6-4f7a-8b9c-0d1e2f3a4b5c";
    let base_time = Utc::now() - Duration::minutes(10);
    let m1_id = "memo-mobile-001";
    let m2_id = "memo-mobile-002";

    // Distinct binary payloads simulating all 4 card image assets
    let orig_bytes = b"\x89PNG\r\n\x1a\nORIGINAL-MOBILE-CARD".to_vec();
    let logo_bytes = b"\x89PNG\r\n\x1a\nCOMPANY-LOGO-PNG".to_vec();
    let port_bytes = b"\x89PNG\r\n\x1a\nPORTRAIT-HEADSHOT".to_vec();
    let bg_bytes = b"\x89PNG\r\n\x1a\nPATTERN-BACKGROUND".to_vec();

    // 1. Mobile writes raw schema v1 JSON + 4 PNGs + index.json directly to cloud folder
    let card_folder = cloud_dir.path().join("cards").join(card_id);
    std::fs::create_dir_all(&card_folder).unwrap();
    std::fs::write(card_folder.join("original.png"), &orig_bytes).unwrap();
    std::fs::write(card_folder.join("logo.png"), &logo_bytes).unwrap();
    std::fs::write(card_folder.join("portrait.png"), &port_bytes).unwrap();
    std::fs::write(card_folder.join("background.png"), &bg_bytes).unwrap();

    let mobile_card_json = json!({
        "schema_version": 1,
        "id": card_id,
        "revision": 1,
        "created_at": base_time.to_rfc3339(),
        "updated_at": base_time.to_rfc3339(),
        "last_modified_device": "mobile-ios-18",
        "is_deleted": false,
        "mobile_ocr_confidence": 0.98,
        "geo_tag": { "lat": 37.5012, "lng": 127.0396, "venue": "COEX" },
        "profile": {
            "name": "서지현",
            "name_sub": "Jihyun Seo",
            "company": "노바바이오",
            "company_sub": "NovaBio Inc.",
            "department": "글로벌사업개발",
            "title": "본부장",
            "mobiles": ["010-8877-6655"],
            "phones": ["02-555-1234"],
            "faxes": [],
            "emails": ["jh.seo@novabio.kr"],
            "addresses": ["서울시 강남구 영동대로 513"],
            "websites": ["https://novabio.kr"],
            "extra_fields": [{ "label": "LinkedIn", "value": "in/jhseo" }],
            "raw_ocr_text": "노바바이오 서지현 본부장 010-8877-6655"
        },
        "assets": {
            "original_front": "original.png",
            "logo": "logo.png",
            "portrait": "portrait.png",
            "background": "background.png"
        },
        "visual_theme": {
            "background_type": "gradient",
            "primary_color": "#102A43",
            "secondary_color": "#334E68",
            "accent_color": "#D4AF37",
            "recommended_text_color": "#FFFFFF",
            "gradient_angle_deg": 135.0,
            "overlay_opacity": 0.25,
            "color_family": "navy_blue"
        },
        "memos": [
            {
                "id": m1_id,
                "field_tag": "meeting",
                "content": "바이오 컨벤션 부스 미팅",
                "is_important": false,
                "is_deleted": false,
                "mobile_voice_note_sec": 42,
                "created_at": base_time.to_rfc3339(),
                "updated_at": base_time.to_rfc3339()
            },
            {
                "id": m2_id,
                "field_tag": "email",
                "content": "NDA 초안 요청 예정",
                "is_important": true,
                "is_deleted": false,
                "created_at": (base_time + Duration::seconds(5)).to_rfc3339(),
                "updated_at": (base_time + Duration::seconds(5)).to_rfc3339()
            }
        ]
    });
    let card_json_bytes = serde_json::to_vec_pretty(&mobile_card_json).unwrap();
    std::fs::write(card_folder.join("card.json"), &card_json_bytes).unwrap();

    let index_json = json!({
        "schema_version": 1,
        "updated_at": base_time.to_rfc3339(),
        "entries": [
            {
                "id": card_id,
                "revision": 1,
                "updated_at": base_time.to_rfc3339(),
                "is_deleted": false,
                "content_hash": sha256_hex(&card_json_bytes),
                "name": "서지현",
                "company": "노바바이오"
            }
        ]
    });
    std::fs::write(
        cloud_dir.path().join("index.json"),
        serde_json::to_vec_pretty(&index_json).unwrap(),
    )
    .unwrap();

    let backend =
        RemoteBackend::LocalFolder(LocalFolderRemoteStorage::new(cloud_dir.path()).unwrap());

    // 2. PC hydrates mobile-authored card + all 4 PNG assets
    let mut pc_repo = LocalRepository::open(pc_dir.path()).unwrap();
    let r1 = sync_with_remote(&mut pc_repo, &backend).await.unwrap();
    assert_eq!(r1.pulled, 1);

    let pc_card = pc_repo.get_card(card_id).unwrap().unwrap();
    assert_eq!(pc_card.profile.name, "서지현");
    assert_eq!(pc_card.profile.company, "노바바이오");
    assert_eq!(pc_card.memos.len(), 2);
    assert_eq!(pc_card.important_memo_count(), 1);
    assert_eq!(pc_card.visual_theme.primary_color, "#102A43");

    for (fname, expected) in [
        ("original.png", &orig_bytes),
        ("logo.png", &logo_bytes),
        ("portrait.png", &port_bytes),
        ("background.png", &bg_bytes),
    ] {
        let local_bytes = pc_repo
            .assets()
            .read_asset_bytes(card_id, fname)
            .unwrap()
            .unwrap();
        assert_eq!(sha256_hex(&local_bytes), sha256_hex(expected));
    }

    // 3. Mobile repo also syncs initial baseline
    let mut mobile_repo = LocalRepository::open(mobile_dir.path()).unwrap();
    let rm1 = sync_with_remote(&mut mobile_repo, &backend).await.unwrap();
    assert_eq!(rm1.pulled, 1);

    // 4. PC edits profile, toggles m1 important = true, adds a PC memo
    pc_repo
        .set_memo_important(card_id, m1_id, true, "pc-windows")
        .unwrap();
    pc_repo
        .add_memo(
            card_id,
            MemoFieldTag::Phone,
            "PC에서 후속 통화 완료",
            false,
            "pc-windows",
        )
        .unwrap();
    let mut pc_edited = pc_repo.get_card(card_id).unwrap().unwrap();
    pc_edited.profile.title = "부사장 (승진)".into();
    pc_edited.updated_at = base_time + Duration::seconds(90);
    pc_repo.upsert_card(&pc_edited, true).unwrap();

    // 5. Mobile concurrently updates m2 text and adds a new mobile memo
    mobile_repo
        .update_memo(
            card_id,
            m2_id,
            MemoFieldTag::Email,
            "NDA 서명본 회신 완료",
            true,
            "mobile-ios-18",
        )
        .unwrap();
    mobile_repo
        .add_memo(
            card_id,
            MemoFieldTag::Address,
            "강남 미팅룸 3층 방문 예정",
            true,
            "mobile-ios-18",
        )
        .unwrap();
    let mut mob_edited = mobile_repo.get_card(card_id).unwrap().unwrap();
    mob_edited.updated_at = base_time + Duration::seconds(60);
    mobile_repo.upsert_card(&mob_edited, true).unwrap();

    // 6. Mobile pushes first, PC merges & pushes, Mobile pulls final converged state
    let rm2 = sync_with_remote(&mut mobile_repo, &backend).await.unwrap();
    assert_eq!(rm2.pushed, 1);

    let r2 = sync_with_remote(&mut pc_repo, &backend).await.unwrap();
    assert_eq!(r2.merged, 1);

    let rm3 = sync_with_remote(&mut mobile_repo, &backend).await.unwrap();
    assert_eq!(rm3.pulled, 1);

    let final_pc = pc_repo.get_card(card_id).unwrap().unwrap();
    let final_mob = mobile_repo.get_card(card_id).unwrap().unwrap();

    assert_eq!(final_pc.profile.title, "부사장 (승진)");
    assert_eq!(final_mob.profile.title, "부사장 (승진)");
    assert_eq!(final_pc.memos.len(), 4);
    assert_eq!(final_mob.memos.len(), 4);
    assert!(
        final_mob
            .memos
            .iter()
            .find(|m| m.id == m1_id)
            .unwrap()
            .is_important
    );
    assert_eq!(
        final_pc
            .memos
            .iter()
            .find(|m| m.id == m2_id)
            .unwrap()
            .content,
        "NDA 서명본 회신 완료"
    );
    assert_eq!(final_pc.important_memo_count(), 3);
    assert_eq!(final_mob.important_memo_count(), 3);

    // 7. Verify raw cloud index.json remains valid JSON schema v1
    let raw_index: Value = serde_json::from_str(
        &std::fs::read_to_string(cloud_dir.path().join("index.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(raw_index["schema_version"], 1);
    assert_eq!(raw_index["entries"][0]["id"], card_id);

    // 8. Verify all 4 binary assets remain byte-for-byte intact in cloud folder
    for (fname, expected) in [
        ("original.png", &orig_bytes),
        ("logo.png", &logo_bytes),
        ("portrait.png", &port_bytes),
        ("background.png", &bg_bytes),
    ] {
        let cloud_bytes = std::fs::read(card_folder.join(fname)).unwrap();
        assert_eq!(sha256_hex(&cloud_bytes), sha256_hex(expected));
    }
}
