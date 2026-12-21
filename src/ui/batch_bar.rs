//! 批量模式操作条：显示已选数量，全选 / 取消全选 / 批量添加到分类 / 批量删除。
//!
//! 开启 / 关闭批量模式时操作条高度平滑展开 / 收起（约 0.18s / 0.14s），
//! 不再瞬间把网格顶下去；展开动画期间按钮的点击先不生效（统一忽略 action）。

use eframe::egui;

use crate::ui::motion::{approach_progress, smoothstep};
use crate::{theme, AppState};

/// 展开 / 收起时长（秒）
const OPEN_SECS: f32 = 0.18;
const CLOSE_SECS: f32 = 0.14;

/// 操作条上的动作
pub enum BatchAction {
    SelectAll,
    ClearAll,
    AddToCategory,
    /// 批量重命名：打开多条目重命名窗口
    Rename,
    /// 批量置顶 / 取消置顶（true = 置顶）
    Pin(bool),
    Delete,
}

/// 批量模式开启时，在顶栏下方画一条操作条。
///
/// 窄窗口下按钮会自动换行（用 `horizontal_wrapped`），不会像原来那样溢出窗口。
pub fn show(ui: &mut egui::Ui, state: &mut AppState) -> Option<BatchAction> {
    let dt = ui.ctx().input(|i| i.stable_dt);
    let target = if state.batch_mode { 1.0 } else { 0.0 };
    let duration = if target > 0.5 { OPEN_SECS } else { CLOSE_SECS };
    let still_moving = approach_progress(&mut state.batch_bar_progress, target, dt, duration);
    // 完全收起后不占任何布局空间（与没开批量模式时一样）
    if !state.batch_mode && state.batch_bar_progress <= 0.0001 {
        return None;
    }
    if still_moving {
        ui.ctx().request_repaint();
    }
    let t = smoothstep(state.batch_bar_progress);
    let full_h = state.batch_bar_full_h;
    let bar_h = (full_h * t).max(0.0);
    let p_owned = state.palette_display;
    let p = &p_owned;
    let interactive = state.batch_mode && state.batch_bar_progress >= 0.999;
    let mut action = None;
    let mut measured = 0.0f32;

    egui::Panel::top("batch_bar").show(ui, |ui| {
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), bar_h),
            egui::Sense::hover(),
        );
        // 独立子 Ui：按自然高度排版内容（首帧也能量出真实高度），绘制时裁到当前动画高度、
        // 整体按进度降不透明度；动画期间的点击统一忽略（interactive 为 false）。
        let mut child = ui.new_child(
            egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(
                rect.min,
                egui::vec2(rect.width(), 10_000.0),
            )),
        );
        child.set_clip_rect(rect.intersect(ui.clip_rect()));
        child.set_opacity(t);
        let child_action = bar_contents(&mut child, state, p);
        measured = child.min_rect().height();
        if interactive {
            action = child_action;
        }
    });

    if measured > 1.0 {
        state.batch_bar_full_h = measured;
    }
    action
}

/// 操作条内容（按自然高度排版，不自己管高度 / 裁切）。
fn bar_contents(
    ui: &mut egui::Ui,
    state: &mut AppState,
    p: &theme::Palette,
) -> Option<BatchAction> {
    let mut action = None;
    ui.add_space(theme::SPACE_XS);
    ui.horizontal_wrapped(|ui| {
        ui.add_space(theme::SPACE_SM);
        ui.label(
            egui::RichText::new(format!("已选 {} 张", state.batch_selected.len()))
                .color(p.text_secondary),
        );
        ui.separator();

        if theme::pill_button(ui, "全选", false, true, p).clicked() {
            action = Some(BatchAction::SelectAll);
        }
        if theme::pill_button(ui, "取消全选", false, true, p).clicked() {
            action = Some(BatchAction::ClearAll);
        }

        ui.separator();

        let has_selection = !state.batch_selected.is_empty();
        if theme::pill_button(ui, "添加到分类…", false, has_selection, p).clicked()
            && has_selection
        {
            action = Some(BatchAction::AddToCategory);
        }
        if theme::pill_button(ui, "批量重命名…", false, has_selection, p).clicked()
            && has_selection
        {
            action = Some(BatchAction::Rename);
        }
        if theme::pill_button(ui, "置顶", false, has_selection, p).clicked() && has_selection {
            action = Some(BatchAction::Pin(true));
        }
        if theme::pill_button(ui, "取消置顶", false, has_selection, p).clicked() && has_selection {
            action = Some(BatchAction::Pin(false));
        }
        // 历史视图下「删除」只移除历史记录（图片保留），文案也跟着变
        let history_mode = matches!(state.selected, crate::BrowseKey::History);
        let delete_label = if history_mode { "从历史移除" } else { "删除" };
        if theme::pill_button(ui, delete_label, false, has_selection, p).clicked()
            && has_selection
        {
            action = Some(BatchAction::Delete);
        }
    });
    ui.add_space(theme::SPACE_XS);
    action
}
