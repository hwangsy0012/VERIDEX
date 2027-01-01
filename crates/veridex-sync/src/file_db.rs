//! Encrypted lightweight single-file SQLite database backend (`.vdxdb` / `.sqlite`).
//!
//! Stores business cards, image assets (excluding deprecated `background.png`), and up to 5
//! registered sync devices with dynamic `is_<Device>` columns in one portable file.
//! When a password is set, the serialized SQLite image is encrypted purely in memory using
//! PBKDF2-HMAC-SHA256 (210,000 iterations) + AES-256-GCM so plaintext database bytes never
//! touch temporary disk files.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::ptr::NonNull;

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use chrono::{DateTime, Utc};
use hmac::Hmac;
use pbkdf2::pbkdf2;
use rand::rngs::OsRng;
use rand::RngCore;
use rusqlite::serialize::OwnedData;
use rusqlite::{ffi, params, Connection, DatabaseName, OptionalExtension};
use sha2::Sha256;
use veridex_core::{
    device_column_name, merge_cards, BusinessCard, SyncDeviceSlot, MAX_SYNC_DEVICES,
};

use crate::assets::{atomic_write, sha256_hex};
use crate::error::{Result, SyncError};
use crate::local_db::LocalRepository;
use crate::sync_engine::SyncReport;

const MAGIC: &[u8; 8] = b"VDXSQL01";
const SQLITE_MAGIC: &[u8; 16] = b"SQLite format 3\0";
const PBKDF2_ITERATIONS: u32 = 210_000;
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 12;
const HEADER_LEN: usize = MAGIC.len() + 4 + SALT_LEN + NONCE_LEN;

/// Derives a stable, path-scoped credential vault account key for a lightweight SQLite file DB password.
/// Shared across Windows Credential Manager and Android Keystore backends.
pub fn file_db_password_account(path: &Path) -> String {
    let normalized = path
        .canonicalize()
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .to_string();
    #[cfg(windows)]
    let normalized = normalized.to_lowercase();
    let digest = sha256_hex(normalized.as_bytes());
    format!("sqlite_file_db_pw_{}", &digest[..16])
}

/// Format inspection state for a candidate lightweight file DB path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileDbStatus {
    NotFound,
    PlainSqlite,
    EncryptedVault,
    InvalidFormat,
}

/// Inspects a file DB header without decrypting or modifying the file.
pub fn inspect_file_db(path: &Path) -> Result<FileDbStatus> {
    if !path.exists() {
        return Ok(FileDbStatus::NotFound);
    }
    let bytes = std::fs::read(path)?;
    if bytes.starts_with(MAGIC) {
        Ok(FileDbStatus::EncryptedVault)
    } else if bytes.starts_with(SQLITE_MAGIC) {
        Ok(FileDbStatus::PlainSqlite)
    } else {
        Ok(FileDbStatus::InvalidFormat)
    }
}

