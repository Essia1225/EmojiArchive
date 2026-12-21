//! 便签：置顶浮层（侧栏「便签」开关）+ 便签页面（侧栏「便签页面」，主区整页）。
//!
//! 两者共用 `AppState.notes` 这一份数据：
//! - 每条便签有标题 + 内容，改完稳定 0.5s 自动写进 `notes` 表（由 App 层的 persist_note 落库）
//! - 每条右侧有图钉按钮，钉住哪条记在 settings 的 `ui.note_pinned`，置顶浮层显示被钉住的那条
//! - 旧版单条便签（settings 的 `ui.note`）启动时已在 db::init 里迁成第一条并钉住

use eframe::egui;

use crate::{theme, AppState};

/// 置顶浮层的默认尺寸
const NOTE_W: f32 = 360.0;
const NOTE_H: f32 = 320.0;
/// 便签列表单行高度
const NOTE_ROW_H: f32 = 56.0;

/// 便签页面产生的、需要 App 层落库的动作（新建 / 确认删除）
pub enum NoteAction {
    New,
    Delete(i64),
}

/// 内容摘要：第一行非空文字，过长截断
fn note_summary(content: &str) -> String {
    let line = content
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    let chars: Vec<char> = line.chars().collect();
    if chars.len() > 52 {
        let mut s: String = chars[..52].iter().collect();
        s.push('…');
        s
    } else {
        line.to_owned()
    }
}

/// 把 Unix 秒格式化成「月-日 时:分」
fn format_time(ts: i64) -> String {
    if ts <= 0 {
        return String::new();
    }
    use chrono::TimeZone;
    match chrono::Local.timestamp_opt(ts, 0).single() {
        Some(t) => t.format("%m-%d %H:%M").to_string(),
        None => String::new(),
    }
}

/// 画一个单色图钉图标（不用系统彩色 emoji）。
fn paint_pin(painter: &egui::Painter, center: egui::Pos2, pinned: bool, color: egui::Color32) {
    let head = egui::Rect::from_center_size(
        center + egui::vec2(0.0, -4.0),
        egui::vec2(11.0, 7.0),
    );
    let stroke = egui::Stroke::new(1.5, color);
    if pinned {
        painter.rect_filled(head, 3.0, color);
        painter.line_segment(
            [center + egui::vec2(-4.5, 0.5), center + egui::vec2(4.5, 0.5)],
            egui::Stroke::new(2.0, color),
        );
        painter.add(egui::Shape::convex_polygon(
            vec![
                center + egui::vec2(-1.8, 1.5),
                center + egui::vec2(1.8, 1.5),
                center + egui::vec2(0.0, 8.0),
            ],
            color,
            egui::Stroke::NONE,
        ));
    } else {
        painter.rect_stroke(head, 3.0, stroke, egui::StrokeKind::Inside);
        painter.line_segment(
            [center + egui::vec2(-4.5, 0.5), center + egui::vec2(4.5, 0.5)],
            stroke,
        );
        painter.line_segment(
            [center + egui::vec2(-1.8, 1.5), center + egui::vec2(0.0, 8.0)],
            stroke,
        );
        painter.line_segment(
            [center + egui::vec2(1.8, 1.5), center + egui::vec2(0.0, 8.0)],
            stroke,
        );
    }
}

