//! Non-blocking background worker bridge between `egui` and a dedicated `tokio` runtime.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};

use image::DynamicImage;
use tracing::info;
use veridex_core::SyncDeviceSlot;
use veridex_sync::{
    authorize_interactive, inspect_file_db, load_file_db_password, load_secret,
    refresh_access_token, store_file_db_password, sync_with_remote_for_device, FileDbStatus,
    GoogleDriveClient, LightweightFileDb, LocalFolderRemoteStorage, LocalRepository, RemoteBackend,
    SyncError, SyncReport, KEY_GDRIVE_CLIENT_SECRET,
};
use veridex_vision::{
    extract_business_card, extract_sheet_with_ai, test_ai_connection, AiConnectionTestReport,
    AiProviderConfig, ExtractionResult, SheetAiExtractionResult, MAX_CARDS_PER_SHEET,
};

use crate::settings_modal::{SyncMode, SyncSettings};

/// Commands dispatched from the GUI thread to the background runtime.
pub enum BackgroundCommand {
    Ping,
    ExtractCard {
        image: Box<DynamicImage>,
        config: AiProviderConfig,
        api_key: Option<String>,
    },
    ExtractBackCard {
        image: Box<DynamicImage>,
        config: AiProviderConfig,
        api_key: Option<String>,
    },
    ExtractBatchItem {
        job_id: u64,
        index: usize,
        image: Box<DynamicImage>,
        config: AiProviderConfig,
        api_key: Option<String>,
    },
    ExtractSheetAi {
        job_id: u64,
        label: String,
        image: Box<DynamicImage>,
        config: AiProviderConfig,
        api_key: Option<String>,
    },
    TestAiConnection {
        config: AiProviderConfig,
        api_key: Option<String>,
    },
    SyncNow {
        data_dir: PathBuf,
        sync_settings: SyncSettings,
        evict_device: Option<String>,
        file_db_password_override: Option<String>,
    },
    ConnectGoogleDrive {
        client_id: String,
        client_secret: String,
        folder_name: String,
    },
    Shutdown,
}

/// Completion events delivered back to the GUI thread.
pub enum BackgroundEvent {
    Pong,
    ExtractionDone(Box<ExtractionResult>),
    BackExtractionDone(Box<ExtractionResult>),
    BatchItemDone {
        job_id: u64,
        index: usize,
        result: Box<ExtractionResult>,
    },
    SheetAiDone {
        job_id: u64,
        label: String,
        source_image: Box<DynamicImage>,
        result: Result<SheetAiExtractionResult, String>,
    },
    AiConnectionTested(AiConnectionTestReport),
    SyncFinished(Result<(SyncReport, Option<String>), String>),
    SyncNeedsFileDbPassword {
        path: PathBuf,
        is_existing_encrypted: bool,
        error_hint: Option<String>,
    },
    DeviceLimitReached {
        incoming_device: String,
        existing_devices: Vec<SyncDeviceSlot>,
    },
    GoogleDriveConnected {
        folder_id: String,
        folder_name: String,
    },
    GoogleDriveAuthFailed(String),
    StatusMessage(String),
}

/// Owns a multi-threaded Tokio runtime and typed channels to the UI.
pub struct AsyncBus {
    runtime: Option<tokio::runtime::Runtime>,
    cmd_tx: Option<Sender<BackgroundCommand>>,
    event_rx: Receiver<BackgroundEvent>,
}

