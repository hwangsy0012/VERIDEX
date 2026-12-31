//! VERIDEX Desktop Application entry point (v0.0.1 bootstrap).

mod fonts;
mod theme;

use std::time::{Duration, Instant};

use eframe::egui;
use fonts::{bold_family, configure_korean_fonts, extrabold_family, FontLoadReport};
use theme::{apply_executive_theme, Palette, ThemeMode};
use tracing::info;
use veridex_core::{app_version, APP_NAME, APP_SUBTITLE, APP_SUBTITLE_KO};

struct VeridexBootstrapApp {
    theme_mode: ThemeMode,
    font_report: FontLoadReport,
    started_at: Instant,
    auto_exit_after: Option<Duration>,
    frames_rendered: u64,
}

impl VeridexBootstrapApp {
    fn new(cc: &eframe::CreationContext<'_>, auto_exit_after: Option<Duration>) -> Self {
        let font_report = configure_korean_fonts(&cc.egui_ctx);
        let theme_mode = ThemeMode::Light;
        apply_executive_theme(&cc.egui_ctx, theme_mode);
        info!(
            version = app_version(),
            regular = ?font_report.regular_source,
            bold = ?font_report.bold_source,
            extrabold = ?font_report.extrabold_source,
            "VERIDEX initialized"
        );
        Self {
            theme_mode,
            font_report,
            started_at: Instant::now(),
            auto_exit_after,
            frames_rendered: 0,
        }
    }
}

impl eframe::App for VeridexBootstrapApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.frames_rendered += 1;

        if let Some(limit) = self.auto_exit_after {
            if self.started_at.elapsed() >= limit && self.frames_rendered >= 2 {
                info!(
                    frames = self.frames_rendered,
                    "VERIDEX smoke test exiting cleanly"
                );
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                ctx.request_repaint_after(Duration::from_millis(50));
            }
        }

        let p = Palette::for_mode(self.theme_mode);

        egui::TopBottomPanel::top("top_bar")
            .frame(
                egui::Frame::new()
                    .fill(p.panel_bg)
                    .inner_margin(egui::Margin::symmetric(20, 12))
                    .stroke(egui::Stroke::new(1.0_f32, p.border)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(APP_NAME)
                            .family(extrabold_family())
                            .size(20.0)
                            .color(p.accent_navy),
                    );
                    ui.label(
                        egui::RichText::new(format!("v{}", app_version()))
                            .family(bold_family())
                            .size(12.0)
                            .color(p.accent_gold),
                    );
                    ui.separator();
                    ui.label(
                        egui::RichText::new(APP_SUBTITLE)
                            .size(12.5)
                            .color(p.text_muted),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(self.theme_mode.label()).clicked() {
                            self.theme_mode = self.theme_mode.toggle();
                            apply_executive_theme(ctx, self.theme_mode);
                        }
                    });
                });
            });

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(p.window_bg)
                    .inner_margin(egui::Margin::same(32)),
            )
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(40.0);
                    egui::Frame::new()
                        .fill(p.surface_bg)
                        .stroke(egui::Stroke::new(1.0_f32, p.border))
                        .corner_radius(egui::CornerRadius::same(12))
                        .inner_margin(egui::Margin::same(32))
                        .show(ui, |ui| {
                            ui.set_max_width(680.0);
                            ui.label(
                                egui::RichText::new(format!("{APP_NAME} v{}", app_version()))
                                    .family(extrabold_family())
                                    .size(28.0)
                                    .color(p.accent_navy),
                            );
                            ui.add_space(6.0);
                            ui.label(
                                egui::RichText::new(APP_SUBTITLE_KO)
                                    .family(bold_family())
                                    .size(16.0)
                                    .color(p.text_secondary),
                            );
                            ui.add_space(16.0);
                            ui.separator();
                            ui.add_space(16.0);
                            ui.label(
                                egui::RichText::new(
                                    "한글 타이포그래피 렌더링 검증 (Regular / Bold / ExtraBold)",
                                )
                                .family(bold_family())
                                .size(13.5)
                                .color(p.text_primary),
                            );
                            ui.add_space(8.0);
                            ui.label(
                                egui::RichText::new(
                                    "일반 메모: 2027년 1분기 신규 프로젝트 미팅 예정",
                                )
                                .size(13.5)
                                .color(p.text_secondary),
                            );
                            egui::Frame::new()
                                .fill(p.important_bg)
                                .stroke(egui::Stroke::new(1.0_f32, p.important_border))
                                .corner_radius(egui::CornerRadius::same(6))
                                .inner_margin(egui::Margin::symmetric(12, 8))
                                .show(ui, |ui| {
                                    ui.label(
                                        egui::RichText::new(
                                            "중요 메모 [✓]: 직통 번호보다 오후 2시 이후 휴대폰 연락 선호",
                                        )
                                        .family(bold_family())
                                        .size(13.5)
                                        .color(p.important_border),
                                    );
                                });
                            ui.add_space(12.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new("● 정상").size(11.5).color(p.success),
                                );
                                ui.label(
                                    egui::RichText::new("● 주의").size(11.5).color(p.danger),
                                );
                            });
                            ui.add_space(16.0);
                            ui.separator();
                            ui.add_space(12.0);
                            ui.label(
                                egui::RichText::new(format!(
                                    "Regular: {}",
                                    self.font_report
                                        .regular_source
                                        .as_deref()
                                        .unwrap_or("default")
                                ))
                                .size(11.5)
                                .color(p.text_muted),
                            );
                            ui.label(
                                egui::RichText::new(format!(
                                    "Bold: {}",
                                    self.font_report
                                        .bold_source
                                        .as_deref()
                                        .unwrap_or("fallback")
                                ))
                                .size(11.5)
                                .color(p.text_muted),
                            );
                            ui.label(
                                egui::RichText::new(format!(
                                    "ExtraBold: {}",
                                    self.font_report
                                        .extrabold_source
                                        .as_deref()
                                        .unwrap_or("fallback")
                                ))
                                .size(11.5)
                                .color(p.text_muted),
                            );
                        });
                });
            });
    }
}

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
    let title = format!("{APP_NAME} v{} — {APP_SUBTITLE}", app_version());
    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(title)
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([960.0, 640.0]),
        ..Default::default()
    };

    eframe::run_native(
        APP_NAME,
        native_options,
        Box::new(move |cc| Ok(Box::new(VeridexBootstrapApp::new(cc, auto_exit_after)))),
    )
}