/// 置顶浮层（侧栏「便签」开关）：显示被图钉钉住的那条便签，可以直接编辑。
/// 返回 true 表示内容改了（调用方据此重置防抖计时）。
pub fn show(ctx: &egui::Context, state: &mut AppState) -> bool {
    if !state.show_note {
        return false;
    }
    let p_owned = state.palette_display;
    let p = &p_owned;
    let radius = state.corner_radius.round().clamp(0.0, 24.0) as u8;
    let mut changed = false;
    let mut open = true;

    let frame = egui::Frame::window(&ctx.style_of(egui::Theme::Dark))
        .fill(p.bg_panel)
        .corner_radius(egui::CornerRadius::same(radius))
        .stroke(egui::Stroke::new(1.0, p.border))
        .inner_margin(egui::Margin::same(theme::SPACE_MD as i8));

    let pinned_id = state
        .note_pinned
        .filter(|id| state.notes.iter().any(|n| n.id == *id));
    let title = pinned_id
        .and_then(|id| state.notes.iter().find(|n| n.id == id))
        .map(|n| {
            let t = n.title.trim();
            if t.is_empty() {
                "便签".to_owned()
            } else {
                format!("便签 · {t}")
            }
        })
        .unwrap_or_else(|| "便签".to_owned());

    let mut changed_local = false;
    // 固定窗口 id：改标题 / 切换置顶的便签时，浮层的位置与大小不被重置
    let window_id = egui::Id::unique("note_float_window");
    // 浮层可自由拖动：同一会话里位置由 egui 按窗口 id 记住，关掉再开保持；
    // 首次打开放右下角，跨重启的位置由 App 层存进 ui.settings 的 note_pos。
    let default_pos = state.note_pos.unwrap_or_else(|| {
        let viewport = ctx.viewport_rect();
        egui::pos2(
            viewport.right() - NOTE_W - 16.0,
            viewport.bottom() - NOTE_H - 16.0,
        )
    });
    if let Some(id) = pinned_id {
        egui::Window::new(title)
            .id(window_id)
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size([NOTE_W, NOTE_H])
            .min_width(150.0)
            .min_height(96.0)
            .default_pos(default_pos)
            .frame(frame)
            .show(ctx, |ui| {
                let Some(note) = state.notes.iter_mut().find(|n| n.id == id) else {
                    return;
                };
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("随手记点什么…")
                            .size(11.0)
                            .color(p.text_weak),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("清空").clicked() {
                            note.content.clear();
                            changed_local = true;
                        }
                    });
                });
                ui.add_space(theme::SPACE_XS);
                let resp = ui.add_sized(
                    [ui.available_width(), (ui.available_height() - 8.0).max(60.0)],
                    egui::TextEdit::multiline(&mut note.content)
                        .hint_text("便签内容，自动保存")
                        .desired_width(f32::INFINITY)
                        .font(egui::TextStyle::Body),
                );
                if resp.changed() {
                    changed_local = true;
                }
            });
    } else {
        egui::Window::new("便签")
            .id(window_id)
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size([NOTE_W, NOTE_H])
            .min_width(150.0)
            .min_height(96.0)
            .default_pos(default_pos)
            .frame(frame)
            .show(ctx, |ui| {
                ui.label(
                    egui::RichText::new("还没有置顶便签")
                        .size(14.0)
                        .color(p.text_primary),
                );
                ui.add_space(theme::SPACE_XS);
                ui.label(
                    egui::RichText::new("在便签页面点每条右侧的图钉，把想置顶的钉住。")
                        .size(12.0)
                        .color(p.text_weak),
                );
                ui.add_space(theme::SPACE_SM);
                if theme::pill_button(ui, "打开便签页面", false, true, p).clicked() {
                    state.show_note_page = true;
                }
            });
    }

    // 记下浮层当前左上角位置（拖动后这里会变，App 层据此防抖写进 ui.settings）
    if let Some(rect) = ctx.memory(|m| m.area_rect(window_id)) {
        state.note_pos = Some(rect.min);
    }

    if changed_local {
        changed = true;
        if let Some(id) = pinned_id {
            state.note_dirty.insert(id);
            state.note_dirty_since = Some(ctx.input(|i| i.time));
        }
    }
    if !open {
        state.show_note = false;
    }
    changed
}

