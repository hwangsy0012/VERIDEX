//! VERIDEX Desktop Application entry point.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod async_bus;
mod batch_modal;
mod card_visual;
mod crop_editor;
mod fonts;
mod form_modal;
mod memo_panel;
mod onboarding;
mod samples;
mod settings_modal;
mod state;
mod textures;
mod theme;
mod viewer_modal;

use std::time::Duration;

use app::VeridexApp;
use eframe::egui;
use veridex_core::{app_version, APP_NAME, APP_SUBTITLE};

fn parse_auto_exit() -> Option<Duration> {
    std::env::var("VERIDEX_AUTO_EXIT_MS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .map(Duration::from_millis)
}

fn main() -> eframe::Result {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let auto_exit_after = parse_auto_exit();
    let mode_tag = if app::is_portable_mode() {
        " [Portable]"
    } else {
        ""
    };
    let title = format!("{APP_NAME} v{}{mode_tag} — {APP_SUBTITLE}", app_version());
    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(title)
            .with_inner_size([1320.0, 840.0])
            .with_min_inner_size([960.0, 640.0]),
        ..Default::default()
    };

    eframe::run_native(
        APP_NAME,
        native_options,
        Box::new(move |cc| Ok(Box::new(VeridexApp::new(cc, auto_exit_after)))),
    )
}