impl AsyncBus {
    /// Spawns the background Tokio runtime bound to the given `egui::Context` for repaints.
    pub fn new(ctx: egui::Context) -> Self {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .thread_name("veridex-worker")
            .build()
            .expect("failed to start Tokio runtime");

        let handle = runtime.handle().clone();
        let (cmd_tx, cmd_rx) = mpsc::channel::<BackgroundCommand>();
        let (event_tx, event_rx) = mpsc::channel::<BackgroundEvent>();

        runtime.spawn_blocking(move || {
            info!("VERIDEX async worker bus started");
            while let Ok(cmd) = cmd_rx.recv() {
                match cmd {
                    BackgroundCommand::Ping => {
                        let _ = event_tx.send(BackgroundEvent::Pong);
                        ctx.request_repaint();
                    }
                    BackgroundCommand::ExtractCard {
                        image,
                        config,
                        api_key,
                    } => {
                        let tx = event_tx.clone();
                        let ctx_clone = ctx.clone();
                        handle.spawn(async move {
                            let res =
                                extract_business_card(&image, &config, api_key.as_deref()).await;
                            let _ = tx.send(BackgroundEvent::ExtractionDone(Box::new(res)));
                            ctx_clone.request_repaint();
                        });
                    }
                    BackgroundCommand::ExtractBackCard {
                        image,
                        config,
                        api_key,
                    } => {
                        let tx = event_tx.clone();
                        let ctx_clone = ctx.clone();
                        handle.spawn(async move {
                            let res =
                                extract_business_card(&image, &config, api_key.as_deref()).await;
                            let _ = tx.send(BackgroundEvent::BackExtractionDone(Box::new(res)));
                            ctx_clone.request_repaint();
                        });
                    }
                    BackgroundCommand::ExtractBatchItem {
                        job_id,
                        index,
                        image,
                        config,
                        api_key,
                    } => {
                        let tx = event_tx.clone();
                        let ctx_clone = ctx.clone();
                        handle.spawn(async move {
                            let res =
                                extract_business_card(&image, &config, api_key.as_deref()).await;
                            let _ = tx.send(BackgroundEvent::BatchItemDone {
                                job_id,
                                index,
                                result: Box::new(res),
                            });
                            ctx_clone.request_repaint();
                        });
                    }
                    BackgroundCommand::ExtractSheetAi {
                        job_id,
                        label,
                        image,
                        config,
                        api_key,
                    } => {
                        let tx = event_tx.clone();
                        let ctx_clone = ctx.clone();
                        handle.spawn(async move {
                            let res = match api_key.as_deref().filter(|k| !k.trim().is_empty()) {
                                Some(key) => {
                                    extract_sheet_with_ai(&image, MAX_CARDS_PER_SHEET, &config, key)
                                        .await
                                        .map_err(|e| e.to_string())
                                }
                                None => Err("AI API 키가 등록되어 있지 않습니다.".to_string()),
                            };
                            let _ = tx.send(BackgroundEvent::SheetAiDone {
                                job_id,
                                label,
                                source_image: image,
                                result: res,
                            });
                            ctx_clone.request_repaint();
                        });
                    }
                    BackgroundCommand::TestAiConnection { config, api_key } => {
                        let tx = event_tx.clone();
                        let ctx_clone = ctx.clone();
                        handle.spawn(async move {
                            let report = test_ai_connection(&config, api_key.as_deref()).await;
                            let _ = tx.send(BackgroundEvent::AiConnectionTested(report));
                            ctx_clone.request_repaint();
                        });
                    }
                    BackgroundCommand::SyncNow {
                        data_dir,
                        sync_settings,
                        evict_device,
                        file_db_password_override,
                    } => {
                        let tx = event_tx.clone();
                        let ctx_clone = ctx.clone();
                        let rt_handle = handle.clone();
                        handle.spawn_blocking(move || {
                            let event = rt_handle.block_on(async move {
                                run_sync_job(
                                    data_dir,
                                    sync_settings,
                                    evict_device,
                                    file_db_password_override,
                                )
                                .await
                            });
                            let _ = tx.send(event);
                            ctx_clone.request_repaint();
                        });
                    }
                    BackgroundCommand::ConnectGoogleDrive {
                        client_id,
                        client_secret,
                        folder_name,
                    } => {
                        let tx = event_tx.clone();
                        let ctx_clone = ctx.clone();
                        handle.spawn(async move {
                            let res =
                                run_oauth_connect(client_id, client_secret, folder_name).await;
                            match res {
                                Ok((folder_id, folder_name)) => {
                                    let _ = tx.send(BackgroundEvent::GoogleDriveConnected {
                                        folder_id,
                                        folder_name,
                                    });
                                }
                                Err(err) => {
                                    let _ = tx.send(BackgroundEvent::GoogleDriveAuthFailed(err));
                                }
                            }
                            ctx_clone.request_repaint();
                        });
                    }
                    BackgroundCommand::Shutdown => {
                        let _ = event_tx.send(BackgroundEvent::StatusMessage("종료됨".into()));
                        break;
                    }
                }
            }
            info!("VERIDEX async worker bus stopped");
        });

        Self {
            runtime: Some(runtime),
            cmd_tx: Some(cmd_tx),
            event_rx,
        }
    }