/// Encrypts serialized SQLite bytes with PBKDF2-HMAC-SHA256 + AES-256-GCM.
pub fn encrypt_db_bytes(plain: &[u8], password: &str) -> Result<Vec<u8>> {
    if password.is_empty() {
        return Err(SyncError::PasswordRequired("empty password".into()));
    }
    let mut salt = [0u8; SALT_LEN];
    let mut nonce_bytes = [0u8; NONCE_LEN];
    OsRng.fill_bytes(&mut salt);
    OsRng.fill_bytes(&mut nonce_bytes);

    let mut key = [0u8; 32];
    pbkdf2::<Hmac<Sha256>>(password.as_bytes(), &salt, PBKDF2_ITERATIONS, &mut key)
        .map_err(|e| SyncError::Remote(format!("PBKDF2 key derivation failed: {e}")))?;

    let cipher = Aes256Gcm::new_from_slice(&key)
        .map_err(|e| SyncError::Remote(format!("AES-GCM init failed: {e}")))?;
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ciphertext = cipher
        .encrypt(nonce, plain)
        .map_err(|e| SyncError::Remote(format!("AES-GCM encrypt failed: {e}")))?;

    let mut out = Vec::with_capacity(HEADER_LEN + ciphertext.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&PBKDF2_ITERATIONS.to_be_bytes());
    out.extend_from_slice(&salt);
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

/// Decrypts bytes produced by [`encrypt_db_bytes`].
pub fn decrypt_db_bytes(raw: &[u8], password: &str) -> Result<Vec<u8>> {
    if raw.len() <= HEADER_LEN || !raw.starts_with(MAGIC) {
        return Err(SyncError::InvalidPassword);
    }
    let mut iter_buf = [0u8; 4];
    iter_buf.copy_from_slice(&raw[8..12]);
    let iterations = u32::from_be_bytes(iter_buf);
    if iterations == 0 {
        return Err(SyncError::InvalidPassword);
    }
    let salt = &raw[12..12 + SALT_LEN];
    let nonce_bytes = &raw[12 + SALT_LEN..HEADER_LEN];
    let ciphertext = &raw[HEADER_LEN..];

    let mut key = [0u8; 32];
    pbkdf2::<Hmac<Sha256>>(password.as_bytes(), salt, iterations, &mut key)
        .map_err(|_| SyncError::InvalidPassword)?;

    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|_| SyncError::InvalidPassword)?;
    let nonce = Nonce::from_slice(nonce_bytes);
    cipher
        .decrypt(nonce, ciphertext)
        .map_err(|_| SyncError::InvalidPassword)
}

fn deserialize_in_memory(bytes: &[u8]) -> Result<Connection> {
    let mut conn = Connection::open_in_memory()?;
    if bytes.is_empty() {
        return Ok(conn);
    }
    let size = bytes.len() as u64;
    let raw_ptr = unsafe { ffi::sqlite3_malloc64(size) };
    let nn = NonNull::new(raw_ptr.cast::<u8>())
        .ok_or_else(|| SyncError::Remote("sqlite3_malloc64 returned null".into()))?;
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), nn.as_ptr(), bytes.len());
    }
    let owned = unsafe { OwnedData::from_raw_nonnull(nn, bytes.len()) };
    conn.deserialize(DatabaseName::Main, owned, false)?;
    Ok(conn)
}

fn serialize_connection(conn: &Connection) -> Result<Vec<u8>> {
    let data = conn.serialize(DatabaseName::Main)?;
    Ok(data.to_vec())
}

fn validate_device_col_ident(col: &str) -> bool {
    col.starts_with("is_") && col.len() > 3 && col.chars().all(|c| c.is_alphanumeric() || c == '_')
}

fn quote_ident(col: &str) -> String {
    format!("\"{}\"", col.replace('"', ""))
}

/// Portable single-file SQLite backend with optional AES-256-GCM encryption.
pub struct LightweightFileDb {
    path: PathBuf,
    password: Option<String>,
    conn: Connection,
}