/// 左侧列表：新建按钮 + 计数 + 每条便签（标题 / 摘要 / 时间 + 图钉）。
fn note_list_ui(
    ui: &mut egui::Ui,
    state: &mut AppState,
    p: &theme::Palette,
    radius: u8,
    max_h: f32,
) -> Option<NoteAction> {
    let mut action = None;
    ui.horizontal(|ui| {
        if theme::pill_button(ui, "＋ 新建便签", false, true, p).clicked() {
            action = Some(NoteAction::New);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                egui::RichText::new(format!("共 {} 条", state.notes.len()))
                    .size(13.0)
                    .color(p.text_secondary),
            );
        });
    });
    ui.add_space(theme::SPACE_SM);

    let list_h = (max_h - 44.0).max(80.0);
    egui::ScrollArea::vertical()
        .id_salt("note_page_list_scroll")
        .auto_shrink([false, false])
        .max_height(list_h)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            if state.notes.is_empty() {
                ui.add_space(theme::SPACE_MD);
                ui.label(
                    egui::RichText::new("还没有便签")
                        .size(13.0)
                        .color(p.text_secondary),
                );
                ui.add_space(theme::SPACE_XS);
                ui.label(
                    egui::RichText::new("点上面的「新建便签」开始记吧")
                        .size(12.0)
                        .color(p.text_weak),
                );
                return;
            }
            let ids: Vec<i64> = state.notes.iter().map(|n| n.id).collect();
            for id in ids {
                let Some(note) = state.notes.iter().find(|n| n.id == id) else {
                    continue;
                };
                let title = if note.title.trim().is_empty() {
                    "（无标题）".to_owned()
                } else {
                    note.title.trim().to_owned()
                };
                let raw_summary = note_summary(&note.content);
                let time = format_time(note.updated_at);
                let selected = state.note_selected == Some(id);
                let pinned = state.note_pinned == Some(id);

                let width = ui.available_width();
                let (rect, row_resp) =
                    ui.allocate_exact_size(egui::vec2(width, NOTE_ROW_H), egui::Sense::click());
                let pin_rect = egui::Rect::from_center_size(
                    egui::pos2(rect.right() - 20.0, rect.center().y),
                    egui::vec2(26.0, 26.0),
                );
                let pin_resp = ui.interact(
                    pin_rect,
                    ui.scope_id().with(("note_pin_row", id)),
                    egui::Sense::click(),
                );
                let hovered = row_resp.hovered() || pin_resp.hovered();
                let fill = if selected {
                    p.bg_selected
                } else if hovered {
                    p.bg_hover
                } else {
                    egui::Color32::TRANSPARENT
                };
                if fill != egui::Color32::TRANSPARENT {
                    ui.painter().rect_filled(rect, radius as f32, fill);
                }
                let text_left = rect.left() + 10.0;
                let text_right = pin_rect.left() - 6.0;
                let max_w = (text_right - text_left).max(20.0);
                let text_color = if selected || hovered {
                    p.text_primary
                } else {
                    p.text_secondary
                };
                let font_title = egui::FontId::proportional(14.0);
                let shown_title = theme::ellipsize(ui.painter(), &title, &font_title, max_w);
                ui.painter().text(
                    egui::pos2(text_left, rect.top() + 15.0),
                    egui::Align2::LEFT_CENTER,
                    shown_title,
                    font_title,
                    text_color,
                );
                let font_small = egui::FontId::proportional(12.0);
                let font_time = egui::FontId::proportional(13.0);
                let time_w = if time.is_empty() {
                    0.0
                } else {
                    ui.painter()
                        .layout_no_wrap(time.clone(), font_time.clone(), p.text_secondary)
                        .size()
                        .x
                        + 6.0
                };
                let sum_text = if raw_summary.is_empty() {
                    "（空）".to_owned()
                } else {
                    raw_summary
                };
                let shown_sum = theme::ellipsize(
                    ui.painter(),
                    &sum_text,
                    &font_small,
                    (max_w - time_w).max(10.0),
                );
                ui.painter().text(
                    egui::pos2(text_left, rect.top() + 37.0),
                    egui::Align2::LEFT_CENTER,
                    shown_sum,
                    font_small.clone(),
                    p.text_weak,
                );
                if !time.is_empty() {
                    ui.painter().text(
                        egui::pos2(text_right, rect.top() + 37.0),
                        egui::Align2::RIGHT_CENTER,
                        time,
                        font_time,
                        p.text_secondary,
                    );
                }
                if pin_resp.hovered() {
                    ui.painter().rect_filled(pin_rect, 6.0, p.bg_hover);
                }
                let pin_color = if pinned {
                    p.pin
                } else if pin_resp.hovered() {
                    p.text_primary
                } else {
                    p.text_weak
                };
                paint_pin(ui.painter(), pin_rect.center(), pinned, pin_color);
                let pin_resp = pin_resp.on_hover_text(if pinned {
                    "取消置顶"
                } else {
                    "置顶到浮层"
                });

                if pin_resp.clicked() {
                    state.note_pinned = if pinned { None } else { Some(id) };
                    state.note_pinned_dirty = true;
                } else if row_resp.clicked() {
                    state.note_selected = Some(id);
                }
                row_resp.context_menu(|ui| {
                    ui.style_mut()
                        .text_styles
                        .insert(egui::TextStyle::Button, egui::FontId::proportional(14.0));
                    ui.set_min_width(120.0);
                    let label = if pinned { "取消置顶" } else { "置顶到浮层" };
                    if ui.button(label).clicked() {
                        state.note_pinned = if pinned { None } else { Some(id) };
                        state.note_pinned_dirty = true;
                        ui.close();
                    }
                    if ui
                        .button(egui::RichText::new("删除").color(p.danger))
                        .clicked()
                    {
                        state.note_delete_confirm = Some(id);
                        ui.close();
                    }
                });
            }
        });
    action
}

