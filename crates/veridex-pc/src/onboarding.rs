//! First-run skippable 3-step onboarding wizard for VERIDEX.

use egui::{Color32, CornerRadius, Margin, RichText, Stroke, Vec2};
use veridex_core::{APP_NAME, APP_SUBTITLE, APP_SUBTITLE_KO};
use veridex_vision::ExtractionMode;

use crate::fonts::{bold_family, extrabold_family};
use crate::theme::Palette;

pub struct OnboardingState {
    pub step: u8, // 0, 1, 2
    pub extraction_mode: ExtractionMode,
    pub load_samples_on_finish: bool,
}

pub enum OnboardingAction {
    None,
    Skip,
    Finish {
        extraction_mode: ExtractionMode,
        load_samples: bool,
    },
}

impl OnboardingState {
    pub fn new(current_mode: ExtractionMode) -> Self {
        Self {
            step: 0,
            extraction_mode: current_mode,
            load_samples_on_finish: true,
        }
    }

    pub fn render(&mut self, ctx: &egui::Context, p: Palette) -> OnboardingAction {
        let mut action = OnboardingAction::None;
        let mut keep_open = true;

        egui::Window::new("VERIDEX 시작 가이드")
            .collapsible(false)
            .resizable(false)
            .default_width(540.0)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .open(&mut keep_open)
            .show(ctx, |ui| {
                // Step indicator
                ui.horizontal(|ui| {
                    for (idx, label) in [
                        (0u8, "1. 환영"),
                        (1u8, "2. OCR 추출 모드"),
                        (2u8, "3. 동기화 및 시작"),
                    ] {
                        let active = self.step == idx;
                        let color = if active { p.accent_navy } else { p.text_muted };
                        ui.label(
                            RichText::new(label)
                                .family(if active {
                                    extrabold_family()
                                } else {
                                    bold_family()
                                })
                                .size(12.5)
                                .color(color),
                        );
                        if idx < 2 {
                            ui.label(RichText::new("  ›  ").color(p.text_muted));
                        }
                    }
                });
                ui.separator();
                ui.add_space(10.0);

                egui::Frame::new()
                    .fill(p.surface_elevated)
                    .stroke(Stroke::new(1.0_f32, p.border))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(16))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        match self.step {
                            0 => {
                                ui.label(
                                    RichText::new(format!("{APP_NAME}에 오신 것을 환영합니다"))
                                        .family(extrabold_family())
                                        .size(18.0)
                                        .color(p.accent_navy),
                                );
                                ui.label(
                                    RichText::new(format!("{APP_SUBTITLE} · {APP_SUBTITLE_KO}"))
                                        .size(12.0)
                                        .color(p.accent_gold),
                                );
                                ui.add_space(10.0);
                                ui.label("• 실물 명함 사진에서 인적사항·로고·인물 사진·배경 무늬를 함께 추출하고 보존합니다.");
                                ui.label("• 회사 로고 이미지와 텍스트 회사명을 항상 함께 표시하며, 바탕색을 UI 테마로 반영합니다.");
                                ui.label("• 인적사항 아래 누적 메모를 기록하고 중요 체크 시 실제 굵은 글꼴로 강조합니다.");
                                ui.label("• 한글 초성(ㅎㄱㄷ), 전화번호 숫자, 메모 본문 전체를 즉시 검색할 수 있습니다.");
                            }
                            1 => {
                                ui.label(
                                    RichText::new("기본 OCR 및 이미지 추출 방식 선택")
                                        .family(bold_family())
                                        .size(14.5)
                                        .color(p.text_primary),
                                );
                                ui.add_space(8.0);
                                ui.radio_value(
                                    &mut self.extraction_mode,
                                    ExtractionMode::AiWithLocalFallback,
                                    ExtractionMode::AiWithLocalFallback.label_ko(),
                                );
                                ui.label(
                                    RichText::new("   기본 권장: 설정 → 추출 / AI 탭에 Google API 키를 등록하면 Gemini Helium이 고정밀 분류하며, 키 미등록·오프라인 시 로컬 OCR로 자동 폴백됩니다.")
                                        .size(11.5)
                                        .color(p.text_muted),
                                );
                                ui.add_space(8.0);
                                ui.radio_value(
                                    &mut self.extraction_mode,
                                    ExtractionMode::LocalOnly,
                                    ExtractionMode::LocalOnly.label_ko(),
                                );
                                ui.label(
                                    RichText::new("   외부 API 키 없이 Windows 내장 OCR과 로컬 비전 엔진으로만 오프라인 동작합니다.")
                                        .size(11.5)
                                        .color(p.text_muted),
                                );
                            }
                            _ => {
                                ui.label(
                                    RichText::new("Google Drive 동기화 및 빠른 시작")
                                        .family(bold_family())
                                        .size(14.5)
                                        .color(p.text_primary),
                                );
                                ui.add_space(8.0);
                                ui.label("PC와 모바일 간 공유 저장을 위해 설정 → Google Drive 동기화 탭에서");
                                ui.label("동기화 폴더(예: G:\\내 드라이브\\Veridex) 또는 OAuth 2.0 계정을 연결할 수 있습니다.");
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new("공용 포맷: index.json + cards/<uuid>/{card.json, original/logo/portrait/background.png}")
                                        .size(11.5)
                                        .color(p.text_muted),
                                );
                                ui.add_space(10.0);
                                ui.checkbox(
                                    &mut self.load_samples_on_finish,
                                    "시작 시 로고·배경·메모가 포함된 샘플 명함 3건 바로 불러오기",
                                );
                            }
                        }
                    });

                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui.button("건너뛰기").clicked() {
                        action = OnboardingAction::Skip;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if self.step < 2 {
                            let next_btn = egui::Button::new(
                                RichText::new("다음 ▶")
                                    .family(bold_family())
                                    .color(Color32::WHITE),
                            )
                            .fill(p.accent_navy);
                            if ui.add(next_btn).clicked() {
                                self.step += 1;
                            }
                        } else {
                            let done_btn = egui::Button::new(
                                RichText::new("VERIDEX 시작하기")
                                    .family(bold_family())
                                    .color(Color32::WHITE),
                            )
                            .fill(p.accent_navy);
                            if ui.add(done_btn).clicked() {
                                action = OnboardingAction::Finish {
                                    extraction_mode: self.extraction_mode,
                                    load_samples: self.load_samples_on_finish,
                                };
                            }
                        }
                        if self.step > 0 && ui.button("◀ 이전").clicked() {
                            self.step -= 1;
                        }
                    });
                });
            });

        if !keep_open {
            return OnboardingAction::Skip;
        }
        action
    }
}