impl LightweightFileDb {
    /// Opens an existing file DB (encrypted or plain) or creates a brand-new in-memory DB
    /// bound to `path`. Encrypted DBs require a matching non-empty `password`.
    pub fn open_or_create(path: impl Into<PathBuf>, password: Option<&str>) -> Result<Self> {
        let path = path.into();
        let clean_pw = password.map(str::trim).filter(|s| !s.is_empty());

        let (conn, effective_pw) = match inspect_file_db(&path)? {
            FileDbStatus::NotFound => (Connection::open_in_memory()?, clean_pw.map(str::to_string)),
            FileDbStatus::PlainSqlite => {
                let raw = std::fs::read(&path)?;
                (deserialize_in_memory(&raw)?, clean_pw.map(str::to_string))
            }
            FileDbStatus::EncryptedVault => {
                let pw = clean_pw
                    .ok_or_else(|| SyncError::PasswordRequired(path.display().to_string()))?;
                let raw = std::fs::read(&path)?;
                let plain = decrypt_db_bytes(&raw, pw)?;
                (deserialize_in_memory(&plain)?, Some(pw.to_string()))
            }
            FileDbStatus::InvalidFormat => {
                return Err(SyncError::Remote(
                    "유효한 VERIDEX 경량 파일 DB(.vdxdb / .sqlite) 형식이 아닙니다.".into(),
                ));
            }
        };

        let db = Self {
            path,
            password: effective_pw,
            conn,
        };
        db.init_schema()?;
        Ok(db)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn is_encrypted(&self) -> bool {
        self.password.as_deref().is_some_and(|p| !p.is_empty())
    }

    fn init_schema(&self) -> Result<()> {
        self.conn.pragma_update(None, "foreign_keys", "ON")?;
        self.conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS cards (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL DEFAULT '',
                company TEXT NOT NULL DEFAULT '',
                department TEXT NOT NULL DEFAULT '',
                title TEXT NOT NULL DEFAULT '',
                primary_phone TEXT NOT NULL DEFAULT '',
                revision INTEGER NOT NULL DEFAULT 1,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                is_deleted INTEGER NOT NULL DEFAULT 0,
                card_json TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS card_assets (
                card_id TEXT NOT NULL,
                filename TEXT NOT NULL,
                sha256 TEXT NOT NULL,
                data BLOB NOT NULL,
                PRIMARY KEY (card_id, filename),
                FOREIGN KEY (card_id) REFERENCES cards(id) ON DELETE CASCADE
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
            "#,
        )?;
        Ok(())
    }

    /// Serializes the in-memory SQLite DB, encrypts if configured, and atomically writes to disk.
    pub fn save(&self) -> Result<()> {
        if let Some(parent) = self.path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let plain = serialize_connection(&self.conn)?;
        let out_bytes = match self.password.as_deref().filter(|p| !p.is_empty()) {
            Some(pw) => encrypt_db_bytes(&plain, pw)?,
            None => plain,
        };
        atomic_write(&self.path, &out_bytes)
    }

    /// Changes (or removes when `None`) the encryption password and immediately re-saves.
    pub fn change_password(&mut self, new_password: Option<String>) -> Result<()> {
        self.password = new_password
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        self.save()
    }

    /// Lists all registered sync devices ordered by slot index (`1..=5`).
    pub fn list_devices(&self) -> Result<Vec<SyncDeviceSlot>> {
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

    fn rebuild_device_sync_table(&self, devices: &[SyncDeviceSlot]) -> Result<()> {
        let mut cols: Vec<String> = Vec::new();
        for d in devices.iter().take(MAX_SYNC_DEVICES) {
            if validate_device_col_ident(&d.column_name) && !cols.contains(&d.column_name) {
                cols.push(d.column_name.clone());
            }
        }
        let existing_cols = self.list_card_device_sync_columns()?;
        let shared_cols: Vec<String> = cols
            .iter()
            .filter(|c| existing_cols.contains(c))
            .cloned()
            .collect();

        let mut create_defs = vec![
            "card_id TEXT PRIMARY KEY".to_string(),
            "FOREIGN KEY (card_id) REFERENCES cards(id) ON DELETE CASCADE".to_string(),
        ];
        for c in &cols {
            create_defs.insert(
                create_defs.len() - 1,
                format!("{} INTEGER NOT NULL DEFAULT 0", quote_ident(c)),
            );
        }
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
            copy_list.extend(shared_cols.iter().map(|c| quote_ident(c)));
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

    fn apply_devices(&self, devices: &[SyncDeviceSlot], evicted_col: Option<&str>) -> Result<()> {
        self.conn.execute("DELETE FROM sync_devices", [])?;
        for (i, d) in devices.iter().take(MAX_SYNC_DEVICES).enumerate() {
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
        self.rebuild_device_sync_table(devices)?;

        if let Some(victim_col) = evicted_col {
            let all = self.list_all_cards()?;
            for mut c in all {
                if c.device_sync_flags.remove(victim_col).is_some() {
                    let json = serde_json::to_string(&c)?;
                    self.conn.execute(
                        "UPDATE cards SET card_json = ?2 WHERE id = ?1",
                        params![c.id, json],
                    )?;
                }
            }
        }
        Ok(())
    }

    fn set_card_device_flags(&self, card_id: &str, flags: &BTreeMap<String, bool>) -> Result<()> {
        let valid_cols = self.list_card_device_sync_columns()?;
        self.conn.execute(
            "INSERT OR IGNORE INTO card_device_sync (card_id) VALUES (?1)",
            params![card_id],
        )?;
        for col in valid_cols {
            let val = if flags.get(&col).copied().unwrap_or(false) {
                1i64
            } else {
                0i64
            };
            let q = quote_ident(&col);
            self.conn.execute(
                &format!("UPDATE card_device_sync SET {q} = ?2 WHERE card_id = ?1"),
                params![card_id, val],
            )?;
        }
        Ok(())
    }

    fn list_all_cards(&self) -> Result<Vec<BusinessCard>> {
        let mut stmt = self.conn.prepare("SELECT card_json FROM cards")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            let raw = row?;
            out.push(serde_json::from_str(&raw)?);
        }
        Ok(out)
    }

    fn upsert_card(&self, card: &BusinessCard) -> Result<()> {
        let json = serde_json::to_string(card)?;
        let primary_phone = card.profile.primary_phone().unwrap_or("");
        self.conn.execute(
            r#"
            INSERT INTO cards (
                id, name, company, department, title, primary_phone,
                revision, created_at, updated_at, is_deleted, card_json
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
            ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                company = excluded.company,
                department = excluded.department,
                title = excluded.title,
                primary_phone = excluded.primary_phone,
                revision = excluded.revision,
                updated_at = excluded.updated_at,
                is_deleted = excluded.is_deleted,
                card_json = excluded.card_json
            "#,
            params![
                card.id,
                card.profile.name,
                card.profile.company,
                card.profile.department,
                card.profile.title,
                primary_phone,
                card.revision as i64,
                card.created_at.to_rfc3339(),
                card.updated_at.to_rfc3339(),
                if card.is_deleted { 1 } else { 0 },
                json,
            ],
        )?;
        self.set_card_device_flags(&card.id, &card.device_sync_flags)?;
        Ok(())
    }

    fn read_asset(&self, card_id: &str, filename: &str) -> Result<Option<Vec<u8>>> {
        let data: Option<Vec<u8>> = self
            .conn
            .query_row(
                "SELECT data FROM card_assets WHERE card_id = ?1 AND filename = ?2",
                params![card_id, filename],
                |r| r.get(0),
            )
            .optional()?;
        Ok(data)
    }

    fn write_asset(&self, card_id: &str, filename: &str, bytes: &[u8]) -> Result<()> {
        let hash = sha256_hex(bytes);
        let existing_hash: Option<String> = self
            .conn
            .query_row(
                "SELECT sha256 FROM card_assets WHERE card_id = ?1 AND filename = ?2",
                params![card_id, filename],
                |r| r.get(0),
            )
            .optional()?;
        if existing_hash.as_deref() == Some(&hash) {
            return Ok(());
        }
        self.conn.execute(
            r#"
            INSERT INTO card_assets (card_id, filename, sha256, data)
            VALUES (?1, ?2, ?3, ?4)
            ON CONFLICT(card_id, filename) DO UPDATE SET
                sha256 = excluded.sha256,
                data = excluded.data
            "#,
            params![card_id, filename, hash, bytes],
        )?;
        Ok(())
    }

    fn sync_assets_to_file_db(&self, repo: &LocalRepository, card: &BusinessCard) -> Result<()> {
        for filename in card.assets.all_filenames() {
            if filename == "background.png" {
                continue;
            }
            if let Some(local_bytes) = repo.assets().read_asset_bytes(&card.id, filename)? {
                self.write_asset(&card.id, filename, &local_bytes)?;
            }
        }
        Ok(())
    }

    fn hydrate_assets_to_local(&self, repo: &LocalRepository, card: &BusinessCard) -> Result<()> {
        for filename in card.assets.all_filenames() {
            if filename == "background.png" {
                continue;
            }
            if let Some(bytes) = self.read_asset(&card.id, filename)? {
                repo.save_asset(&card.id, filename, &bytes)?;
            }
        }
        Ok(())
    }

    /// Runs a full bidirectional delta sync between `repo` and this single-file SQLite DB,
    /// enforcing the 5-device limit and marking `is_<Device> = true` on every synced card.
    pub fn sync_with_local_repo(
        &mut self,
        repo: &mut LocalRepository,
        device_name: &str,
        evict_device: Option<&str>,
    ) -> Result<SyncReport> {
        let mut report = SyncReport::default();
        let clean_name = if device_name.trim().is_empty() {
            "PC"
        } else {
            device_name.trim()
        };

        // Reconcile device rosters between file DB and local repository (file DB is authoritative on conflict)
        let mut devices = self.list_devices()?;
        for ld in repo.list_sync_devices()? {
            if !devices
                .iter()
                .any(|d| d.name.eq_ignore_ascii_case(&ld.name))
                && devices.len() < MAX_SYNC_DEVICES
            {
                devices.push(ld);
            }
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

        let now = Utc::now();
        let current_col = if let Some(slot) = devices
            .iter_mut()
            .find(|d| d.name.eq_ignore_ascii_case(clean_name))
        {
            slot.last_synced_at = now;
            slot.column_name.clone()
        } else if devices.len() >= MAX_SYNC_DEVICES {
            return Err(SyncError::DeviceLimitReached {
                incoming_device: clean_name.to_string(),
                existing_devices: devices,
            });
        } else {
            let base_col = device_column_name(clean_name);
            let mut col = base_col.clone();
            let mut suffix = 2usize;
            while devices.iter().any(|d| d.column_name == col) {
                col = format!("{base_col}_{suffix}");
                suffix += 1;
            }
            devices.push(SyncDeviceSlot {
                name: clean_name.to_string(),
                column_name: col.clone(),
                registered_at: now,
                last_synced_at: now,
            });
            col
        };

        self.apply_devices(&devices, evicted_col.as_deref())?;
        if let Some(ref vc) = evicted_col {
            repo.strip_device_flag_from_all_cards(vc)?;
        }
        repo.reconcile_sync_devices(&devices)?;

        let local_cards: BTreeMap<String, BusinessCard> = repo
            .list_all_cards_including_deleted()?
            .into_iter()
            .map(|c| (c.id.clone(), c))
            .collect();
        let remote_cards: BTreeMap<String, BusinessCard> = self
            .list_all_cards()?
            .into_iter()
            .map(|c| (c.id.clone(), c))
            .collect();

        let all_ids: BTreeSet<String> = local_cards
            .keys()
            .chain(remote_cards.keys())
            .cloned()
            .collect();

        for card_id in all_ids {
            match (local_cards.get(&card_id), remote_cards.get(&card_id)) {
                (Some(lc), None) => {
                    let mut card = lc.clone();
                    card.device_sync_flags.insert(current_col.clone(), true);
                    self.upsert_card(&card)?;
                    self.sync_assets_to_file_db(repo, &card)?;
                    let hash = repo.upsert_card(&card, false)?;
                    repo.mark_synced(&card_id, card.revision, &hash)?;
                    report.pushed += 1;
                }
                (None, Some(rc)) => {
                    let mut card = rc.clone();
                    card.device_sync_flags.insert(current_col.clone(), true);
                    self.upsert_card(&card)?;
                    self.hydrate_assets_to_local(repo, &card)?;
                    let hash = repo.upsert_card(&card, false)?;
                    repo.mark_synced(&card_id, card.revision, &hash)?;
                    report.pulled += 1;
                }
                (Some(lc), Some(rc)) => {
                    let meta = repo.get_sync_meta(&card_id)?;
                    let local_dirty = meta.as_ref().is_none_or(|m| m.dirty);
                    let remote_newer = (rc.updated_at, rc.revision) > (lc.updated_at, lc.revision);
                    let needs_flag = !lc
                        .device_sync_flags
                        .get(&current_col)
                        .copied()
                        .unwrap_or(false)
                        || !rc
                            .device_sync_flags
                            .get(&current_col)
                            .copied()
                            .unwrap_or(false);

                    if !local_dirty && !remote_newer && !needs_flag {
                        report.skipped += 1;
                        continue;
                    }

                    if local_dirty && remote_newer {
                        let outcome = merge_cards(lc, rc);
                        let mut merged = outcome.card;
                        merged.device_sync_flags.insert(current_col.clone(), true);
                        self.hydrate_assets_to_local(repo, &merged)?;
                        self.sync_assets_to_file_db(repo, &merged)?;
                        self.upsert_card(&merged)?;
                        let hash = repo.upsert_card(&merged, false)?;
                        repo.mark_synced(&card_id, merged.revision, &hash)?;
                        report.merged += 1;
                        if outcome.had_profile_conflict {
                            report.profile_conflicts += 1;
                        }
                        report.memos_added_from_remote += outcome.memos_added_from_remote;
                    } else if local_dirty {
                        let mut card = lc.clone();
                        for (k, &v) in &rc.device_sync_flags {
                            let e = card.device_sync_flags.entry(k.clone()).or_insert(false);
                            *e |= v;
                        }
                        card.device_sync_flags.insert(current_col.clone(), true);
                        self.upsert_card(&card)?;
                        self.sync_assets_to_file_db(repo, &card)?;
                        let hash = repo.upsert_card(&card, false)?;
                        repo.mark_synced(&card_id, card.revision, &hash)?;
                        report.pushed += 1;
                    } else if remote_newer {
                        let mut card = rc.clone();
                        for (k, &v) in &lc.device_sync_flags {
                            let e = card.device_sync_flags.entry(k.clone()).or_insert(false);
                            *e |= v;
                        }
                        card.device_sync_flags.insert(current_col.clone(), true);
                        self.upsert_card(&card)?;
                        self.hydrate_assets_to_local(repo, &card)?;
                        let hash = repo.upsert_card(&card, false)?;
                        repo.mark_synced(&card_id, card.revision, &hash)?;
                        report.pulled += 1;
                    } else {
                        let mut card = lc.clone();
                        for (k, &v) in &rc.device_sync_flags {
                            let e = card.device_sync_flags.entry(k.clone()).or_insert(false);
                            *e |= v;
                        }
                        card.device_sync_flags.insert(current_col.clone(), true);
                        self.upsert_card(&card)?;
                        let hash = repo.upsert_card(&card, false)?;
                        repo.mark_synced(&card_id, card.revision, &hash)?;
                        report.skipped += 1;
                    }
                }
                (None, None) => {}
            }
        }

        self.save()?;
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;
    use veridex_core::{ContactProfile, MemoFieldTag};

    use super::*;

    #[test]
    fn encrypted_file_db_roundtrip_password_validation_and_change() {
        let dir = TempDir::new().unwrap();
        let db_path = dir.path().join("vault.vdxdb");
        let local_dir = TempDir::new().unwrap();
        let mut local = LocalRepository::open(local_dir.path()).unwrap();

        let mut card = BusinessCard::new(ContactProfile {
            name: "김철수".into(),
            company: "보안랩".into(),
            mobiles: vec!["010-1234-5678".into()],
            ..Default::default()
        });
        card.assets.logo = Some("logo.png".into());
        card.add_memo(MemoFieldTag::Meeting, "암호화 테스트", true, "PC");
        local
            .save_asset(&card.id, "logo.png", b"LOGO-DATA")
            .unwrap();
        local.upsert_card(&card, true).unwrap();

        let mut fdb = LightweightFileDb::open_or_create(&db_path, Some("strong-pw-123")).unwrap();
        let rep = fdb.sync_with_local_repo(&mut local, "PC", None).unwrap();
        assert_eq!(rep.pushed, 1);
        assert_eq!(
            inspect_file_db(&db_path).unwrap(),
            FileDbStatus::EncryptedVault
        );

        // File must start with magic header and NOT contain plaintext card name
        let disk_bytes = std::fs::read(&db_path).unwrap();
        assert!(disk_bytes.starts_with(MAGIC));
        assert!(!disk_bytes.windows(9).any(|w| w == "김철수".as_bytes()));

        // Missing password -> PasswordRequired
        assert!(matches!(
            LightweightFileDb::open_or_create(&db_path, None),
            Err(SyncError::PasswordRequired(_))
        ));
        // Wrong password -> InvalidPassword
        assert!(matches!(
            LightweightFileDb::open_or_create(&db_path, Some("wrong-pw")),
            Err(SyncError::InvalidPassword)
        ));

        // Change password and reopen with new password
        let mut reopened =
            LightweightFileDb::open_or_create(&db_path, Some("strong-pw-123")).unwrap();
        reopened.change_password(Some("new-pw-456".into())).unwrap();
        assert!(matches!(
            LightweightFileDb::open_or_create(&db_path, Some("strong-pw-123")),
            Err(SyncError::InvalidPassword)
        ));

        let mobile_dir = TempDir::new().unwrap();
        let mut mobile = LocalRepository::open(mobile_dir.path()).unwrap();
        let mut reopened2 =
            LightweightFileDb::open_or_create(&db_path, Some("new-pw-456")).unwrap();
        let mrep = reopened2
            .sync_with_local_repo(&mut mobile, "Mobile", None)
            .unwrap();
        assert_eq!(mrep.pulled, 1);
        assert!(mobile.asset_path(&card.id, "logo.png").is_some());
        let cols = reopened2.list_card_device_sync_columns().unwrap();
        assert!(cols.contains(&"is_PC".to_string()));
        assert!(cols.contains(&"is_Mobile".to_string()));
    }

    #[test]
    fn enforces_max_5_devices_and_evicts_selected_device_for_6th() {
        let dir = TempDir::new().unwrap();
        let db_path = dir.path().join("plain.sqlite");
        let local_dir = TempDir::new().unwrap();
        let mut local = LocalRepository::open(local_dir.path()).unwrap();
        let card = BusinessCard::new(ContactProfile {
            name: "이영희".into(),
            company: "멀티디바이스".into(),
            ..Default::default()
        });
        local.upsert_card(&card, true).unwrap();

        let mut fdb = LightweightFileDb::open_or_create(&db_path, None).unwrap();

        for dev in ["PC", "Mobile", "Laptop", "Tablet", "HomePC"] {
            fdb.sync_with_local_repo(&mut local, dev, None).unwrap();
        }
        assert_eq!(
            inspect_file_db(&db_path).unwrap(),
            FileDbStatus::PlainSqlite
        );
        let cols5 = fdb.list_card_device_sync_columns().unwrap();
        assert_eq!(cols5.len(), 5);
        assert!(cols5.contains(&"is_Tablet".to_string()));

        // 6th device without eviction must fail with DeviceLimitReached listing all 5 devices
        let err = fdb
            .sync_with_local_repo(&mut local, "WorkPC", None)
            .unwrap_err();
        match err {
            SyncError::DeviceLimitReached {
                incoming_device,
                existing_devices,
            } => {
                assert_eq!(incoming_device, "WorkPC");
                assert_eq!(existing_devices.len(), 5);
            }
            other => panic!("expected DeviceLimitReached, got {other:?}"),
        }

        // Retrying with eviction replaces Tablet -> WorkPC while keeping <= 5 columns
        fdb.sync_with_local_repo(&mut local, "WorkPC", Some("Tablet"))
            .unwrap();
        let cols_after = fdb.list_card_device_sync_columns().unwrap();
        assert_eq!(cols_after.len(), 5);
        assert!(!cols_after.contains(&"is_Tablet".to_string()));
        assert!(cols_after.contains(&"is_WorkPC".to_string()));

        let loaded = local.get_card(&card.id).unwrap().unwrap();
        assert_eq!(loaded.device_sync_flags.get("is_WorkPC"), Some(&true));
        assert!(!loaded.device_sync_flags.contains_key("is_Tablet"));
    }
}
