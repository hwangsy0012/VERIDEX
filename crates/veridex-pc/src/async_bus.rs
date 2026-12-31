//! Non-blocking background worker bridge between `egui` and a dedicated `tokio` runtime.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};

use image::DynamicImage;
use tracing::info;
use veridex_sync::{
    authorize_interactive, load_secret, refresh_access_token, sync_with_remote, GoogleDriveClient,
    LocalFolderRemoteStorage, LocalRepository, RemoteBackend, SyncReport, KEY_GDRIVE_CLIENT_SECRET,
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
                    } => {
                        let tx = event_tx.clone();
                        let ctx_clone = ctx.clone();
                        let rt_handle = handle.clone();
                        handle.spawn_blocking(move || {
                            let result = rt_handle.block_on(async move {
                                run_sync_job(data_dir, sync_settings).await
                            });
                            let _ = tx.send(BackgroundEvent::SyncFinished(result));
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
) -> Result<(SyncReport, Option<String>), String> {
    let mut repo =
        LocalRepository::open(&data_dir).map_err(|e| format!("로컬 DB 열기 실패: {e}"))?;
    let (backend, resolved_folder_id) = match sync_settings.mode {
        SyncMode::Disabled => return Err("동기화 모드가 비활성화되어 있습니다.".into()),
        SyncMode::LocalFolder => {
            let trimmed = sync_settings.local_folder_path.trim();
            if trimmed.is_empty() {
                return Err("동기화 폴더 경로가 설정되지 않았습니다.".into());
            }
            let storage = LocalFolderRemoteStorage::new(trimmed)
                .map_err(|e| format!("동기화 폴더 접근 실패: {e}"))?;
            (RemoteBackend::LocalFolder(storage), None)
        }
        SyncMode::GoogleDriveApi => {
            let client_id = sync_settings.gdrive_client_id.trim();
            if client_id.is_empty() {
                return Err("Google OAuth Client ID가 설정되지 않았습니다.".into());
            }
            let client_secret = load_secret(KEY_GDRIVE_CLIENT_SECRET).unwrap_or_default();
            let access_token = refresh_access_token(client_id, &client_secret)
                .await
                .map_err(|e| format!("토큰 갱신 실패: {e}"))?;
            let client = GoogleDriveClient::new(access_token)
                .map_err(|e| format!("Drive 클라이언트 오류: {e}"))?;
            let folder_name = if sync_settings.gdrive_folder_name.trim().is_empty() {
                "Veridex"
            } else {
                sync_settings.gdrive_folder_name.trim()
            };
            let folder_id = if let Some(existing_id) = sync_settings
                .gdrive_folder_id
                .as_deref()
                .filter(|s| !s.trim().is_empty())
            {
                existing_id.to_string()
            } else {
                client
                    .find_or_create_folder(folder_name, None)
                    .await
                    .map_err(|e| format!("Drive 폴더 확인 실패: {e}"))?
                    .id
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

    let report = sync_with_remote(&mut repo, &backend)
        .await
        .map_err(|e| format!("동기화 실패: {e}"))?;
    Ok((report, resolved_folder_id))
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
