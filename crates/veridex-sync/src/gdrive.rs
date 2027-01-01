//! Google Drive REST API v3 client managing `Veridex/` folder layout.

use std::time::Duration;

use serde::Deserialize;
use serde_json::json;

use crate::error::{Result, SyncError};

const DRIVE_API_BASE: &str = "https://www.googleapis.com/drive/v3";
const DRIVE_UPLOAD_BASE: &str = "https://www.googleapis.com/upload/drive/v3";
const FOLDER_MIME: &str = "application/vnd.google-apps.folder";

#[derive(Debug, Clone, Deserialize)]
pub struct DriveFileMeta {
    pub id: String,
    pub name: String,
    #[serde(rename = "mimeType")]
    pub mime_type: Option<String>,
}

#[derive(Debug, Deserialize)]
struct DriveListResponse {
    files: Vec<DriveFileMeta>,
}

/// Thin async wrapper around Google Drive REST API v3.
#[derive(Debug, Clone)]
pub struct GoogleDriveClient {
    http: reqwest::Client,
    access_token: String,
}

impl GoogleDriveClient {
    pub fn new(access_token: impl Into<String>) -> Result<Self> {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|e| SyncError::Remote(e.to_string()))?;
        Ok(Self {
            http,
            access_token: access_token.into(),
        })
    }

    /// Lists accessible non-trashed folders (optionally scoped under `parent_id`).
    pub async fn list_folders(&self, parent_id: Option<&str>) -> Result<Vec<DriveFileMeta>> {
        let q = match parent_id {
            Some(pid) => {
                format!("mimeType='{FOLDER_MIME}' and '{pid}' in parents and trashed=false")
            }
            None => format!("mimeType='{FOLDER_MIME}' and trashed=false"),
        };
        let resp = self
            .http
            .get(format!("{DRIVE_API_BASE}/files"))
            .bearer_auth(&self.access_token)
            .query(&[
                ("q", q.as_str()),
                ("fields", "files(id,name,mimeType)"),
                ("pageSize", "100"),
                ("orderBy", "name"),
            ])
            .send()
            .await
            .map_err(|e| SyncError::Remote(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(SyncError::Remote(format!(
                "Drive 폴더 목록 실패 (HTTP {})",
                resp.status()
            )));
        }
        let body: DriveListResponse = resp
            .json()
            .await
            .map_err(|e| SyncError::Remote(e.to_string()))?;
        Ok(body.files)
    }

    /// Finds an immediate child file or folder by exact name under `parent_id`.
    pub async fn find_child(
        &self,
        parent_id: &str,
        name: &str,
        is_folder: bool,
    ) -> Result<Option<DriveFileMeta>> {
        let escaped = name.replace('\'', "\\'");
        let mime_filter = if is_folder {
            format!("and mimeType='{FOLDER_MIME}'")
        } else {
            format!("and mimeType!='{FOLDER_MIME}'")
        };
        let q = format!(
            "name='{escaped}' and '{parent_id}' in parents and trashed=false {mime_filter}"
        );
        let resp = self
            .http
            .get(format!("{DRIVE_API_BASE}/files"))
            .bearer_auth(&self.access_token)
            .query(&[("q", q.as_str()), ("fields", "files(id,name,mimeType)")])
            .send()
            .await
            .map_err(|e| SyncError::Remote(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(SyncError::Remote(format!(
                "Drive 파일 검색 실패 (HTTP {})",
                resp.status()
            )));
        }
        let body: DriveListResponse = resp
            .json()
            .await
            .map_err(|e| SyncError::Remote(e.to_string()))?;
        Ok(body.files.into_iter().next())
    }

    /// Creates a Drive folder under an optional `parent_id`.
    pub async fn create_folder(
        &self,
        name: &str,
        parent_id: Option<&str>,
    ) -> Result<DriveFileMeta> {
        let mut meta = json!({
            "name": name,
            "mimeType": FOLDER_MIME,
        });
        if let Some(pid) = parent_id {
            meta["parents"] = json!([pid]);
        }
        let resp = self
            .http
            .post(format!("{DRIVE_API_BASE}/files"))
            .bearer_auth(&self.access_token)
            .query(&[("fields", "id,name,mimeType")])
            .json(&meta)
            .send()
            .await
            .map_err(|e| SyncError::Remote(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(SyncError::Remote(format!(
                "Drive 폴더 생성 실패 (HTTP {})",
                resp.status()
            )));
        }
        resp.json()
            .await
            .map_err(|e| SyncError::Remote(e.to_string()))
    }

    /// Resolves an existing folder or creates it if missing.
    pub async fn find_or_create_folder(
        &self,
        name: &str,
        parent_id: Option<&str>,
    ) -> Result<DriveFileMeta> {
        let existing = match parent_id {
            Some(pid) => self.find_child(pid, name, true).await?,
            None => self
                .list_folders(None)
                .await?
                .into_iter()
                .find(|f| f.name == name),
        };
        match existing {
            Some(folder) => Ok(folder),
            None => self.create_folder(name, parent_id).await,
        }
    }

    /// Walks (and creates if missing) a nested Drive folder path such as `"Veridex"` or
    /// `"업무/Veridex"`, returning the leaf folder metadata.
    pub async fn resolve_or_create_folder_path(&self, path: &str) -> Result<DriveFileMeta> {
        let segments: Vec<&str> = path
            .split(['/', '\\'])
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        let effective = if segments.is_empty() {
            vec!["Veridex"]
        } else {
            segments
        };
        let mut parent_id: Option<String> = None;
        let mut current: Option<DriveFileMeta> = None;
        for seg in effective {
            let meta = self
                .find_or_create_folder(seg, parent_id.as_deref())
                .await?;
            parent_id = Some(meta.id.clone());
            current = Some(meta);
        }
        current.ok_or_else(|| SyncError::Remote("Drive 폴더 경로 해석 실패".into()))
    }

    /// Downloads raw file bytes from Google Drive.
    pub async fn download_bytes(&self, file_id: &str) -> Result<Vec<u8>> {
        let resp = self
            .http
            .get(format!("{DRIVE_API_BASE}/files/{file_id}"))
            .bearer_auth(&self.access_token)
            .query(&[("alt", "media")])
            .send()
            .await
            .map_err(|e| SyncError::Remote(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(SyncError::Remote(format!(
                "Drive 다운로드 실패 (HTTP {})",
                resp.status()
            )));
        }
        resp.bytes()
            .await
            .map(|b| b.to_vec())
            .map_err(|e| SyncError::Remote(e.to_string()))
    }

    /// Uploads or overwrites a child file under `parent_id` using multipart create or media patch.
    pub async fn upsert_file(
        &self,
        parent_id: &str,
        filename: &str,
        mime_type: &str,
        bytes: &[u8],
    ) -> Result<DriveFileMeta> {
        if let Some(existing) = self.find_child(parent_id, filename, false).await? {
            let resp = self
                .http
                .patch(format!("{DRIVE_UPLOAD_BASE}/files/{}", existing.id))
                .bearer_auth(&self.access_token)
                .query(&[("uploadType", "media"), ("fields", "id,name,mimeType")])
                .header("Content-Type", mime_type)
                .body(bytes.to_vec())
                .send()
                .await
                .map_err(|e| SyncError::Remote(e.to_string()))?;
            if !resp.status().is_success() {
                return Err(SyncError::Remote(format!(
                    "Drive 업로드 갱신 실패 (HTTP {})",
                    resp.status()
                )));
            }
            return resp
                .json()
                .await
                .map_err(|e| SyncError::Remote(e.to_string()));
        }

        let boundary = "veridex-drive-boundary-7f3a2c";
        let meta = json!({
            "name": filename,
            "parents": [parent_id],
        })
        .to_string();

        let mut body = Vec::with_capacity(meta.len() + bytes.len() + 256);
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(b"Content-Type: application/json; charset=UTF-8\r\n\r\n");
        body.extend_from_slice(meta.as_bytes());
        body.extend_from_slice(format!("\r\n--{boundary}\r\n").as_bytes());
        body.extend_from_slice(format!("Content-Type: {mime_type}\r\n\r\n").as_bytes());
        body.extend_from_slice(bytes);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

        let resp = self
            .http
            .post(format!("{DRIVE_UPLOAD_BASE}/files"))
            .bearer_auth(&self.access_token)
            .query(&[("uploadType", "multipart"), ("fields", "id,name,mimeType")])
            .header(
                "Content-Type",
                format!("multipart/related; boundary={boundary}"),
            )
            .body(body)
            .send()
            .await
            .map_err(|e| SyncError::Remote(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(SyncError::Remote(format!(
                "Drive 신규 업로드 실패 (HTTP {})",
                resp.status()
            )));
        }
        resp.json()
            .await
            .map_err(|e| SyncError::Remote(e.to_string()))
    }
}
