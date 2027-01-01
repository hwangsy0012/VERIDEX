//! Executive tabbed Settings modal (Dual-Mode OCR, Google Drive Sync, Theme & Management).

use egui::{Color32, CornerRadius, Margin, RichText, Stroke};
use serde::{Deserialize, Serialize};
use veridex_core::{device_column_name, SyncDeviceSlot, MAX_SYNC_DEVICES};
use veridex_sync::detect_google_drive_desktop_dir;
use veridex_vision::{AiConnectionTestReport, AiProviderConfig, AiProviderKind, ExtractionMode};

use crate::card_visual::MAX_OVERLAY_OPACITY;
use crate::fonts::bold_family;
use crate::theme::{Palette, ThemeMode};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsTab {
    #[default]
    Extraction,
    CloudSync,
    Appearance,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncMode {
    #[default]
    Disabled,
    LocalFolder,
    GoogleDriveApi,
    SqliteFileDb,
}

impl SyncMode {
    pub fn label_ko(self) -> &'static str {
        match self {
            Self::Disabled => "사용 안 함 (로컬 저장소 전용)",
            Self::LocalFolder => "동기화 폴더 지정 (Google Drive 데스크톱 / 로컬 폴더)",
            Self::GoogleDriveApi => "Google Drive API 직접 연동 (OAuth 2.0 PKCE)",
            Self::SqliteFileDb => "경량 파일 DB (암호화 SQLite 단일 파일 .vdxdb / .sqlite)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileDbPasswordMode {
    UnlockOrCreate,
    ChangePassword,
}

fn default_device_name() -> String {
    "PC".to_string()
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SyncSettings {
    pub mode: SyncMode,
    pub local_folder_path: String,
    pub gdrive_folder_name: String,
    pub gdrive_folder_id: Option<String>,
    pub gdrive_client_id: String,
    #[serde(default = "default_device_name")]
    pub device_name: String,
    #[serde(default)]
    pub sqlite_file_path: String,
    #[serde(default = "default_true")]
    pub sqlite_encrypted: bool,
}

impl Default for SyncSettings {
    fn default() -> Self {
        Self {
            mode: SyncMode::Disabled,
            local_folder_path: String::new(),
            gdrive_folder_name: "Veridex".to_string(),
            gdrive_folder_id: None,
            gdrive_client_id: String::new(),
            device_name: default_device_name(),
            sqlite_file_path: String::new(),
            sqlite_encrypted: true,
        }
    }
}

pub struct SettingsModalState {
    pub tab: SettingsTab,
    pub ai_config: AiProviderConfig,
    pub api_key_input: String,
    pub api_key_saved: bool,
    pub testing_ai_connection: bool,
    pub ai_test_report: Option<AiConnectionTestReport>,
    pub auto_extract_on_import: bool,
    pub batch_precision_mode: bool,
    pub sync_settings: SyncSettings,
    pub gdrive_secret_input: String,
    pub gdrive_connected: bool,
    pub sqlite_pw_saved: bool,
    pub registered_devices: Vec<SyncDeviceSlot>,
    pub global_overlay_enabled: bool,
    pub global_overlay_opacity: f32,
}

pub enum SettingsAction {
    None,
    Close,
    SaveAiConfig(AiProviderConfig, bool, bool),
    SaveApiKey(String),
    DeleteApiKey,
    TestAiConnection {
        config: AiProviderConfig,
        api_key_override: Option<String>,
    },
    SaveSyncSettings(SyncSettings),
    ConnectGoogleDrive {
        client_id: String,
        client_secret: String,
        folder_name: String,
    },
    DisconnectGoogleDrive,
    PromptFileDbPassword {
        path: String,
        mode: FileDbPasswordMode,
    },
    ClearFileDbPassword(String),
    RemoveSyncDevice(String),
    ExportCsv,
    ExportVcardAll,
    BackupZip,
    RestoreZip,
    OpenOnboarding,
    ToggleTheme,
    SetGlobalOverlay {
        enabled: bool,
        opacity: f32,
    },
    ApplyOverlayToAllCards(f32),
}

impl SettingsModalState {
    #[allow(clippy::too_many_arguments)]
    pub fn open(
        ai_config: AiProviderConfig,
        api_key_saved: bool,
        auto_extract_on_import: bool,
        batch_precision_mode: bool,
        sync_settings: SyncSettings,
        gdrive_connected: bool,
        sqlite_pw_saved: bool,
        registered_devices: Vec<SyncDeviceSlot>,
        global_overlay_enabled: bool,
        global_overlay_opacity: f32,
    ) -> Self {
        Self {
            tab: SettingsTab::Extraction,
            ai_config,
            api_key_input: String::new(),
            api_key_saved,
            testing_ai_connection: false,
            ai_test_report: None,
            auto_extract_on_import,
            batch_precision_mode,
            sync_settings,
            gdrive_secret_input: String::new(),
            gdrive_connected,
            sqlite_pw_saved,
            registered_devices,
            global_overlay_enabled,
            global_overlay_opacity: global_overlay_opacity.clamp(0.0, MAX_OVERLAY_OPACITY),
        }
    }

    pub fn render(
        &mut self,
        ctx: &egui::Context,
        theme_mode: ThemeMode,
        p: Palette,
    ) -> SettingsAction {
        let mut keep_open = true;
        let mut action = SettingsAction::None;

        let (default_pos, default_size) = crate::theme::responsive_window_rect(ctx, 680.0, 580.0);
        egui::Window::new("VERIDEX 환경 설정")
            .id(egui::Id::new("veridex_settings_modal"))
            .collapsible(false)
            .resizable(true)
            .movable(true)
            .default_pos(default_pos)
            .default_size(default_size)
            .min_size([560.0, 440.0])
            .constrain_to(ctx.screen_rect())
            .open(&mut keep_open)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.tab, SettingsTab::Extraction, "추출 / AI");
                    ui.selectable_value(&mut self.tab, SettingsTab::CloudSync, "저장 / 동기화");
                    ui.selectable_value(&mut self.tab, SettingsTab::Appearance, "테마 및 관리");
                });
                ui.separator();
                ui.add_space(6.0);

                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| match self.tab {
                        SettingsTab::Extraction => {
                            action = self.render_extraction_tab(ui, p);
                        }
                        SettingsTab::CloudSync => {
                            action = self.render_cloud_tab(ui, p);
                        }
                        SettingsTab::Appearance => {
                            action = self.render_appearance_tab(ui, theme_mode, p);
                        }
                    });
            });

        if !keep_open {
            return SettingsAction::Close;
        }
        action
    }

    fn render_extraction_tab(&mut self, ui: &mut egui::Ui, p: Palette) -> SettingsAction {
        let mut action = SettingsAction::None;
        egui::Frame::new()
            .fill(p.surface_elevated)
            .stroke(Stroke::new(1.0_f32, p.border))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::same(14))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(
                    RichText::new("OCR 및 로고·사진·배경 추출 모드")
                        .family(bold_family())
                        .size(13.5)
                        .color(p.text_primary),
                );
                ui.add_space(6.0);
                ui.radio_value(
                    &mut self.ai_config.mode,
                    ExtractionMode::LocalOnly,
                    ExtractionMode::LocalOnly.label_ko(),
                );
                ui.radio_value(
                    &mut self.ai_config.mode,
                    ExtractionMode::AiWithLocalFallback,
                    ExtractionMode::AiWithLocalFallback.label_ko(),
                );
                ui.add_space(6.0);
                ui.checkbox(
                    &mut self.auto_extract_on_import,
                    "명함 이미지 불러오기/드롭/붙여넣기 시 자동 추출 실행",
                );
                ui.checkbox(
                    &mut self.batch_precision_mode,
                    "일괄 처리 시 AI 정밀 모드 기본 사용 (여러 파일·폴더·PDF 시트 정밀 분할)",
                );

                if self.ai_config.mode == ExtractionMode::AiWithLocalFallback {
                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("AI 제공자").family(bold_family()).size(12.0));
                        egui::ComboBox::from_id_salt("ai_provider_combo")
                            .selected_text(self.ai_config.provider.label_ko())
                            .show_ui(ui, |ui| {
                                for kind in
                                    [AiProviderKind::Gemini, AiProviderKind::OpenAiCompatible]
                                {
                                    if ui
                                        .selectable_value(
                                            &mut self.ai_config.provider,
                                            kind,
                                            kind.label_ko(),
                                        )
                                        .changed()
                                    {
                                        self.ai_config.model = kind.default_model().to_string();
                                        self.ai_config.endpoint =
                                            kind.default_endpoint().to_string();
                                        self.ai_test_report = None;
                                    }
                                }
                            });
                    });
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [76.0, 20.0],
                            egui::Label::new(
                                RichText::new("모델명").family(bold_family()).size(12.0),
                            ),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut self.ai_config.model)
                                .desired_width(390.0),
                        );
                    });
                    if self.ai_config.provider == AiProviderKind::Gemini {
                        ui.horizontal(|ui| {
                            ui.add_space(80.0);
                            for (preset, label) in [
                                ("gemini-helium", "gemini-helium (기본)"),
                                ("gemini-4-helium", "gemini-4-helium"),
                                ("gemini-2.5-flash", "gemini-2.5-flash"),
                            ] {
                                let active = self.ai_config.model.trim() == preset;
                                if ui.selectable_label(active, label).clicked() {
                                    self.ai_config.model = preset.to_string();
                                }
                            }
                        });
                    }
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [76.0, 20.0],
                            egui::Label::new(
                                RichText::new("엔드포인트").family(bold_family()).size(12.0),
                            ),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut self.ai_config.endpoint)
                                .desired_width(390.0),
                        );
                    });
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [76.0, 20.0],
                            egui::Label::new(
                                RichText::new("API 키").family(bold_family()).size(12.0),
                            ),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut self.api_key_input)
                                .password(true)
                                .hint_text(if self.api_key_saved {
                                    "OS 보안 키체인에 저장됨 (교체 시 입력)"
                                } else {
                                    "AI API 키 입력..."
                                })
                                .desired_width(270.0),
                        );
                        if ui.button("키 저장").clicked() && !self.api_key_input.trim().is_empty()
                        {
                            action = SettingsAction::SaveApiKey(self.api_key_input.clone());
                            self.api_key_input.clear();
                            self.api_key_saved = true;
                        }
                        if self.api_key_saved
                            && ui.button(RichText::new("삭제").color(p.danger)).clicked()
                        {
                            action = SettingsAction::DeleteApiKey;
                            self.api_key_saved = false;
                            self.ai_test_report = None;
                        }
                    });
                    ui.label(
                        RichText::new(if self.api_key_saved {
                            "● API 키가 Windows 자격 증명 관리자에 안전하게 저장되어 있습니다."
                        } else {
                            "○ API 키 미등록 — 등록 전에는 로컬 OCR 모드로 자동 동작합니다."
                        })
                        .size(11.0)
                        .color(if self.api_key_saved {
                            p.success
                        } else {
                            p.text_muted
                        }),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let btn_label = if self.testing_ai_connection {
                            "외부 AI 연결 확인 중..."
                        } else {
                            "외부 AI 연결 확인"
                        };
                        let test_btn = ui
                            .add_enabled(
                                !self.testing_ai_connection,
                                egui::Button::new(
                                    RichText::new(btn_label).family(bold_family()).size(12.0),
                                ),
                            )
                            .on_hover_text(
                                "입력란의 키(비어 있으면 저장된 키)로 단일 테스트 요청을 보내 인증·모델·결제 상태를 확인합니다",
                            );
                        if test_btn.clicked() {
                            let trimmed = self.api_key_input.trim();
                            let api_key_override = (!trimmed.is_empty()).then(|| trimmed.to_string());
                            self.testing_ai_connection = true;
                            self.ai_test_report = None;
                            action = SettingsAction::TestAiConnection {
                                config: self.ai_config.clone(),
                                api_key_override,
                            };
                        }
                        if self.testing_ai_connection {
                            ui.spinner();
                        } else {
                            ui.label(
                                RichText::new(
                                    "입력한 키 우선 사용 · 최대 15초 · 재시도 없음",
                                )
                                .size(10.5)
                                .color(p.text_muted),
                            );
                        }
                    });
                    if let Some(ref report) = self.ai_test_report {
                        ui.add_space(6.0);
                        let accent = if report.ok { p.success } else { p.danger };
                        let icon = if report.ok { "✓" } else { "✕" };
                        egui::Frame::new()
                            .fill(p.surface_bg)
                            .stroke(Stroke::new(1.2_f32, accent))
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(Margin::symmetric(10, 8))
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.label(
                                    RichText::new(format!("{icon} {}", report.summary_ko))
                                        .family(bold_family())
                                        .size(12.0)
                                        .color(accent),
                                );
                                ui.add_space(2.0);
                                ui.label(
                                    RichText::new(&report.detail_ko)
                                        .size(11.0)
                                        .color(p.text_secondary),
                                );
                                ui.add_space(2.0);
                                let meta = if report.latency_ms > 0 {
                                    format!(
                                        "모델: {}  ·  엔드포인트: {}  ·  {} ms",
                                        report.model, report.endpoint, report.latency_ms
                                    )
                                } else {
                                    format!(
                                        "모델: {}  ·  엔드포인트: {}",
                                        report.model, report.endpoint
                                    )
                                };
                                ui.label(RichText::new(meta).size(10.0).color(p.text_muted));
                            });
                    }
                }
            });

        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let save_btn = egui::Button::new(
                    RichText::new("추출 설정 저장")
                        .family(bold_family())
                        .color(Color32::WHITE),
                )
                .fill(p.accent_navy);
                if ui.add(save_btn).clicked() {
                    action = SettingsAction::SaveAiConfig(
                        self.ai_config.clone(),
                        self.auto_extract_on_import,
                        self.batch_precision_mode,
                    );
                }
            });
        });
        action
    }

    fn render_cloud_tab(&mut self, ui: &mut egui::Ui, p: Palette) -> SettingsAction {
        let mut action = SettingsAction::None;
        egui::Frame::new()
            .fill(p.surface_elevated)
            .stroke(Stroke::new(1.0_f32, p.border))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::same(14))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(
                    RichText::new("저장소 및 PC ↔ 모바일 동기화 방식")
                        .family(bold_family())
                        .size(13.5),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        "● 모든 명함은 항상 로컬 DB에 우선 안전 저장됩니다. 상단 [동기화] 버튼을 누를 때 지정한 경로를 탐색하여 양방향 동기화합니다.",
                    )
                    .size(11.0)
                    .color(p.success),
                );
                ui.label(
                    RichText::new(
                        "공용 폴더 규격: index.json + cards/<uuid>/{card.json, original/logo/portrait.png}",
                    )
                    .size(10.5)
                    .color(p.text_muted),
                );
                ui.add_space(8.0);
                for mode in [
                    SyncMode::Disabled,
                    SyncMode::LocalFolder,
                    SyncMode::GoogleDriveApi,
                    SyncMode::SqliteFileDb,
                ] {
                    ui.radio_value(&mut self.sync_settings.mode, mode, mode.label_ko());
                }

                ui.add_space(8.0);
                match self.sync_settings.mode {
                    SyncMode::Disabled => {}
                    SyncMode::LocalFolder => {
                        ui.separator();
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(
                                    &mut self.sync_settings.local_folder_path,
                                )
                                .hint_text(r"예: G:\내 드라이브\Veridex")
                                .desired_width(340.0),
                            );
                            if ui.button("폴더 선택...").clicked() {
                                if let Some(path) = rfd::FileDialog::new()
                                    .set_title("VERIDEX 동기화 폴더 선택")
                                    .pick_folder()
                                {
                                    self.sync_settings.local_folder_path =
                                        path.display().to_string();
                                }
                            }
                            if ui.button("Google Drive 경로 자동 탐색").clicked() {
                                if let Some(detected) = detect_google_drive_desktop_dir() {
                                    self.sync_settings.local_folder_path =
                                        detected.display().to_string();
                                }
                            }
                        });
                    }
                    SyncMode::GoogleDriveApi => {
                        ui.separator();
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.add_sized(
                                [110.0, 20.0],
                                egui::Label::new(
                                    RichText::new("Drive 폴더 경로").family(bold_family()).size(12.0),
                                ),
                            );
                            ui.add(
                                egui::TextEdit::singleline(
                                    &mut self.sync_settings.gdrive_folder_name,
                                )
                                .hint_text("예: Veridex 또는 업무/Veridex")
                                .desired_width(340.0),
                            );
                        });
                        ui.horizontal(|ui| {
                            ui.add_sized(
                                [110.0, 20.0],
                                egui::Label::new(
                                    RichText::new("Client ID").family(bold_family()).size(12.0),
                                ),
                            );
                            ui.add(
                                egui::TextEdit::singleline(
                                    &mut self.sync_settings.gdrive_client_id,
                                )
                                .hint_text("Google Cloud Desktop OAuth Client ID")
                                .desired_width(340.0),
                            );
                        });
                        ui.horizontal(|ui| {
                            ui.add_sized(
                                [110.0, 20.0],
                                egui::Label::new(
                                    RichText::new("Client Secret").family(bold_family()).size(12.0),
                                ),
                            );
                            ui.add(
                                egui::TextEdit::singleline(&mut self.gdrive_secret_input)
                                    .password(true)
                                    .hint_text("선택 사항 (OS 보안 키체인 저장)")
                                    .desired_width(340.0),
                            );
                        });
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if self.gdrive_connected {
                                ui.label(
                                    RichText::new("● Google 계정 연결됨")
                                        .family(bold_family())
                                        .size(12.0)
                                        .color(p.success),
                                );
                                if ui
                                    .button(RichText::new("연결 해제").color(p.danger))
                                    .clicked()
                                {
                                    action = SettingsAction::DisconnectGoogleDrive;
                                    self.gdrive_connected = false;
                                }
                            } else if ui.button("Google 계정 연결 (OAuth 2.0)").clicked() {
                                action = SettingsAction::ConnectGoogleDrive {
                                    client_id: self.sync_settings.gdrive_client_id.clone(),
                                    client_secret: self.gdrive_secret_input.clone(),
                                    folder_name: self.sync_settings.gdrive_folder_name.clone(),
                                };
                                self.gdrive_secret_input.clear();
                            }
                        });
                    }
                    SyncMode::SqliteFileDb => {
                        ui.separator();
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(
                                    &mut self.sync_settings.sqlite_file_path,
                                )
                                .hint_text(r"예: G:\내 드라이브\Veridex\cards.vdxdb")
                                .desired_width(340.0),
                            );
                            if ui.button("새 파일 DB 만들기...").clicked() {
                                if let Some(path) = rfd::FileDialog::new()
                                    .set_title("새 VERIDEX 경량 파일 DB 저장")
                                    .set_file_name("veridex_cards.vdxdb")
                                    .add_filter("VERIDEX DB", &["vdxdb", "sqlite", "db"])
                                    .save_file()
                                {
                                    self.sync_settings.sqlite_file_path =
                                        path.display().to_string();
                                }
                            }
                            if ui.button("기존 파일 DB 열기...").clicked() {
                                if let Some(path) = rfd::FileDialog::new()
                                    .set_title("기존 VERIDEX 경량 파일 DB 선택")
                                    .add_filter("VERIDEX DB", &["vdxdb", "sqlite", "db"])
                                    .pick_file()
                                {
                                    self.sync_settings.sqlite_file_path =
                                        path.display().to_string();
                                }
                            }
                        });
                        ui.add_space(4.0);
                        ui.checkbox(
                            &mut self.sync_settings.sqlite_encrypted,
                            "암호화 사용 (PBKDF2-HMAC-SHA256 + AES-256-GCM)",
                        );
                        ui.label(
                            RichText::new(if self.sqlite_pw_saved {
                                "● 이 파일 DB의 암호가 Windows 자격 증명 관리자에 안전하게 저장되어 있습니다. (자동 접속)"
                            } else {
                                "○ 암호 미저장 — 최초 접속/동기화 시 1회 입력하면 OS 보안 키체인에 안전하게 보관됩니다."
                            })
                            .size(11.0)
                            .color(if self.sqlite_pw_saved {
                                p.success
                            } else {
                                p.text_muted
                            }),
                        );
                        ui.add_space(4.0);
                        let has_path = !self.sync_settings.sqlite_file_path.trim().is_empty();
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .add_enabled(has_path, egui::Button::new("암호 설정 / 잠금 해제..."))
                                .clicked()
                            {
                                action = SettingsAction::PromptFileDbPassword {
                                    path: self.sync_settings.sqlite_file_path.clone(),
                                    mode: FileDbPasswordMode::UnlockOrCreate,
                                };
                            }
                            if ui
                                .add_enabled(
                                    has_path && self.sqlite_pw_saved,
                                    egui::Button::new("암호 변경..."),
                                )
                                .clicked()
                            {
                                action = SettingsAction::PromptFileDbPassword {
                                    path: self.sync_settings.sqlite_file_path.clone(),
                                    mode: FileDbPasswordMode::ChangePassword,
                                };
                            }
                            if has_path
                                && self.sqlite_pw_saved
                                && ui
                                    .button(RichText::new("저장된 암호 삭제").color(p.danger))
                                    .clicked()
                            {
                                action = SettingsAction::ClearFileDbPassword(
                                    self.sync_settings.sqlite_file_path.clone(),
                                );
                                self.sqlite_pw_saved = false;
                            }
                        });
                    }
                }
            });

        ui.add_space(10.0);
        egui::Frame::new()
            .fill(p.surface_elevated)
            .stroke(Stroke::new(1.0_f32, p.border))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::same(14))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(
                    RichText::new(format!(
                        "동기화 디바이스 관리 (등록 {} / 최대 {MAX_SYNC_DEVICES}개)",
                        self.registered_devices.len()
                    ))
                    .family(bold_family())
                    .size(13.0),
                );
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new("현재 디바이스")
                            .family(bold_family())
                            .size(12.0),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.sync_settings.device_name)
                            .hint_text("PC")
                            .desired_width(140.0),
                    );
                    for preset in ["PC", "Mobile", "Laptop", "Tablet", "Office_PC"] {
                        let active = self.sync_settings.device_name.trim() == preset;
                        if ui.selectable_label(active, preset).clicked() {
                            self.sync_settings.device_name = preset.to_string();
                        }
                    }
                });
                let preview_col = device_column_name(&self.sync_settings.device_name);
                ui.label(
                    RichText::new(format!(
                        "동기화 시 DB 및 카드에 체크되는 열 이름: {preview_col}"
                    ))
                    .size(11.0)
                    .color(p.text_muted),
                );
                if !self.registered_devices.is_empty() {
                    ui.add_space(6.0);
                    for dev in &self.registered_devices {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("• {} ({})", dev.name, dev.column_name))
                                    .family(bold_family())
                                    .size(11.5),
                            );
                            ui.label(
                                RichText::new(
                                    dev.last_synced_at
                                        .with_timezone(&chrono::Local)
                                        .format("%Y-%m-%d %H:%M")
                                        .to_string(),
                                )
                                .size(10.5)
                                .color(p.text_muted),
                            );
                            if ui
                                .small_button(RichText::new("제거").color(p.danger))
                                .clicked()
                            {
                                action = SettingsAction::RemoveSyncDevice(dev.name.clone());
                            }
                        });
                    }
                }
            });

        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let save_btn = egui::Button::new(
                    RichText::new("저장 / 동기화 설정 저장")
                        .family(bold_family())
                        .color(Color32::WHITE),
                )
                .fill(p.accent_navy);
                if ui.add(save_btn).clicked() {
                    action = SettingsAction::SaveSyncSettings(self.sync_settings.clone());
                }
            });
        });
        action
    }

    fn render_appearance_tab(
        &mut self,
        ui: &mut egui::Ui,
        theme_mode: ThemeMode,
        p: Palette,
    ) -> SettingsAction {
        let mut action = SettingsAction::None;
        egui::Frame::new()
            .fill(p.surface_elevated)
            .stroke(Stroke::new(1.0_f32, p.border))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::same(14))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("화면 테마")
                            .family(bold_family())
                            .size(13.0)
                            .color(p.text_primary),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .button(format!("현재: {} (전환)", theme_mode.label()))
                            .clicked()
                        {
                            action = SettingsAction::ToggleTheme;
                        }
                    });
                });
            });

        ui.add_space(10.0);
        egui::Frame::new()
            .fill(p.surface_elevated)
            .stroke(Stroke::new(1.0_f32, p.border))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::same(14))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(
                    RichText::new("명함 오버레이 투명도 (전역 설정)")
                        .family(bold_family())
                        .size(13.0)
                        .color(p.text_primary),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        "명함 상세 헤더 배경 위 텍스트 가독성 오버레이의 투명도를 모든 명함에 전역으로 적용합니다.",
                    )
                    .size(11.0)
                    .color(p.text_muted),
                );
                ui.add_space(6.0);
                let mut overlay_changed = ui
                    .checkbox(
                        &mut self.global_overlay_enabled,
                        "모든 명함에 전역 오버레이 투명도 일괄 적용",
                    )
                    .changed();
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("전역 투명도").family(bold_family()).size(12.0));
                    if ui
                        .add(
                            egui::Slider::new(
                                &mut self.global_overlay_opacity,
                                0.0..=MAX_OVERLAY_OPACITY,
                            )
                            .show_value(false),
                        )
                        .changed()
                    {
                        overlay_changed = true;
                    }
                    let pct = (self.global_overlay_opacity * 100.0).round() as i32;
                    ui.label(
                        RichText::new(format!("{pct}%"))
                            .family(bold_family())
                            .size(12.0)
                            .color(p.accent_navy),
                    );
                    ui.separator();
                    for preset in [0.0_f32, 0.25, 0.45, 0.65, 0.85] {
                        let p_pct = (preset * 100.0).round() as i32;
                        let selected = self.global_overlay_enabled && p_pct == pct;
                        if ui.selectable_label(selected, format!("{p_pct}%")).clicked() {
                            self.global_overlay_opacity = preset;
                            self.global_overlay_enabled = true;
                            overlay_changed = true;
                        }
                    }
                });
                if overlay_changed {
                    action = SettingsAction::SetGlobalOverlay {
                        enabled: self.global_overlay_enabled,
                        opacity: self.global_overlay_opacity,
                    };
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui
                        .button("저장된 모든 명함에 현재 값 일괄 기록")
                        .on_hover_text(
                            "전역 적용을 해제하거나 다른 기기와 동기화해도 유지되도록 각 명함의 overlay_opacity에 현재 값을 직접 기록합니다",
                        )
                        .clicked()
                    {
                        action = SettingsAction::ApplyOverlayToAllCards(self.global_overlay_opacity);
                    }
                });
            });

        ui.add_space(10.0);
        egui::Frame::new()
            .fill(p.surface_elevated)
            .stroke(Stroke::new(1.0_f32, p.border))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::same(14))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(
                    RichText::new("데이터 내보내기 및 백업/복원")
                        .family(bold_family())
                        .size(13.0)
                        .color(p.text_primary),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        "Excel 호환 UTF-8 BOM CSV, 휴대폰/Outlook용 vCard 3.0(.vcf), 전체 이미지 포함 ZIP 백업을 지원합니다.",
                    )
                    .size(11.0)
                    .color(p.text_muted),
                );
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.button("CSV 내보내기").clicked() {
                        action = SettingsAction::ExportCsv;
                    }
                    if ui.button("전체 vCard (.vcf) 내보내기").clicked() {
                        action = SettingsAction::ExportVcardAll;
                    }
                    if ui.button("전체 백업 (.zip)").clicked() {
                        action = SettingsAction::BackupZip;
                    }
                    if ui.button("백업 복원 (.zip)...").clicked() {
                        action = SettingsAction::RestoreZip;
                    }
                    if ui.button("시작 가이드 다시 보기").clicked() {
                        action = SettingsAction::OpenOnboarding;
                    }
                });
            });
        action
    }
}
