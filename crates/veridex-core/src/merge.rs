//! Conflict-free deterministic merging between PC and Mobile card revisions.

use std::collections::BTreeMap;

use chrono::Utc;

use crate::model::{BusinessCard, CardMemo};

/// Result metadata produced when merging two versions of the same business card.
#[derive(Debug, Clone)]
pub struct MergeOutcome {
    pub card: BusinessCard,
    pub had_profile_conflict: bool,
    pub memos_added_from_remote: usize,
    pub memos_updated_from_remote: usize,
}

/// Deterministically merges `local` and `remote` versions of the same `BusinessCard`.
///
/// Rules:
/// - `profile`, `assets`, and `visual_theme` take the newer `(updated_at, revision)`.
/// - `memos` perform a **lossless union by `memo.id`**, keeping the newer `updated_at`
///   for each individual memo (preserving edits, `is_important` toggles, and deletions).
/// - `is_deleted` respects the newer card timestamp.
pub fn merge_cards(local: &BusinessCard, remote: &BusinessCard) -> MergeOutcome {
    debug_assert_eq!(local.id, remote.id, "cannot merge cards with different IDs");

    let remote_is_newer = (remote.updated_at, remote.revision) > (local.updated_at, local.revision);
    let had_profile_conflict =
        local.profile != remote.profile && local.updated_at != remote.updated_at;

    let mut merged = if remote_is_newer {
        remote.clone()
    } else {
        local.clone()
    };

    // Lossless ID-union merge for memos
    let mut memo_map: BTreeMap<String, CardMemo> = BTreeMap::new();
    for memo in &local.memos {
        memo_map.insert(memo.id.clone(), memo.clone());
    }

    let mut memos_added_from_remote = 0usize;
    let mut memos_updated_from_remote = 0usize;

    for rm in &remote.memos {
        match memo_map.get(&rm.id) {
            None => {
                memo_map.insert(rm.id.clone(), rm.clone());
                memos_added_from_remote += 1;
            }
            Some(lm) => {
                if rm.updated_at > lm.updated_at {
                    memo_map.insert(rm.id.clone(), rm.clone());
                    memos_updated_from_remote += 1;
                } else if rm.updated_at == lm.updated_at && rm.is_important && !lm.is_important {
                    // Tie-breaker: favor important flag to avoid dropping user emphasis
                    memo_map.insert(rm.id.clone(), rm.clone());
                    memos_updated_from_remote += 1;
                }
            }
        }
    }

    let mut merged_memos: Vec<CardMemo> = memo_map.into_values().collect();
    merged_memos.sort_by(|a, b| {
        a.created_at
            .cmp(&b.created_at)
            .then_with(|| a.id.cmp(&b.id))
    });
    merged.memos = merged_memos;

    // Ensure non-empty assets are preserved if the newer side didn't clear them intentionally
    if merged.assets.logo.is_none() && local.assets.logo.is_some() && !remote_is_newer {
        merged.assets.logo = local.assets.logo.clone();
    }
    if merged.assets.original_front.is_none() {
        merged.assets.original_front = local
            .assets
            .original_front
            .clone()
            .or_else(|| remote.assets.original_front.clone());
    }

    // Logical OR union for multi-device sync flags (preserve every true checkmark)
    let mut flags = BTreeMap::new();
    for (k, &v) in local
        .device_sync_flags
        .iter()
        .chain(remote.device_sync_flags.iter())
    {
        let entry = flags.entry(k.clone()).or_insert(false);
        *entry |= v;
    }
    merged.device_sync_flags = flags;

    merged.revision = local.revision.max(remote.revision) + 1;
    merged.created_at = local.created_at.min(remote.created_at);
    merged.updated_at = local.updated_at.max(remote.updated_at).max(Utc::now());

    MergeOutcome {
        card: merged,
        had_profile_conflict,
        memos_added_from_remote,
        memos_updated_from_remote,
    }
}

#[cfg(test)]
mod tests {
    use chrono::Duration;

    use super::*;
    use crate::model::{ContactProfile, MemoFieldTag};

    #[test]
    fn lossless_memo_union_preserves_pc_and_mobile_memos() {
        let mut pc = BusinessCard::new(ContactProfile {
            name: "김서연".into(),
            company: "한빛디자인".into(),
            title: "아트디렉터".into(),
            ..Default::default()
        });
        let base_time = pc.updated_at;
        let m1_id = pc.add_memo(MemoFieldTag::Meeting, "초기 미팅", false, "pc-windows");

        // Mobile diverges from same card
        let mut mobile = pc.clone();
        mobile.profile.title = "CD (크리에이티브 디렉터)".into();
        mobile.revision = pc.revision + 2;
        mobile.updated_at = base_time + Duration::seconds(60);
        // Mobile marks m1 important
        mobile.memos[0].is_important = true;
        mobile.memos[0].updated_at = base_time + Duration::seconds(45);
        // Mobile adds m2
        let mut m2 = CardMemo::new(MemoFieldTag::Phone, "모바일 추가 메모", true);
        m2.created_at = base_time + Duration::seconds(50);
        m2.updated_at = m2.created_at;
        mobile.memos.push(m2);

        // PC concurrently adds m3
        let mut m3 = CardMemo::new(MemoFieldTag::Email, "PC 추가 메모", false);
        m3.created_at = base_time + Duration::seconds(30);
        m3.updated_at = m3.created_at;
        pc.memos.push(m3);
        pc.updated_at = base_time + Duration::seconds(30);

        let outcome = merge_cards(&pc, &mobile);
        assert!(outcome.had_profile_conflict);
        assert_eq!(outcome.card.profile.title, "CD (크리에이티브 디렉터)");
        assert_eq!(outcome.card.memos.len(), 3);
        let merged_m1 = outcome.card.memos.iter().find(|m| m.id == m1_id).unwrap();
        assert!(merged_m1.is_important, "mobile importance toggle must win");
        assert_eq!(outcome.memos_added_from_remote, 1);
        assert_eq!(outcome.memos_updated_from_remote, 1);
        assert_eq!(outcome.card.important_memo_count(), 2);
    }

    #[test]
    fn merge_cards_unions_device_sync_flags() {
        let mut pc = BusinessCard::new(ContactProfile {
            name: "이민수".into(),
            company: "샘플".into(),
            ..Default::default()
        });
        pc.device_sync_flags.insert("is_PC".into(), true);
        pc.device_sync_flags.insert("is_Mobile".into(), false);

        let mut mobile = pc.clone();
        mobile.device_sync_flags.insert("is_PC".into(), false);
        mobile.device_sync_flags.insert("is_Mobile".into(), true);
        mobile.device_sync_flags.insert("is_Tablet".into(), true);

        let merged = merge_cards(&pc, &mobile).card;
        assert_eq!(merged.device_sync_flags.get("is_PC"), Some(&true));
        assert_eq!(merged.device_sync_flags.get("is_Mobile"), Some(&true));
        assert_eq!(merged.device_sync_flags.get("is_Tablet"), Some(&true));
    }
}
