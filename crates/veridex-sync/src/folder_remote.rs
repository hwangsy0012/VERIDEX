//! Folder-backed remote storage implementing the exact VERIDEX cloud layout.
//!
//! Ideal for Google Drive for Desktop synced folders (`G:\My Drive\Veridex`)
//! and deterministic multi-device integration testing.

use std::path::{Path, PathBuf};

use veridex_core::{BusinessCard, CloudIndex};

use crate::assets::{atomic_write, validate_asset_filename};
use crate::error::Result;

#[derive(Debug, Clone)]
pub struct LocalFolderRemoteStorage {
    root: PathBuf,
}

impl LocalFolderRemoteStorage {
    pub fn new(root: impl Into<PathBuf>) -> Result<Self> {
        let root = root.into();
        std::fs::create_dir_all(root.join("cards"))?;
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn index_path(&self) -> PathBuf {
        self.root.join("index.json")
    }

    fn card_dir(&self, card_id: &str) -> PathBuf {
        self.root.join("cards").join(card_id)
    }

    pub fn read_index(&self) -> Result<Option<CloudIndex>> {
        let path = self.index_path();
        if !path.exists() {
            return Ok(None);
        }
        let raw = std::fs::read_to_string(path)?;
        let idx: CloudIndex = serde_json::from_str(&raw)?;
        Ok(Some(idx))
    }

    pub fn write_index(&self, index: &CloudIndex) -> Result<()> {
        let json = serde_json::to_string_pretty(index)?;
        atomic_write(&self.index_path(), json.as_bytes())
    }

    pub fn read_card_json(&self, card_id: &str) -> Result<Option<BusinessCard>> {
        let path = self.card_dir(card_id).join("card.json");
        if !path.exists() {
            return Ok(None);
        }
        let raw = std::fs::read_to_string(path)?;
        Ok(Some(serde_json::from_str(&raw)?))
    }

    pub fn write_card_json(&self, card: &BusinessCard) -> Result<()> {
        let dir = self.card_dir(&card.id);
        std::fs::create_dir_all(&dir)?;
        let json = serde_json::to_string_pretty(card)?;
        atomic_write(&dir.join("card.json"), json.as_bytes())
    }

    pub fn read_asset(&self, card_id: &str, filename: &str) -> Result<Option<Vec<u8>>> {
        validate_asset_filename(filename)?;
        let path = self.card_dir(card_id).join(filename);
        if !path.exists() {
            return Ok(None);
        }
        Ok(Some(std::fs::read(path)?))
    }

    pub fn write_asset(&self, card_id: &str, filename: &str, bytes: &[u8]) -> Result<()> {
        validate_asset_filename(filename)?;
        let dir = self.card_dir(card_id);
        std::fs::create_dir_all(&dir)?;
        atomic_write(&dir.join(filename), bytes)
    }
}

/// Probes common Google Drive for Desktop mount paths on Windows and returns `<root>\Veridex`
/// for the first accessible Google Drive root found.
pub fn detect_google_drive_desktop_dir() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = vec![
        PathBuf::from(r"G:\내 드라이브"),
        PathBuf::from(r"G:\My Drive"),
        PathBuf::from(r"H:\내 드라이브"),
        PathBuf::from(r"H:\My Drive"),
        PathBuf::from(r"I:\내 드라이브"),
        PathBuf::from(r"I:\My Drive"),
    ];
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let base = PathBuf::from(profile);
        candidates.push(base.join("내 드라이브"));
        candidates.push(base.join("Google Drive"));
    }
    for root in candidates {
        if root.is_dir() {
            return Some(root.join("Veridex"));
        }
    }
    None
}
