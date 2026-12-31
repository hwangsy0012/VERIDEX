//! Integrated cumulative memo panel rendered directly below the contact profile.

use chrono::Local;
use egui::{Color32, CornerRadius, Margin, RichText, Stroke, Vec2};
use veridex_core::{BusinessCard, MemoFieldTag};

use crate::fonts::bold_family;
use crate::theme::Palette;

#[derive(Default)]
pub struct MemoPanelState {
    pub draft_tag: MemoFieldTag,
    pub draft_content: String,
    pub draft_important: bool,
    pub request_input_focus: bool,
    pub editing_memo_id: Option<String>,
    pub edit_tag: MemoFieldTag,
    pub edit_content: String,
    pub edit_important: bool,
    pub only_important: bool,
    pub filter_tag: Option<MemoFieldTag>,
}

pub enum MemoAction {
    None,
    Add {
        card_id: String,
        tag: MemoFieldTag,
        content: String,
        is_important: bool,
    },
    ToggleImportant {
        card_id: String,
        memo_id: String,
        is_important: bool,
    },
    Update {
        card_id: String,
        memo_id: String,
        tag: MemoFieldTag,
        content: String,
        is_important: bool,
    },
    Delete {
        card_id: String,
        memo_id: String,
    },
}

impl MemoPanelState {
    /// Pre-selects a contact field tag and focuses the memo composer on the next frame.
    pub fn focus_with_tag(&mut self, tag: MemoFieldTag) {
        self.draft_tag = tag;
        self.request_input_focus = true;
    }

