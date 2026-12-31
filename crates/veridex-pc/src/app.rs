//! Primary VERIDEX desktop application (2-panel Master-Detail executive layout).

use std::path::PathBuf;
use std::time::{Duration, Instant};

use egui::{Color32, CornerRadius, Margin, RichText, ScrollArea, Stroke, Vec2};
use tracing::{info, warn};
use veridex_core::{
    app_version, parse_hex_rgb, BusinessCard, SortOrder, APP_NAME, APP_SUBTITLE, APP_SUBTITLE_KO,
};
use veridex_sync::LocalRepository;

use crate::async_bus::{AsyncBus, BackgroundCommand, BackgroundEvent};
use crate::fonts::{bold_family, configure_korean_fonts, extrabold_family};
use crate::samples::build_sample_cards;
use crate::state::{SyncStatus, ToastKind, ToastQueue};
use crate::theme::{apply_executive_theme, Palette, ThemeMode};

pub fn resolve_data_dir() -> PathBuf {
    if let Ok(custom) = std::env::var("VERIDEX_DATA_DIR") {
        let p = PathBuf::from(custom);
        if !p.as_os_str().is_empty() {
            return p;
        }
    }
    if let Some(proj) = directories::ProjectDirs::from("com", "Veridex", "VERIDEX") {
        return proj.data_local_dir().to_path_buf();
    }
    PathBuf::from("local_data")
}

fn hex_to_color32(hex: &str, fallback: Color32) -> Color32 {
    parse_hex_rgb(hex)
        .map(|(r, g, b)| Color32::from_rgb(r, g, b))
        .unwrap_or(fallback)
}

pub struct VeridexApp {
    repo: LocalRepository,
    async_bus: AsyncBus,
    cards: Vec<BusinessCard>,
    selected_card_id: Option<String>,
    search_query: String,
    sort_order: SortOrder,
    theme_mode: ThemeMode,
    toasts: ToastQueue,
    sync_status: SyncStatus,
    started_at: Instant,
    auto_exit_after: Option<Duration>,
    frames_rendered: u64,
}

impl VeridexApp {
    pub fn new(cc: &eframe::CreationContext<'_>, auto_exit_after: Option<Duration>) -> Self {
        let font_report = configure_korean_fonts(&cc.egui_ctx);
        let data_dir = resolve_data_dir();
        let repo = LocalRepository::open(&data_dir).expect("failed to initialize local repository");

        let theme_mode = match repo.get_setting("theme_mode").ok().flatten().as_deref() {
            Some("dark") => ThemeMode::Dark,
            _ => ThemeMode::Light,
        };
        apply_executive_theme(&cc.egui_ctx, theme_mode);

        let async_bus = AsyncBus::new(cc.egui_ctx.clone());
        async_bus.send(BackgroundCommand::Ping);

        let cards = repo.list_cards(SortOrder::UpdatedDesc).unwrap_or_default();
        let selected_card_id = cards.first().map(|c| c.id.clone());
        let dirty_count = repo.dirty_card_count().unwrap_or(0);

        info!(
            version = app_version(),
            data_dir = %data_dir.display(),
            cards = cards.len(),
            regular = ?font_report.regular_source,
            bold = ?font_report.bold_source,
            "VERIDEX initialized"
        );

        Self {
            repo,
            async_bus,
            cards,
            selected_card_id,
            search_query: String::new(),
            sort_order: SortOrder::UpdatedDesc,
            theme_mode,
            toasts: ToastQueue::new(),
            sync_status: SyncStatus::LocalOnly { dirty_count },
            started_at: Instant::now(),
            auto_exit_after,
            frames_rendered: 0,
        }
    }

    fn reload_cards(&mut self) {
        match self.repo.list_cards(self.sort_order) {
            Ok(list) => {
                self.cards = list;
                if let Some(sel) = &self.selected_card_id {
                    if !self.cards.iter().any(|c| &c.id == sel) {
                        self.selected_card_id = self.cards.first().map(|c| c.id.clone());
                    }
                } else {
                    self.selected_card_id = self.cards.first().map(|c| c.id.clone());
                }
                let dirty_count = self.repo.dirty_card_count().unwrap_or(0);
                self.sync_status = SyncStatus::LocalOnly { dirty_count };
            }
            Err(err) => {
                warn!(error = %err, "Failed to reload cards");
                self.toasts
                    .push(ToastKind::Error, format!("목록 불러오기 실패: {err}"));
            }
        }
    }

