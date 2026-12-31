//! Non-blocking background worker bridge between `egui` and a dedicated `tokio` runtime.

use std::sync::mpsc::{self, Receiver, Sender};

use image::DynamicImage;
use tracing::info;
use veridex_vision::{extract_business_card, AiProviderConfig, ExtractionResult};

/// Commands dispatched from the GUI thread to the background runtime.
pub enum BackgroundCommand {
    Ping,
    ExtractCard {
        image: Box<DynamicImage>,
        config: AiProviderConfig,
        api_key: Option<String>,
    },
    Shutdown,
}

/// Completion events delivered back to the GUI thread.
pub enum BackgroundEvent {
    Pong,
    ExtractionDone(Box<ExtractionResult>),
    StatusMessage(String),
}

/// Owns a multi-threaded Tokio runtime and typed channels to the UI.
pub struct AsyncBus {
    _runtime: tokio::runtime::Runtime,
    cmd_tx: Sender<BackgroundCommand>,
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
                    BackgroundCommand::Shutdown => {
                        let _ = event_tx.send(BackgroundEvent::StatusMessage("종료됨".into()));
                        break;
                    }
                }
            }
            info!("VERIDEX async worker bus stopped");
        });

        Self {
            _runtime: runtime,
            cmd_tx,
            event_rx,
        }
    }

    pub fn send(&self, cmd: BackgroundCommand) {
        let _ = self.cmd_tx.send(cmd);
    }

    pub fn try_recv_all(&self) -> Vec<BackgroundEvent> {
        let mut events = Vec::new();
        while let Ok(ev) = self.event_rx.try_recv() {
            events.push(ev);
        }
        events
    }
}

impl Drop for AsyncBus {
    fn drop(&mut self) {
        let _ = self.cmd_tx.send(BackgroundCommand::Shutdown);
    }
}
