//! Local SQLite repository paired with `AssetStore` for offline-first storage.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use tracing::info;
use veridex_core::{BusinessCard, CardMemo, MemoFieldTag, SearchFilter, SortOrder};

use crate::assets::AssetStore;
use crate::error::{Result, SyncError};

/// Search hit returned by `LocalRepository::search_cards`.
#[derive(Debug, Clone)]
pub struct SearchHit {
    pub card: BusinessCard,
    pub matched_in_memo: bool,
}

/// Sync tracking metadata for a single business card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardSyncMeta {
    pub card_id: String,
    pub local_revision: u64,
    pub remote_revision: u64,
    pub content_hash: String,
    pub dirty: bool,
    pub last_synced_at: Option<DateTime<Utc>>,
}

/// Local SQLite + file-asset repository powering VERIDEX offline-first workflows.
pub struct LocalRepository {
    conn: Connection,
    assets: AssetStore,
    db_path: PathBuf,
}

impl LocalRepository {
    /// Opens or initializes a VERIDEX workspace directory (creating `veridex.db` and `cards/`).
    pub fn open(data_dir: impl Into<PathBuf>) -> Result<Self> {
        let dir = data_dir.into();
        std::fs::create_dir_all(&dir)?;
        let db_path = dir.join("veridex.db");
        let conn = Connection::open(&db_path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "busy_timeout", 5000)?;
        let assets = AssetStore::new(&dir)?;
        let repo = Self {
            conn,
            assets,
            db_path,
        };
        repo.init_schema()?;
        info!(db = %repo.db_path.display(), "Opened local VERIDEX repository");
        Ok(repo)
    }

    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    pub fn assets(&self) -> &AssetStore {
        &self.assets
    }

    pub fn data_dir(&self) -> &Path {
        self.assets.root()
    }

