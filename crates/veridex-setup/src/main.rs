//! VERIDEX pure-Rust Windows GUI setup installer & uninstaller.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod payload;
mod win_integration;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{
    Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Margin, RichText, Stroke,
};
use veridex_core::{app_version, APP_NAME, APP_SUBTITLE_KO};

use crate::payload::{extract_payload_to, read_embedded_payload};
use crate::win_integration::{
    create_shortcut, default_install_dir, default_user_data_dir, desktop_shortcut_path,
    register_uninstall_entry, remove_shortcuts, schedule_self_delete, start_menu_dir,
    unregister_uninstall_entry,
};

const INSTALLED_FILES: &[&str] = &[
    "veridex.exe",
    "README.md",
    "USER_GUIDE.md",
    "CHANGELOG.md",
    "SHA256SUMS.txt",
];

const NAVY: Color32 = Color32::from_rgb(24, 44, 78);
const GOLD: Color32 = Color32::from_rgb(198, 152, 66);
const BG: Color32 = Color32::from_rgb(246, 245, 242);
const SURFACE: Color32 = Color32::WHITE;
const BORDER: Color32 = Color32::from_rgb(218, 222, 228);
const TEXT_PRIMARY: Color32 = Color32::from_rgb(28, 34, 44);
const TEXT_MUTED: Color32 = Color32::from_rgb(104, 114, 128);
const SUCCESS: Color32 = Color32::from_rgb(31, 122, 82);
const DANGER: Color32 = Color32::from_rgb(186, 48, 48);

#[derive(Debug, Clone)]
struct CliOptions {
    uninstall: bool,
    silent: bool,
    install_dir: PathBuf,
    no_shortcuts: bool,
    no_registry: bool,
    delete_user_data: bool,
    auto_exit_after: Option<Duration>,
}

fn parse_cli() -> CliOptions {
    let mut uninstall = false;
    let mut silent = false;
    let mut install_dir = default_install_dir();
    let mut no_shortcuts = false;
    let mut no_registry = false;
    let mut delete_user_data = false;

    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut idx = 0usize;
    while idx < args.len() {
        match args[idx].as_str() {
            "--uninstall" => uninstall = true,
            "--silent" | "/S" | "-s" => silent = true,
            "--no-shortcuts" => no_shortcuts = true,
            "--no-registry" => no_registry = true,
            "--delete-data" => delete_user_data = true,
            "--dir" => {
                if let Some(val) = args.get(idx + 1) {
                    install_dir = PathBuf::from(val);
                    idx += 1;
                }
            }
            _ => {}
        }
        idx += 1;
    }

    let auto_exit_after = std::env::var("VERIDEX_SETUP_AUTO_EXIT_MS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .map(Duration::from_millis);

    CliOptions {
        uninstall,
        silent,
        install_dir,
        no_shortcuts,
        no_registry,
        delete_user_data,
        auto_exit_after,
    }
}

fn perform_install(
    install_dir: &Path,
    create_desktop_shortcut: bool,
    create_start_menu: bool,
    register_registry: bool,
) -> Result<PathBuf, String> {
    let current_exe =
        std::env::current_exe().map_err(|e| format!("실행 파일 경로 확인 실패: {e}"))?;
    let payload = read_embedded_payload(&current_exe)?;

    let extracted = extract_payload_to(&payload.zip_bytes, install_dir)?;
    let exe_path = install_dir.join("veridex.exe");
    if !exe_path.exists() {
        return Err("설치 패키지에서 veridex.exe를 찾을 수 없습니다.".into());
    }

    // Write lean uninstaller stub (without embedded payload ZIP)
    let stub_bytes = {
        use std::io::Read;
        let mut f =
            std::fs::File::open(&current_exe).map_err(|e| format!("스텁 읽기 실패: {e}"))?;
        let mut buf = vec![0u8; payload.stub_size as usize];
        f.read_exact(&mut buf)
            .map_err(|e| format!("스텁 복사 실패: {e}"))?;
        buf
    };
    let uninstall_exe = install_dir.join("uninstall.exe");
    std::fs::write(&uninstall_exe, &stub_bytes).map_err(|e| format!("제거기 생성 실패: {e}"))?;

    if create_desktop_shortcut {
        if let Some(lnk) = desktop_shortcut_path() {
            create_shortcut(
                &lnk,
                &exe_path,
                install_dir,
                "",
                "VERIDEX — 프로페셔널 명함·인물 기록 원장",
            )?;
        }
    }

    if create_start_menu {
        if let Some(menu_dir) = start_menu_dir() {
            std::fs::create_dir_all(&menu_dir).map_err(|e| e.to_string())?;
            create_shortcut(
                &menu_dir.join("VERIDEX.lnk"),
                &exe_path,
                install_dir,
                "",
                "VERIDEX 실행",
            )?;
            let uninst_args = format!("--uninstall --dir \"{}\"", install_dir.display());
            create_shortcut(
                &menu_dir.join("VERIDEX 제거.lnk"),
                &uninstall_exe,
                install_dir,
                &uninst_args,
                "VERIDEX 제거",
            )?;
        }
    }

    if register_registry {
        let mut total_bytes = stub_bytes.len() as u64;
        for rel in &extracted {
            if let Ok(m) = std::fs::metadata(install_dir.join(rel)) {
                total_bytes += m.len();
            }
        }
        let size_kb = (total_bytes / 1024).max(1) as u32;
        register_uninstall_entry(install_dir, app_version(), size_kb)?;
    }

    Ok(exe_path)
}

fn perform_uninstall(
    install_dir: &Path,
    delete_user_data: bool,
    remove_sc: bool,
    remove_reg: bool,
) -> Result<(), String> {
    for rel in INSTALLED_FILES {
        let path = install_dir.join(rel);
        if path.exists() {
            std::fs::remove_file(&path).map_err(|e| format!("파일 삭제 실패 ({rel}): {e}"))?;
        }
    }
    if remove_sc {
        remove_shortcuts();
    }
    if remove_reg {
        unregister_uninstall_entry()?;
    }
    if delete_user_data {
        if let Some(data_dir) = default_user_data_dir() {
            if data_dir.exists() {
                let _ = std::fs::remove_dir_all(&data_dir);
            }
        }
    }
    let uninstall_exe = install_dir.join("uninstall.exe");
    let running_inside = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from))
        .is_some_and(|cur| cur == install_dir);
    if running_inside {
        schedule_self_delete(&uninstall_exe, install_dir);
    } else if uninstall_exe.exists() {
        let _ = std::fs::remove_file(&uninstall_exe);
        let _ = std::fs::remove_dir(install_dir);
    }
    Ok(())
}