/// 右侧编辑区：标题 + 图钉 + 删除 + 时间 + 多行内容。
fn note_editor_ui(
    ui: &mut egui::Ui,
    state: &mut AppState,
    p: &theme::Palette,
    _radius: u8,
) -> Option<NoteAction> {
    let mut action = None;
    let Some(id) = state
        .note_selected
        .filter(|id| state.notes.iter().any(|n| n.id == *id))
    else {
        ui.add_space(60.0);
        ui.vertical_centered(|ui| {
            ui.label(egui::RichText::new("(´･ω･`)").size(26.0).color(p.text_weak));
            ui.add_space(theme::SPACE_SM);
            ui.label(
                egui::RichText::new("从左侧选择一条便签，或新建一条")
                    .size(14.0)
                    .color(p.text_secondary),
            );
            ui.add_space(theme::SPACE_MD);
            if theme::pill_button(ui, "＋ 新建便签", false, true, p).clicked() {
                action = Some(NoteAction::New);
            }
        });
        return action;
    };

    let index = state.notes.iter().position(|n| n.id == id).unwrap_or(0);
    let pinned = state.note_pinned == Some(id);
    let mut changed = false;
    let mut pin_clicked = false;

    {
        let note = &mut state.notes[index];
        ui.horizontal(|ui| {
            let w = (ui.available_width() - 80.0).max(80.0);
            let title_resp = ui.add_sized(
                [w, 28.0],
                egui::TextEdit::singleline(&mut note.title)
                    .hint_text("标题（可留空）")
                    .desired_width(f32::INFINITY),
            );
            if title_resp.changed() {
                changed = true;
            }
            let (pin_rect, pin_resp) =
                ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::click());
            if pin_resp.hovered() {
                ui.painter().rect_filled(pin_rect, 6.0, p.bg_hover);
            }
            let color = if pinned {
                p.pin
            } else if pin_resp.hovered() {
                p.text_primary
            } else {
                p.text_secondary
            };
            paint_pin(ui.painter(), pin_rect.center(), pinned, color);
            let pin_resp = pin_resp.on_hover_text(if pinned {
                "取消置顶"
            } else {
                "置顶到浮层"
            });
            if pin_resp.clicked() {
                pin_clicked = true;
            }
            if ui
                .add(egui::Button::new(
                    egui::RichText::new("删除").color(p.danger),
                ))
                .clicked()
            {
                state.note_delete_confirm = Some(id);
            }
        });
        if note.updated_at > 0 {
            ui.add_space(theme::SPACE_XS);
            ui.label(
                egui::RichText::new(format!("最后编辑：{}", format_time(note.updated_at)))
                    .size(13.0)
                    .color(p.text_secondary),
            );
        }
        ui.add_space(theme::SPACE_SM);
        let content_h = (ui.available_height() - 8.0).max(60.0);
        let content_resp = ui.add_sized(
            [ui.available_width(), content_h],
            egui::TextEdit::multiline(&mut note.content)
                .hint_text("写下便签内容…（自动保存）")
                .desired_width(f32::INFINITY)
                .font(egui::TextStyle::Body),
        );
        if content_resp.changed() {
            changed = true;
        }
    }
    if pin_clicked {
        state.note_pinned = if pinned { None } else { Some(id) };
        state.note_pinned_dirty = true;
    }
    if changed {
        state.note_dirty.insert(id);
        state.note_dirty_since = Some(ui.ctx().input(|i| i.time));
    }
    action
}