    pub fn send(&self, cmd: BackgroundCommand) {
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.send(cmd);
        }
    }

    /// Signals the worker dispatcher to stop and shuts down the Tokio runtime without blocking.
    ///
    /// Dropping a `tokio::runtime::Runtime` normally waits indefinitely for every active
    /// `spawn_blocking` thread and in-flight HTTP task, which freezes the GUI window on close.
    pub fn shutdown_fast(&mut self) {
        if let Some(tx) = self.cmd_tx.take() {
            let _ = tx.send(BackgroundCommand::Shutdown);
        }
        if let Some(rt) = self.runtime.take() {
            rt.shutdown_background();
        }
    }

    pub fn try_recv_all(&self) -> Vec<BackgroundEvent> {
        let mut events = Vec::new();
        while let Ok(ev) = self.event_rx.try_recv() {
            events.push(ev);
        }
        events
    }
}

async fn run_sync_job(
    data_dir: PathBuf,
    sync_settings: SyncSettings,
    evict_device: Option<String>,
    file_db_password_override: Option<String>,
) -> BackgroundEvent {
    let mut repo = match LocalRepository::open(&data_dir) {
        Ok(r) => r,
        Err(e) => return BackgroundEvent::SyncFinished(Err(format!("로컬 DB 열기 실패: {e}"))),
    };
    let device_name = if sync_settings.device_name.trim().is_empty() {
        "PC".to_string()
    } else {
        sync_settings.device_name.trim().to_string()
    };

    if sync_settings.mode == SyncMode::SqliteFileDb {
        let trimmed = sync_settings.sqlite_file_path.trim();
        if trimmed.is_empty() {
            return BackgroundEvent::SyncFinished(Err(
                "경량 파일 DB(.vdxdb / .sqlite) 경로가 설정되지 않았습니다.".into(),
            ));
        }
        let path = PathBuf::from(trimmed);
        let status = match inspect_file_db(&path) {
            Ok(s) => s,
            Err(e) => {
                return BackgroundEvent::SyncFinished(Err(format!("파일 DB 확인 실패: {e}")));
            }
        };
        let is_existing_encrypted = status == FileDbStatus::EncryptedVault;
        let needs_password = is_existing_encrypted
            || (status == FileDbStatus::NotFound && sync_settings.sqlite_encrypted);
        let override_pw = file_db_password_override
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let effective_pw = override_pw.clone().or_else(|| load_file_db_password(&path));

        if needs_password && effective_pw.is_none() {
            return BackgroundEvent::SyncNeedsFileDbPassword {
                path,
                is_existing_encrypted,
                error_hint: None,
            };
        }

        let mut fdb = match LightweightFileDb::open_or_create(&path, effective_pw.as_deref()) {
            Ok(d) => d,
            Err(SyncError::PasswordRequired(_)) => {
                return BackgroundEvent::SyncNeedsFileDbPassword {
                    path,
                    is_existing_encrypted: true,
                    error_hint: None,
                };
            }
            Err(SyncError::InvalidPassword) => {
                return BackgroundEvent::SyncNeedsFileDbPassword {
                    path,
                    is_existing_encrypted: true,
                    error_hint: Some("암호가 올바르지 않습니다. 다시 입력하세요.".into()),
                };
            }
            Err(e) => {
                return BackgroundEvent::SyncFinished(Err(format!("경량 파일 DB 열기 실패: {e}")));
            }
        };

        if let Some(ref pw) = override_pw {
            let _ = store_file_db_password(&path, pw);
        }

        return match fdb.sync_with_local_repo(&mut repo, &device_name, evict_device.as_deref()) {
            Ok(report) => BackgroundEvent::SyncFinished(Ok((report, None))),
            Err(SyncError::DeviceLimitReached {
                incoming_device,
                existing_devices,
            }) => BackgroundEvent::DeviceLimitReached {
                incoming_device,
                existing_devices,
            },
            Err(e) => BackgroundEvent::SyncFinished(Err(format!("파일 DB 동기화 실패: {e}"))),
        };
    }

    let (backend, resolved_folder_id) = match sync_settings.mode {
        SyncMode::Disabled => {
            return BackgroundEvent::SyncFinished(Err(
                "동기화 모드가 비활성화되어 있습니다.".into()
            ));
        }
        SyncMode::SqliteFileDb => unreachable!(),
        SyncMode::LocalFolder => {
            let trimmed = sync_settings.local_folder_path.trim();
            if trimmed.is_empty() {
                return BackgroundEvent::SyncFinished(Err(
                    "동기화 폴더 경로가 설정되지 않았습니다.".into(),
                ));
            }
            let storage = match LocalFolderRemoteStorage::new(trimmed) {
                Ok(s) => s,
                Err(e) => {
                    return BackgroundEvent::SyncFinished(Err(format!(
                        "동기화 폴더 접근 실패: {e}"
                    )));
                }
            };
            (RemoteBackend::LocalFolder(storage), None)
        }
        SyncMode::GoogleDriveApi => {
            let client_id = sync_settings.gdrive_client_id.trim();
            if client_id.is_empty() {
                return BackgroundEvent::SyncFinished(Err(
                    "Google OAuth Client ID가 설정되지 않았습니다.".into(),
                ));
            }
            let client_secret = load_secret(KEY_GDRIVE_CLIENT_SECRET).unwrap_or_default();
            let access_token = match refresh_access_token(client_id, &client_secret).await {
                Ok(t) => t,
                Err(e) => {
                    return BackgroundEvent::SyncFinished(Err(format!("토큰 갱신 실패: {e}")));
                }
            };
            let client = match GoogleDriveClient::new(access_token) {
                Ok(c) => c,
                Err(e) => {
                    return BackgroundEvent::SyncFinished(Err(format!(
                        "Drive 클라이언트 오류: {e}"
                    )));
                }
            };
            let folder_path = if sync_settings.gdrive_folder_name.trim().is_empty() {
                "Veridex"
            } else {
                sync_settings.gdrive_folder_name.trim()
            };
            // Always explore/resolve the configured Drive path when Sync is clicked
            let folder_id = match client.resolve_or_create_folder_path(folder_path).await {
                Ok(meta) => meta.id,
                Err(e) => {
                    return BackgroundEvent::SyncFinished(Err(format!(
                        "Drive 경로 탐색 실패: {e}"
                    )));
                }
            };
            (
                RemoteBackend::GoogleDrive {
                    client,
                    root_folder_id: folder_id.clone(),
                },
                Some(folder_id),
            )
        }
    };

    match sync_with_remote_for_device(&mut repo, &backend, &device_name, evict_device.as_deref())
        .await
    {
        Ok(report) => BackgroundEvent::SyncFinished(Ok((report, resolved_folder_id))),
        Err(SyncError::DeviceLimitReached {
            incoming_device,
            existing_devices,
        }) => BackgroundEvent::DeviceLimitReached {
            incoming_device,
            existing_devices,
        },
        Err(e) => BackgroundEvent::SyncFinished(Err(format!("동기화 실패: {e}"))),
    }
}