    fn init_schema(&self) -> Result<()> {
        self.conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS cards (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL DEFAULT '',
                company TEXT NOT NULL DEFAULT '',
                department TEXT NOT NULL DEFAULT '',
                title TEXT NOT NULL DEFAULT '',
                primary_phone TEXT NOT NULL DEFAULT '',
                primary_phone_digits TEXT NOT NULL DEFAULT '',
                color_family TEXT NOT NULL DEFAULT 'monochrome',
                revision INTEGER NOT NULL DEFAULT 1,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                is_deleted INTEGER NOT NULL DEFAULT 0,
                important_memo_count INTEGER NOT NULL DEFAULT 0,
                memo_count INTEGER NOT NULL DEFAULT 0,
                card_json TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS memos (
                id TEXT PRIMARY KEY,
                card_id TEXT NOT NULL,
                field_tag TEXT NOT NULL,
                content TEXT NOT NULL,
                is_important INTEGER NOT NULL DEFAULT 0,
                is_deleted INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                FOREIGN KEY (card_id) REFERENCES cards(id) ON DELETE CASCADE
            );

            CREATE INDEX IF NOT EXISTS idx_memos_card_id ON memos(card_id);
            CREATE INDEX IF NOT EXISTS idx_memos_important ON memos(is_important);
            CREATE INDEX IF NOT EXISTS idx_cards_updated ON cards(updated_at);
            CREATE INDEX IF NOT EXISTS idx_cards_company ON cards(company);

            CREATE TABLE IF NOT EXISTS sync_state (
                card_id TEXT PRIMARY KEY,
                local_revision INTEGER NOT NULL DEFAULT 1,
                remote_revision INTEGER NOT NULL DEFAULT 0,
                content_hash TEXT NOT NULL DEFAULT '',
                dirty INTEGER NOT NULL DEFAULT 1,
                last_synced_at TEXT,
                FOREIGN KEY (card_id) REFERENCES cards(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS app_settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );

            CREATE VIRTUAL TABLE IF NOT EXISTS cards_fts USING fts5(
                card_id UNINDEXED,
                name,
                company,
                department,
                title,
                phones,
                phones_digits,
                emails,
                addresses,
                websites,
                memos_text,
                raw_ocr_text,
                tokenize = 'unicode61 remove_diacritics 2'
            );
            "#,
        )?;
        self.backfill_fts_if_needed()?;
        Ok(())
    }

    fn backfill_fts_if_needed(&self) -> Result<()> {
        let active_cards: i64 =
            self.conn
                .query_row("SELECT COUNT(*) FROM cards WHERE is_deleted = 0", [], |r| {
                    r.get(0)
                })?;
        let indexed_rows: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM cards_fts", [], |r| r.get(0))?;
        if active_cards > 0 && indexed_rows != active_cards {
            let cards = self.list_cards(SortOrder::UpdatedDesc)?;
            self.conn.execute("DELETE FROM cards_fts", [])?;
            for card in &cards {
                Self::index_card_fts(&self.conn, card)?;
            }
        }
        Ok(())
    }

    fn index_card_fts(conn: &Connection, card: &BusinessCard) -> Result<()> {
        conn.execute("DELETE FROM cards_fts WHERE card_id = ?1", params![card.id])?;
        if card.is_deleted {
            return Ok(());
        }
        let p = &card.profile;
        let all_phones: Vec<&str> = p
            .mobiles
            .iter()
            .chain(p.phones.iter())
            .chain(p.faxes.iter())
            .map(String::as_str)
            .collect();
        let phones_joined = all_phones.join(" ");
        let phones_digits: String = all_phones
            .iter()
            .map(|s| s.chars().filter(|c| c.is_ascii_digit()).collect::<String>())
            .collect::<Vec<_>>()
            .join(" ");
        let memos_text = card
            .active_memos()
            .map(|m| format!("{} {}", m.field_tag.label_ko(), m.content))
            .collect::<Vec<_>>()
            .join(" ");
        conn.execute(
            r#"
            INSERT INTO cards_fts (
                card_id, name, company, department, title, phones, phones_digits,
                emails, addresses, websites, memos_text, raw_ocr_text
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
            "#,
            params![
                card.id,
                format!("{} {}", p.name, p.name_sub),
                format!("{} {}", p.company, p.company_sub),
                p.department,
                p.title,
                phones_joined,
                phones_digits,
                p.emails.join(" "),
                p.addresses.join(" "),
                p.websites.join(" "),
                memos_text,
                p.raw_ocr_text,
            ],
        )?;
        Ok(())
    }

    /// Saves or updates a card in SQLite and writes `cards/<uuid>/card.json`.
    pub fn upsert_card(&mut self, card: &BusinessCard, mark_dirty: bool) -> Result<String> {
        let content_hash = self.assets.write_card_json(card)?;
        let card_json = serde_json::to_string(card)?;
        let primary_phone = card.profile.primary_phone().unwrap_or("");
        let digits: String = primary_phone
            .chars()
            .filter(|c| c.is_ascii_digit())
            .collect();
        let color_family = serde_json::to_string(&card.visual_theme.color_family)
            .unwrap_or_else(|_| "\"monochrome\"".to_string())
            .trim_matches('"')
            .to_string();
        let important_count = card.important_memo_count() as i64;
        let memo_count = card.active_memo_count() as i64;

        let tx = self.conn.transaction()?;
        tx.execute(
            r#"
            INSERT INTO cards (
                id, name, company, department, title, primary_phone, primary_phone_digits,
                color_family, revision, created_at, updated_at, is_deleted,
                important_memo_count, memo_count, card_json
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
            ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                company = excluded.company,
                department = excluded.department,
                title = excluded.title,
                primary_phone = excluded.primary_phone,
                primary_phone_digits = excluded.primary_phone_digits,
                color_family = excluded.color_family,
                revision = excluded.revision,
                updated_at = excluded.updated_at,
                is_deleted = excluded.is_deleted,
                important_memo_count = excluded.important_memo_count,
                memo_count = excluded.memo_count,
                card_json = excluded.card_json
            "#,
            params![
                card.id,
                card.profile.name,
                card.profile.company,
                card.profile.department,
                card.profile.title,
                primary_phone,
                digits,
                color_family,
                card.revision as i64,
                card.created_at.to_rfc3339(),
                card.updated_at.to_rfc3339(),
                if card.is_deleted { 1 } else { 0 },
                important_count,
                memo_count,
                card_json,
            ],
        )?;

        // Rebuild memo rows cleanly for this card
        tx.execute("DELETE FROM memos WHERE card_id = ?1", params![card.id])?;
        for memo in &card.memos {
            let tag = memo.field_tag.label_ko();
            tx.execute(
                r#"
                INSERT INTO memos (id, card_id, field_tag, content, is_important, is_deleted, created_at, updated_at)
                VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                "#,
                params![
                    memo.id,
                    card.id,
                    tag,
                    memo.content,
                    if memo.is_important { 1 } else { 0 },
                    if memo.is_deleted { 1 } else { 0 },
                    memo.created_at.to_rfc3339(),
                    memo.updated_at.to_rfc3339(),
                ],
            )?;
        }

        let dirty_int = if mark_dirty { 1 } else { 0 };
        tx.execute(
            r#"
            INSERT INTO sync_state (card_id, local_revision, remote_revision, content_hash, dirty)
            VALUES (?1, ?2, 0, ?3, ?4)
            ON CONFLICT(card_id) DO UPDATE SET
                local_revision = excluded.local_revision,
                content_hash = excluded.content_hash,
                dirty = CASE WHEN ?4 = 1 THEN 1 ELSE sync_state.dirty END
            "#,
            params![card.id, card.revision as i64, content_hash, dirty_int],
        )?;

        Self::index_card_fts(&tx, card)?;
        tx.commit()?;
        Ok(content_hash)
    }

    /// Searches active cards using SQLite FTS5 across profile, phones, emails, addresses, memos, and OCR text.
    pub fn search_cards(&self, filter: &SearchFilter, order: SortOrder) -> Result<Vec<SearchHit>> {
        let q = filter.query.trim();
        let q_lower = q.to_lowercase();
        let q_digits: String = q.chars().filter(|c| c.is_ascii_digit()).collect();

        let base_cards = if q.is_empty() {
            self.list_cards(order)?
        } else {
            let fts_match = build_fts_query(q);
            let mut matched_ids = Vec::new();
            if let Some(expr) = fts_match {
                let sql = "SELECT card_id FROM cards_fts WHERE cards_fts MATCH ?1";
                if let Ok(mut stmt) = self.conn.prepare(sql) {
                    if let Ok(rows) = stmt.query_map(params![expr], |r| r.get::<_, String>(0)) {
                        for r in rows.flatten() {
                            matched_ids.push(r);
                        }
                    }
                }
            }
            // Also include exact substring matches (handles partial Korean syllables & phone suffixes)
            let all_cards = self.list_cards(order)?;
            all_cards
                .into_iter()
                .filter(|c| {
                    matched_ids.iter().any(|id| id == &c.id)
                        || card_contains_query(c, &q_lower, &q_digits)
                })
                .collect()
        };

        let mut hits = Vec::new();
        for card in base_cards {
            if filter.only_with_important_memos && card.important_memo_count() == 0 {
                continue;
            }
            if let Some(ref comp) = filter.company_filter {
                if card.profile.company != *comp {
                    continue;
                }
            }
            if let Some(ref tag) = filter.memo_tag_filter {
                if !card.active_memos().any(|m| &m.field_tag == tag) {
                    continue;
                }
            }
            if let Some(cf) = filter.color_family_filter {
                if card.visual_theme.color_family != cf {
                    continue;
                }
            }
            let matched_in_memo = !q_lower.is_empty()
                && card
                    .active_memos()
                    .any(|m| m.content.to_lowercase().contains(&q_lower));
            hits.push(SearchHit {
                card,
                matched_in_memo,
            });
        }
        Ok(hits)
    }

    /// Retrieves a single card by ID (including tombstoned cards if present).
    pub fn get_card(&self, card_id: &str) -> Result<Option<BusinessCard>> {
        let json: Option<String> = self
            .conn
            .query_row(
                "SELECT card_json FROM cards WHERE id = ?1",
                params![card_id],
                |row| row.get(0),
            )
            .optional()?;
        match json {
            Some(s) => Ok(Some(serde_json::from_str(&s)?)),
            None => Ok(None),
        }
    }

    /// Lists all active (non-deleted) cards sorted by `order`.
    pub fn list_cards(&self, order: SortOrder) -> Result<Vec<BusinessCard>> {
        let order_clause = match order {
            SortOrder::UpdatedDesc => "updated_at DESC",
            SortOrder::CreatedDesc => "created_at DESC",
            SortOrder::NameAsc => "name COLLATE NOCASE ASC, company COLLATE NOCASE ASC",
            SortOrder::CompanyAsc => "company COLLATE NOCASE ASC, name COLLATE NOCASE ASC",
        };
        let sql =
            format!("SELECT card_json FROM cards WHERE is_deleted = 0 ORDER BY {order_clause}");
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        let mut cards = Vec::new();
        for row in rows {
            cards.push(serde_json::from_str(&row?)?);
        }
        Ok(cards)
    }

    /// Lists every card including soft-deleted tombstones (used by sync engine).
    pub fn list_all_cards_including_deleted(&self) -> Result<Vec<BusinessCard>> {
        let mut stmt = self
            .conn
            .prepare("SELECT card_json FROM cards ORDER BY updated_at DESC")?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        let mut cards = Vec::new();
        for row in rows {
            cards.push(serde_json::from_str(&row?)?);
        }
        Ok(cards)
    }

    /// Marks a card as soft-deleted so deletions propagate cleanly to mobile/cloud.
    pub fn soft_delete_card(&mut self, card_id: &str, device: &str) -> Result<BusinessCard> {
        let mut card = self
            .get_card(card_id)?
            .ok_or_else(|| SyncError::NotFound(card_id.to_string()))?;
        card.is_deleted = true;
        card.touch(device);
        self.upsert_card(&card, true)?;
        Ok(card)
    }

    /// Appends a cumulative memo to the given card.
    pub fn add_memo(
        &mut self,
        card_id: &str,
        tag: MemoFieldTag,
        content: impl Into<String>,
        is_important: bool,
        device: &str,
    ) -> Result<CardMemo> {
        let mut card = self
            .get_card(card_id)?
            .ok_or_else(|| SyncError::NotFound(card_id.to_string()))?;
        let memo_id = card.add_memo(tag, content, is_important, device);
        self.upsert_card(&card, true)?;
        card.memos
            .into_iter()
            .find(|m| m.id == memo_id)
            .ok_or_else(|| SyncError::MemoNotFound(memo_id))
    }

    /// Updates a memo's tag, text content, and/or importance flag.
    pub fn update_memo(
        &mut self,
        card_id: &str,
        memo_id: &str,
        tag: MemoFieldTag,
        content: impl Into<String>,
        is_important: bool,
        device: &str,
    ) -> Result<BusinessCard> {
        let mut card = self
            .get_card(card_id)?
            .ok_or_else(|| SyncError::NotFound(card_id.to_string()))?;
        let memo = card
            .memos
            .iter_mut()
            .find(|m| m.id == memo_id)
            .ok_or_else(|| SyncError::MemoNotFound(memo_id.to_string()))?;
        memo.field_tag = tag;
        memo.content = content.into().trim().to_string();
        memo.is_important = is_important;
        memo.updated_at = Utc::now();
        card.touch(device);
        self.upsert_card(&card, true)?;
        Ok(card)
    }

    /// Toggles a memo's importance checkbox and persists immediately.
    pub fn set_memo_important(
        &mut self,
        card_id: &str,
        memo_id: &str,
        is_important: bool,
        device: &str,
    ) -> Result<BusinessCard> {
        let mut card = self
            .get_card(card_id)?
            .ok_or_else(|| SyncError::NotFound(card_id.to_string()))?;
        let memo = card
            .memos
            .iter_mut()
            .find(|m| m.id == memo_id)
            .ok_or_else(|| SyncError::MemoNotFound(memo_id.to_string()))?;
        memo.is_important = is_important;
        memo.updated_at = Utc::now();
        card.touch(device);
        self.upsert_card(&card, true)?;
        Ok(card)
    }

    /// Soft-deletes a memo so deletions merge cleanly across devices.
    pub fn delete_memo(
        &mut self,
        card_id: &str,
        memo_id: &str,
        device: &str,
    ) -> Result<BusinessCard> {
        let mut card = self
            .get_card(card_id)?
            .ok_or_else(|| SyncError::NotFound(card_id.to_string()))?;
        let memo = card
            .memos
            .iter_mut()
            .find(|m| m.id == memo_id)
            .ok_or_else(|| SyncError::MemoNotFound(memo_id.to_string()))?;
        memo.is_deleted = true;
        memo.updated_at = Utc::now();
        card.touch(device);
        self.upsert_card(&card, true)?;
        Ok(card)
    }

    /// Saves an image asset under `<data_dir>/cards/<card_id>/<filename>`.
    pub fn save_asset(&self, card_id: &str, filename: &str, bytes: &[u8]) -> Result<String> {
        self.assets.write_asset_bytes(card_id, filename, bytes)
    }

    /// Returns the existing disk path for an asset, if present.
    pub fn asset_path(&self, card_id: &str, filename: &str) -> Option<PathBuf> {
        self.assets.existing_asset_path(card_id, filename)
    }

    /// Retrieves sync tracking metadata for a card.
    pub fn get_sync_meta(&self, card_id: &str) -> Result<Option<CardSyncMeta>> {
        let row = self
            .conn
            .query_row(
                r#"
                SELECT card_id, local_revision, remote_revision, content_hash, dirty, last_synced_at
                FROM sync_state WHERE card_id = ?1
                "#,
                params![card_id],
                |r| {
                    let last_synced_str: Option<String> = r.get(5)?;
                    let last_synced_at = last_synced_str
                        .and_then(|s| DateTime::parse_from_rfc3339(&s).ok())
                        .map(|d| d.with_timezone(&Utc));
                    Ok(CardSyncMeta {
                        card_id: r.get(0)?,
                        local_revision: r.get::<_, i64>(1)? as u64,
                        remote_revision: r.get::<_, i64>(2)? as u64,
                        content_hash: r.get(3)?,
                        dirty: r.get::<_, i64>(4)? != 0,
                        last_synced_at,
                    })
                },
            )
            .optional()?;
        Ok(row)
    }

    /// Marks a card cleanly synced at the given remote revision.
    pub fn mark_synced(&self, card_id: &str, revision: u64, content_hash: &str) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        self.conn.execute(
            r#"
            UPDATE sync_state
            SET local_revision = ?2, remote_revision = ?2, content_hash = ?3, dirty = 0, last_synced_at = ?4
            WHERE card_id = ?1
            "#,
            params![card_id, revision as i64, content_hash, now],
        )?;
        Ok(())
    }

    /// Returns count of locally modified cards awaiting cloud sync.
    pub fn dirty_card_count(&self) -> Result<usize> {
        let count: i64 =
            self.conn
                .query_row("SELECT COUNT(*) FROM sync_state WHERE dirty = 1", [], |r| {
                    r.get(0)
                })?;
        Ok(count as usize)
    }

    /// Stores a non-secret configuration key/value pair.
    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            r#"
            INSERT INTO app_settings (key, value) VALUES (?1, ?2)
            ON CONFLICT(key) DO UPDATE SET value = excluded.value
            "#,
            params![key, value],
        )?;
        Ok(())
    }

