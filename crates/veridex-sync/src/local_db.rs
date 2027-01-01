//! Local SQLite repository paired with `AssetStore` for offline-first storage.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use tracing::info;
use veridex_core::{
    card_choseong_blob, card_phone_digits_blob, device_column_name, is_choseong_query,
    normalize_phone_digits, BusinessCard, CardMemo, MemoFieldTag, SearchFilter, SortOrder,
    SyncDeviceSlot, MAX_SYNC_DEVICES,
};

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
    pub last_synced_hash: String,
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
                choseong_text TEXT NOT NULL DEFAULT '',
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
                last_synced_hash TEXT NOT NULL DEFAULT '',
                dirty INTEGER NOT NULL DEFAULT 1,
                last_synced_at TEXT,
                FOREIGN KEY (card_id) REFERENCES cards(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS app_settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS sync_devices (
                slot_index INTEGER PRIMARY KEY CHECK (slot_index BETWEEN 1 AND 5),
                name TEXT NOT NULL UNIQUE,
                column_name TEXT NOT NULL UNIQUE,
                registered_at TEXT NOT NULL,
                last_synced_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS card_device_sync (
                card_id TEXT PRIMARY KEY,
                FOREIGN KEY (card_id) REFERENCES cards(id) ON DELETE CASCADE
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
        self.migrate_columns_if_needed()?;
        self.backfill_fts_if_needed()?;
        Ok(())
    }

    fn migrate_columns_if_needed(&self) -> Result<()> {
        let mut stmt = self.conn.prepare("PRAGMA table_info(cards)")?;
        let cols: Vec<String> = stmt
            .query_map([], |r| r.get::<_, String>(1))?
            .filter_map(std::result::Result::ok)
            .collect();
        if !cols.iter().any(|c| c == "choseong_text") {
            self.conn.execute(
                "ALTER TABLE cards ADD COLUMN choseong_text TEXT NOT NULL DEFAULT ''",
                [],
            )?;
            let cards = self.list_cards(SortOrder::UpdatedDesc)?;
            for c in &cards {
                let cho = card_choseong_blob(c);
                let digits = card_phone_digits_blob(c);
                self.conn.execute(
                    "UPDATE cards SET choseong_text = ?1, primary_phone_digits = ?2 WHERE id = ?3",
                    params![cho, digits, c.id],
                )?;
            }
        }
        let mut s_stmt = self.conn.prepare("PRAGMA table_info(sync_state)")?;
        let s_cols: Vec<String> = s_stmt
            .query_map([], |r| r.get::<_, String>(1))?
            .filter_map(std::result::Result::ok)
            .collect();
        if !s_cols.iter().any(|c| c == "last_synced_hash") {
            self.conn.execute(
                "ALTER TABLE sync_state ADD COLUMN last_synced_hash TEXT NOT NULL DEFAULT ''",
                [],
            )?;
            self.conn.execute(
                "UPDATE sync_state SET last_synced_hash = content_hash WHERE dirty = 0",
                [],
            )?;
        }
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
        let fp = p.foreign_profile.as_ref();
        let all_phones: Vec<&str> = p
            .mobiles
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
        let fp_name = fp.map(|f| f.name.as_str()).unwrap_or("");
        let fp_company = fp.map(|f| f.company.as_str()).unwrap_or("");
        let fp_dept = fp.map(|f| f.department.as_str()).unwrap_or("");
        let fp_title = fp.map(|f| f.title.as_str()).unwrap_or("");
        let fp_cred = fp.map(|f| f.credentials.join(" ")).unwrap_or_default();
        let fp_sec_aff = fp
            .map(|f| f.secondary_affiliations.join(" "))
            .unwrap_or_default();
        let fp_postal = fp.map(|f| f.postal_code.as_str()).unwrap_or("");
        let fp_addr = fp.map(|f| f.addresses.join(" ")).unwrap_or_default();
        let fp_web = fp.map(|f| f.websites.join(" ")).unwrap_or_default();
        let fp_sns = fp.map(|f| f.sns_links.join(" ")).unwrap_or_default();
        let fp_biz = fp.map(|f| f.business_areas.join(" ")).unwrap_or_default();
        let fp_career = fp.map(|f| f.career_history.join(" ")).unwrap_or_default();
        let fp_slogan = fp.map(|f| f.slogan.as_str()).unwrap_or("");
        let fp_raw = fp.map(|f| f.raw_ocr_text.as_str()).unwrap_or("");
        let extra_blob = p
            .extra_fields
            .iter()
            .map(|e| format!("{} {}", e.label, e.value))
            .collect::<Vec<_>>()
            .join(" ");
        let all_addr = format!(
            "{} {} {fp_postal} {fp_addr}",
            p.postal_code,
            p.addresses.join(" ")
        );
        let all_web = format!(
            "{} {} {fp_web} {fp_sns}",
            p.websites.join(" "),
            p.sns_links.join(" ")
        );
        let all_raw = format!(
            "{} {} {} {extra_blob} {fp_biz} {fp_career} {fp_slogan} {fp_raw}",
            p.raw_ocr_text,
            p.business_areas.join(" "),
            p.career_history.join(" ")
        );
        conn.execute(
            r#"
            INSERT INTO cards_fts (
                card_id, name, company, department, title, phones, phones_digits,
                emails, addresses, websites, memos_text, raw_ocr_text
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
            "#,
            params![
                card.id,
                format!("{} {} {} {fp_name}", p.name, p.name_hanja, p.name_sub),
                format!(
                    "{} {} {} {} {fp_company}",
                    p.company,
                    p.company_sub,
                    p.slogan,
                    p.certifications.join(" ")
                ),
                format!(
                    "{} {} {fp_dept} {fp_sec_aff}",
                    p.department,
                    p.secondary_affiliations.join(" ")
                ),
                format!(
                    "{} {} {fp_title} {fp_cred}",
                    p.title,
                    p.credentials.join(" ")
                ),
                phones_joined,
                phones_digits,
                format!(
                    "{} {}",
                    p.emails.join(" "),
                    fp.map(|f| f.emails.join(" ")).unwrap_or_default()
                ),
                all_addr,
                all_web,
                memos_text,
                all_raw,
            ],
        )?;
        Ok(())
    }

    /// Saves or updates a card in SQLite and writes `cards/<uuid>/card.json`.
    pub fn upsert_card(&mut self, card: &BusinessCard, mark_dirty: bool) -> Result<String> {
        let content_hash = self.assets.write_card_json(card)?;
        let card_json = serde_json::to_string(card)?;
        let primary_phone = card.profile.primary_phone().unwrap_or("");
        let digits = card_phone_digits_blob(card);
        let choseong = card_choseong_blob(card);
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
                choseong_text, color_family, revision, created_at, updated_at, is_deleted,
                important_memo_count, memo_count, card_json
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
            ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                company = excluded.company,
                department = excluded.department,
                title = excluded.title,
                primary_phone = excluded.primary_phone,
                primary_phone_digits = excluded.primary_phone_digits,
                choseong_text = excluded.choseong_text,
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
                choseong,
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
        self.set_card_device_flags(&card.id, &card.device_sync_flags)?;
        Ok(content_hash)
    }

    /// Searches active cards directly in SQL (FTS5 + Choseong + phone digits + compound filters).
    ///
    /// Deserializes only matching rows for sub-10ms responsiveness at 1,000+ cards.
    pub fn search_cards(&self, filter: &SearchFilter, order: SortOrder) -> Result<Vec<SearchHit>> {
        let q = filter.query.trim();
        let q_lower = q.to_lowercase();
        let q_digits = normalize_phone_digits(q);
        let choseong_mode = is_choseong_query(q);
        let fts_match = if !q.is_empty() && !choseong_mode {
            build_fts_query(q)
        } else {
            None
        };

        let mut where_clauses = vec!["c.is_deleted = 0".to_string()];
        let mut bind_values: Vec<rusqlite::types::Value> = Vec::new();

        if !q.is_empty() {
            let mut q_or = Vec::new();
            let like_pat = format!("%{q_lower}%");

            if choseong_mode {
                let compact_cho: String = q.chars().filter(|c| !c.is_whitespace()).collect();
                bind_values.push(format!("%{compact_cho}%").into());
                q_or.push(format!(
                    "REPLACE(c.choseong_text, ' ', '') LIKE ?{}",
                    bind_values.len()
                ));
            } else {
                if let Some(expr) = fts_match {
                    bind_values.push(expr.into());
                    q_or.push(format!(
                        "c.id IN (SELECT card_id FROM cards_fts WHERE cards_fts MATCH ?{})",
                        bind_values.len()
                    ));
                }
                bind_values.push(like_pat.clone().into());
                let p_idx = bind_values.len();
                q_or.push(format!(
                    "(LOWER(c.name) LIKE ?{p_idx} OR LOWER(c.company) LIKE ?{p_idx} OR LOWER(c.department) LIKE ?{p_idx} OR LOWER(c.title) LIKE ?{p_idx} OR LOWER(c.card_json) LIKE ?{p_idx})"
                ));
                if q_digits.len() >= 3 {
                    bind_values.push(format!("%{q_digits}%").into());
                    q_or.push(format!(
                        "c.primary_phone_digits LIKE ?{}",
                        bind_values.len()
                    ));
                }
            }
            where_clauses.push(format!("({})", q_or.join(" OR ")));
        }

        if filter.only_with_important_memos {
            where_clauses.push("c.important_memo_count > 0".to_string());
        }
        if let Some(ref comp) = filter.company_filter {
            bind_values.push(comp.clone().into());
            where_clauses.push(format!("c.company = ?{}", bind_values.len()));
        }
        if let Some(ref tag) = filter.memo_tag_filter {
            bind_values.push(tag.label_ko().to_string().into());
            where_clauses.push(format!(
                "EXISTS (SELECT 1 FROM memos m WHERE m.card_id = c.id AND m.is_deleted = 0 AND m.field_tag = ?{})",
                bind_values.len()
            ));
        }
        if let Some(cf) = filter.color_family_filter {
            let cf_str = serde_json::to_string(&cf)
                .unwrap_or_else(|_| "\"monochrome\"".to_string())
                .trim_matches('"')
                .to_string();
            bind_values.push(cf_str.into());
            where_clauses.push(format!("c.color_family = ?{}", bind_values.len()));
        }

        let order_clause = match order {
            SortOrder::UpdatedDesc => "c.updated_at DESC",
            SortOrder::CreatedDesc => "c.created_at DESC",
            SortOrder::NameAsc => "c.name COLLATE NOCASE ASC, c.company COLLATE NOCASE ASC",
            SortOrder::CompanyAsc => "c.company COLLATE NOCASE ASC, c.name COLLATE NOCASE ASC",
        };

        let sql = format!(
            "SELECT c.card_json FROM cards c WHERE {} ORDER BY {order_clause}",
            where_clauses.join(" AND ")
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(bind_values.iter()), |r| {
            r.get::<_, String>(0)
        })?;

        let mut hits = Vec::new();
        for row in rows {
            let card: BusinessCard = serde_json::from_str(&row?)?;
            let matched_in_memo = !q_lower.is_empty()
                && !choseong_mode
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
                SELECT card_id, local_revision, remote_revision, content_hash, last_synced_hash, dirty, last_synced_at
                FROM sync_state WHERE card_id = ?1
                "#,
                params![card_id],
                |r| {
                    let last_synced_str: Option<String> = r.get(6)?;
                    let last_synced_at = last_synced_str
                        .and_then(|s| DateTime::parse_from_rfc3339(&s).ok())
                        .map(|d| d.with_timezone(&Utc));
                    Ok(CardSyncMeta {
                        card_id: r.get(0)?,
                        local_revision: r.get::<_, i64>(1)? as u64,
                        remote_revision: r.get::<_, i64>(2)? as u64,
                        content_hash: r.get(3)?,
                        last_synced_hash: r.get(4)?,
                        dirty: r.get::<_, i64>(5)? != 0,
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
            SET local_revision = ?2, remote_revision = ?2, content_hash = ?3, last_synced_hash = ?3, dirty = 0, last_synced_at = ?4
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

    /// Lists all registered sync devices ordered by slot index (`1..=5`).
    pub fn list_sync_devices(&self) -> Result<Vec<SyncDeviceSlot>> {
        let mut stmt = self.conn.prepare(
            "SELECT name, column_name, registered_at, last_synced_at FROM sync_devices ORDER BY slot_index ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            let reg_s: String = r.get(2)?;
            let last_s: String = r.get(3)?;
            Ok(SyncDeviceSlot {
                name: r.get(0)?,
                column_name: r.get(1)?,
                registered_at: DateTime::parse_from_rfc3339(&reg_s)
                    .map(|d| d.with_timezone(&Utc))
                    .unwrap_or_else(|_| Utc::now()),
                last_synced_at: DateTime::parse_from_rfc3339(&last_s)
                    .map(|d| d.with_timezone(&Utc))
                    .unwrap_or_else(|_| Utc::now()),
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Lists all dynamic `is_*` columns currently present on `card_device_sync`.
    pub fn list_card_device_sync_columns(&self) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare("PRAGMA table_info(card_device_sync)")?;
        let cols: Vec<String> = stmt
            .query_map([], |r| r.get::<_, String>(1))?
            .filter_map(std::result::Result::ok)
            .filter(|c| c != "card_id")
            .collect();
        Ok(cols)
    }

    /// Ensures `device_name` is registered in `sync_devices` (max 5 slots) and has an `is_*`
    /// column on `card_device_sync`. Returns `SyncError::DeviceLimitReached` when 5 devices
    /// are already registered and `evict_device` is `None`.
    pub fn ensure_sync_device(
        &mut self,
        device_name: &str,
        evict_device: Option<&str>,
    ) -> Result<SyncDeviceSlot> {
        let clean_name = if device_name.trim().is_empty() {
            "PC"
        } else {
            device_name.trim()
        };
        let mut devices = self.list_sync_devices()?;
        let now = Utc::now();

        if let Some(pos) = devices
            .iter()
            .position(|d| d.name.eq_ignore_ascii_case(clean_name))
        {
            devices[pos].last_synced_at = now;
            let slot = devices[pos].clone();
            self.reconcile_sync_devices(&devices)?;
            return Ok(slot);
        }

        let mut evicted_col: Option<String> = None;
        if let Some(victim) = evict_device.map(str::trim).filter(|s| !s.is_empty()) {
            if let Some(pos) = devices
                .iter()
                .position(|d| d.name.eq_ignore_ascii_case(victim))
            {
                let removed = devices.remove(pos);
                evicted_col = Some(removed.column_name);
            }
        }

        if devices.len() >= MAX_SYNC_DEVICES {
            return Err(SyncError::DeviceLimitReached {
                incoming_device: clean_name.to_string(),
                existing_devices: devices,
            });
        }

        let base_col = device_column_name(clean_name);
        let mut col = base_col.clone();
        let mut suffix = 2usize;
        while devices.iter().any(|d| d.column_name == col) {
            col = format!("{base_col}_{suffix}");
            suffix += 1;
        }
        let slot = SyncDeviceSlot {
            name: clean_name.to_string(),
            column_name: col,
            registered_at: now,
            last_synced_at: now,
        };
        devices.push(slot.clone());

        if let Some(ref vc) = evicted_col {
            self.strip_device_flag_from_all_cards(vc)?;
        }
        self.reconcile_sync_devices(&devices)?;
        Ok(slot)
    }

    /// Removes `device_name` from `sync_devices`, drops its `is_*` column, and strips its flag
    /// from every stored card JSON.
    pub fn evict_sync_device(&mut self, device_name: &str) -> Result<()> {
        let mut devices = self.list_sync_devices()?;
        let Some(pos) = devices
            .iter()
            .position(|d| d.name.eq_ignore_ascii_case(device_name.trim()))
        else {
            return Ok(());
        };
        let removed = devices.remove(pos);
        self.strip_device_flag_from_all_cards(&removed.column_name)?;
        self.reconcile_sync_devices(&devices)?;
        Ok(())
    }

    /// Strips a removed device column key from all cards' stored `device_sync_flags`.
    pub fn strip_device_flag_from_all_cards(&mut self, column_name: &str) -> Result<()> {
        let all = self.list_all_cards_including_deleted()?;
        for mut card in all {
            if card.device_sync_flags.remove(column_name).is_some() {
                let json = serde_json::to_string(&card)?;
                self.conn.execute(
                    "UPDATE cards SET card_json = ?2 WHERE id = ?1",
                    params![card.id, json],
                )?;
            }
        }
        Ok(())
    }

    /// Synchronizes local `sync_devices` and `card_device_sync` columns to match `devices`
    /// (capped at `MAX_SYNC_DEVICES` = 5).
    pub fn reconcile_sync_devices(&mut self, devices: &[SyncDeviceSlot]) -> Result<()> {
        let capped: Vec<SyncDeviceSlot> = devices.iter().take(MAX_SYNC_DEVICES).cloned().collect();
        self.conn.execute("DELETE FROM sync_devices", [])?;
        for (i, d) in capped.iter().enumerate() {
            self.conn.execute(
                r#"
                INSERT INTO sync_devices (slot_index, name, column_name, registered_at, last_synced_at)
                VALUES (?1, ?2, ?3, ?4, ?5)
                "#,
                params![
                    (i + 1) as i64,
                    d.name,
                    d.column_name,
                    d.registered_at.to_rfc3339(),
                    d.last_synced_at.to_rfc3339(),
                ],
            )?;
        }

        let valid_cols: Vec<String> = capped
            .iter()
            .filter(|d| is_safe_device_col(&d.column_name))
            .map(|d| d.column_name.clone())
            .collect();
        let existing_cols = self.list_card_device_sync_columns()?;
        let shared_cols: Vec<String> = valid_cols
            .iter()
            .filter(|c| existing_cols.contains(c))
            .cloned()
            .collect();

        let mut create_defs = vec!["card_id TEXT PRIMARY KEY".to_string()];
        for c in &valid_cols {
            create_defs.push(format!("{} INTEGER NOT NULL DEFAULT 0", quote_sql_ident(c)));
        }
        create_defs
            .push("FOREIGN KEY (card_id) REFERENCES cards(id) ON DELETE CASCADE".to_string());

        self.conn.execute_batch(&format!(
            "DROP TABLE IF EXISTS card_device_sync_new;
             CREATE TABLE card_device_sync_new ({});",
            create_defs.join(", ")
        ))?;

        if shared_cols.is_empty() {
            self.conn.execute_batch(
                "INSERT OR IGNORE INTO card_device_sync_new (card_id)
                 SELECT card_id FROM card_device_sync;",
            )?;
        } else {
            let mut copy_list = vec!["card_id".to_string()];
            copy_list.extend(shared_cols.iter().map(|c| quote_sql_ident(c)));
            let joined = copy_list.join(", ");
            self.conn.execute_batch(&format!(
                "INSERT OR IGNORE INTO card_device_sync_new ({joined})
                 SELECT {joined} FROM card_device_sync;"
            ))?;
        }
        self.conn.execute_batch(
            "DROP TABLE card_device_sync;
             ALTER TABLE card_device_sync_new RENAME TO card_device_sync;",
        )?;
        Ok(())
    }

    /// Updates `card_device_sync` row flags for all currently registered `is_*` columns.
    pub fn set_card_device_flags(
        &self,
        card_id: &str,
        flags: &BTreeMap<String, bool>,
    ) -> Result<()> {
        let cols = self.list_card_device_sync_columns()?;
        self.conn.execute(
            "INSERT OR IGNORE INTO card_device_sync (card_id) VALUES (?1)",
            params![card_id],
        )?;
        for col in cols {
            if !is_safe_device_col(&col) {
                continue;
            }
            let v = if flags.get(&col).copied().unwrap_or(false) {
                1i64
            } else {
                0i64
            };
            let q = quote_sql_ident(&col);
            self.conn.execute(
                &format!("UPDATE card_device_sync SET {q} = ?2 WHERE card_id = ?1"),
                params![card_id, v],
            )?;
        }
        Ok(())
    }
}

fn is_safe_device_col(col: &str) -> bool {
    col.starts_with("is_") && col.len() > 3 && col.chars().all(|c| c.is_alphanumeric() || c == '_')
}

fn quote_sql_ident(col: &str) -> String {
    format!("\"{}\"", col.replace('"', ""))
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

    #[test]
    fn choseong_and_phone_digit_search_work_accurately() {
        let tmp = TempDir::new().unwrap();
        let mut repo = LocalRepository::open(tmp.path()).unwrap();
        let card = BusinessCard::new(ContactProfile {
            name: "홍길동".into(),
            company: "(주)테크노베이션".into(),
            mobiles: vec!["010-1234-5678".into()],
            ..Default::default()
        });
        repo.upsert_card(&card, true).unwrap();

        let cho1 = repo
            .search_cards(
                &SearchFilter {
                    query: "ㅎㄱㄷ".into(),
                    ..Default::default()
                },
                SortOrder::UpdatedDesc,
            )
            .unwrap();
        assert_eq!(cho1.len(), 1);

        let cho2 = repo
            .search_cards(
                &SearchFilter {
                    query: "ㅌㅋㄴ".into(),
                    ..Default::default()
                },
                SortOrder::UpdatedDesc,
            )
            .unwrap();
        assert_eq!(cho2.len(), 1);

        let phone_hit = repo
            .search_cards(
                &SearchFilter {
                    query: "5678".into(),
                    ..Default::default()
                },
                SortOrder::UpdatedDesc,
            )
            .unwrap();
        assert_eq!(phone_hit.len(), 1);

        let full_digits = repo
            .search_cards(
                &SearchFilter {
                    query: "0101234".into(),
                    ..Default::default()
                },
                SortOrder::UpdatedDesc,
            )
            .unwrap();
        assert_eq!(full_digits.len(), 1);
    }

    #[test]
    fn compound_filters_combine_company_tag_important_and_color_family() {
        use veridex_core::ColorFamily;
        let tmp = TempDir::new().unwrap();
        let mut repo = LocalRepository::open(tmp.path()).unwrap();

        let mut c1 = BusinessCard::new(ContactProfile {
            name: "강서준".into(),
            company: "A컨설팅".into(),
            ..Default::default()
        });
        c1.visual_theme.color_family = ColorFamily::NavyBlue;
        c1.add_memo(MemoFieldTag::Meeting, "전략 논의", true, "pc-windows");
        repo.upsert_card(&c1, true).unwrap();

        let mut c2 = BusinessCard::new(ContactProfile {
            name: "윤하린".into(),
            company: "B스튜디오".into(),
            ..Default::default()
        });
        c2.visual_theme.color_family = ColorFamily::GoldWarm;
        c2.add_memo(MemoFieldTag::Email, "제안서 발송", false, "pc-windows");
        repo.upsert_card(&c2, true).unwrap();

        let hits = repo
            .search_cards(
                &SearchFilter {
                    query: String::new(),
                    only_with_important_memos: true,
                    company_filter: Some("A컨설팅".into()),
                    memo_tag_filter: Some(MemoFieldTag::Meeting),
                    color_family_filter: Some(ColorFamily::NavyBlue),
                },
                SortOrder::NameAsc,
            )
            .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].card.profile.name, "강서준");

        let empty = repo
            .search_cards(
                &SearchFilter {
                    only_with_important_memos: true,
                    color_family_filter: Some(ColorFamily::GoldWarm),
                    ..Default::default()
                },
                SortOrder::NameAsc,
            )
            .unwrap();
        assert!(empty.is_empty());
    }

    #[test]
    fn search_benchmark_1200_cards_fts_choseong_and_filters() {
        use std::time::Instant;
        use veridex_core::ColorFamily;

        let tmp = TempDir::new().unwrap();
        let mut repo = LocalRepository::open(tmp.path()).unwrap();

        // Bulk insert 1,200 cards cleanly using a single SQLite transaction
        let total = 1_200usize;
        let tx = repo.conn.transaction().unwrap();
        for i in 0..total {
            let is_needle = i == 777;
            let mut card = BusinessCard::new(ContactProfile {
                name: if is_needle {
                    "홍길동".into()
                } else {
                    format!("담당자{i:04}")
                },
                company: if is_needle {
                    "퀀텀리서치".into()
                } else {
                    format!("기업{:02}", i % 40)
                },
                title: "이사".into(),
                mobiles: vec![format!("010-{:04}-{:04}", (i / 100) % 10000, i % 10000)],
                emails: vec![format!("u{i}@corp.example")],
                ..Default::default()
            });
            card.visual_theme.color_family = if is_needle {
                ColorFamily::NavyBlue
            } else {
                ColorFamily::Monochrome
            };
            if is_needle {
                card.add_memo(
                    MemoFieldTag::Meeting,
                    "취리히 서밋 초청 VIP 확인",
                    true,
                    "pc-windows",
                );
            }
            let json = serde_json::to_string(&card).unwrap();
            let digits = card_phone_digits_blob(&card);
            let cho = card_choseong_blob(&card);
            let cf = if is_needle { "navy_blue" } else { "monochrome" };
            tx.execute(
                r#"
                INSERT INTO cards (
                    id, name, company, department, title, primary_phone, primary_phone_digits,
                    choseong_text, color_family, revision, created_at, updated_at, is_deleted,
                    important_memo_count, memo_count, card_json
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, 0, ?13, ?14, ?15)
                "#,
                params![
                    card.id,
                    card.profile.name,
                    card.profile.company,
                    card.profile.department,
                    card.profile.title,
                    card.profile.primary_phone().unwrap_or(""),
                    digits,
                    cho,
                    cf,
                    card.revision as i64,
                    card.created_at.to_rfc3339(),
                    card.updated_at.to_rfc3339(),
                    card.important_memo_count() as i64,
                    card.active_memo_count() as i64,
                    json,
                ],
            )
            .unwrap();
            if is_needle {
                for m in &card.memos {
                    tx.execute(
                        "INSERT INTO memos (id, card_id, field_tag, content, is_important, is_deleted, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6, ?7)",
                        params![
                            m.id,
                            card.id,
                            m.field_tag.label_ko(),
                            m.content,
                            if m.is_important { 1 } else { 0 },
                            m.created_at.to_rfc3339(),
                            m.updated_at.to_rfc3339(),
                        ],
                    )
                    .unwrap();
                }
            }
            LocalRepository::index_card_fts(&tx, &card).unwrap();
        }
        tx.commit().unwrap();

        let t0 = Instant::now();
        let fts_hits = repo
            .search_cards(
                &SearchFilter {
                    query: "취리히".into(),
                    ..Default::default()
                },
                SortOrder::UpdatedDesc,
            )
            .unwrap();
        let fts_ms = t0.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(fts_hits.len(), 1);
        assert!(fts_hits[0].matched_in_memo);

        let t1 = Instant::now();
        let cho_hits = repo
            .search_cards(
                &SearchFilter {
                    query: "ㅎㄱㄷ".into(),
                    ..Default::default()
                },
                SortOrder::UpdatedDesc,
            )
            .unwrap();
        let cho_ms = t1.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(cho_hits.len(), 1);
        assert_eq!(cho_hits[0].card.profile.name, "홍길동");

        let t2 = Instant::now();
        let phone_hits = repo
            .search_cards(
                &SearchFilter {
                    query: "01000070777".into(),
                    ..Default::default()
                },
                SortOrder::UpdatedDesc,
            )
            .unwrap();
        let phone_ms = t2.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(phone_hits.len(), 1);

        let t3 = Instant::now();
        let filter_hits = repo
            .search_cards(
                &SearchFilter {
                    only_with_important_memos: true,
                    memo_tag_filter: Some(MemoFieldTag::Meeting),
                    color_family_filter: Some(ColorFamily::NavyBlue),
                    ..Default::default()
                },
                SortOrder::UpdatedDesc,
            )
            .unwrap();
        let filter_ms = t3.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(filter_hits.len(), 1);

        println!(
            "1200-card benchmark: fts={fts_ms:.2}ms cho={cho_ms:.2}ms phone={phone_ms:.2}ms filter={filter_ms:.2}ms"
        );
        assert!(fts_ms < 250.0, "FTS5 search too slow: {fts_ms:.2}ms");
        assert!(cho_ms < 250.0, "Choseong search too slow: {cho_ms:.2}ms");
        assert!(phone_ms < 250.0, "Phone search too slow: {phone_ms:.2}ms");
        assert!(
            filter_ms < 250.0,
            "Filter search too slow: {filter_ms:.2}ms"
        );
    }

    #[test]
    fn stores_both_original_sides_and_indexes_foreign_profile_in_fts5() {
        use veridex_core::ForeignProfile;
        let tmp = TempDir::new().unwrap();
        let mut repo = LocalRepository::open(tmp.path()).unwrap();

        let mut card = BusinessCard::new(ContactProfile {
            name: "이민수".into(),
            company: "글로벌컨설팅".into(),
            title: "상무".into(),
            foreign_profile: Some(ForeignProfile {
                language_hint: "EN".into(),
                name: "Minsu Lee".into(),
                company: "Global Consulting Group".into(),
                department: "Strategy Practice".into(),
                title: "Managing Director".into(),
                addresses: vec!["500 Fifth Avenue, New York".into()],
                ..Default::default()
            }),
            ..Default::default()
        });
        card.assets.original_front = Some("original.png".into());
        card.assets.original_back = Some("original_back.png".into());
        let id = card.id.clone();

        repo.save_asset(&id, "original.png", b"FRONT-PNG").unwrap();
        repo.save_asset(&id, "original_back.png", b"BACK-PNG")
            .unwrap();
        repo.upsert_card(&card, true).unwrap();

        assert!(repo.asset_path(&id, "original.png").is_some());
        assert!(repo.asset_path(&id, "original_back.png").is_some());

        let hits = repo
            .search_cards(
                &SearchFilter {
                    query: "Managing Director".into(),
                    ..Default::default()
                },
                SortOrder::UpdatedDesc,
            )
            .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].card.id, id);

        let addr_hits = repo
            .search_cards(
                &SearchFilter {
                    query: "Fifth Avenue".into(),
                    ..Default::default()
                },
                SortOrder::UpdatedDesc,
            )
            .unwrap();
        assert_eq!(addr_hits.len(), 1);
    }
}