async fn run_oauth_connect(
    client_id: String,
    client_secret: String,
    folder_name: String,
) -> Result<(String, String), String> {
    let secret = if client_secret.trim().is_empty() {
        load_secret(KEY_GDRIVE_CLIENT_SECRET).unwrap_or_default()
    } else {
        client_secret
    };
    let access_token = authorize_interactive(&client_id, &secret)
        .await
        .map_err(|e| e.to_string())?;
    let client =
        GoogleDriveClient::new(access_token).map_err(|e| format!("Drive 클라이언트 오류: {e}"))?;
    let clean_name = if folder_name.trim().is_empty() {
        "Veridex".to_string()
    } else {
        folder_name.trim().to_string()
    };
    let meta = client
        .find_or_create_folder(&clean_name, None)
        .await
        .map_err(|e| format!("Drive 폴더 생성 실패: {e}"))?;
    Ok((meta.id, clean_name))
}

impl Drop for AsyncBus {
    fn drop(&mut self) {
        self.shutdown_fast();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    #[test]
    fn shutdown_fast_returns_immediately_with_active_blocking_task() {
        let mut bus = AsyncBus::new(egui::Context::default());
        let (started_tx, started_rx) = mpsc::channel();
        if let Some(rt) = bus.runtime.as_ref() {
            rt.spawn_blocking(move || {
                let _ = started_tx.send(());
                std::thread::sleep(Duration::from_secs(3));
            });
        }
        started_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("blocking task should start");

        let t0 = Instant::now();
        bus.shutdown_fast();
        let elapsed = t0.elapsed();
        assert!(
            elapsed < Duration::from_millis(200),
            "shutdown_fast blocked too long: {elapsed:?}"
        );
        // Calling shutdown_fast again is safe and idempotent.
        bus.shutdown_fast();
    }
}
