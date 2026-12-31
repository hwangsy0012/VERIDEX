//! Bidirectional delta synchronization and conflict-free merge engine.
//!
//! Coordinates `LocalRepository` (SQLite + local `cards/<uuid>/`) against any
//! `RemoteBackend` (Google Drive API v3 or desktop-synced local folder) using
//! deterministic `veridex_core::merge_cards` lossless memo ID-union merging.

use std::collections::{BTreeMap, BTreeSet};

use chrono::Utc;
use veridex_core::{merge_cards, BusinessCard, IndexEntry};

use crate::error::Result;
use crate::local_db::LocalRepository;
use crate::remote::RemoteBackend;

/// Summary produced by a single bidirectional sync pass.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyncReport {
    pub pushed: usize,
    pub pulled: usize,
    pub merged: usize,
    pub skipped: usize,
    pub profile_conflicts: usize,
    pub memos_added_from_remote: usize,
    pub index_updated: bool,
}

impl SyncReport {
    pub fn total_changes(&self) -> usize {
        self.pushed + self.pulled + self.merged
    }

    pub fn summary_ko(&self) -> String {
        if self.total_changes() == 0 {
            return format!("동기화 완료 (변경 없음, {}건 최신)", self.skipped);
        }
        let mut parts = Vec::new();
        if self.pushed > 0 {
            parts.push(format!("업로드 {}건", self.pushed));
        }
        if self.pulled > 0 {
            parts.push(format!("수신 {}건", self.pulled));
        }
        if self.merged > 0 {
            parts.push(format!("병합 {}건", self.merged));
        }
        if self.memos_added_from_remote > 0 {
            parts.push(format!("원격 메모 +{}건", self.memos_added_from_remote));
        }
        format!("동기화 완료 ({})", parts.join(", "))
    }
}