fn load_korean_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let regular = [
        r"C:\Windows\Fonts\NanumSquareR.ttf",
        r"C:\Windows\Fonts\NanumBarunGothic.ttf",
        r"C:\Windows\Fonts\malgun.ttf",
    ];
    let bold = [
        r"C:\Windows\Fonts\NanumSquareB.ttf",
        r"C:\Windows\Fonts\NanumBarunGothicBold.ttf",
        r"C:\Windows\Fonts\malgunbd.ttf",
    ];
    for path in regular {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert("setup_reg".into(), Arc::new(FontData::from_owned(bytes)));
            fonts
                .families
                .entry(FontFamily::Proportional)
                .or_default()
                .insert(0, "setup_reg".into());
            break;
        }
    }
    for path in bold {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert("setup_bold".into(), Arc::new(FontData::from_owned(bytes)));
            let mut chain = fonts
                .families
                .get(&FontFamily::Proportional)
                .cloned()
                .unwrap_or_default();
            chain.insert(0, "setup_bold".into());
            fonts
                .families
                .insert(FontFamily::Name("Bold".into()), chain);
            break;
        }
    }
    ctx.set_fonts(fonts);
}

fn bold_font() -> FontFamily {
    FontFamily::Name("Bold".into())
}

enum WizardStage {
    Ready,
    Done(String),
    Error(String),
}

struct SetupApp {
    opts: CliOptions,
    install_dir_text: String,
    desktop_shortcut: bool,
    start_menu_shortcut: bool,
    launch_after_install: bool,
    delete_user_data: bool,
    stage: WizardStage,
    installed_exe: Option<PathBuf>,
    started_at: Instant,
}

impl SetupApp {
    fn new(cc: &eframe::CreationContext<'_>, opts: CliOptions) -> Self {
        load_korean_fonts(&cc.egui_ctx);
        let mut visuals = egui::Visuals::light();
        visuals.panel_fill = BG;
        visuals.window_fill = SURFACE;
        cc.egui_ctx.set_visuals(visuals);

        let install_dir_text = opts.install_dir.display().to_string();
        let desktop_shortcut = !opts.no_shortcuts;
        let start_menu_shortcut = !opts.no_shortcuts;
        let delete_user_data = opts.delete_user_data;

        Self {
            opts,
            install_dir_text,
            desktop_shortcut,
            start_menu_shortcut,
            launch_after_install: true,
            delete_user_data,
            stage: WizardStage::Ready,
            installed_exe: None,
            started_at: Instant::now(),
        }
    }