    pub fn render(&mut self, ui: &mut egui::Ui, card: &BusinessCard, p: Palette) -> MemoAction {
        let mut action = MemoAction::None;

        egui::Frame::new()
            .fill(p.surface_bg)
            .stroke(Stroke::new(1.0_f32, p.border))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::same(18))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("누적 메모 ({}건)", card.active_memo_count()))
                            .family(bold_family())
                            .size(14.5)
                            .color(p.text_primary),
                    );
                    let imp = card.important_memo_count();
                    if imp > 0 {
                        egui::Frame::new()
                            .fill(p.important_bg)
                            .stroke(Stroke::new(1.0_f32, p.important_border))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(Margin::symmetric(8, 2))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(format!("★ 중요 {imp}"))
                                        .family(bold_family())
                                        .size(11.0)
                                        .color(p.important_border),
                                );
                            });
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.toggle_value(&mut self.only_important, "중요 메모만 보기");
                    });
                });
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .selectable_label(self.filter_tag.is_none(), "전체")
                        .clicked()
                    {
                        self.filter_tag = None;
                    }
                    for tag in MemoFieldTag::presets() {
                        let selected = self.filter_tag.as_ref() == Some(&tag);
                        if ui.selectable_label(selected, tag.label_ko()).clicked() {
                            self.filter_tag = if selected { None } else { Some(tag) };
                        }
                    }
                });
                ui.add_space(6.0);
                ui.separator();
                ui.add_space(8.0);

                // Cumulative memo list with active filters
                let active: Vec<_> = card
                    .active_memos()
                    .filter(|m| !self.only_important || m.is_important)
                    .filter(|m| self.filter_tag.as_ref().is_none_or(|ft| &m.field_tag == ft))
                    .cloned()
                    .collect();
                if active.is_empty() {
                    let msg = if card.active_memo_count() == 0 {
                        "작성된 메모가 없습니다. 아래에서 첫 메모를 추가해 보세요."
                    } else {
                        "선택한 필터 조건에 해당하는 메모가 없습니다."
                    };
                    ui.label(RichText::new(msg).size(12.5).color(p.text_muted));
                    ui.add_space(8.0);
                }

                for memo in active {
                    let is_editing = self.editing_memo_id.as_deref() == Some(memo.id.as_str());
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

                    let memo_frame = egui::Frame::new()
                        .fill(bg)
                        .stroke(Stroke::new(1.0_f32, stroke))
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin {
                            left: if memo.is_important { 14 } else { 10 },
                            right: 10,
                            top: 8,
                            bottom: 8,
                        })
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            if is_editing {
                                ui.horizontal(|ui| {
                                    ui.checkbox(&mut self.edit_important, "중요");
                                    egui::ComboBox::from_id_salt(("memo_edit_tag", &memo.id))
                                        .selected_text(self.edit_tag.label_ko())
                                        .width(96.0)
                                        .show_ui(ui, |ui| {
                                            for t in MemoFieldTag::presets() {
                                                ui.selectable_value(
                                                    &mut self.edit_tag,
                                                    t.clone(),
                                                    t.label_ko(),
                                                );
                                            }
                                        });
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.edit_content)
                                            .desired_width(
                                                (ui.available_width() - 120.0).max(160.0),
                                            ),
                                    );
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("저장")
                                                    .family(bold_family())
                                                    .color(Color32::WHITE),
                                            )
                                            .fill(p.accent_navy),
                                        )
                                        .clicked()
                                        && !self.edit_content.trim().is_empty()
                                    {
                                        action = MemoAction::Update {
                                            card_id: card.id.clone(),
                                            memo_id: memo.id.clone(),
                                            tag: self.edit_tag.clone(),
                                            content: self.edit_content.clone(),
                                            is_important: self.edit_important,
                                        };
                                        self.editing_memo_id = None;
                                    }
                                    if ui.button("취소").clicked() {
                                        self.editing_memo_id = None;
                                    }
                                });
                            } else {
                                let mut checked = memo.is_important;
                                ui.horizontal(|ui| {
                                    if ui
                                        .checkbox(&mut checked, "")
                                        .on_hover_text("체크하면 중요 메모로 진하게 출력됩니다")
                                        .changed()
                                    {
                                        action = MemoAction::ToggleImportant {
                                            card_id: card.id.clone(),
                                            memo_id: memo.id.clone(),
                                            is_important: checked,
                                        };
                                    }
                                    let tag_text = format!("[{}]", memo.field_tag.label_ko());
                                    let tag_rich = if memo.is_important {
                                        RichText::new(tag_text)
                                            .family(bold_family())
                                            .size(12.0)
                                            .color(p.important_border)
                                    } else {
                                        RichText::new(tag_text).size(12.0).color(p.text_muted)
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

                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui
                                                .small_button(RichText::new("삭제").color(p.danger))
                                                .clicked()
                                            {
                                                action = MemoAction::Delete {
                                                    card_id: card.id.clone(),
                                                    memo_id: memo.id.clone(),
                                                };
                                            }
                                            if ui.small_button("수정").clicked() {
                                                self.editing_memo_id = Some(memo.id.clone());
                                                self.edit_tag = memo.field_tag.clone();
                                                self.edit_content = memo.content.clone();
                                                self.edit_important = memo.is_important;
                                            }
                                        },
                                    );
                                });
                                let ts = memo
                                    .updated_at
                                    .with_timezone(&Local)
                                    .format("%Y-%m-%d %H:%M");
                                let meta_text = if memo.is_edited() {
                                    format!("{ts} (수정됨)")
                                } else {
                                    ts.to_string()
                                };
                                ui.horizontal(|ui| {
                                    ui.add_space(26.0);
                                    ui.label(
                                        RichText::new(meta_text).size(10.5).color(p.text_muted),
                                    );
                                });
                            }
                        });
                    // Paint crisp executive amber left accent bar on important memos
                    if memo.is_important {
                        let r = memo_frame.response.rect;
                        let bar = egui::Rect::from_min_max(
                            egui::pos2(r.left() + 1.0, r.top() + 2.0),
                            egui::pos2(r.left() + 6.0, r.bottom() - 2.0),
                        );
                        ui.painter().rect_filled(
                            bar,
                            CornerRadius {
                                nw: 5,
                                sw: 5,
                                ne: 0,
                                se: 0,
                            },
                            p.important_border,
                        );
                    }
                    ui.add_space(5.0);
                }

                ui.add_space(8.0);
                ui.separator();
                ui.add_space(8.0);

                // Memo composer bar
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt("memo_draft_tag")
                        .selected_text(self.draft_tag.label_ko())
                        .width(96.0)
                        .show_ui(ui, |ui| {
                            for tag in MemoFieldTag::presets() {
                                ui.selectable_value(
                                    &mut self.draft_tag,
                                    tag.clone(),
                                    tag.label_ko(),
                                );
                            }
                        });
                    ui.checkbox(&mut self.draft_important, "중요");
                    let input_resp = ui.add(
                        egui::TextEdit::singleline(&mut self.draft_content)
                            .hint_text("새 메모 입력... (Enter로 즉시 추가)")
                            .desired_width((ui.available_width() - 80.0).max(160.0)),
                    );
                    if self.request_input_focus {
                        input_resp.request_focus();
                        input_resp.scroll_to_me(Some(egui::Align::Center));
                        self.request_input_focus = false;
                    }
                    let enter_submit =
                        input_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let add_clicked = ui
                        .add_sized(
                            Vec2::new(62.0, 26.0),
                            egui::Button::new(
                                RichText::new("추가")
                                    .family(bold_family())
                                    .color(Color32::WHITE),
                            )
                            .fill(p.accent_navy),
                        )
                        .clicked();

                    if (enter_submit || add_clicked) && !self.draft_content.trim().is_empty() {
                        action = MemoAction::Add {
                            card_id: card.id.clone(),
                            tag: self.draft_tag.clone(),
                            content: self.draft_content.trim().to_string(),
                            is_important: self.draft_important,
                        };
                        self.draft_content.clear();
                        self.draft_important = false;
                    }
                });
            });

        action
    }
}
