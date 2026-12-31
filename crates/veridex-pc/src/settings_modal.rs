//! Executive Settings modal (Dual-Mode OCR + Windows Credential Manager key vault + Theme).

use egui::{Color32, CornerRadius, Margin, RichText, Stroke, Vec2};
use veridex_vision::{AiProviderConfig, AiProviderKind, ExtractionMode};

use crate::fonts::bold_family;
use crate::theme::{Palette, ThemeMode};

pub struct SettingsModalState {
    pub ai_config: AiProviderConfig,
    pub api_key_input: String,
    pub api_key_saved: bool,
    pub auto_extract_on_import: bool,
}

pub enum SettingsAction {
    None,
    Close,
    SaveAiConfig(AiProviderConfig, bool),
    SaveApiKey(String),
    DeleteApiKey,
    ToggleTheme,
}

impl SettingsModalState {
    pub fn open(
        ai_config: AiProviderConfig,
        api_key_saved: bool,
        auto_extract_on_import: bool,
    ) -> Self {
        Self {
            ai_config,
            api_key_input: String::new(),
            api_key_saved,
            auto_extract_on_import,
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

        egui::Window::new("환경 설정")
            .collapsible(false)
            .resizable(false)
            .default_width(560.0)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .open(&mut keep_open)
            .show(ctx, |ui| {
                // Extraction engine section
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

                        if self.ai_config.mode == ExtractionMode::AiWithLocalFallback {
                            ui.add_space(8.0);
                            ui.separator();
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("AI 제공자").family(bold_family()).size(12.0));
                                egui::ComboBox::from_id_salt("ai_provider_combo")
                                    .selected_text(self.ai_config.provider.label_ko())
                                    .show_ui(ui, |ui| {
                                        for kind in [
                                            AiProviderKind::Gemini,
                                            AiProviderKind::OpenAiCompatible,
                                        ] {
                                            if ui
                                                .selectable_value(
                                                    &mut self.ai_config.provider,
                                                    kind,
                                                    kind.label_ko(),
                                                )
                                                .changed()
                                            {
                                                self.ai_config.model =
                                                    kind.default_model().to_string();
                                                self.ai_config.endpoint =
                                                    kind.default_endpoint().to_string();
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
                                        .desired_width(360.0),
                                );
                            });
                            ui.horizontal(|ui| {
                                ui.add_sized(
                                    [76.0, 20.0],
                                    egui::Label::new(
                                        RichText::new("엔드포인트").family(bold_family()).size(12.0),
                                    ),
                                );
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.ai_config.endpoint)
                                        .desired_width(360.0),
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
                                        .desired_width(250.0),
                                );
                                if ui.button("키 저장").clicked() && !self.api_key_input.trim().is_empty() {
                                    action = SettingsAction::SaveApiKey(self.api_key_input.clone());
                                    self.api_key_input.clear();
                                    self.api_key_saved = true;
                                }
                                if self.api_key_saved
                                    && ui.button(RichText::new("삭제").color(p.danger)).clicked()
                                {
                                    action = SettingsAction::DeleteApiKey;
                                    self.api_key_saved = false;
                                }
                            });
                            ui.label(
                                RichText::new(if self.api_key_saved {
                                    "● API 키가 Windows 자격 증명 관리자에 안전하게 저장되어 있습니다."
                                } else {
                                    "○ API 키 미등록 — 등록 전에는 로컬 OCR 모드로 자동 동작합니다."
                                })
                                .size(11.0)
                                .color(if self.api_key_saved { p.success } else { p.text_muted }),
                            );
                        }
                    });

                ui.add_space(10.0);
                // Display Theme section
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

                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let save_btn = egui::Button::new(
                            RichText::new("설정 저장")
                                .family(bold_family())
                                .color(Color32::WHITE),
                        )
                        .fill(p.accent_navy);
                        if ui.add(save_btn).clicked() {
                            action = SettingsAction::SaveAiConfig(
                                self.ai_config.clone(),
                                self.auto_extract_on_import,
                            );
                        }
                    });
                });
            });

        if !keep_open {
            return SettingsAction::Close;
        }
        action
    }
}