    fn render_header(&self, ui: &mut egui::Ui, subtitle: &str) {
        egui::Frame::new()
            .fill(NAVY)
            .inner_margin(Margin::symmetric(22, 16))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(APP_NAME)
                            .family(bold_font())
                            .size(22.0)
                            .color(Color32::WHITE),
                    );
                    ui.label(
                        RichText::new(format!("v{}", app_version()))
                            .family(bold_font())
                            .size(12.5)
                            .color(GOLD),
                    );
                });
                ui.label(
                    RichText::new(subtitle)
                        .size(12.0)
                        .color(Color32::from_rgb(212, 222, 238)),
                );
            });
    }
}

impl eframe::App for SetupApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if let Some(limit) = self.opts.auto_exit_after {
            if self.started_at.elapsed() >= limit {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                ctx.request_repaint_after(Duration::from_millis(50));
            }
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG))
            .show(ctx, |ui| {
                let subtitle = if self.opts.uninstall {
                    format!("{APP_SUBTITLE_KO} — 프로그램 제거")
                } else {
                    format!("{APP_SUBTITLE_KO} — 설치 마법사")
                };
                self.render_header(ui, &subtitle);

                ui.add_space(18.0);
                egui::Frame::new()
                    .fill(SURFACE)
                    .stroke(Stroke::new(1.0_f32, BORDER))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(18))
                    .outer_margin(Margin::symmetric(18, 0))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        if self.opts.uninstall {
                            self.render_uninstall_body(ctx, ui);
                        } else {
                            self.render_install_body(ctx, ui);
                        }
                    });
            });
    }
}

