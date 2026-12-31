//! Local per-card asset directory management (`<data_dir>/cards/<uuid>/`).

use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use veridex_core::BusinessCard;

use crate::error::{Result, SyncError};

/// Manages card JSON manifests and extracted image assets on disk.
#[derive(Debug, Clone)]
pub struct AssetStore {
    root: PathBuf,
}

impl AssetStore {
    /// Creates or opens an asset store at `root`.
    pub fn new(root: impl Into<PathBuf>) -> Result<Self> {
        let root = root.into();
        std::fs::create_dir_all(root.join("cards"))?;
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn cards_dir(&self) -> PathBuf {
        self.root.join("cards")
    }

    pub fn card_dir(&self, card_id: &str) -> PathBuf {
        self.cards_dir().join(sanitize_segment(card_id))
    }

    pub fn card_json_path(&self, card_id: &str) -> PathBuf {
        self.card_dir(card_id).join("card.json")
    }

    pub fn asset_path(&self, card_id: &str, filename: &str) -> Result<PathBuf> {
        validate_asset_filename(filename)?;
        Ok(self.card_dir(card_id).join(filename))
    }

    /// Writes `cards/<uuid>/card.json` atomically via temp file rename.
    pub fn write_card_json(&self, card: &BusinessCard) -> Result<String> {
        let dir = self.card_dir(&card.id);
        std::fs::create_dir_all(&dir)?;
        let json = serde_json::to_string_pretty(card)?;
        let hash = sha256_hex(json.as_bytes());
        atomic_write(&dir.join("card.json"), json.as_bytes())?;
        Ok(hash)
    }

    /// Reads `cards/<uuid>/card.json` if present.
    pub fn read_card_json(&self, card_id: &str) -> Result<Option<BusinessCard>> {
        let path = self.card_json_path(card_id);
        if !path.exists() {
            return Ok(None);
        }
        let raw = std::fs::read_to_string(path)?;
        let card: BusinessCard = serde_json::from_str(&raw)?;
        Ok(Some(card))
    }

    /// Writes an image asset file atomically and returns its SHA-256 hex digest.
    pub fn write_asset_bytes(&self, card_id: &str, filename: &str, bytes: &[u8]) -> Result<String> {
        let path = self.asset_path(card_id, filename)?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        atomic_write(&path, bytes)?;
        Ok(sha256_hex(bytes))
    }

    /// Reads an image asset's raw bytes if the file exists.
    pub fn read_asset_bytes(&self, card_id: &str, filename: &str) -> Result<Option<Vec<u8>>> {
        let path = self.asset_path(card_id, filename)?;
        if !path.exists() {
            return Ok(None);
        }
        Ok(Some(std::fs::read(path)?))
    }

    /// Removes an asset file if it exists.
    pub fn remove_asset(&self, card_id: &str, filename: &str) -> Result<()> {
        let path = self.asset_path(card_id, filename)?;
        if path.exists() {
            std::fs::remove_file(path)?;
        }
        Ok(())
    }

    /// Returns an asset path only if the file currently exists on disk.
    pub fn existing_asset_path(&self, card_id: &str, filename: &str) -> Option<PathBuf> {
        let path = self.asset_path(card_id, filename).ok()?;
        path.exists().then_some(path)
    }

    /// Computes SHA-256 hex digest of an existing asset file.
    pub fn asset_hash(&self, card_id: &str, filename: &str) -> Result<Option<String>> {
        let path = self.asset_path(card_id, filename)?;
        if !path.exists() {
            return Ok(None);
        }
        let bytes = std::fs::read(path)?;
        Ok(Some(sha256_hex(&bytes)))
    }
}

/// Computes lowercase SHA-256 hex digest.
pub fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

fn sanitize_segment(segment: &str) -> String {
    segment
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect()
}

pub fn validate_asset_filename(filename: &str) -> Result<()> {
    if filename.is_empty()
        || filename.contains('/')
        || filename.contains('\\')
        || filename.contains("..")
    {
        return Err(SyncError::InvalidAssetName(filename.to_string()));
    }
    Ok(())
}

/// Writes bytes to a sibling temporary file then renames it into place.
pub fn atomic_write(target: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = target.with_extension("veridex.tmp");
    std::fs::write(&tmp, bytes)?;
    if let Err(err) = std::fs::rename(&tmp, target) {
        // Windows sometimes refuses rename over existing target in rare lock races
        if target.exists() {
            let _ = std::fs::remove_file(target);
            std::fs::rename(&tmp, target)?;
        } else {
            return Err(err.into());
        }
    }
    Ok(())
}