    fn load_sample_cards(&mut self) {
        let samples = build_sample_cards();
        let mut added = 0usize;
        for card in samples {
            if self.repo.upsert_card(&card, true).is_ok() {
                added += 1;
            }
        }
        self.reload_cards();
        self.toasts.push(
            ToastKind::Success,
            format!("샘플 명함 {added}건을 추가했습니다."),
        );
    }

    fn process_events(&mut self) {
        for ev in self.async_bus.try_recv_all() {
            match ev {
                BackgroundEvent::Pong => {
                    info!("Async worker bus responded to ping");
                }
                BackgroundEvent::StatusMessage(msg) => {
                    self.toasts.push(ToastKind::Info, msg);
                }
            }
        }
        self.toasts.prune();
    }

    fn filtered_cards(&self) -> Vec<&BusinessCard> {
        let q = self.search_query.trim().to_lowercase();
        if q.is_empty() {
            return self.cards.iter().collect();
        }
        self.cards
            .iter()
            .filter(|c| {
                c.profile.name.to_lowercase().contains(&q)
                    || c.profile.company.to_lowercase().contains(&q)
                    || c.profile.title.to_lowercase().contains(&q)
                    || c.profile.department.to_lowercase().contains(&q)
                    || c.profile
                        .mobiles
                        .iter()
                        .any(|m| m.to_lowercase().contains(&q))
                    || c.memos
                        .iter()
                        .any(|m| !m.is_deleted && m.content.to_lowercase().contains(&q))
            })
            .collect()
    }