    /// Reads a configuration value by key.
    pub fn get_setting(&self, key: &str) -> Result<Option<String>> {
        let val = self
            .conn
            .query_row(
                "SELECT value FROM app_settings WHERE key = ?1",
                params![key],
                |r| r.get(0),
            )
            .optional()?;
        Ok(val)
    }

    /// Returns distinct active company names sorted alphabetically.
    pub fn list_companies(&self) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT DISTINCT company FROM cards WHERE is_deleted = 0 AND TRIM(company) != '' ORDER BY company COLLATE NOCASE ASC",
        )?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }
}

fn build_fts_query(raw: &str) -> Option<String> {
    let tokens: Vec<String> = raw
        .split_whitespace()
        .map(|t| {
            let clean: String = t
                .chars()
                .filter(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            clean
        })
        .filter(|s| !s.is_empty())
        .map(|s| format!("\"{s}\"*"))
        .collect();
    if tokens.is_empty() {
        None
    } else {
        Some(tokens.join(" AND "))
    }
}

fn card_contains_query(card: &BusinessCard, q_lower: &str, q_digits: &str) -> bool {
    let p = &card.profile;
    if !q_digits.is_empty() && q_digits.len() >= 3 {
        let digit_hit = p
            .mobiles
            .iter()
            .chain(p.phones.iter())
            .chain(p.faxes.iter())
            .any(|ph| {
                let d: String = ph.chars().filter(|c| c.is_ascii_digit()).collect();
                d.contains(q_digits)
            });
        if digit_hit {
            return true;
        }
    }
    p.name.to_lowercase().contains(q_lower)
        || p.name_sub.to_lowercase().contains(q_lower)
        || p.company.to_lowercase().contains(q_lower)
        || p.company_sub.to_lowercase().contains(q_lower)
        || p.department.to_lowercase().contains(q_lower)
        || p.title.to_lowercase().contains(q_lower)
        || p.emails.iter().any(|e| e.to_lowercase().contains(q_lower))
        || p.addresses
            .iter()
            .any(|a| a.to_lowercase().contains(q_lower))
        || p.websites
            .iter()
            .any(|w| w.to_lowercase().contains(q_lower))
        || p.raw_ocr_text.to_lowercase().contains(q_lower)
        || card
            .active_memos()
            .any(|m| m.content.to_lowercase().contains(q_lower))
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;
    use veridex_core::ContactProfile;

    use super::*;

    #[test]
    fn sqlite_crud_reopen_and_assets_persist() {
        let tmp = TempDir::new().unwrap();
        let mut repo = LocalRepository::open(tmp.path()).unwrap();

        let mut card = BusinessCard::new(ContactProfile {
            name: "박준호".into(),
            company: "정우회계법인".into(),
            department: "세무자문본부".into(),
            title: "파트너".into(),
            mobiles: vec!["010-5555-7777".into()],
            ..Default::default()
        });
        card.assets.logo = Some("logo.png".into());
        let id = card.id.clone();

        repo.upsert_card(&card, true).unwrap();
        let hash = repo.save_asset(&id, "logo.png", b"PNG-MOCK-BYTES").unwrap();
        assert_eq!(hash.len(), 64);

        let memo = repo
            .add_memo(
                &id,
                MemoFieldTag::Meeting,
                "결산 시즌 전 사전 미팅",
                false,
                "pc-windows",
            )
            .unwrap();
        repo.set_memo_important(&id, &memo.id, true, "pc-windows")
            .unwrap();
        assert_eq!(repo.dirty_card_count().unwrap(), 1);
        drop(repo);

        // Reopen from disk to prove durability
        let mut repo2 = LocalRepository::open(tmp.path()).unwrap();
        let loaded = repo2.get_card(&id).unwrap().unwrap();
        assert_eq!(loaded.profile.name, "박준호");
        assert_eq!(loaded.important_memo_count(), 1);
        assert!(repo2.asset_path(&id, "logo.png").is_some());
        assert!(repo2.assets().read_card_json(&id).unwrap().is_some());
        assert_eq!(repo2.list_companies().unwrap(), vec!["정우회계법인"]);

        repo2.set_setting("theme_mode", "dark").unwrap();
        assert_eq!(
            repo2.get_setting("theme_mode").unwrap().as_deref(),
            Some("dark")
        );

        repo2.soft_delete_card(&id, "pc-windows").unwrap();
        assert!(repo2.list_cards(SortOrder::UpdatedDesc).unwrap().is_empty());
        assert_eq!(repo2.list_all_cards_including_deleted().unwrap().len(), 1);
    }

    #[test]
    fn fts5_search_matches_memo_only_keywords_and_safe_punctuation() {
        let tmp = TempDir::new().unwrap();
        let mut repo = LocalRepository::open(tmp.path()).unwrap();
        let mut card = BusinessCard::new(ContactProfile {
            name: "최윤서".into(),
            company: "미래전략파트너스".into(),
            mobiles: vec!["010-4422-9988".into()],
            emails: vec!["ys@mirae.co.kr".into()],
            ..Default::default()
        });
        card.add_memo(
            MemoFieldTag::Meeting,
            "싱가포르 컨퍼런스 VIP 초대 논의",
            true,
            "pc-windows",
        );
        repo.upsert_card(&card, true).unwrap();

        let hits = repo
            .search_cards(
                &SearchFilter {
                    query: "싱가포르".into(),
                    ..Default::default()
                },
                SortOrder::UpdatedDesc,
            )
            .unwrap();
        assert_eq!(hits.len(), 1);
        assert!(hits[0].matched_in_memo);

        // Punctuation must never cause an FTS5 syntax error
        let email_hits = repo
            .search_cards(
                &SearchFilter {
                    query: "ys@mirae.co.kr".into(),
                    ..Default::default()
                },
                SortOrder::UpdatedDesc,
            )
            .unwrap();
        assert_eq!(email_hits.len(), 1);
    }
}
