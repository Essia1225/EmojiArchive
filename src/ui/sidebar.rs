use eframe::egui;

use crate::ui::category_dialog::CategoryDialog;
use crate::ui::motion::{Spring, SpringParams};
use crate::{theme, AppState, BrowseKey};

/// 分类让位 / 松手回位：与主网格排序同一套手感（临界阻尼、不回弹；约 0.22s 停稳）
const CATEGORY_SPRING: SpringParams = SpringParams {
    omega: 40.0,
    zeta: 1.0,
    eps: 0.25,
    speed_eps: 2.0,
};

/// 拖放落点（侧栏分类行）。「全部」不是分类，不参与拖放。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DropTarget {
    /// 「未分类」行：多分类下含义是「从当前分类移出」（见 App::drop_to_category）
    Uncategorized,
    Category(i64),
}

/// 左侧分类栏：全部、未分类、自定义分类、新建分类。
///
/// 拖动卡片时分类行会显示拖放高亮；每帧把行位置记录进 `state.sidebar_targets`，
/// 供网格松手时做命中测试（拖到分类 = 加入该分类；拖到「未分类」= 从当前分类移出）。
/// 返回值：用户在侧栏里拖动分类改了顺序时，返回新的分类 id 顺序（由 App 层写库）。
pub fn show(ui: &mut egui::Ui, state: &mut AppState) -> Option<Vec<i64>> {
    let p_owned = state.palette_display;
    let p = &p_owned;
    let dt = ui.ctx().input(|i| i.stable_dt);
    let mut reorder_request: Option<Vec<i64>> = None;
    // 主区正显示便签页面时，表情浏览项（全部/未分类/历史/分类）不高亮
    let on_note_page = state.show_note_page;
    // 有卡片正在被拖动：分类行据此显示拖放高亮。
    // 普通模式拖动是原生拖出（不放分类），排序模式拖动才可放进分类。
    let dragging = state.drag.is_some() || state.sort_drag.is_some();
    // 每帧重建（「全部」不是分类，不参与投放）
    state.sidebar_targets.clear();

    // 侧栏宽度策略：**始终按窗口宽度 × 比例**算（不是记住上次像素宽），
    // 这样窗口变窄时被压缩、变宽时也会按比例长回来。
    // - 比例默认 1/5（侧栏 : 主区 ≈ 1 : 4），可用 drag 分隔线调整（存到 state.sidebar_ratio）
    // - 下限 = 刚好放得下底部「＋ 新建分类」按钮的文字
    let window_w = ui.available_width();
    let btn_text_w = ui
        .painter()
        .layout_no_wrap(
            "＋ 新建分类".to_owned(),
            egui::FontId::proportional(14.0),
            egui::Color32::WHITE,
        )
        .size()
        .x;
    let min_side = (btn_text_w + 2.0 * theme::SPACE_MD + 20.0).clamp(120.0, 240.0);
    // 上限：给主区至少留 160px
    let max_side = (window_w - 160.0).max(min_side);
    let side_w = (window_w * state.sidebar_ratio).clamp(min_side, max_side);

    egui::Panel::left("sidebar")
        .exact_size(side_w)
        .show(ui, |ui| {
        // 侧栏空白处按住拖动 = 移动窗口（和拖标题栏一样）；按钮在它上层，点击不受影响
        let drag_bg = ui.interact(
            ui.max_rect(),
            egui::Id::unique("sidebar_drag_bg"),
            egui::Sense::click_and_drag(),
        );
        if drag_bg.drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }

        ui.add_space(theme::SPACE_SM);

        if theme::list_item(
            ui,
            "▤  全部",
            Some(state.total_count),
            state.selected == BrowseKey::All && !on_note_page,
            false,
            false,
            p,
        )
        .clicked()
        {
            state.selected = BrowseKey::All;
            state.show_note_page = false;
        }

        let resp = theme::list_item(
            ui,
            "▢  未分类",
            Some(state.uncategorized_count),
            state.selected == BrowseKey::Uncategorized && !on_note_page,
            dragging,
            false,
            p,
        );
        if resp.clicked() {
            state.selected = BrowseKey::Uncategorized;
            state.show_note_page = false;
        }
        state
            .sidebar_targets
            .push((DropTarget::Uncategorized, resp.rect));

        // 历史：最近复制过的 50 张（不是真实分类，不参与拖放）
        if theme::list_item(
            ui,
            "历史",
            None,
            state.selected == BrowseKey::History && !on_note_page,
            false,
            false,
            p,
        )
        .clicked()
        {
            state.selected = BrowseKey::History;
            state.show_note_page = false;
        }

        // 便签页面：主区整页的多条便签管理（置顶便签开关在顶栏工具组）
        if theme::list_item(
            ui,
            "便签页面",
            Some(state.notes.len() as i64),
            state.show_note_page,
            false,
            false,
            p,
        )
        .clicked()
        {
            state.show_note_page = true;
            state.batch_mode = false;
            state.sort_mode = false;
        }

        ui.add_space(theme::SPACE_SM);
        ui.separator();
        ui.label(egui::RichText::new("分类").size(12.0).color(p.text_weak));
        ui.add_space(theme::SPACE_XS);

        // 分类列表（从数据库加载）。clone 一份避免与后面的可变借用冲突。
        let categories = state.categories.clone();
        if categories.is_empty() {
            ui.label(
                egui::RichText::new("还没有分类")
                    .size(12.0)
                    .color(p.text_weak),
            );
        } else {
            // 分类多/窗口矮时可滚动，避免底部分类看不到
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .wheel_scroll_multiplier(egui::vec2(1.0, state.scroll_speed))
                .max_height((ui.available_height() - 56.0).max(80.0))
                .show(ui, |ui| {
                    let row_h = 28.0;
                    // 行距：与 ui 的 item_spacing.y 一致，用于「让位」位移量
                    let step = row_h + ui.spacing().item_spacing.y;

                    // ---- 1) 固定布局：先给每行分配矩形（位置不变，动画只在绘制时偏移）----
                    let mut laid: Vec<(usize, egui::Rect, egui::Response)> = Vec::new();
                    for (idx, _category) in categories.iter().enumerate() {
                        let (rect, resp) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), row_h),
                            egui::Sense::click_and_drag(),
                        );
                        laid.push((idx, rect, resp));
                    }

                    // ---- 2) 交互：选中 / 开始拖动 / 右键菜单 ----
                    for (idx, _rect, resp) in &laid {
                        let category = &categories[*idx];
                        if resp.clicked() {
                            state.selected = BrowseKey::Category(category.id);
                            state.show_note_page = false;
                        }
                        if resp.drag_started() {
                            state.category_drag = Some(category.id);
                            // 记住按下点相对行中心的偏移，拖动时行跟着抓取点走（不跳动）
                            state.category_grab_offset = ui
                                .ctx()
                                .pointer_interact_pos()
                                .map(|p| p.y - resp.rect.center().y)
                                .unwrap_or(0.0);
                        }
                        resp.context_menu(|ui| {
                            ui.style_mut()
                                .text_styles
                                .insert(egui::TextStyle::Button, egui::FontId::proportional(14.0));
                            ui.style_mut()
                                .text_styles
                                .insert(egui::TextStyle::Body, egui::FontId::proportional(14.0));
                            ui.spacing_mut().item_spacing = egui::vec2(6.0, 2.0);
                            ui.spacing_mut().button_padding = egui::vec2(8.0, 4.0);
                            ui.set_min_width(120.0);

                            if ui.button("重命名").clicked() {
                                state.category_input = category.name.clone();
                                state.category_dialog = Some(CategoryDialog::Rename {
                                    id: category.id,
                                    name: category.name.clone(),
                                });
                                ui.close();
                            }
                            if ui
                                .button(egui::RichText::new("删除").color(p.danger))
                                .clicked()
                            {
                                state.category_dialog = Some(CategoryDialog::Delete {
                                    id: category.id,
                                    name: category.name.clone(),
                                });
                                ui.close();
                            }
                        });
                    }

                    // ---- 3) 拖动中：目标插入位置 + 每行目标偏移 ----
                    let drag_id = state.category_drag;
                    let from = drag_id.and_then(|id| {
                        categories.iter().position(|c| c.id == id)
                    });
                    if drag_id.is_some() {
                        if let Some(pos) = ui.ctx().pointer_interact_pos() {
                            // 判定用「半行」阈值：指针越过相邻行中心与本行中心的中点就换位。
                            // 之前是整行（要跨过相邻行中心）才动，视觉上被拖框已经盖住
                            // 上一行一半了、行还没让位，而且上下手感不一致。
                            if let Some(f) = from {
                                let half_step = step * 0.5;
                                // 被拖行当前的中心（跟随抓取点），判定以它为准
                                let drag_center = pos.y - state.category_grab_offset;
                                let mut target = f;
                                // 往上：越过上方相邻行的中心再上半行
                                while target > 0 {
                                    let prev_center = laid[target - 1].1.center().y;
                                    if drag_center < prev_center + half_step {
                                        target -= 1;
                                    } else {
                                        break;
                                    }
                                }
                                // 往下：越过下方相邻行的中心再下半行
                                while target + 1 < laid.len() {
                                    let next_center = laid[target + 1].1.center().y;
                                    if drag_center > next_center - half_step {
                                        target += 1;
                                    } else {
                                        break;
                                    }
                                }
                                state.category_drop_index = Some(target);
                            }
                        }
                    }
                    let target = state.category_drop_index;

                    // 平滑让位：除被拖行外，落在「被让开的区间」里的行整体移位。
                    // 用时基弹簧推进（与主网格排序同一套参数）：目标中途反转保留速度；
                    // 松手后目标全变 0，各行从旧位置滑回重载后的新槽位（不再每帧 lerp）。
                    for (idx, _rect, _resp) in &laid {
                        let id = categories[*idx].id;
                        let mut goal = 0.0;
                        if let (Some(f), Some(t), Some(d)) = (from, target, drag_id) {
                            if id != d {
                                if t > f && *idx > f && *idx <= t {
                                    goal = -step;
                                } else if t < f && *idx >= t && *idx < f {
                                    goal = step;
                                }
                            }
                        }
                        let spring = state
                            .category_offsets
                            .entry(id)
                            .or_insert_with(|| Spring::new(0.0));
                        if spring.step(goal, dt, CATEGORY_SPRING) {
                            ui.ctx().request_repaint();
                        }
                    }

                    // ---- 4) 绘制：普通行按偏移画，被拖行最后画并跟随指针 ----
                    for (idx, rect, _resp) in &laid {
                        let category = &categories[*idx];
                        if Some(category.id) == drag_id {
                            continue;
                        }
                        let offset = state
                            .category_offsets
                            .get(&category.id)
                            .map(|spring| spring.value)
                            .unwrap_or(0.0);
                        let draw_rect = rect.translate(egui::vec2(0.0, offset));
                        // 悬停高亮：按「绘制后的位置」判断指针（拖动排序时不亮，避免干扰）
                        let hover_pos = ui.ctx().pointer_hover_pos();
                        let hovered = state.category_drag.is_none()
                            && hover_pos
                                .map(|pos| draw_rect.contains(pos))
                                .unwrap_or(false);
                        theme::paint_list_item(
                            ui,
                            ui.scope_id().with(("sidebar_cat_row_anim", category.id)),
                            draw_rect,
                            &category.name,
                            Some(category.count),
                            state.selected == BrowseKey::Category(category.id)
                                && !on_note_page,
                            dragging,
                            hovered,
                            dragging && hovered,
                            p,
                        );
                        // 拖放命中区：只登记当前真正可见的部分，避免命中滚出可视区的分类
                        let visible = ui.clip_rect().intersect(*rect);
                        if visible.width() > 1.0 && visible.height() > 1.0 {
                            state
                                .sidebar_targets
                                .push((DropTarget::Category(category.id), visible));
                        }
                    }

                    // 被拖行：跟随指针、半透明（画在其他行之上）
                    if let (Some(d), Some(pos)) = (drag_id, ui.ctx().pointer_interact_pos()) {
                        if let Some((idx, rect, _)) =
                            laid.iter().find(|(i, _, _)| categories[*i].id == d)
                        {
                            let category = &categories[*idx];
                            let draw_rect = egui::Rect::from_center_size(
                                egui::pos2(
                                    rect.center().x,
                                    pos.y - state.category_grab_offset,
                                ),
                                rect.size(),
                            );
                            let painter = ui.painter();
                            painter.rect_filled(
                                draw_rect,
                                6.0,
                                egui::Color32::from_rgba_unmultiplied(
                                    p.bg_panel.r(),
                                    p.bg_panel.g(),
                                    p.bg_panel.b(),
                                    230,
                                ),
                            );
                            painter.rect_stroke(
                                draw_rect,
                                6.0,
                                egui::Stroke::new(1.0, p.accent),
                                egui::StrokeKind::Inside,
                            );
                            painter.text(
                                draw_rect.left_center() + egui::vec2(10.0, 0.0),
                                egui::Align2::LEFT_CENTER,
                                &category.name,
                                egui::FontId::proportional(14.0),
                                p.text_primary,
                            );
                            if category.count > 0 {
                                painter.text(
                                    draw_rect.right_center() - egui::vec2(10.0, 0.0),
                                    egui::Align2::RIGHT_CENTER,
                                    category.count.to_string(),
                                    egui::FontId::proportional(13.0),
                                    p.text_primary,
                                );
                            }
                        }
                    }

                    // ---- 5) 松手：提交新顺序（用全局按键判断，拖到窗口外也能收到）----
                    if let Some(drag_id) = drag_id {
                        if !ui.ctx().input(|i| i.pointer.primary_down()) {
                            if let (Some(target), Some(from)) = (state.category_drop_index, from) {
                                let mut order: Vec<i64> =
                                    categories.iter().map(|c| c.id).collect();
                                if from < order.len() {
                                    order.remove(from);
                                    // target 已经是「移除后」的最终位置索引（见上面的判定）
                                    let insert_at = target.min(order.len());
                                    order.insert(insert_at, drag_id);
                                    reorder_request = Some(order);
                                }
                            }
                            state.category_drag = None;
                            state.category_drop_index = None;
                            state.category_grab_offset = 0.0;
                        }
                    }
                });
        }

        ui.add_space(theme::SPACE_MD);

        // 新建分类
        if ui
            .add(egui::Button::new("＋ 新建分类").min_size(egui::vec2(ui.available_width(), 0.0)))
            .clicked()
        {
            state.category_input.clear();
            state.category_dialog = Some(CategoryDialog::Create);
        }

        // 右侧分隔线：按住左右拖动调整侧栏宽度。
        // 存的是「比例」而不是像素宽，所以窗口缩放时宽度会按比例一起变
        // （之前用 size_range 记住像素宽，窗口变窄被压小后拉回不会恢复）。
        let panel_rect = ui.max_rect();
        let handle = egui::Rect::from_min_max(
            egui::pos2(panel_rect.right() - 5.0, panel_rect.top()),
            egui::pos2(panel_rect.right(), panel_rect.bottom()),
        );
        let handle_resp = ui.interact(
            handle,
            egui::Id::unique("sidebar_resize_handle"),
            egui::Sense::drag(),
        );
        if handle_resp.hovered() || handle_resp.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        if handle_resp.dragged() {
            let new_w = (side_w + handle_resp.drag_delta().x).clamp(min_side, max_side);
            state.sidebar_ratio = (new_w / window_w).clamp(0.08, 0.6);
        }
    });

    reorder_request
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn category_offset_spring_gives_way_then_settles_without_overshoot() {
        let step = 34.0;
        let dt = 1.0 / 60.0;
        let mut s = Spring::new(0.0);
        let mut t = 0.0f32;
        // 让位途中：只朝 +step 单调靠近，不越过目标
        while t < 0.06 {
            assert!(s.step(step, dt, CATEGORY_SPRING));
            t += dt;
            assert!(s.value > 0.0 && s.value <= step + 1e-3);
        }
        // 目标中途反转（拖出去又拖回来）：保留当前值与速度，不瞬移
        let before = s.value;
        assert!(s.step(0.0, dt, CATEGORY_SPRING));
        assert!((s.value - before).abs() < 10.0, "jumped from {before} to {}", s.value);
        // 最终精确回到 0，且过程中不越过 0（临界阻尼不回弹）
        let mut min = f32::MAX;
        let mut guard = 0;
        while s.step(0.0, dt, CATEGORY_SPRING) {
            guard += 1;
            min = min.min(s.value);
            assert!(guard < 120);
        }
        assert_eq!(s.value, 0.0);
        assert_eq!(s.velocity, 0.0);
        assert!(min >= -1e-4);
    }

    #[test]
    fn category_offset_spring_reaches_its_slot_in_about_a_fifth_of_a_second() {
        let mut s = Spring::new(0.0);
        let dt = 1.0 / 60.0;
        let mut t = 0.0f32;
        while s.step(34.0, dt, CATEGORY_SPRING) {
            t += dt;
            assert!(t < 1.0);
        }
        assert_eq!(s.value, 34.0);
        assert!(t > 0.1 && t < 0.4, "settle took {t}s");
    }
}