    fn render_top_bar(&mut self, ctx: &egui::Context, p: Palette) {
        egui::TopBottomPanel::top("veridex_top_bar")
            .frame(
                egui::Frame::new()
                    .fill(p.panel_bg)
                    .inner_margin(Margin::symmetric(18, 10))
                    .stroke(Stroke::new(1.0_f32, p.border)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(APP_NAME)
                            .family(extrabold_family())
                            .size(19.0)
                            .color(p.accent_navy),
                    );
                    ui.label(
                        RichText::new(format!("v{}", app_version()))
                            .family(bold_family())
                            .size(11.5)
                            .color(p.accent_gold),
                    );
                    ui.add_space(4.0);
                    ui.label(RichText::new(APP_SUBTITLE).size(11.5).color(p.text_muted));

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(self.theme_mode.label()).clicked() {
                            self.theme_mode = self.theme_mode.toggle();
                            apply_executive_theme(ctx, self.theme_mode);
                            let mode_str = match self.theme_mode {
                                ThemeMode::Light => "light",
                                ThemeMode::Dark => "dark",
                            };
                            let _ = self.repo.set_setting("theme_mode", mode_str);
                        }

                        egui::Frame::new()
                            .fill(p.surface_elevated)
                            .stroke(Stroke::new(1.0_f32, p.border))
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(Margin::symmetric(10, 4))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(format!("● {}", self.sync_status.label()))
                                        .size(11.5)
                                        .color(p.text_secondary),
                                );
                            });

                        if ui
                            .button("샘플 명함 추가")
                            .on_hover_text("미리보기용 샘플 명함 3건을 추가합니다")
                            .clicked()
                        {
                            self.load_sample_cards();
                        }
                    });
                });
            });
    }

    fn render_left_panel(&mut self, ctx: &egui::Context, p: Palette) {
        egui::SidePanel::left("veridex_master_list")
            .resizable(true)
            .default_width(320.0)
            .width_range(260.0..=440.0)
            .frame(
                egui::Frame::new()
                    .fill(p.panel_bg)
                    .inner_margin(Margin::same(12))
                    .stroke(Stroke::new(1.0_f32, p.border)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.search_query)
                            .hint_text("이름, 회사, 직책, 번호, 메모 검색...")
                            .desired_width(ui.available_width() - 8.0),
                    );
                });
                ui.add_space(6.0);

                ui.horizontal(|ui| {
                    let count = self.filtered_cards().len();
                    ui.label(
                        RichText::new(format!("명함 {count}건"))
                            .family(bold_family())
                            .size(12.0)
                            .color(p.text_secondary),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        egui::ComboBox::from_id_salt("sort_order_combo")
                            .selected_text(self.sort_order.label_ko())
                            .width(120.0)
                            .show_ui(ui, |ui| {
                                for ord in SortOrder::ALL {
                                    if ui
                                        .selectable_value(&mut self.sort_order, ord, ord.label_ko())
                                        .changed()
                                    {
                                        self.reload_cards();
                                    }
                                }
                            });
                    });
                });
                ui.add_space(6.0);
                ui.separator();
                ui.add_space(6.0);

                let filtered: Vec<BusinessCard> =
                    self.filtered_cards().into_iter().cloned().collect();
                if filtered.is_empty() {
                    ui.add_space(24.0);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new("등록된 명함이 없습니다")
                                .family(bold_family())
                                .size(13.5)
                                .color(p.text_secondary),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("상단의 [샘플 명함 추가]로\n미리보기를 시작해보세요.")
                                .size(12.0)
                                .color(p.text_muted),
                        );
                    });
                    return;
                }

                ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for card in filtered {
                            let is_selected =
                                self.selected_card_id.as_deref() == Some(card.id.as_str());
                            let bar_color =
                                hex_to_color32(&card.visual_theme.primary_color, p.accent_navy);
                            let fill = if is_selected {
                                p.selection_bg_hint(self.theme_mode)
                            } else {
                                p.surface_bg
                            };
                            let border = if is_selected {
                                p.accent_navy
                            } else {
                                p.border_subtle
                            };

                            let resp = egui::Frame::new()
                                .fill(fill)
                                .stroke(Stroke::new(
                                    if is_selected { 1.5_f32 } else { 1.0_f32 },
                                    border,
                                ))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::symmetric(12, 10))
                                .show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    let top_rect = ui.max_rect();
                                    let strip = egui::Rect::from_min_size(
                                        egui::pos2(top_rect.left() - 12.0, top_rect.top() - 10.0),
                                        Vec2::new(5.0, (top_rect.height() + 20.0).max(58.0)),
                                    );
                                    ui.painter().rect_filled(
                                        strip,
                                        CornerRadius::same(2),
                                        bar_color,
                                    );

                                    ui.horizontal(|ui| {
                                        egui::Frame::new()
                                            .fill(bar_color)
                                            .corner_radius(CornerRadius::same(5))
                                            .inner_margin(Margin::symmetric(5, 3))
                                            .show(ui, |ui| {
                                                let txt = hex_to_color32(
                                                    &card.visual_theme.recommended_text_color,
                                                    Color32::WHITE,
                                                );
                                                ui.label(
                                                    RichText::new(card.profile.company_initials())
                                                        .family(bold_family())
                                                        .size(10.0)
                                                        .color(txt),
                                                );
                                            });
                                        ui.label(
                                            RichText::new(card.profile.display_company())
                                                .family(bold_family())
                                                .size(12.0)
                                                .color(p.text_secondary),
                                        );
                                    });
                                    ui.add_space(3.0);
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(card.profile.display_name())
                                                .family(extrabold_family())
                                                .size(14.5)
                                                .color(p.text_primary),
                                        );
                                        if !card.profile.title.is_empty() {
                                            ui.label(
                                                RichText::new(format!("| {}", card.profile.title))
                                                    .size(12.0)
                                                    .color(p.text_muted),
                                            );
                                        }
                                    });
                                    ui.horizontal(|ui| {
                                        if let Some(phone) = card.profile.primary_phone() {
                                            ui.label(
                                                RichText::new(phone).size(11.5).color(p.text_muted),
                                            );
                                        }
                                        let imp = card.important_memo_count();
                                        if imp > 0 {
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    ui.label(
                                                        RichText::new(format!("★ 중요 {imp}"))
                                                            .family(bold_family())
                                                            .size(11.0)
                                                            .color(p.important_border),
                                                    );
                                                },
                                            );
                                        }
                                    });
                                })
                                .response
                                .interact(egui::Sense::click());

                            if resp.clicked() {
                                self.selected_card_id = Some(card.id);
                            }
                            ui.add_space(6.0);
                        }
                    });
            });
    }

    fn render_detail_panel(&mut self, ctx: &egui::Context, p: Palette) {
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(p.window_bg)
                    .inner_margin(Margin::same(24)),
            )
            .show(ctx, |ui| {
                let Some(selected_id) = self.selected_card_id.clone() else {
                    ui.vertical_centered(|ui| {
                        ui.add_space(90.0);
                        ui.label(
                            RichText::new(APP_NAME)
                                .family(extrabold_family())
                                .size(30.0)
                                .color(p.accent_navy),
                        );
                        ui.label(
                            RichText::new(APP_SUBTITLE_KO)
                                .family(bold_family())
                                .size(15.0)
                                .color(p.text_secondary),
                        );
                        ui.add_space(16.0);
                        ui.label(
                            RichText::new(
                                "좌측 목록에서 명함을 선택하거나 샘플 명함을 추가해 주세요.",
                            )
                            .size(13.0)
                            .color(p.text_muted),
                        );
                    });
                    return;
                };

                let Some(card) = self.cards.iter().find(|c| c.id == selected_id).cloned() else {
                    return;
                };

                ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let primary =
                            hex_to_color32(&card.visual_theme.primary_color, p.accent_navy);
                        let on_primary = hex_to_color32(
                            &card.visual_theme.recommended_text_color,
                            Color32::WHITE,
                        );
                        let accent = hex_to_color32(&card.visual_theme.accent_color, p.accent_gold);

                        // Executive Card Preview Header
                        egui::Frame::new()
                            .fill(primary)
                            .stroke(Stroke::new(1.5_f32, accent))
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(Margin::same(24))
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    egui::Frame::new()
                                        .fill(Color32::from_rgba_unmultiplied(255, 255, 255, 34))
                                        .stroke(Stroke::new(1.0_f32, accent))
                                        .corner_radius(CornerRadius::same(8))
                                        .inner_margin(Margin::symmetric(10, 8))
                                        .show(ui, |ui| {
                                            ui.label(
                                                RichText::new(card.profile.company_initials())
                                                    .family(extrabold_family())
                                                    .size(16.0)
                                                    .color(on_primary),
                                            );
                                        });
                                    ui.vertical(|ui| {
                                        ui.label(
                                            RichText::new(card.profile.display_company())
                                                .family(extrabold_family())
                                                .size(18.0)
                                                .color(on_primary),
                                        );
                                        if !card.profile.company_sub.is_empty() {
                                            ui.label(
                                                RichText::new(&card.profile.company_sub)
                                                    .size(11.5)
                                                    .color(on_primary.linear_multiply(0.8)),
                                            );
                                        }
                                    });
                                });
                                ui.add_space(16.0);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(card.profile.display_name())
                                            .family(extrabold_family())
                                            .size(26.0)
                                            .color(on_primary),
                                    );
                                    if !card.profile.name_sub.is_empty() {
                                        ui.label(
                                            RichText::new(&card.profile.name_sub)
                                                .size(14.0)
                                                .color(on_primary.linear_multiply(0.82)),
                                        );
                                    }
                                });
                                let role = card.profile.role_summary();
                                if !role.is_empty() {
                                    ui.label(
                                        RichText::new(role)
                                            .family(bold_family())
                                            .size(13.5)
                                            .color(accent),
                                    );
                                }
                            });

                        ui.add_space(16.0);

                        // Structured Contact Profile
                        egui::Frame::new()
                            .fill(p.surface_bg)
                            .stroke(Stroke::new(1.0_f32, p.border))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(Margin::same(18))
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.label(
                                    RichText::new("인적사항 상세")
                                        .family(bold_family())
                                        .size(14.5)
                                        .color(p.text_primary),
                                );
                                ui.add_space(8.0);
                                ui.separator();
                                ui.add_space(8.0);

                                let role = card.profile.role_summary();
                                let rows: Vec<(&str, String)> = vec![
                                    ("회사명", card.profile.display_company().to_string()),
                                    ("부서/직책", role),
                                    ("휴대폰", card.profile.mobiles.join(", ")),
                                    ("유선전화", card.profile.phones.join(", ")),
                                    ("팩스", card.profile.faxes.join(", ")),
                                    ("이메일", card.profile.emails.join(", ")),
                                    ("주소", card.profile.addresses.join(", ")),
                                    ("웹사이트", card.profile.websites.join(", ")),
                                ];
                                for (label, value) in rows {
                                    if value.is_empty() {
                                        continue;
                                    }
                                    ui.horizontal(|ui| {
                                        ui.add_sized(
                                            [88.0, 20.0],
                                            egui::Label::new(
                                                RichText::new(label)
                                                    .family(bold_family())
                                                    .size(12.5)
                                                    .color(p.text_muted),
                                            ),
                                        );
                                        ui.label(
                                            RichText::new(value).size(13.0).color(p.text_primary),
                                        );
                                    });
                                }
                            });

                        ui.add_space(16.0);

                        // Cumulative Memos Directly Underneath Profile
                        egui::Frame::new()
                            .fill(p.surface_bg)
                            .stroke(Stroke::new(1.0_f32, p.border))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(Margin::same(18))
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.label(
                                    RichText::new(format!(
                                        "누적 메모 ({}건)",
                                        card.active_memo_count()
                                    ))
                                    .family(bold_family())
                                    .size(14.5)
                                    .color(p.text_primary),
                                );
                                ui.add_space(8.0);
                                for memo in card.active_memos() {
                                    let bg = if memo.is_important {
                                        p.important_bg
                                    } else {
                                        p.surface_elevated
                                    };
                                    let stroke = if memo.is_important {
                                        p.important_border
                                    } else {
                                        p.border_subtle
                                    };
                                    let mut checked = memo.is_important;
                                    egui::Frame::new()
                                        .fill(bg)
                                        .stroke(Stroke::new(1.0_f32, stroke))
                                        .corner_radius(CornerRadius::same(6))
                                        .inner_margin(Margin::symmetric(10, 8))
                                        .show(ui, |ui| {
                                            ui.set_min_width(ui.available_width());
                                            ui.horizontal(|ui| {
                                                if ui.checkbox(&mut checked, "").changed()
                                                    && self
                                                        .repo
                                                        .set_memo_important(
                                                            &card.id,
                                                            &memo.id,
                                                            checked,
                                                            "pc-windows",
                                                        )
                                                        .is_ok()
                                                {
                                                    self.reload_cards();
                                                }
                                                let tag_text =
                                                    format!("[{}]", memo.field_tag.label_ko());
                                                let tag_rich = if memo.is_important {
                                                    RichText::new(tag_text)
                                                        .family(bold_family())
                                                        .size(12.0)
                                                        .color(p.important_border)
                                                } else {
                                                    RichText::new(tag_text)
                                                        .size(12.0)
                                                        .color(p.text_muted)
                                                };
                                                ui.label(tag_rich);

                                                let body = if memo.is_important {
                                                    RichText::new(&memo.content)
                                                        .family(bold_family())
                                                        .size(13.0)
                                                        .color(p.text_primary)
                                                } else {
                                                    RichText::new(&memo.content)
                                                        .size(13.0)
                                                        .color(p.text_secondary)
                                                };
                                                ui.label(body);
                                            });
                                        });
                                    ui.add_space(5.0);
                                }
                            });
                    });
            });
    }

    fn render_toasts(&self, ctx: &egui::Context, p: Palette) {
        if self.toasts.items().is_empty() {
            return;
        }
        egui::Area::new(egui::Id::new("veridex_toasts"))
            .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-20.0, -20.0))
            .show(ctx, |ui| {
                for toast in self.toasts.items() {
                    let accent = match toast.kind {
                        ToastKind::Info => p.accent_navy,
                        ToastKind::Success => p.success,
                        ToastKind::Warning => p.important_border,
                        ToastKind::Error => p.danger,
                    };
                    egui::Frame::new()
                        .fill(p.surface_bg)
                        .stroke(Stroke::new(1.5_f32, accent))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(14, 10))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(&toast.message)
                                    .family(bold_family())
                                    .size(12.5)
                                    .color(p.text_primary),
                            );
                        });
                    ui.add_space(6.0);
                }
            });
    }
}

impl Palette {
    fn selection_bg_hint(self, mode: ThemeMode) -> Color32 {
        match mode {
            ThemeMode::Light => Color32::from_rgb(236, 242, 250),
            ThemeMode::Dark => Color32::from_rgb(35, 48, 68),
        }
    }
}

impl eframe::App for VeridexApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.frames_rendered += 1;
        self.process_events();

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
        self.render_top_bar(ctx, p);
        self.render_left_panel(ctx, p);
        self.render_detail_panel(ctx, p);
        self.render_toasts(ctx, p);
    }
}