impl SetupApp {
    fn render_install_body(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        match &self.stage {
            WizardStage::Ready => {
                ui.label(
                    RichText::new("설치 폴더 선택")
                        .family(bold_font())
                        .size(13.5)
                        .color(TEXT_PRIMARY),
                );
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.install_dir_text).desired_width(370.0),
                    );
                    if ui.button("찾아보기...").clicked() {
                        if let Some(dir) = rfd::FileDialog::new()
                            .set_title("VERIDEX 설치 폴더 선택")
                            .pick_folder()
                        {
                            self.install_dir_text = dir.join("VERIDEX").display().to_string();
                        }
                    }
                });
                ui.add_space(12.0);
                ui.checkbox(&mut self.desktop_shortcut, "바탕화면에 바로가기 만들기");
                ui.checkbox(
                    &mut self.start_menu_shortcut,
                    "시작 메뉴에 등록 (실행 및 제거 바로가기)",
                );
                ui.checkbox(&mut self.launch_after_install, "설치 완료 후 VERIDEX 실행");
                ui.add_space(8.0);
                ui.label(
                    RichText::new(
                        "관리자 권한이 필요하지 않은 사용자 전용 설치입니다. 기존 명함 데이터는 안전하게 보존됩니다.",
                    )
                    .size(11.0)
                    .color(TEXT_MUTED),
                );
                ui.add_space(18.0);
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let btn = egui::Button::new(
                            RichText::new("설치 시작")
                                .family(bold_font())
                                .size(13.5)
                                .color(Color32::WHITE),
                        )
                        .fill(NAVY)
                        .min_size(egui::vec2(110.0, 34.0));
                        if ui.add(btn).clicked() {
                            let target = PathBuf::from(self.install_dir_text.trim());
                            match perform_install(
                                &target,
                                self.desktop_shortcut,
                                self.start_menu_shortcut,
                                !self.opts.no_registry,
                            ) {
                                Ok(exe) => {
                                    self.installed_exe = Some(exe);
                                    self.stage = WizardStage::Done(format!(
                                        "VERIDEX v{} 설치가 완료되었습니다.\n경로: {}",
                                        app_version(),
                                        target.display()
                                    ));
                                }
                                Err(err) => {
                                    self.stage = WizardStage::Error(err);
                                }
                            }
                        }
                        if ui.button("취소").clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    });
                });
            }
            WizardStage::Done(msg) => {
                ui.label(
                    RichText::new("설치 완료")
                        .family(bold_font())
                        .size(16.0)
                        .color(SUCCESS),
                );
                ui.add_space(8.0);
                ui.label(RichText::new(msg).size(12.5).color(TEXT_PRIMARY));
                ui.add_space(18.0);
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let finish_btn = egui::Button::new(
                            RichText::new("마침")
                                .family(bold_font())
                                .color(Color32::WHITE),
                        )
                        .fill(NAVY)
                        .min_size(egui::vec2(96.0, 32.0));
                        if ui.add(finish_btn).clicked() {
                            if self.launch_after_install {
                                if let Some(ref exe) = self.installed_exe {
                                    let _ = std::process::Command::new(exe).spawn();
                                }
                            }
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    });
                });
            }
            WizardStage::Error(err) => {
                ui.label(
                    RichText::new("설치 중 오류 발생")
                        .family(bold_font())
                        .size(15.0)
                        .color(DANGER),
                );
                ui.add_space(8.0);
                ui.label(RichText::new(err).size(12.0).color(TEXT_PRIMARY));
                ui.add_space(18.0);
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("닫기").clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    });
                });
            }
        }
    }

    fn render_uninstall_body(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        match &self.stage {
            WizardStage::Ready => {
                ui.label(
                    RichText::new("VERIDEX 프로그램을 제거하시겠습니까?")
                        .family(bold_font())
                        .size(14.5)
                        .color(TEXT_PRIMARY),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!("설치 경로: {}", self.install_dir_text))
                        .size(12.0)
                        .color(TEXT_MUTED),
                );
                ui.add_space(12.0);
                ui.checkbox(
                    &mut self.delete_user_data,
                    "로컬 명함 데이터도 함께 삭제 (주의: 복구 불가)",
                );
                ui.add_space(18.0);
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let btn = egui::Button::new(
                            RichText::new("제거")
                                .family(bold_font())
                                .color(Color32::WHITE),
                        )
                        .fill(DANGER)
                        .min_size(egui::vec2(96.0, 32.0));
                        if ui.add(btn).clicked() {
                            let target = PathBuf::from(self.install_dir_text.trim());
                            match perform_uninstall(
                                &target,
                                self.delete_user_data,
                                !self.opts.no_shortcuts,
                                !self.opts.no_registry,
                            ) {
                                Ok(()) => {
                                    self.stage = WizardStage::Done(
                                        "VERIDEX 프로그램이 제거되었습니다.".into(),
                                    );
                                }
                                Err(err) => {
                                    self.stage = WizardStage::Error(err);
                                }
                            }
                        }
                        if ui.button("취소").clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    });
                });
            }
            WizardStage::Done(msg) => {
                ui.label(
                    RichText::new("제거 완료")
                        .family(bold_font())
                        .size(15.5)
                        .color(SUCCESS),
                );
                ui.add_space(8.0);
                ui.label(RichText::new(msg).size(12.5).color(TEXT_PRIMARY));
                ui.add_space(18.0);
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("닫기").clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    });
                });
            }
            WizardStage::Error(err) => {
                ui.label(
                    RichText::new("제거 오류")
                        .family(bold_font())
                        .size(15.0)
                        .color(DANGER),
                );
                ui.add_space(8.0);
                ui.label(RichText::new(err).size(12.0).color(TEXT_PRIMARY));
                ui.add_space(18.0);
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("닫기").clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    });
                });
            }
        }
    }
}

fn main() {
    let opts = parse_cli();

    if opts.silent {
        let res = if opts.uninstall {
            perform_uninstall(
                &opts.install_dir,
                opts.delete_user_data,
                !opts.no_shortcuts,
                !opts.no_registry,
            )
        } else {
            perform_install(
                &opts.install_dir,
                !opts.no_shortcuts,
                !opts.no_shortcuts,
                !opts.no_registry,
            )
            .map(|_| ())
        };
        if let Err(err) = res {
            eprintln!("VERIDEX Setup error: {err}");
            std::process::exit(1);
        }
        return;
    }

    let title = if opts.uninstall {
        format!("{APP_NAME} v{} 제거", app_version())
    } else {
        format!("{APP_NAME} v{} 설치 마법사", app_version())
    };
    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(title)
            .with_inner_size([560.0, 360.0])
            .with_resizable(false),
        ..Default::default()
    };

    if let Err(err) = eframe::run_native(
        "VERIDEX Setup",
        native_options,
        Box::new(move |cc| Ok(Box::new(SetupApp::new(cc, opts)))),
    ) {
        eprintln!("VERIDEX Setup GUI error: {err}");
        std::process::exit(1);
    }
}
