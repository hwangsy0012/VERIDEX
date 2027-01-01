//! Unified remote storage backend abstracting Google Drive REST API v3 and local/desktop-synced folders.

use veridex_core::{BusinessCard, CloudIndex};

use crate::assets::sha256_hex;
use crate::error::{Result, SyncError};
use crate::folder_remote::LocalFolderRemoteStorage;
use crate::gdrive::GoogleDriveClient;
use crate::local_db::LocalRepository;

/// Cloud storage backend supporting both Google Drive API and synced folders.
#[derive(Debug, Clone)]
pub enum RemoteBackend {
    LocalFolder(LocalFolderRemoteStorage),
    GoogleDrive {
        client: GoogleDriveClient,
        root_folder_id: String,
    },
}

impl RemoteBackend {
    pub async fn read_index(&self) -> Result<Option<CloudIndex>> {
        match self {
            Self::LocalFolder(f) => f.read_index(),
            Self::GoogleDrive {
                client,
                root_folder_id,
            } => {
                let Some(meta) = client
                    .find_child(root_folder_id, "index.json", false)
                    .await?
                else {
                    return Ok(None);
                };
                let bytes = client.download_bytes(&meta.id).await?;
                let idx: CloudIndex = serde_json::from_slice(&bytes)?;
                Ok(Some(idx))
            }
        }
    }

    pub async fn write_index(&self, index: &CloudIndex) -> Result<()> {
        match self {
            Self::LocalFolder(f) => f.write_index(index),
            Self::GoogleDrive {
                client,
                root_folder_id,
            } => {
                let bytes = serde_json::to_vec_pretty(index)?;
                client
                    .upsert_file(root_folder_id, "index.json", "application/json", &bytes)
                    .await?;
                Ok(())
            }
        }
    }

    pub async fn read_card_json(&self, card_id: &str) -> Result<Option<BusinessCard>> {
        match self {
            Self::LocalFolder(f) => f.read_card_json(card_id),
            Self::GoogleDrive {
                client,
                root_folder_id,
            } => {
                let cards_folder = client.find_child(root_folder_id, "cards", true).await?;
                let Some(cards_folder) = cards_folder else {
                    return Ok(None);
                };
                let Some(card_folder) = client.find_child(&cards_folder.id, card_id, true).await?
                else {
                    return Ok(None);
                };
                let Some(json_file) = client
                    .find_child(&card_folder.id, "card.json", false)
                    .await?
                else {
                    return Ok(None);
                };
                let bytes = client.download_bytes(&json_file.id).await?;
                Ok(Some(serde_json::from_slice(&bytes)?))
            }
        }
    }

    pub async fn write_card_json(&self, card: &BusinessCard) -> Result<()> {
        match self {
            Self::LocalFolder(f) => f.write_card_json(card),
            Self::GoogleDrive {
                client,
                root_folder_id,
            } => {
                let cards_folder = client
                    .find_or_create_folder("cards", Some(root_folder_id))
                    .await?;
                let card_folder = client
                    .find_or_create_folder(&card.id, Some(&cards_folder.id))
                    .await?;
                let bytes = serde_json::to_vec_pretty(card)?;
                client
                    .upsert_file(&card_folder.id, "card.json", "application/json", &bytes)
                    .await?;
                Ok(())
            }
        }
    }

    pub async fn read_asset(&self, card_id: &str, filename: &str) -> Result<Option<Vec<u8>>> {
        match self {
            Self::LocalFolder(f) => f.read_asset(card_id, filename),
            Self::GoogleDrive {
                client,
                root_folder_id,
            } => {
                let Some(cards_folder) = client.find_child(root_folder_id, "cards", true).await?
                else {
                    return Ok(None);
                };
                let Some(card_folder) = client.find_child(&cards_folder.id, card_id, true).await?
                else {
                    return Ok(None);
                };
                let Some(file) = client.find_child(&card_folder.id, filename, false).await? else {
                    return Ok(None);
                };
                Ok(Some(client.download_bytes(&file.id).await?))
            }
        }
    }

    pub async fn write_asset(&self, card_id: &str, filename: &str, bytes: &[u8]) -> Result<()> {
        match self {
            Self::LocalFolder(f) => f.write_asset(card_id, filename, bytes),
            Self::GoogleDrive {
                client,
                root_folder_id,
            } => {
                let cards_folder = client
                    .find_or_create_folder("cards", Some(root_folder_id))
                    .await?;
                let card_folder = client
                    .find_or_create_folder(card_id, Some(&cards_folder.id))
                    .await?;
                let mime = mime_for_asset(filename);
                client
                    .upsert_file(&card_folder.id, filename, mime, bytes)
                    .await?;
                Ok(())
            }
        }
    }