/// 删除便签确认小窗。
fn delete_confirm(
    ctx: &egui::Context,
    state: &mut AppState,
    p: &theme::Palette,
    radius: u8,
) -> Option<NoteAction> {
    let id = state.note_delete_confirm?;
    let Some(note) = state.notes.iter().find(|n| n.id == id) else {
        state.note_delete_confirm = None;
        return None;
    };
    let title = if note.title.trim().is_empty() {
        "（无标题）".to_owned()
    } else {
        note.title.trim().to_owned()
    };
    let frame = egui::Frame::window(&ctx.style_of(egui::Theme::Dark))
        .fill(p.bg_panel)
        .corner_radius(egui::CornerRadius::same(radius))
        .stroke(egui::Stroke::new(1.0, p.border))
        .inner_margin(egui::Margin::same(theme::SPACE_MD as i8));
    let mut open = true;
    let mut action = None;
    let mut cancel = false;
    egui::Window::new("删除便签")
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .frame(frame)
        .show(ctx, |ui| {
            ui.label(
                egui::RichText::new(format!("确定删除便签「{title}」吗？"))
                    .color(p.text_primary),
            );
            ui.label(
                egui::RichText::new("删除后无法恢复。")
                    .size(12.0)
                    .color(p.text_weak),
            );
            ui.add_space(theme::SPACE_SM);
            ui.horizontal(|ui| {
                if ui
                    .add(egui::Button::new(
                        egui::RichText::new("删除").color(p.danger),
                    ))
                    .clicked()
                {
                    action = Some(NoteAction::Delete(id));
                }
                if ui.button("取消").clicked() {
                    cancel = true;
                }
            });
        });
    if action.is_some() || cancel || !open {
        state.note_delete_confirm = None;
    }
    action
}

/// 便签页面（主区整页）：左侧便签列表，右侧编辑区；主区很窄时改为上下堆叠。
pub fn show_page(ui: &mut egui::Ui, state: &mut AppState) -> Option<NoteAction> {
    let p_owned = state.palette_display;
    let p = &p_owned;
    let radius = state.corner_radius.round().clamp(0.0, 24.0) as u8;
    let mut action = None;
    let total_w = ui.available_width();
    let total_h = ui.available_height();
    let compact = total_w < 420.0;

    if !compact {
        let list_w = (total_w * 0.32)
            .clamp(170.0, 300.0)
            .min((total_w - 150.0).max(120.0));
        egui::Panel::left("note_page_list")
            .exact_size(list_w)
            .resizable(false)
            .frame(
                egui::Frame::NONE
                    .fill(p.bg_panel)
                    .inner_margin(egui::Margin::same(theme::SPACE_SM as i8)),
            )
            .show(ui, |ui| {
                action = note_list_ui(ui, state, p, radius, total_h - theme::SPACE_SM * 2.0);
            });
    }

    egui::CentralPanel::default()
        .frame(
            egui::Frame::NONE
                .fill(p.bg_panel)
                .inner_margin(egui::Margin::same(theme::SPACE_MD as i8)),
        )
        .show(ui, |ui| {
            if compact {
                let list_h = (total_h * 0.38).clamp(130.0, 240.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), list_h),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        action = note_list_ui(ui, state, p, radius, list_h);
                    },
                );
                ui.separator();
            }
            if action.is_none() {
                action = note_editor_ui(ui, state, p, radius);
            }
        });

    let ctx = ui.ctx().clone();
    if let Some(a) = delete_confirm(&ctx, state, p, radius) {
        action = Some(a);
    }
    action
}