/// Runs a full bidirectional delta sync between `repo` and `remote`.
///
/// Guarantees:
/// - New local cards (and tombstones) are pushed to remote and registered in `index.json`.
/// - New remote cards are hydrated locally along with all image assets.
/// - Concurrent edits on PC & mobile are merged via `merge_cards` (lossless memo ID-union).
/// - Unchanged assets are skipped via SHA-256 comparison inside `RemoteBackend`.
pub async fn sync_with_remote(
    repo: &mut LocalRepository,
    remote: &RemoteBackend,
) -> Result<SyncReport> {
    let mut report = SyncReport::default();

    let remote_index_existed = remote.read_index().await?;
    let had_index = remote_index_existed.is_some();
    let mut index = remote_index_existed.unwrap_or_default();

    let local_cards: BTreeMap<String, BusinessCard> = repo
        .list_all_cards_including_deleted()?
        .into_iter()
        .map(|c| (c.id.clone(), c))
        .collect();

    let remote_entries: BTreeMap<String, IndexEntry> = index
        .entries
        .iter()
        .map(|e| (e.id.clone(), e.clone()))
        .collect();

    let all_ids: BTreeSet<String> = local_cards
        .keys()
        .chain(remote_entries.keys())
        .cloned()
        .collect();

    for card_id in all_ids {
        let local_opt = local_cards.get(&card_id);
        let remote_opt = remote_entries.get(&card_id);

        match (local_opt, remote_opt) {
            // Case 1: Only exists locally -> push card + assets to remote
            (Some(local_card), None) => {
                let meta = repo.get_sync_meta(&card_id)?;
                let hash = meta
                    .as_ref()
                    .map(|m| m.content_hash.clone())
                    .unwrap_or_default();
                remote.upload_card_and_assets(repo, local_card).await?;
                repo.mark_synced(&card_id, local_card.revision, &hash)?;
                index.upsert_entry(index_entry_from(local_card, hash));
                report.pushed += 1;
                report.index_updated = true;
            }

            // Case 2: Only exists remotely -> pull card + assets into local DB
            (None, Some(remote_entry)) => {
                match remote.download_card_and_assets(repo, &card_id).await {
                    Ok(downloaded) => {
                        let hash = if !remote_entry.content_hash.is_empty() {
                            remote_entry.content_hash.clone()
                        } else {
                            repo.get_sync_meta(&card_id)?
                                .map(|m| m.content_hash)
                                .unwrap_or_default()
                        };
                        repo.mark_synced(&card_id, downloaded.revision, &hash)?;
                        report.pulled += 1;
                    }
                    Err(_) if remote_entry.is_deleted => {
                        // Tombstone entry whose payload was pruned remotely
                        report.skipped += 1;
                    }
                    Err(err) => return Err(err),
                }
            }

            // Case 3: Exists on both sides -> delta compare / conflict-free merge
            (Some(local_card), Some(remote_entry)) => {
                let meta = repo.get_sync_meta(&card_id)?;
                let local_dirty = meta.as_ref().is_none_or(|m| m.dirty);
                let local_hash = meta
                    .as_ref()
                    .map(|m| m.content_hash.clone())
                    .unwrap_or_default();
                let local_synced_hash = meta
                    .as_ref()
                    .map(|m| m.last_synced_hash.clone())
                    .unwrap_or_default();
                let local_remote_rev = meta.as_ref().map_or(0, |m| m.remote_revision);

                let baseline_hash = if !local_synced_hash.is_empty() {
                    &local_synced_hash
                } else {
                    &local_hash
                };
                let remote_changed = remote_entry.revision > local_remote_rev
                    || (!remote_entry.content_hash.is_empty()
                        && remote_entry.content_hash != *baseline_hash);

                if !local_dirty && !remote_changed {
                    report.skipped += 1;
                    continue;
                }

                if local_dirty && !remote_changed {
                    remote.upload_card_and_assets(repo, local_card).await?;
                    repo.mark_synced(&card_id, local_card.revision, &local_hash)?;
                    index.upsert_entry(index_entry_from(local_card, local_hash));
                    report.pushed += 1;
                    report.index_updated = true;
                    continue;
                }

                if !local_dirty && remote_changed {
                    let downloaded = remote.download_card_and_assets(repo, &card_id).await?;
                    let new_hash = if !remote_entry.content_hash.is_empty() {
                        remote_entry.content_hash.clone()
                    } else {
                        repo.get_sync_meta(&card_id)?
                            .map(|m| m.content_hash)
                            .unwrap_or_default()
                    };
                    repo.mark_synced(&card_id, downloaded.revision, &new_hash)?;
                    report.pulled += 1;
                    continue;
                }

                // Both local and remote changed -> lossless deterministic merge
                let Some(remote_card) = remote.read_card_json(&card_id).await? else {
                    remote.upload_card_and_assets(repo, local_card).await?;
                    repo.mark_synced(&card_id, local_card.revision, &local_hash)?;
                    index.upsert_entry(index_entry_from(local_card, local_hash));
                    report.pushed += 1;
                    report.index_updated = true;
                    continue;
                };

                let outcome = merge_cards(local_card, &remote_card);
                let merged = outcome.card;

                // Hydrate any assets referenced by the merged card that are missing locally
                for filename in merged.assets.all_filenames() {
                    if repo.asset_path(&card_id, filename).is_none() {
                        if let Some(bytes) = remote.read_asset(&card_id, filename).await? {
                            repo.save_asset(&card_id, filename, &bytes)?;
                        }
                    }
                }

                let merged_hash = repo.upsert_card(&merged, false)?;
                remote.upload_card_and_assets(repo, &merged).await?;
                repo.mark_synced(&card_id, merged.revision, &merged_hash)?;
                index.upsert_entry(index_entry_from(&merged, merged_hash));

                report.merged += 1;
                if outcome.had_profile_conflict {
                    report.profile_conflicts += 1;
                }
                report.memos_added_from_remote += outcome.memos_added_from_remote;
                report.index_updated = true;
            }

            (None, None) => {}
        }
    }

    if report.index_updated || !had_index {
        index.updated_at = Utc::now();
        remote.write_index(&index).await?;
        report.index_updated = true;
    }

    Ok(report)
}

fn index_entry_from(card: &BusinessCard, content_hash: String) -> IndexEntry {
    IndexEntry {
        id: card.id.clone(),
        revision: card.revision,
        updated_at: card.updated_at,
        is_deleted: card.is_deleted,
        content_hash,
        name: card.profile.name.clone(),
        company: card.profile.company.clone(),
    }
}

#[cfg(test)]
mod tests {
    use chrono::Duration;
    use tempfile::TempDir;
    use veridex_core::{ContactProfile, MemoFieldTag, SortOrder};

    use super::*;
    use crate::folder_remote::LocalFolderRemoteStorage;