    /// Uploads a card's `card.json` and any asset files whose SHA-256 differs from remote.
    pub async fn upload_card_and_assets(
        &self,
        repo: &LocalRepository,
        card: &BusinessCard,
    ) -> Result<()> {
        self.write_card_json(card).await?;
        for filename in card.assets.all_filenames() {
            let Some(local_bytes) = repo.assets().read_asset_bytes(&card.id, filename)? else {
                continue;
            };
            // Skip unchanged binary uploads via SHA-256 comparison
            if let Ok(Some(remote_bytes)) = self.read_asset(&card.id, filename).await {
                if sha256_hex(&remote_bytes) == sha256_hex(&local_bytes) {
                    continue;
                }
            }
            self.write_asset(&card.id, filename, &local_bytes).await?;
        }
        Ok(())
    }

    /// Downloads a card's `card.json` and all referenced asset files into local storage.
    pub async fn download_card_and_assets(
        &self,
        repo: &mut LocalRepository,
        card_id: &str,
    ) -> Result<BusinessCard> {
        let card = self
            .read_card_json(card_id)
            .await?
            .ok_or_else(|| SyncError::NotFound(card_id.to_string()))?;
        for filename in card.assets.all_filenames() {
            if let Some(remote_bytes) = self.read_asset(card_id, filename).await? {
                repo.save_asset(card_id, filename, &remote_bytes)?;
            }
        }
        repo.upsert_card(&card, false)?;
        Ok(card)
    }
}

fn mime_for_asset(filename: &str) -> &'static str {
    let lower = filename.to_lowercase();
    if lower.ends_with(".png") {
        "image/png"
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        "image/jpeg"
    } else if lower.ends_with(".webp") {
        "image/webp"
    } else if lower.ends_with(".json") {
        "application/json"
    } else {
        "application/octet-stream"
    }
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;
    use veridex_core::{ContactProfile, IndexEntry};

    use super::*;

    #[tokio::test]
    async fn full_upload_and_hydrate_preserves_json_and_all_four_images() {
        let pc_dir = TempDir::new().unwrap();
        let cloud_dir = TempDir::new().unwrap();
        let mobile_dir = TempDir::new().unwrap();

        let mut pc_repo = LocalRepository::open(pc_dir.path()).unwrap();
        let backend =
            RemoteBackend::LocalFolder(LocalFolderRemoteStorage::new(cloud_dir.path()).unwrap());

        let mut card = BusinessCard::new(ContactProfile {
            name: "송지훈".into(),
            company: "베리덱스코리아".into(),
            ..Default::default()
        });
        card.assets.original_front = Some("original.png".into());
        card.assets.logo = Some("logo.png".into());
        card.assets.portrait = Some("portrait.png".into());
        card.assets.background = Some("background.png".into());
        let id = card.id.clone();

        for (name, bytes) in [
            ("original.png", &b"ORIG"[..]),
            ("logo.png", &b"LOGO"[..]),
            ("portrait.png", &b"PORT"[..]),
            ("background.png", &b"BG"[..]),
        ] {
            pc_repo.save_asset(&id, name, bytes).unwrap();
        }
        let hash = pc_repo.upsert_card(&card, true).unwrap();

        backend
            .upload_card_and_assets(&pc_repo, &card)
            .await
            .unwrap();
        let mut idx = CloudIndex::default();
        idx.upsert_entry(IndexEntry {
            id: id.clone(),
            revision: card.revision,
            updated_at: card.updated_at,
            is_deleted: false,
            content_hash: hash,
            name: card.profile.name.clone(),
            company: card.profile.company.clone(),
            device_sync_flags: Default::default(),
        });
        backend.write_index(&idx).await.unwrap();

        // Hydrate a brand new empty mobile repository from cloud
        let mut mobile_repo = LocalRepository::open(mobile_dir.path()).unwrap();
        let remote_idx = backend.read_index().await.unwrap().unwrap();
        assert_eq!(remote_idx.entries.len(), 1);
        let hydrated = backend
            .download_card_and_assets(&mut mobile_repo, &id)
            .await
            .unwrap();
        assert_eq!(hydrated.profile.name, "송지훈");
        for name in ["original.png", "logo.png", "portrait.png", "background.png"] {
            assert!(mobile_repo.asset_path(&id, name).is_some());
        }
    }
}
