//! 「重命名表情包」小窗。
//!
//! 条目列表可上下滚动；每条是一个输入框：输入为空时在框内渲染原名称（占位文字），
//! 一旦输入就不再显示原名称。右键单个重命名先传一个条目进来，批量重命名以后复用同一窗口。
//! 只修改数据库里的显示名称，不动原文件；网格、搜索按新名称生效。

use eframe::egui;

use crate::{theme, AppState};

/// 重命名窗口的目标宽度（实际不超过主窗口减 32px）
const DIALOG_W: f32 = 380.0;
/// 重命名窗口的最大高度上限（条目多时列表在其内部滚动）
const DIALOG_MAX_H: f32 = 420.0;

/// 一条待重命名的条目
#[derive(Clone)]
pub struct RenameItem {
    pub id: i64,
    /// 原名称：输入为空时作为输入框的占位渲染，不参与输入
    pub original: String,
    /// 新名称（输入框里的内容，初始为空）
    pub new_name: String,
}

/// 正在重命名的目标（可多条）
#[derive(Clone)]
pub struct RenameDialog {
    pub items: Vec<RenameItem>,
}

impl RenameDialog {
    /// 单条重命名（右键菜单）：新名称输入框留空，原名称只作为占位渲染。
    pub fn single(id: i64, original: String) -> Self {
        Self::from_items([(id, original)])
    }

    /// 多条重命名（批量重命名）：每个条目一个新名称输入框，原名称只作为占位渲染。
    pub fn from_items(items: impl IntoIterator<Item = (i64, String)>) -> Self {
        Self {
            items: items
                .into_iter()
                .map(|(id, original)| RenameItem {
                    id,
                    original,
                    new_name: String::new(),
                })
                .collect(),
        }
    }
}

/// 用户确认的结果
pub enum RenameAction {
    /// 需要改名的条目（id, 新名称）；已去空白，且跳过未填写/未变化的条目
    Confirm(Vec<(i64, String)>),
}

/// 绘制重命名小窗，返回用户确认的操作。
pub fn show(ctx: &egui::Context, state: &mut AppState) -> Option<RenameAction> {
    let Some(dialog) = state.rename_dialog.as_mut() else {
        return None;
    };

    let p = theme::preset(state.palette_index);
    let radius = state.corner_radius.round().clamp(0.0, 24.0) as u8;

    let frame = egui::Frame::window(&ctx.style_of(egui::Theme::Dark))
        .fill(p.bg_panel)
        .corner_radius(egui::CornerRadius::same(radius))
        .stroke(egui::Stroke::new(1.0, p.border))
        .inner_margin(egui::Margin::same(theme::SPACE_MD as i8));

    let title = if dialog.items.len() > 1 {
        format!("重命名表情包（{} 条）", dialog.items.len())
    } else {
        "重命名表情包".to_owned()
    };
    // 窗口大小限制：宽度固定上限、高度不超过主窗口且封顶 DIALOG_MAX_H
    let (dialog_w, viewport_max_h) = theme::dialog_size(ctx, DIALOG_W);
    let dialog_h = viewport_max_h.min(DIALOG_MAX_H);
    // 列表可滚动区域的最大高度（给标题栏/按钮/内边距留出空间）
    let list_max_h = (dialog_h - 96.0).max(72.0);

    let mut open = true;
    let mut action = None;
    let mut cancel = false;

    egui::Window::new(title)
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .frame(frame)
        .default_width(dialog_w)
        .min_width(dialog_w)
        .max_width(dialog_w)
        .max_height(dialog_h)
        .default_pos(ctx.viewport_rect().center() - egui::vec2(dialog_w / 2.0, 90.0))
        .show(ctx, |ui| {
            // 在 TextEdit 之前消费 Enter：焦点不在输入框时也能提交
            let enter = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));

            // 可滚动的条目列表
            egui::ScrollArea::vertical()
                .id_salt("rename_dialog_list")
                .auto_shrink([false, false])
                .max_height(list_max_h)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    for item in dialog.items.iter_mut() {
                        ui.push_id(item.id, |ui| {
                            // 单列输入框：输入为空时用 hint 渲染原名称，有输入时 hint 自动隐藏
                            ui.add_sized(
                                [ui.available_width(), 28.0],
                                egui::TextEdit::singleline(&mut item.new_name)
                                    .hint_text(
                                        egui::RichText::new(&item.original)
                                            .color(p.text_weak),
                                    )
                                    .desired_width(f32::INFINITY),
                            );
                        });
                    }
                });

            // 需要提交的改名（去空白、跳过空输入与未变化的条目）
            let changes: Vec<(i64, String)> = dialog
                .items
                .iter()
                .filter_map(|item| {
                    let name = item.new_name.trim();
                    if name.is_empty() || name == item.original.trim() {
                        None
                    } else {
                        Some((item.id, name.to_owned()))
                    }
                })
                .collect();

            if enter && !changes.is_empty() {
                action = Some(RenameAction::Confirm(changes.clone()));
            }

            ui.add_space(theme::SPACE_SM);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!changes.is_empty(), egui::Button::new("确定"))
                    .clicked()
                {
                    action = Some(RenameAction::Confirm(changes));
                }
                if ui.button("取消").clicked() {
                    cancel = true;
                }
            });
        });

    if action.is_some() || cancel || !open {
        state.rename_dialog = None;
    }
    action
}