    #[tokio::test]
    async fn bidirectional_multi_device_sync_merges_concurrent_edits_and_tombstones() {
        let pc_dir = TempDir::new().unwrap();
        let cloud_dir = TempDir::new().unwrap();
        let mobile_dir = TempDir::new().unwrap();

        let mut pc = LocalRepository::open(pc_dir.path()).unwrap();
        let mut mobile = LocalRepository::open(mobile_dir.path()).unwrap();
        let backend =
            RemoteBackend::LocalFolder(LocalFolderRemoteStorage::new(cloud_dir.path()).unwrap());

        // 1. PC creates card A with logo & initial memo and pushes to cloud
        let mut card_a = BusinessCard::new(ContactProfile {
            name: "강민재".into(),
            company: "세연벤처스".into(),
            title: "심사역".into(),
            mobiles: vec!["010-1234-5678".into()],
            ..Default::default()
        });
        card_a.assets.logo = Some("logo.png".into());
        let a_id = card_a.id.clone();
        let m1_id = card_a.add_memo(MemoFieldTag::Meeting, "초기 투자 검토", false, "pc-windows");
        pc.save_asset(&a_id, "logo.png", b"LOGO-V1").unwrap();
        pc.upsert_card(&card_a, true).unwrap();

        let r1 = sync_with_remote(&mut pc, &backend).await.unwrap();
        assert_eq!(r1.pushed, 1);
        assert_eq!(pc.dirty_card_count().unwrap(), 0);

        // 2. Mobile hydrates card A from cloud
        let r2 = sync_with_remote(&mut mobile, &backend).await.unwrap();
        assert_eq!(r2.pulled, 1);
        assert!(mobile.asset_path(&a_id, "logo.png").is_some());

        // 3. Offline divergence: PC edits card A (adds memo m2 + adds card B),
        //    Mobile concurrently edits card A (updates title, toggles m1 important, adds memo m3)
        let mut pc_a = pc.get_card(&a_id).unwrap().unwrap();
        pc_a.add_memo(
            MemoFieldTag::Email,
            "PC 후속 IR 자료 발송",
            false,
            "pc-windows",
        );
        pc_a.updated_at = card_a.updated_at + Duration::seconds(20);
        pc.upsert_card(&pc_a, true).unwrap();

        let card_b = BusinessCard::new(ContactProfile {
            name: "윤하린".into(),
            company: "오름법률".into(),
            ..Default::default()
        });
        let b_id = card_b.id.clone();
        pc.upsert_card(&card_b, true).unwrap();

        let mut mob_a = mobile.get_card(&a_id).unwrap().unwrap();
        mob_a.profile.title = "수석 심사역".into();
        let m1_mob = mob_a.memos.iter_mut().find(|m| m.id == m1_id).unwrap();
        m1_mob.is_important = true;
        m1_mob.updated_at = card_a.updated_at + Duration::seconds(50);
        mob_a.add_memo(MemoFieldTag::Phone, "모바일 통화 메모", true, "mobile-ios");
        mob_a.revision += 2;
        mob_a.updated_at = card_a.updated_at + Duration::seconds(60);
        mobile.upsert_card(&mob_a, true).unwrap();

        // 4. Mobile pushes first; PC syncs second and must merge without data loss
        let r3 = sync_with_remote(&mut mobile, &backend).await.unwrap();
        assert_eq!(r3.pushed, 1);

        let r4 = sync_with_remote(&mut pc, &backend).await.unwrap();
        assert_eq!(r4.pushed, 1, "card B should be pushed");
        assert_eq!(r4.merged, 1, "card A should be merged");
        assert_eq!(r4.profile_conflicts, 1);
        assert_eq!(r4.memos_added_from_remote, 1);

        // 5. Mobile pulls merged state so both devices converge identically
        let r5 = sync_with_remote(&mut mobile, &backend).await.unwrap();
        assert_eq!(r5.pulled, 2);

        let pc_final = pc.get_card(&a_id).unwrap().unwrap();
        let mob_final = mobile.get_card(&a_id).unwrap().unwrap();
        assert_eq!(pc_final.profile.title, "수석 심사역");
        assert_eq!(mob_final.profile.title, "수석 심사역");
        assert_eq!(pc_final.memos.len(), 3);
        assert_eq!(mob_final.memos.len(), 3);
        assert!(
            pc_final
                .memos
                .iter()
                .find(|m| m.id == m1_id)
                .unwrap()
                .is_important
        );
        assert_eq!(pc_final.important_memo_count(), 2);
        assert!(mobile.get_card(&b_id).unwrap().is_some());

        // 6. Soft-delete propagation: PC deletes card B -> mobile receives tombstone
        pc.soft_delete_card(&b_id, "pc-windows").unwrap();
        let r6 = sync_with_remote(&mut pc, &backend).await.unwrap();
        assert_eq!(r6.pushed, 1);
        let r7 = sync_with_remote(&mut mobile, &backend).await.unwrap();
        assert_eq!(r7.pulled, 1);
        assert_eq!(mobile.list_cards(SortOrder::UpdatedDesc).unwrap().len(), 1);
        assert!(mobile.get_card(&b_id).unwrap().unwrap().is_deleted);

        // 7. Re-sync with no changes skips everything
        let r8 = sync_with_remote(&mut pc, &backend).await.unwrap();
        assert_eq!(r8.total_changes(), 0);
        assert_eq!(r8.skipped, 2);
    }
}
