//! 主区表情包网格。
//!
//! - 虚拟滚动：`ScrollArea::show_rows`，只布局当前视口内的行，500+ 张不卡
//! - 缩略图：首次显示时从 `thumbs/` 解码并上传纹理，缓存复用
//! - 悬停动图：鼠标在 GIF / 动态 WebP 上停留一小会儿后逐帧解码播放，
//!   离开后恢复静态缩略图（逐帧纹理按需上传，不一次性占用大量显存）

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui;
use egui::{Color32, Rect, Sense};

use crate::core::db::Emoji;
use crate::core::file_manager;
use crate::ui::motion::{approach_progress, smoothstep, Spring, SpringParams, SpringPos};
use crate::ui::rename_dialog::RenameDialog;
use crate::ui::sidebar::DropTarget;
use crate::{theme, AppState};

/// 动图播放时的单帧纹理最长边（比缩略图稍大，悬停时更清晰）
const ANIM_MAX: u32 = 256;
/// 动图最多保留帧数；超过后隔帧抽稀（保持循环总时长）
const ANIM_MAX_FRAMES: usize = 72;
/// 悬停多久后开始播放（避免鼠标扫过时频繁解码大动图）
const HOVER_DELAY: f64 = 0.12;
/// 每帧最多加载几张新缩略图（避免一次性解码导致卡顿）
const TEXTURE_BUDGET: usize = 6;
/// 悬停时卡片放大比例（整卡等比放大，带过渡动画）
const HOVER_SCALE: f32 = 1.04;
/// 鼠标按住卡片时的轻微下压比例（松开后由回弹弹簧回到悬停比例）
const PRESS_SCALE: f32 = 0.98;
/// 悬停底色 / 描边 / 阴影 / 名称色的淡入淡出时长（秒）
const HOVER_FADE_IN: f32 = 0.14;
const HOVER_FADE_OUT: f32 = 0.12;
/// 拖起预览的弹簧放大目标（轻轻抬升一点）
const DRAG_LIFT_SCALE: f32 = 1.03;
const DRAG_LIFT_SPRING: SpringParams = SpringParams {
    omega: 34.0,
    zeta: 0.48,
    eps: 0.0005,
    speed_eps: 0.02,
};
/// 悬停进入：欠阻尼弹簧，约 1.050 的小幅过冲后回落到 1.04
const HOVER_IN: SpringParams = SpringParams {
    omega: 34.0,
    zeta: 0.40,
    eps: 0.0004,
    speed_eps: 0.02,
};
/// 悬停移开：临界阻尼，直接收回 1.0，不来回震
const HOVER_OUT: SpringParams = SpringParams {
    omega: 38.0,
    zeta: 1.0,
    eps: 0.0004,
    speed_eps: 0.02,
};
/// 排序让位 / 松手回位：临界阻尼、不回弹；像素阈值 0.25px / 2px/s，约 0.24s 停稳
const SORT_SPRING: SpringParams = SpringParams {
    omega: 40.0,
    zeta: 1.0,
    eps: 0.25,
    speed_eps: 2.0,
};
/// 落位迟滞：新格子要比当前格子的重叠面积多出这么多（占一格的面积）才换位。
/// 0.10 在格子交界处形成约 10px 的死区，避免来回翻。
const SORT_HYSTERESIS: f32 = 0.10;
/// 卡片阴影向滚动区裁剪范围外多画几像素（CentralPanel 自带 8px 内边距，够容纳描边阴影）
const CARD_SHADOW_BLEED: f32 = 8.0;
/// 勾选淡入 / 取消淡出时长（秒）
const SELECT_FADE_IN: f32 = 0.15;
const SELECT_FADE_OUT: f32 = 0.11;
/// 选中时整卡浅色底的最大 alpha（0..255）
const SELECT_TINT_ALPHA: f32 = 24.0;
/// 角标弹入：欠阻尼弹簧（峰值约 1.126 → 角标比例约 1.05 后回落 1.0）
const SELECT_POP_IN: SpringParams = SpringParams {
    omega: 38.0,
    zeta: 0.55,
    eps: 0.004,
    speed_eps: 0.05,
};
/// 角标收回：临界阻尼，不来回震
const SELECT_POP_OUT: SpringParams = SpringParams {
    omega: 44.0,
    zeta: 1.0,
    eps: 0.004,
    speed_eps: 0.05,
};
/// 框选预选：进框 / 出框的淡入淡出时长（秒）
const BOX_PREVIEW_IN: f32 = 0.10;
const BOX_PREVIEW_OUT: f32 = 0.08;
/// 预选「将选中」的底色 / 描边最大 alpha，比正式选中弱一档
const PREVIEW_TINT_ALPHA: f32 = 12.0;
const PREVIEW_BORDER_ALPHA: f32 = 150.0;
/// 框选松手后，新选中的卡片从预选强度接着淡入的起始进度（避免先消失再出现）
const SELECT_SEED_FROM_PREVIEW: f32 = 0.35;
/// 网格入场：单卡淡入 + 上移的时长（秒）
const ENTRY_DURATION: f32 = 0.20;
/// 相邻卡片的错开间隔（秒）
const ENTRY_STAGGER: f32 = 0.016;
/// 最多错开几个间隔（第 10 张起同一批启动；总时长约 0.128 + 0.20 = 0.328s）
const ENTRY_STAGGER_STEPS: usize = 8;
/// 入场起始的下移距离（px），随后上移回位
const ENTRY_RISE: f32 = 8.0;
/// 删除 / 移出后的 ghost 淡出时长（秒）与缩小的最大比例（结束时缩到 0.94）
const GHOST_FADE_SECS: f64 = 0.16;
const GHOST_SHRINK: f32 = 0.06;
/// 两次网格绘制间隔超过这个时间，就不再认为列表差异属于「刚才那一次同视图重排」
/// （比如从便签页面切回来 / 窗口在托盘里隐藏过）
const FLIP_MAX_GAP: f64 = 0.5;

/// 动图的一帧（已缩放到显示尺寸，RgbaImage 用 Arc 共享，避免复制）
struct AnimFrame {
    image: Arc<image::RgbaImage>,
    delay_ms: u64,
}

/// 后台线程解码完成的动图（不含纹理；纹理只能在 UI 线程创建）
struct DecodedAnim {
    frames: Vec<AnimFrame>,
    total_ms: u64,
}

/// 正在播放（或已解码待用）的动图
struct PlayingAnim {
    frames: Vec<AnimFrame>,
    total_ms: u64,
    started_at: f64,
    /// 当前帧序号与对应的已上传纹理（只在帧切换时上传，内存占用稳定）
    tex_idx: Option<usize>,
    tex: Option<egui::TextureHandle>,
}

impl PlayingAnim {
    /// 由后台解码结果构造（渲染起点从现在开始）
    fn from_decoded(decoded: DecodedAnim, now: f64) -> Self {
        Self {
            frames: decoded.frames,
            total_ms: decoded.total_ms,
            started_at: now,
            tex_idx: None,
            tex: None,
        }
    }

    /// 按时间取当前应显示的帧序号（循环播放）
    fn index_at(&self, now: f64) -> usize {
        if self.frames.is_empty() || self.total_ms == 0 {
            return 0;
        }
        let elapsed = ((now - self.started_at).max(0.0) * 1000.0) as u64 % self.total_ms;
        let mut acc = 0u64;
        for (i, frame) in self.frames.iter().enumerate() {
            acc += frame.delay_ms.max(10);
            if elapsed < acc {
                return i;
            }
        }
        self.frames.len() - 1
    }
}

/// 网格一帧里产生的用户动作
#[derive(Default)]
pub struct GridAction {
    /// 复制到剪贴板：左键单击，或拖动松手（落在空白 / 窗口外）。
    /// 带 emoji id：复制成功后更新「最近使用」时间。
    pub copy: Option<(i64, PathBuf)>,
    /// 右键「置顶 / 取消置顶」：(id, 是否置顶)
    pub pin: Option<(i64, bool)>,
    /// 右键「在文件夹中打开」：要在资源管理器里选中的文件
    pub reveal: Option<PathBuf>,
    /// 拖动卡片松手在侧栏分类行上：加入该分类 / 从当前分类移除（见 App 层）
    /// 批量拖动时是整组 id
    pub drop_move: Option<(Vec<i64>, DropTarget)>,
    /// 右键「从当前分类移除」：(ids, 当前分类 id)
    pub remove_from_category: Option<(Vec<i64>, i64)>,
    /// 历史视图里的「从历史移除」：只清 last_used_at，不删图片
    pub remove_from_history: Option<Vec<i64>>,
    /// 批量模式：单击切换勾选
    pub toggle_select: Option<i64>,
    /// 批量模式：框选松手时要勾选的 id
    /// 批量模式：拖动框选松手时要切换勾选状态的卡片 id（已选变取消、未选变选中）
    pub box_select: Option<Vec<i64>>,
    /// 排序模式：松手后把卡片（批量拖动时是整组）移到目标起始索引（最终位置语义）
    pub reorder: Option<(Vec<i64>, usize)>,
}

/// 单张卡片的勾选过渡状态（仅批量模式下使用）。
#[derive(Clone, Copy, Debug)]
struct SelectAnim {
    /// 0..1 线性进度（选中淡入约 0.15s，取消淡出约 0.11s；两端再过 smoothstep）
    fade: f32,
    /// 角标弹入 / 收回弹簧（0 隐藏 → 1 到位；进入可略微过冲，取消临界阻尼收回）
    pop: Spring,
}

impl SelectAnim {
    /// 首次见到这张卡时直接落在目标状态（滚动进入的已选卡不重播入场动画）
    fn settled(selected: bool) -> Self {
        let value = if selected { 1.0 } else { 0.0 };
        Self {
            fade: value,
            pop: Spring::new(value),
        }
    }
}

/// 网格布局几何（列数 + 格子尺寸）。窗口缩放 / 拖侧栏分隔线导致它变化时，
/// FLIP 直接落位（不把整屏位移当成重排）。
#[derive(Clone, Copy, PartialEq, Debug)]
struct GridGeometry {
    cols: usize,
    cell_w: f32,
    cell_h: f32,
}

/// 已消失卡片的淡出快照：只用于绘制，不是列表数据（不参与计数 / 搜索 / 命中）。
#[derive(Clone, Copy, Debug)]
struct Ghost {
    id: i64,
    /// 上一帧的布局矩形（卡片槽位，不是放大后的渲染矩形）
    rect: Rect,
    /// 开始淡出的时刻（egui 秒）
    born: f64,
}

/// 网格的纹理 / 动图缓存。放在 `AppState` 里跨帧复用。
#[derive(Default)]
pub struct GridCache {
    /// 缩略图图集（1000+ 张共用少量页纹理，避免每张一个纹理把显存撑爆）
    atlas: crate::ui::atlas::ThumbAtlas,
    /// emoji id -> 已解码的动图（保留最近悬停的那一个）
    anims: HashMap<i64, PlayingAnim>,
    /// 当前悬停的格子与开始时间
    hover_id: Option<i64>,
    hover_since: f64,
    /// 名称截断缓存：id -> (计算时的可用宽度, 原名称, 显示文本)。
    /// 带上原名称，改名后缓存自动失效，不会继续显示旧名字。
    name_cache: HashMap<i64, (f32, String, String)>,
    /// 后台动图解码：正在解码的 emoji id 与结果接收端
    anim_loading: Option<i64>,
    anim_rx: Option<std::sync::mpsc::Receiver<(i64, DecodedAnim)>>,
    /// 排序拖动 / 松手回位中卡片的渲染位置（id -> 位置弹簧，朝布局槽位收敛）
    sort_positions: HashMap<i64, SpringPos>,
    /// 排序拖动当前已提交的落位格（带迟滞；松手 / 取消时清掉）
    sort_drag_slot: Option<usize>,
    /// 悬停放大动画的弹簧状态（id -> 比例 + 速度，时基推进，向 HOVER_SCALE 或 1.0 过渡）
    hover_springs: HashMap<i64, Spring>,
    /// 悬停过渡进度（id -> 0..1）：驱动底色、描边、阴影、名称色，和缩放弹簧分开
    /// （排序模式不缩放，但仍保留悬停提示）
    hover_fades: HashMap<i64, f32>,
    /// 拖起预览的抬升弹簧（None = 当前没有拖动预览）
    drag_lift: Option<Spring>,
    /// 批量模式勾选过渡（id -> 淡入淡出进度 + 角标弹簧）
    select_anims: HashMap<i64, SelectAnim>,
    /// 框选拖动中的预选权重（id -> 0..1；只在框选期间有值）
    box_preview: HashMap<i64, f32>,
    /// 网格入场动画的触发时刻（egui 秒）；None = 不在入场中
    entry_start: Option<f64>,
    /// 上次看到的列表筛选（检测切分类 / 全部 / 未分类 / 历史；不认搜索词）
    last_view_scope: Option<crate::BrowseKey>,
    /// 上次已处理的导入入场代号
    last_entry_epoch: u64,
    /// FLIP：上一帧可见卡的布局矩形（id -> rect，供下一帧取旧中心播种）
    prev_rects: HashMap<i64, Rect>,
    /// 上一帧完整列表的 id 顺序（识别同视图内的重排 / 删除 / 新增）
    prev_ids: Vec<i64>,
    /// 上一帧的视图标识（筛选 + 搜索词）。不同就是换了视图，不播 FLIP / ghost
    prev_view_key: Option<(Option<crate::BrowseKey>, String)>,
    /// 上一帧网格绘制时刻（隔太久再画就不播重排）
    prev_layout_at: Option<f64>,
    /// 上一帧滚动偏移
    prev_scroll_y: Option<f32>,
    /// 上一帧布局几何
    prev_geom: Option<GridGeometry>,
    /// FLIP 同视图重排的渲染位置弹簧（id -> 位置，朝新槽位收敛；与排序拖动的 sort_positions 分开）
    flip_positions: HashMap<i64, SpringPos>,
    /// 删除 / 移出后的 ghost 淡出快照
    ghosts: Vec<Ghost>,
}

impl GridCache {
    /// 列表变化（切换分类/删除）后清理不再存在的缓存，避免内存无限增长。
    pub fn retain_visible(&mut self, emojis: &[Emoji]) {
        let ids: std::collections::HashSet<i64> = emojis.iter().map(|e| e.id).collect();
        self.anims.retain(|id, _| ids.contains(id));
        self.name_cache.retain(|id, _| ids.contains(id));
        self.sort_positions.retain(|id, _| ids.contains(id));
        self.hover_springs.retain(|id, _| ids.contains(id));
        self.hover_fades.retain(|id, _| ids.contains(id));
        self.select_anims.retain(|id, _| ids.contains(id));
        self.box_preview.retain(|id, _| ids.contains(id));
        self.flip_positions.retain(|id, _| ids.contains(id));
        if let Some(hover) = self.hover_id {
            if !ids.contains(&hover) {
                self.hover_id = None;
            }
        }
    }
}

/// 找出两帧可见卡里「两帧都在场、但槽位中心变了」的卡片，返回 `(id, 旧中心)`。
/// 用于给 FLIP 弹簧播种：新出现 / 已消失 / 位置没变的卡片都不需要新弹簧。
fn flip_seeds(
    prev: &[(i64, egui::Pos2)],
    cur: &[(i64, egui::Pos2)],
) -> Vec<(i64, egui::Pos2)> {
    let before: HashMap<i64, egui::Pos2> = prev.iter().copied().collect();
    cur.iter()
        .filter_map(|(id, now)| {
            before
                .get(id)
                .filter(|old| (**old - *now).length_sq() > 0.01)
                .map(|old| (*id, *old))
        })
        .collect()
}

/// 同一视图里从上一帧到这一帧消失、且上一帧在可见区里的卡片 `(id, 旧布局矩形)`。
fn vanished_visible(
    prev_ids: &[i64],
    prev_rects: &HashMap<i64, Rect>,
    cur: &HashSet<i64>,
) -> Vec<(i64, Rect)> {
    prev_ids
        .iter()
        .filter(|id| !cur.contains(id))
        .filter_map(|id| prev_rects.get(id).map(|rect| (*id, *rect)))
        .collect()
}

/// 网格入场运动：`elapsed` 为距触发时刻的秒数，`rank` 为当前可见区内的先后顺序（0 起）。
/// 返回 `(不透明度 0..1, 向下偏移像素)`：ease-out cubic，从下方 `ENTRY_RISE` 处上移回位，不过冲。
fn entry_motion(elapsed: f64, rank: usize) -> (f32, f32) {
    let delay = ENTRY_STAGGER as f64 * rank.min(ENTRY_STAGGER_STEPS) as f64;
    let t = ((elapsed - delay) / ENTRY_DURATION as f64).clamp(0.0, 1.0) as f32;
    let eased = 1.0 - (1.0 - t) * (1.0 - t) * (1.0 - t);
    (eased, (1.0 - eased) * ENTRY_RISE)
}

/// 给不透明颜色套一个 0..255 的透明度（egui 的 Color32 是预乘 alpha，统一走 unmultiplied 构造）。
fn with_alpha(c: Color32, alpha: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha.round().clamp(0.0, 255.0) as u8)
}

/// 主区网格。
///
/// 返回本帧产生的动作（复制 / 拖出），由 App 层执行系统调用。
pub fn show(ui: &mut egui::Ui, state: &mut AppState) -> GridAction {
    let p_owned = state.palette_display;
    let p = &p_owned;
    let radius = state.corner_radius.round().clamp(0.0, 24.0) as u8;
    let ctx = ui.ctx().clone();
    let now = ctx.input(|i| i.time);
    let dt = ctx.input(|i| i.stable_dt);
    // FLIP / ghost 用：本帧的视图标识与完整 id 顺序（此时 state.emojis 已是本帧数据）
    let view_key = (state.emojis_filter.clone(), state.emojis_keyword.clone());
    let cur_ids: Vec<i64> = state.emojis.iter().map(|e| e.id).collect();

    // ---- 网格入场触发：首次载入 / 切浏览位置 / 导入进新图 ----
    // 只认 emojis_filter（切分类、全部、未分类、历史时才变）和导入代号；
    // 搜索逐字变化不在这里（emojis_filter 不变）→ 不会每敲一个字重播入场。
    let view_filter = state.emojis_filter.clone();
    let entered_view = {
        let grid = &mut state.grid;
        let scope_changed =
            view_filter.is_some() && grid.last_view_scope.as_ref() != view_filter.as_ref();
        grid.last_view_scope = view_filter;
        let import_changed = grid.last_entry_epoch != state.grid_entry_epoch;
        grid.last_entry_epoch = state.grid_entry_epoch;
        scope_changed || import_changed
    };
    if entered_view && !state.emojis.is_empty() {
        state.grid.entry_start = Some(now);
    }

    // 只有「同一视图 + 连续绘制 + 不在入场动画里」时，列表 id 的差异才当作同视图重排 / 删除；
    // 切分类 / 搜索词变化 / 导入入场都不算（入场动画照旧播放）。
    let same_view = state.grid.entry_start.is_none()
        && state.grid.prev_view_key.as_ref() == Some(&view_key)
        && state.grid
            .prev_layout_at
            .is_some_and(|t| now - t <= FLIP_MAX_GAP);

    if state.emojis.is_empty() {
        state.grid.entry_start = None;
        state.grid.flip_positions.clear();
        state.grid.ghosts.clear();
        state.grid.prev_ids.clear();
        state.grid.prev_rects.clear();
        state.grid.prev_view_key = None;
        state.grid.prev_layout_at = None;
        state.grid.prev_scroll_y = None;
        state.grid.prev_geom = None;
        egui::CentralPanel::default()
            .frame(egui::Frame::central_panel(ui.style()).fill(p.canvas))
            .show(ui, |ui| empty_state(ui, p));
        return GridAction::default();
    }

    // ---- 同视图重排 / 删除检测（必须在 prev_* 被本帧覆盖之前）----
    let list_changed = same_view && state.grid.prev_ids != cur_ids;
    if !same_view {
        state.grid.ghosts.clear();
        state.grid.flip_positions.clear();
    } else {
        let cur_set: HashSet<i64> = cur_ids.iter().copied().collect();
        // 淡出到时长 / 该 id 又回来了（例如撤销恢复）就移除 ghost；ghost 不是数据，不影响列表与计数
        state
            .grid
            .ghosts
            .retain(|g| now - g.born < GHOST_FADE_SECS && !cur_set.contains(&g.id));
        if list_changed {
            for (id, rect) in vanished_visible(&state.grid.prev_ids, &state.grid.prev_rects, &cur_set)
            {
                state.grid.ghosts.push(Ghost {
                    id,
                    rect,
                    born: now,
                });
            }
        }
    }

    // 字段级拆分借用：列表/目录/开关只读，grid 与重命名输入需要可变
    let emojis: &[Emoji] = &state.emojis;
    let data_dir = &state.data_dir;
    let categories = &state.categories;
    let sidebar_targets = &state.sidebar_targets;
    let show_names = state.show_names;
    let scroll_speed = state.scroll_speed;
    let sort_mode = state.sort_mode;
    let batch_mode = state.batch_mode;
    let has_categories = !categories.is_empty();
    // 只在浏览具体分类时，右键菜单才提供「从当前分类移除」
    let browse_category: Option<i64> = match state.selected {
        crate::BrowseKey::Category(id) => Some(id),
        _ => None,
    };
    // 历史视图下「删除」的含义不同：只把图从历史里移除，不删图片
    let browse_is_history = matches!(state.selected, crate::BrowseKey::History);
    let grid = &mut state.grid;
    let rename_dialog = &mut state.rename_dialog;
    let delete_dialog = &mut state.delete_dialog;
    let move_dialog = &mut state.move_dialog;
    let drag = &mut state.drag;
    let sort_drag = &mut state.sort_drag;
    let sort_drag_group = &mut state.sort_drag_group;
    let batch_selected = &state.batch_selected;
    let box_start = &mut state.batch_box_start;
    let box_rect = &mut state.batch_box_rect;
    let grab_offset = &mut state.grid_grab_offset;

    egui::CentralPanel::default()
        .frame(egui::Frame::central_panel(ui.style()).fill(p.canvas))
        .show(ui, |ui| {
            // 拖放命中测试与跟随提示用（拖拽时指针可能已离开卡片）
            let pointer = ctx.pointer_interact_pos();

            // 行间距（show_rows 会把它算进行高）
            ui.spacing_mut().item_spacing.y = 10.0;

            // ---------------- 布局参数 ----------------
            // 预留滚动条宽度，避免最后一列被盖住
            let avail = (ui.available_width() - 12.0).max(120.0);
            let gap = 10.0;
            let min_cell = 108.0;
            let cols = (((avail + gap) / (min_cell + gap)).floor() as usize).max(1);
            let cell_w = ((avail - gap * cols.saturating_sub(1) as f32) / cols as f32)
                .min(168.0)
                .max(min_cell.min(avail));
            let img_side = cell_w - 12.0;
            // 显示名称时多留一行；关闭后卡片收紧（只影响显示）
            let cell_h = if show_names {
                img_side + 30.0
            } else {
                img_side + 12.0
            };
            let rows = emojis.len().div_ceil(cols);
            let used_w = cell_w * cols as f32 + gap * cols.saturating_sub(1) as f32;
            let left_pad = ((avail - used_w) / 2.0).max(0.0);

            // ---------------- 1) 虚拟滚动布局：只算可见行 ----------------
            let mut cells: Vec<(Rect, egui::Response, usize, &Emoji)> = Vec::new();
            let mut content_clip: Option<Rect> = None;
            // 动作容器提前定义：批量框选在滚动闭包里就能写入
            let mut action = GridAction::default();
            // 本帧可见行范围与内容原点（闭包内记录，闭包外卡片拖动框选时用）
            let mut box_geometry: Option<(egui::Pos2, std::ops::Range<usize>)> = None;

            let scroll_out = egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                // 滚轮灵敏度可在设置里调（默认比 egui 原生快一点）
                .wheel_scroll_multiplier(egui::vec2(1.0, scroll_speed))
                // 滚动条始终占位可见：窄窗口下不会被卡片盖住，也不因出现/消失抖动列数
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                .show_rows(ui, cell_h, rows, |ui, range| {
                    content_clip = Some(ui.clip_rect());
                    // 保存本帧可见行范围与内容原点：闭包外的卡片交互（从图片上拖动框选）也要用
                    box_geometry = Some((ui.min_rect().min, range.clone()));

                    // 批量模式：先注册整片可视区域的拖动区域（卡片后注册在其上层）
                    if batch_mode {
                        // 覆盖整个可见滚动区域，图片之外的空白也能拉框
                        let bg_rect = ui.clip_rect();
                        let bg = ui.interact(
                            bg_rect,
                            egui::Id::unique("grid_batch_bg"),
                            Sense::click_and_drag(),
                        );
                        if bg.drag_started() {
                            *box_start = pointer;
                            *box_rect = None;
                        }
                        if bg.dragged() {
                            if let (Some(start), Some(pos)) = (*box_start, pointer) {
                                *box_rect = Some(Rect::from_two_pos(start, pos));
                            }
                        }
                        if bg.drag_stopped() {
                            if let Some(rect) = box_rect.take() {
                                // 框选 = 切换：框到的卡片已选则取消、未选则选中；框外不动
                                action.box_select = Some(box_ids(
                                    rect,
                                    ui.min_rect().min,
                                    &range,
                                    cols,
                                    left_pad,
                                    cell_w,
                                    cell_h,
                                    gap,
                                    emojis,
                                ));
                            }
                            *box_start = None;
                        }
                    }

                    for row in range.clone() {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            ui.add_space(left_pad);
                            for col in 0..cols {
                                let idx = row * cols + col;
                                if idx >= emojis.len() {
                                    break;
                                }
                                let (rect, resp) = ui.allocate_exact_size(
                                    egui::vec2(cell_w, cell_h),
                                    Sense::click_and_drag(),
                                );
                                // 记录全局下标 idx：滚动后排序/让位都按它在整个列表里的位置算
                                cells.push((rect, resp, idx, &emojis[idx]));
                            }
                        });
                    }
                });
            let scroll_y = scroll_out.state.clamped_offset().y;

            // ---------------- 2) hover 判定（同一时刻只有一个格子） ----------------
            let mut hovered: Option<&Emoji> = None;
            for (_, resp, _, e) in &cells {
                if resp.hovered() {
                    hovered = Some(*e);
                }
            }
            match hovered {
                Some(e) => {
                    if grid.hover_id != Some(e.id) {
                        grid.hover_id = Some(e.id);
                        grid.hover_since = now;
                    }
                }
                None => grid.hover_id = None,
            }

            // 悬停的是动图时，即使还没到播放延迟也要继续出帧，否则鼠标静止后
            // egui 不再重绘，动画永远不会启动。
            let hovered_animated = hovered
                .map(|e| file_manager::is_animated(&e.file_ext))
                .unwrap_or(false);

            // ---------------- 3) 悬停动图：后台解码，解码完才开始播放 ----------------
            let mut playing: Option<i64> = None;

            // 先收后台解码结果（解码在 worker 线程，UI 不卡）
            if let Some(rx) = grid.anim_rx.take() {
                match rx.try_recv() {
                    Ok((id, decoded)) => {
                        grid.anims
                            .insert(id, PlayingAnim::from_decoded(decoded, now));
                        if grid.anim_loading == Some(id) {
                            grid.anim_loading = None;
                        }
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => {
                        grid.anim_rx = Some(rx);
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        grid.anim_loading = None;
                    }
                }
            }

            if let Some(e) = hovered {
                if file_manager::is_animated(&e.file_ext) && now - grid.hover_since >= HOVER_DELAY {
                    // 只保留当前这一张动图，避免同时解码多个大文件
                    grid.anims.retain(|id, _| *id == e.id);
                    if !grid.anims.contains_key(&e.id) && grid.anim_loading != Some(e.id) {
                        // 后台线程解码，回主线程后再建纹理（悬停/拖动都不再阻塞）
                        let path = data_dir.join(&e.file_path);
                        let ext = e.file_ext.clone();
                        let id = e.id;
                        let (tx, rx) = std::sync::mpsc::channel();
                        std::thread::spawn(move || {
                            if let Some(decoded) = decode_animation(&path, &ext) {
                                let _ = tx.send((id, decoded));
                            }
                        });
                        grid.anim_rx = Some(rx);
                        grid.anim_loading = Some(id);
                    }
                    if let Some(anim) = grid.anims.get_mut(&e.id) {
                        let idx = anim.index_at(now);
                        if anim.tex_idx != Some(idx) {
                            let frame = &anim.frames[idx].image;
                            let color = color_image(frame);
                            // 复用同一张纹理更新帧，避免每帧新建纹理把显存撑爆
                            match &mut anim.tex {
                                Some(tex) => tex.set(color, egui::TextureOptions::LINEAR),
                                None => {
                                    anim.tex = Some(ctx.load_texture(
                                        format!("emoji-anim-frame-{}", e.id),
                                        color,
                                        egui::TextureOptions::LINEAR,
                                    ))
                                }
                            }
                            anim.tex_idx = Some(idx);
                        }
                        playing = Some(e.id);
                    }
                }
            }

            // ---------------- 4) 绘制（用滚动区域的 clip 裁剪，避免画到视口外） ----------------
            let base_painter = ui.painter().clone();
            let painter = if let Some(clip) = content_clip {
                base_painter.with_clip_rect(clip)
            } else {
                base_painter
            };
            // 阴影单独用略微放宽的裁剪：滚动区会裁掉卡片外缘的柔和阴影，
            // 而 CentralPanel 的 8px 内边距正好是留给它的空间（不会压到顶栏 / 侧栏）。
            let shadow_painter = match content_clip {
                Some(clip) => ui.painter().with_clip_rect(clip.expand(CARD_SHADOW_BLEED)),
                None => ui.painter().clone(),
            };

            let mut budget = TEXTURE_BUDGET;
            let mut pending_thumb = false;
            // 悬停放大动画是否还在过渡中（需要继续重绘）
            let mut hover_animating = false;
            // 勾选过渡 / 框选预选是否还在动（需要继续重绘）
            let mut select_animating = false;
            let mut preview_animating = false;
            // FLIP 重排 / ghost 淡出是否还在动（需要继续重绘）
            let mut flip_animating = false;

            // 拖拽命中 / 平滑让位用的卡片布局快照（下面的循环会消费 cells）
            let cell_layout: Vec<(usize, Rect)> = cells
                .iter()
                .map(|(rect, _, idx, _)| (*idx, *rect))
                .collect();
            let geometry = GridGeometry {
                cols,
                cell_w,
                cell_h,
            };
            let geometry_changed = grid.prev_geom.as_ref() != Some(&geometry);
            let scroll_moved = grid
                .prev_scroll_y
                .is_some_and(|prev| (prev - scroll_y).abs() > 0.5);

            // 入场动画过期就清掉：所有卡片都已到位，不再逐卡计算、也不再续帧。
            // 用触发时刻统一计时，所以入场结束后才滚进视野的卡片直接是最终状态，不会重播。
            let entry_total =
                ENTRY_DURATION as f64 + ENTRY_STAGGER as f64 * ENTRY_STAGGER_STEPS as f64;
            if let Some(start) = grid.entry_start {
                if now - start >= entry_total {
                    grid.entry_start = None;
                }
            }
            let entry_start = grid.entry_start;
            let entry_animating = entry_start.is_some();
            // 入场错开顺序以「当前可见区第一张」为 0（虚拟滚动滚到中间时也按屏内顺序错开）
            let first_visible_idx = cell_layout.first().map(|(index, _)| *index).unwrap_or(0);

            // ---------------- 3.6) 排序拖动：计算平滑让位位置 ----------------
            if sort_mode {
                if let (Some(drag_id), Some(pos)) = (*sort_drag, pointer) {
                    // 拖动开始时用当前布局初始化每张卡片的渲染位置（速度 0）
                    if grid.sort_positions.is_empty() {
                        for (index, rect) in &cell_layout {
                            if let Some(emoji) = emojis.get(*index) {
                                grid.sort_positions
                                    .insert(emoji.id, SpringPos::new(rect.center()));
                            }
                        }
                    }
                    let cell_size = cell_layout
                        .first()
                        .map(|(_, r)| r.size())
                        .unwrap_or(egui::vec2(120.0, 120.0));
                    // 目标顺序：按「锚点卡片的边框」判定——取与卡片矩形重叠面积最大的格子；
                    // 交界处带迟滞（见 sort_target_index_hysteretic），避免目标在两格之间来回翻。
                    // 批量拖动时整组按同样规则插到目标位置，组内相对顺序保持不变。
                    let drag_rect = Rect::from_center_size(pos - *grab_offset, cell_size);
                    let group: Vec<i64> = if sort_drag_group.is_empty() {
                        vec![drag_id]
                    } else {
                        sort_drag_group.clone()
                    };
                    let target_slot = sort_target_index_hysteretic(
                        &cell_layout,
                        drag_rect,
                        emojis.len(),
                        grid.sort_drag_slot,
                        SORT_HYSTERESIS,
                    );
                    grid.sort_drag_slot = Some(target_slot);
                    if let Some((order, _start)) =
                        group_preview_order(emojis, drag_id, &group, target_slot)
                    {
                        // 其他卡片用临界阻尼弹簧滑向新格子（目标中途改变时保留速度继续）
                        for (new_index, id) in order.iter().enumerate() {
                            if group.contains(id) {
                                continue;
                            }
                            if let Some((_, target_rect)) =
                                cell_layout.iter().find(|(index, _)| *index == new_index)
                            {
                                let goal = target_rect.center();
                                let spring = grid
                                    .sort_positions
                                    .entry(*id)
                                    .or_insert_with(|| SpringPos::new(goal));
                                spring.step(goal, dt, SORT_SPRING);
                            }
                        }
                        // 拖动组整体跟随鼠标（保持抓取点），组内各卡片保持预览槽位里的相对位置
                        let anchor_center = pos - *grab_offset;
                        let anchor_slot = cell_layout
                            .iter()
                            .find(|(index, _)| order.get(*index).copied() == Some(drag_id))
                            .map(|(_, r)| r.center());
                        if let Some(anchor_slot) = anchor_slot {
                            for id in &order {
                                if !group.contains(id) {
                                    continue;
                                }
                                if let Some((_, slot_rect)) = cell_layout
                                    .iter()
                                    .find(|(index, _)| order.get(*index).copied() == Some(*id))
                                {
                                    let center = anchor_center + (slot_rect.center() - anchor_slot);
                                    grid.sort_positions.insert(*id, SpringPos::new(center));
                                }
                            }
                        } else if let Some(entry) = grid.sort_positions.get_mut(&drag_id) {
                            *entry = SpringPos::new(anchor_center);
                        }
                    }
                    ctx.request_repaint();
                } else if sort_drag.is_none() && !grid.sort_positions.is_empty() {
                    // 松手后的回位：包括刚被拖的卡片在内，全部朝当前布局的槽位收敛。
                    // 顺序变更会先重载布局，所以这里的 rect 已是新顺序下的最终槽位。
                    let mut all_settled = true;
                    for (index, rect) in &cell_layout {
                        let Some(emoji) = emojis.get(*index) else {
                            continue;
                        };
                        if let Some(spring) = grid.sort_positions.get_mut(&emoji.id) {
                            if spring.step(rect.center(), dt, SORT_SPRING) {
                                all_settled = false;
                            }
                        }
                    }
                    if all_settled {
                        grid.sort_positions.clear();
                    } else {
                        ctx.request_repaint();
                    }
                }
            } else {
                grid.sort_positions.clear();
                grid.sort_drag_slot = None;
            }

            // ---------------- 3.7) FLIP：同视图重排 / 删除后的卡片收拢 ----------------
            // 置顶、历史里复制、撤销等 reload 后 id 顺序 / 集合变了但视图没变：
            // 仍可见的卡片从上一帧的槽位出发，用同一套临界阻尼弹簧滑向新槽位（约 0.24s）。
            // 切分类 / 改搜索词 / 导入入场 / 排序模式 / 拖动 / 框选 / 滚动 / 缩窗 都不播。
            let allow_flip = !sort_mode
                && same_view
                && !entry_animating
                && !geometry_changed
                && !scroll_moved
                && drag.is_none()
                && sort_drag.is_none()
                && box_rect.is_none();
            if !allow_flip {
                grid.flip_positions.clear();
            }
            if allow_flip {
                if list_changed {
                    let cur_centers: Vec<(i64, egui::Pos2)> = cell_layout
                        .iter()
                        .filter_map(|(idx, rect)| {
                            emojis.get(*idx).map(|e| (e.id, rect.center()))
                        })
                        .collect();
                    let prev_centers: Vec<(i64, egui::Pos2)> = cur_centers
                        .iter()
                        .filter_map(|(id, _)| {
                            grid.prev_rects
                                .get(id)
                                .map(|old| (*id, old.center()))
                        })
                        .collect();
                    for (id, old_center) in flip_seeds(&prev_centers, &cur_centers) {
                        grid.flip_positions
                            .entry(id)
                            .or_insert_with(|| SpringPos::new(old_center));
                    }
                }
                if !grid.flip_positions.is_empty() {
                    let mut all_settled = true;
                    for (idx, rect) in &cell_layout {
                        let Some(emoji) = emojis.get(*idx) else {
                            continue;
                        };
                        if let Some(spring) = grid.flip_positions.get_mut(&emoji.id) {
                            if spring.step(rect.center(), dt, SORT_SPRING) {
                                all_settled = false;
                            }
                        }
                    }
                    // 滚出视野的卡直接落最终位（留在表里会成为永远不收敛的孤儿弹簧）
                    let visible_ids: HashSet<i64> = cell_layout
                        .iter()
                        .filter_map(|(idx, _)| emojis.get(*idx).map(|e| e.id))
                        .collect();
                    grid.flip_positions
                        .retain(|id, _| visible_ids.contains(id));
                    if all_settled || grid.flip_positions.is_empty() {
                        grid.flip_positions.clear();
                    } else {
                        flip_animating = true;
                    }
                }
            }

            // 排序拖动卡片与悬停卡片放到最后绘制，保证它们在图层最上方
            if let Some(drag_id) = *sort_drag {
                let group: Vec<i64> = if sort_drag_group.is_empty() {
                    vec![drag_id]
                } else {
                    sort_drag_group.clone()
                };
                let mut moved = Vec::new();
                let mut i = 0;
                while i < cells.len() {
                    if group.contains(&cells[i].3.id) {
                        moved.push(cells.remove(i));
                    } else {
                        i += 1;
                    }
                }
                cells.extend(moved);
            }
            if !sort_mode {
                if let Some(hover_id) = grid.hover_id {
                    if let Some(pos) = cells.iter().position(|(_, _, _, e)| e.id == hover_id) {
                        let item = cells.remove(pos);
                        cells.push(item);
                    }
                }
            }

            // 退出批量模式就丢掉勾选 / 预选过渡状态（勾选集合本身由顶栏清空），下次进来从头开始。
            if !batch_mode {
                grid.select_anims.clear();
                grid.box_preview.clear();
            }
            // 本帧框选矩形的快照：同一帧内每张卡用同一份；松手当帧仍按「拖动中」绘制一次，
            // 下一帧才切到正式的勾选结果。框选结束后预选权重直接清掉（正式过渡接管）。
            let box_snapshot = if batch_mode { *box_rect } else { None };
            if box_snapshot.is_none() {
                grid.box_preview.clear();
            }

            for (rect, resp, idx, e) in cells {
                if sort_mode {
                    // 排序模式：拖动换位；松手落在侧栏分类行上 = 加入该分类
                    // （把分类拖动放在排序模式里，普通模式的拖动留给「拖出/复制」）
                    if resp.drag_started() {
                        *sort_drag = Some(e.id);
                        grid.sort_drag_slot = None;
                        // 记住按下点相对卡片中心的偏移，拖动时卡片跟随抓取点（不跳）
                        *grab_offset = pointer.unwrap_or(rect.center()) - rect.center();
                        // 批量 + 排序同时开启：按住已选中的卡片拖 = 拖动所有已选（同置顶区域、
                        // 保持视图顺序）；拖未选中的卡片 = 只拖这一张；排序单独开启时也只拖这一张。
                        let group: Vec<i64> = if batch_mode
                            && batch_selected.contains(&e.id)
                            && batch_selected.len() > 1
                        {
                            emojis
                                .iter()
                                .filter(|item| {
                                    item.is_pinned == e.is_pinned
                                        && batch_selected.contains(&item.id)
                                })
                                .map(|item| item.id)
                                .collect()
                        } else {
                            vec![e.id]
                        };
                        *sort_drag_group = group;
                    }
                    if resp.drag_stopped() {
                        if let Some(id) = sort_drag.take() {
                            let group = if sort_drag_group.is_empty() {
                                vec![id]
                            } else {
                                std::mem::take(sort_drag_group)
                            };
                            // 用拖动中已提交的落位（带迟滞），保证松手结果与屏幕上的预览一致。
                            // 不在这里清空 sort_positions：留给下面的回位动画把卡片滑到最终槽位。
                            let committed = grid.sort_drag_slot.take();
                            if let Some(target) =
                                pointer.and_then(|pos| hit_drop_target(sidebar_targets, pos))
                            {
                                action.drop_move = Some((group, target));
                            } else if let Some(pos) = pointer {
                                let target_slot = committed.unwrap_or_else(|| {
                                    let cell_size = cell_layout
                                        .first()
                                        .map(|(_, r)| r.size())
                                        .unwrap_or(egui::vec2(120.0, 120.0));
                                    let drag_rect =
                                        Rect::from_center_size(pos - *grab_offset, cell_size);
                                    sort_target_index(&cell_layout, drag_rect, emojis.len())
                                });
                                if let Some((_, start)) =
                                    group_preview_order(emojis, id, &group, target_slot)
                                {
                                    action.reorder = Some((group, start));
                                }
                            }
                        }
                    }
                    // 批量 + 排序同时开启时：单击仍 = 勾选 / 取消勾选
                    if batch_mode && resp.clicked() {
                        action.toggle_select = Some(e.id);
                    }
                } else if batch_mode {
                    // 批量模式：整卡单击 = 勾选 / 取消勾选，不复制；
                    // 从图片上开始拖动也能框选（与空白处共用 compute_box）
                    if resp.clicked() {
                        action.toggle_select = Some(e.id);
                    }
                    if resp.drag_started() {
                        *box_start = pointer;
                        *box_rect = None;
                    }
                    if resp.dragged() {
                        if let (Some(start), Some(pos)) = (*box_start, pointer) {
                            *box_rect = Some(Rect::from_two_pos(start, pos));
                        }
                    }
                    if resp.drag_stopped() {
                        if let Some(rect) = box_rect.take() {
                            if let Some((origin, range)) = &box_geometry {
                                action.box_select = Some(box_ids(
                                    rect, *origin, range, cols, left_pad, cell_w, cell_h, gap,
                                    emojis,
                                ));
                            }
                        }
                        *box_start = None;
                    }
                } else {
                    // 按住拖动：先在窗口内用 egui 做反馈（分类行高亮 + 半透明预览），
                    // 指针离开窗口后才启动原生拖出（见本函数末尾），
                    // 这样窗口内拖动不再被 DoDragDrop 冻住界面。
                    if resp.drag_started() {
                        let path = data_dir.join(&e.file_path);
                        *drag = Some(crate::DragState { id: e.id, path });
                        *grab_offset = pointer.unwrap_or(rect.center()) - rect.center();
                    }
                    // 普通模式拖动：松手落在侧栏分类行 = 加入该分类（或从当前分类移出）；
                    // 落在别处 = 复制到剪贴板
                    if resp.drag_stopped() {
                        if let Some(dragged) = drag.take() {
                            if let Some(target) =
                                pointer.and_then(|pos| hit_drop_target(sidebar_targets, pos))
                            {
                                action.drop_move = Some((vec![dragged.id], target));
                            } else {
                                action.copy = Some((dragged.id, dragged.path));
                            }
                        }
                    }
                    // 左键单击：复制到剪贴板（拖动释放不会产生 clicked）
                    if resp.clicked() {
                        action.copy = Some((e.id, data_dir.join(&e.file_path)));
                    }
                }

                // 被拖动的卡片不在这里画：改由末尾的 Tooltip 层绘制，
                // 这样拖到侧栏分类行上方时缩略图仍浮在最上层，不会被分类栏/提示压住。
                // 普通拖动：卡片由 Tooltip 层跟随指针绘制，这里跳过；
                // 排序拖动：卡片按槽位（sort_positions）正常绘制，这里不跳过。
                let is_dragged = drag.as_ref().map(|d| d.id) == Some(e.id);
                if is_dragged {
                    continue;
                }

                let hovered_this = grid.hover_id == Some(e.id);
                let pressed_this = !sort_mode && resp.is_pointer_button_down_on();

                // 排序拖动中用 sort_positions；普通模式的同视图重排用 flip_positions
                // （交互命中仍绑定原布局的 rect，不随动画浮动）
                let base_rect = if sort_mode {
                    grid.sort_positions
                        .get(&e.id)
                        .map(|spring| Rect::from_center_size(spring.value(), rect.size()))
                        .unwrap_or(rect)
                } else {
                    grid.flip_positions
                        .get(&e.id)
                        .map(|spring| Rect::from_center_size(spring.value(), rect.size()))
                        .unwrap_or(rect)
                };

                // 悬停放大 / 按压回弹：时基弹簧，进入轻微过冲后回落，移开临界阻尼收回
                // （排序拖动时不缩放；按住时先压到 0.98，松开后弹回悬停比例）
                let target_scale = if sort_mode {
                    1.0
                } else if pressed_this {
                    PRESS_SCALE
                } else if hovered_this {
                    HOVER_SCALE
                } else {
                    1.0
                };
                let scale_now = {
                    let spring = grid
                        .hover_springs
                        .entry(e.id)
                        .or_insert_with(|| Spring::new(1.0));
                    let params = if target_scale > 1.0 { HOVER_IN } else { HOVER_OUT };
                    if spring.step(target_scale, dt, params) {
                        hover_animating = true;
                    }
                    spring.value
                };
                // 悬停色 / 描边 / 阴影 / 名称文字色的过渡进度（和缩放弹簧分开）
                let hover_k = {
                    let fade = grid.hover_fades.entry(e.id).or_insert(0.0);
                    let target = if hovered_this { 1.0 } else { 0.0 };
                    let dur = if target > 0.5 {
                        HOVER_FADE_IN
                    } else {
                        HOVER_FADE_OUT
                    };
                    if approach_progress(fade, target, dt, dur) {
                        hover_animating = true;
                    }
                    smoothstep(*fade)
                };
                // 网格入场：按可见区内的先后顺序错开，淡入 + 从下方 8px 处上移回位（ease-out）。
                let (entry_alpha, entry_dy) = match entry_start {
                    Some(start) => {
                        entry_motion(now - start, idx.saturating_sub(first_visible_idx))
                    }
                    None => (1.0, 0.0),
                };
                let render_rect = Rect::from_center_size(
                    base_rect.center() + egui::vec2(0.0, entry_dy),
                    base_rect.size() * scale_now,
                );
                // 这张卡本帧的画笔：入场时整体降不透明度（底色 / 图片 / 名称 / 描边 / 勾选角标一起淡入）。
                // 只在本张卡的绘制区间内遮蔽外层的 painter，循环后的选框 / 拖动预览不受影响。
                let mut card_painter = painter.clone();
                card_painter.set_opacity(entry_alpha);
                let painter = card_painter;

                // 卡片背景：悬停时混入一点强调色（随 hover_k 渐入渐出）
                let bg = if hover_k > 0.0 {
                    theme::blend(p.card_bg, p.accent, p.card_hover_tint * hover_k)
                } else {
                    p.card_bg
                };
                // 浅色层次：先画阴影再画卡片；深色 / 樱花的 token 是 Shadow::NONE，
                // 不产生任何绘制（与之前完全一致）。只给完整落在可视区内的卡片画，
                // 避免滚动时半个卡片的阴影从滚动区上方漏出来。
                let shadow = theme::mix_shadow(p.card_shadow, p.card_shadow_hover, hover_k);
                if shadow.color.a() > 0
                    && content_clip.map_or(true, |clip| clip.contains_rect(base_rect))
                {
                    // 阴影也跟随入场淡入（阴影用的是放宽裁剪的独立画笔）
                    let mut sp = shadow_painter.clone();
                    sp.multiply_opacity(entry_alpha);
                    sp.add(shadow.as_shape(render_rect, radius));
                }
                painter.rect_filled(render_rect, radius, bg);
                // 常驻 / 悬停描边（只描 1px，选中时的 2px 强调色描边仍由下面覆盖）
                let border = theme::mix_color(p.card_border, p.card_border_hover, hover_k);
                if border.a() > 0 {
                    painter.rect_stroke(
                        render_rect,
                        radius,
                        egui::Stroke::new(1.0, border),
                        egui::StrokeKind::Inside,
                    );
                }

                // 图片区域（卡片内留 6px 边距，下方留名称行；随放大比例一起缩放）
                let img_margin = 6.0 * scale_now;
                let img_rect = Rect::from_min_size(
                    render_rect.min + egui::vec2(img_margin, img_margin),
                    egui::vec2(img_side * scale_now, img_side * scale_now),
                );

                // 优先画动图当前帧，否则画静态缩略图
                let mut drawn = false;
                if playing == Some(e.id) {
                    if let Some(anim) = grid.anims.get(&e.id) {
                        if let Some(tex) = &anim.tex {
                            draw_fit(&painter, img_rect, tex);
                            drawn = true;
                        }
                    }
                }
                if !drawn {
                    let rel = e.thumb_path.as_deref().unwrap_or(&e.file_path);
                    let known = grid.atlas.has(e.id);
                    if !known && budget == 0 {
                        pending_thumb = true;
                    } else {
                        if !known {
                            budget -= 1;
                        }
                        if let Some(thumb) = grid.atlas.get(&ctx, e.id, &data_dir.join(rel)) {
                            draw_thumb(&painter, img_rect, &thumb, Color32::WHITE);
                        }
                    }
                }

                // 名称（可在设置里关闭；只影响显示，搜索/重命名照常）
                if show_names {
                    let name =
                        display_name(&mut grid.name_cache, &painter, e.id, &e.name, cell_w - 12.0);
                    painter.text(
                        egui::pos2(render_rect.center().x, img_rect.bottom() + 3.0 * scale_now),
                        egui::Align2::CENTER_TOP,
                        name,
                        egui::FontId::proportional(12.0 * scale_now),
                        theme::mix_color(p.text_secondary, p.text_primary, hover_k),
                    );
                }

                // 置顶标记（右上角小圆点）
                if e.is_pinned {
                    painter.circle_filled(
                        egui::pos2(render_rect.right() - 10.0, render_rect.top() + 10.0),
                        3.0 * scale_now,
                        p.pin,
                    );
                }

                // 批量模式下右键：若该卡片在选中集合中，菜单作用于所有选中项
                let batch_scope: Option<Vec<i64>> =
                    if batch_mode && batch_selected.contains(&e.id) && batch_selected.len() > 1 {
                        Some(batch_selected.iter().copied().collect())
                    } else {
                        None
                    };

                // 右键菜单：置顶 / 重命名 / 添加到分类 / 从当前分类移除 / 在文件夹中打开 / 删除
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

                    // 置顶 / 取消置顶（置顶的排在列表最前）
                    if ui
                        .button(if e.is_pinned {
                            "取消置顶"
                        } else {
                            "置顶"
                        })
                        .clicked()
                    {
                        action.pin = Some((e.id, !e.is_pinned));
                        ui.close();
                    }

                    let rename_label = match &batch_scope {
                        Some(ids) => format!("批量重命名（{} 张）…", ids.len()),
                        None => "重命名".to_owned(),
                    };
                    if ui.button(rename_label).clicked() {
                        // 批量模式下右键已选多张：一次打开所有选中项（按当前视图顺序）；
                        // 否则只重命名这一张。原名称只作为输入框占位渲染。
                        let items: Vec<(i64, String)> = match &batch_scope {
                            Some(ids) => emojis
                                .iter()
                                .filter(|item| ids.contains(&item.id))
                                .map(|item| (item.id, item.name.clone()))
                                .collect(),
                            None => vec![(e.id, e.name.clone())],
                        };
                        *rename_dialog = Some(RenameDialog::from_items(items));
                        ui.close();
                    }

                    // 没有分类时禁用（只能在「未分类」里点，没有意义）
                    if ui
                        .add_enabled(has_categories, egui::Button::new("添加到分类…"))
                        .clicked()
                    {
                        *move_dialog = Some(match &batch_scope {
                            Some(ids) => crate::ui::move_dialog::MoveDialog::new(
                                ids.clone(),
                                format!("选中的 {} 张", ids.len()),
                                emojis,
                            ),
                            None => crate::ui::move_dialog::MoveDialog::new(
                                vec![e.id],
                                e.name.clone(),
                                emojis,
                            ),
                        });
                        ui.close();
                    }

                    // 只在浏览具体分类时出现：把这张（或这批）从当前分类移出，其他分类保留
                    if let Some(category_id) = browse_category {
                        if ui
                            .add_enabled(
                                e.in_category(category_id),
                                egui::Button::new("从当前分类移除"),
                            )
                            .clicked()
                        {
                            action.remove_from_category = Some((
                                batch_scope
                                    .clone()
                                    .unwrap_or_else(|| vec![e.id]),
                                category_id,
                            ));
                            ui.close();
                        }
                    }

                    if ui.button("在文件夹中打开").clicked() {
                        action.reveal = Some(data_dir.join(&e.file_path));
                        ui.close();
                    }

                    ui.separator();

                    if browse_is_history {
                        // 历史视图：只把这张（或这批）从历史记录里移除，图片本身保留
                        if ui.button("从历史移除").clicked() {
                            action.remove_from_history = Some(match &batch_scope {
                                Some(ids) => ids.clone(),
                                None => vec![e.id],
                            });
                            ui.close();
                        }
                    } else if ui
                        .button(egui::RichText::new("删除").color(p.danger))
                        .clicked()
                    {
                        *delete_dialog = Some(match &batch_scope {
                            Some(ids) => crate::ui::delete_dialog::DeleteDialog {
                                ids: ids.clone(),
                                name: format!("选中的 {} 张", ids.len()),
                            },
                            None => crate::ui::delete_dialog::DeleteDialog {
                                ids: vec![e.id],
                                name: e.name.clone(),
                            },
                        });
                        ui.close();
                    }
                });

                // 正在被拖动的卡片整块压暗，表示已经「拿起」
                if drag.as_ref().map(|d| d.id) == Some(e.id) || sort_drag_group.contains(&e.id) {
                    painter.rect_filled(render_rect, radius, egui::Color32::from_black_alpha(70));
                }

                // 批量模式：勾选过渡（描边 / 浅色底淡入淡出 + 角标弹入）+ 框选拖动中的预选态
                if batch_mode {
                    let selected = batch_selected.contains(&e.id);
                    let anim = grid
                        .select_anims
                        .entry(e.id)
                        .or_insert_with(|| SelectAnim::settled(selected));
                    let target = if selected { 1.0 } else { 0.0 };
                    let fade_time = if selected {
                        SELECT_FADE_IN
                    } else {
                        SELECT_FADE_OUT
                    };
                    if approach_progress(&mut anim.fade, target, dt, fade_time) {
                        select_animating = true;
                    }
                    let pop_params = if selected {
                        SELECT_POP_IN
                    } else {
                        SELECT_POP_OUT
                    };
                    if anim.pop.step(target, dt, pop_params) {
                        select_animating = true;
                    }
                    if !selected && anim.fade <= 0.0 {
                        // 已经淡出干净：角标弹簧不必再为看不见的角标续帧
                        anim.pop = Spring::new(0.0);
                    }
                    let k = smoothstep(anim.fade);
                    if k > 0.002 {
                        // 选中浅色底 → 2px 强调色描边 → 实心角标（0.6 → 1.0 带轻微过冲）
                        painter.rect_filled(
                            render_rect,
                            radius,
                            with_alpha(p.accent, SELECT_TINT_ALPHA * k),
                        );
                        painter.rect_stroke(
                            render_rect,
                            radius,
                            egui::Stroke::new(2.0, with_alpha(p.accent, 255.0 * k)),
                            egui::StrokeKind::Inside,
                        );
                        let scale = (0.6 + 0.4 * anim.pop.value.max(0.0)).max(0.0);
                        let badge =
                            egui::pos2(render_rect.right() - 14.0, render_rect.top() + 14.0);
                        painter.circle_filled(badge, 9.0 * scale, with_alpha(p.accent, 255.0 * k));
                        let check = with_alpha(Color32::WHITE, 255.0 * k);
                        painter.line_segment(
                            [
                                badge + egui::vec2(-4.0, 0.0) * scale,
                                badge + egui::vec2(-1.0, 3.5) * scale,
                            ],
                            egui::Stroke::new(1.6 * scale, check),
                        );
                        painter.line_segment(
                            [
                                badge + egui::vec2(-1.0, 3.5) * scale,
                                badge + egui::vec2(4.5, -3.5) * scale,
                            ],
                            egui::Stroke::new(1.6 * scale, check),
                        );
                    }

                    // 框选预选：命中框的卡片在松手前先给一层轻提示。
                    // 未选中 =「将选中」：浅色底 + 细描边 + 空心环（不加实心勾）；
                    // 已选中 =「将取消」：实心勾角标盖成空心减号环。
                    if let Some(box_now) = box_snapshot {
                        let in_box = box_now.intersects(rect);
                        let weight = grid.box_preview.entry(e.id).or_insert(0.0);
                        let w_target = if in_box { 1.0 } else { 0.0 };
                        let w_time = if in_box {
                            BOX_PREVIEW_IN
                        } else {
                            BOX_PREVIEW_OUT
                        };
                        if approach_progress(weight, w_target, dt, w_time) {
                            preview_animating = true;
                        }
                        let w = smoothstep(*weight);
                        if w > 0.002 {
                            let badge =
                                egui::pos2(render_rect.right() - 14.0, render_rect.top() + 14.0);
                            if selected {
                                painter.circle_filled(
                                    badge,
                                    10.0,
                                    with_alpha(p.card_bg, 255.0 * w),
                                );
                                painter.circle_stroke(
                                    badge,
                                    8.2,
                                    egui::Stroke::new(1.5, with_alpha(p.accent, 210.0 * w)),
                                );
                                painter.line_segment(
                                    [
                                        badge + egui::vec2(-3.6, 0.0),
                                        badge + egui::vec2(3.6, 0.0),
                                    ],
                                    egui::Stroke::new(1.8, with_alpha(p.accent, 235.0 * w)),
                                );
                            } else {
                                painter.rect_filled(
                                    render_rect,
                                    radius,
                                    with_alpha(p.accent, PREVIEW_TINT_ALPHA * w),
                                );
                                painter.rect_stroke(
                                    render_rect,
                                    radius,
                                    egui::Stroke::new(
                                        1.0,
                                        with_alpha(p.accent, PREVIEW_BORDER_ALPHA * w),
                                    ),
                                    egui::StrokeKind::Inside,
                                );
                                painter.circle_filled(
                                    badge,
                                    8.4,
                                    with_alpha(p.card_bg, 235.0 * w),
                                );
                                painter.circle_stroke(
                                    badge,
                                    8.4,
                                    egui::Stroke::new(1.5, with_alpha(p.accent, 215.0 * w)),
                                );
                            }
                        }
                    }
                }

                // 原生拖出（默认未启用）在这里接管拖拽。
            }

            // ---------------- 3.8) 删除 / 移出的 ghost：短暂淡出并略微缩小 ----------------
            // 只用于绘制（不是列表数据）：计数、搜索、点击命中都不受影响。
            if !grid.ghosts.is_empty() {
                let mut ghost_painter = painter.clone();
                for ghost in &grid.ghosts {
                    let raw = ((now - ghost.born) / GHOST_FADE_SECS).clamp(0.0, 1.0) as f32;
                    let k = smoothstep(raw);
                    let fade = 1.0 - k;
                    let scale = 1.0 - GHOST_SHRINK * k;
                    let rect = Rect::from_center_size(ghost.rect.center(), ghost.rect.size() * scale);
                    ghost_painter.set_opacity(fade);
                    ghost_painter.rect_filled(rect, radius, p.card_bg);
                    if let Some(thumb) = grid.atlas.get_existing(ghost.id) {
                        let side = (ghost.rect.width() - 12.0).max(0.0) * scale;
                        let margin = 6.0 * scale;
                        let img_rect = Rect::from_min_size(
                            rect.min + egui::vec2(margin, margin),
                            egui::vec2(side, side),
                        );
                        draw_thumb(&ghost_painter, img_rect, &thumb, Color32::WHITE);
                    }
                    if p.card_border.a() > 0 {
                        ghost_painter.rect_stroke(
                            rect,
                            radius,
                            egui::Stroke::new(1.0, p.card_border),
                            egui::StrokeKind::Inside,
                        );
                    }
                }
            }

            // 框选松手：刚被预选的卡片从预选强度接着淡入正式选中（避免先消失再出现）；
            // 原来已选中的卡片按正常淡出收回。这里只改过渡起点，切换语义仍由主程序处理。
            if let Some(ids) = &action.box_select {
                for id in ids {
                    if !batch_selected.contains(id) {
                        if let Some(anim) = grid.select_anims.get_mut(id) {
                            anim.fade = anim.fade.max(SELECT_SEED_FROM_PREVIEW);
                        }
                    }
                }
            }

            // 拖动松手统一兜底：不依赖被拖卡片的 `resp.drag_stopped()`。
            // 拖动过程中用滚轮把源卡片滚出可视区后，虚拟滚动不再布局它，
            // drag_stopped 就不会触发 → 表现「滚到别处再松手，移动失败」。
            // 这里用全局按键状态判定，按松手时的指针位置决定动作。
            if drag.is_some() || sort_drag.is_some() {
                let still_down = ui.ctx().input(|i| i.pointer.primary_down());
                if !still_down {
                    if let Some(dragged) = drag.take() {
                        if let Some(target) =
                            pointer.and_then(|pos| hit_drop_target(sidebar_targets, pos))
                        {
                            action.drop_move = Some((vec![dragged.id], target));
                        } else if pointer.is_some() {
                            action.copy = Some((dragged.id, dragged.path));
                        }
                    }
                    if let Some(id) = sort_drag.take() {
                        let group = if sort_drag_group.is_empty() {
                            vec![id]
                        } else {
                            std::mem::take(sort_drag_group)
                        };
                        // 与 drag_stopped 一致：沿用拖动中已提交的落位（带迟滞），
                        // 并不清空 sort_positions，交给回位动画收尾。
                        let committed = grid.sort_drag_slot.take();
                        if let Some(target) =
                            pointer.and_then(|pos| hit_drop_target(sidebar_targets, pos))
                        {
                            action.drop_move = Some((group, target));
                        } else if let Some(pos) = pointer {
                            let target_slot = committed.unwrap_or_else(|| {
                                let cell_size = cell_layout
                                    .first()
                                    .map(|(_, r)| r.size())
                                    .unwrap_or(egui::vec2(120.0, 120.0));
                                let drag_rect =
                                    Rect::from_center_size(pos - *grab_offset, cell_size);
                                sort_target_index(&cell_layout, drag_rect, emojis.len())
                            });
                            if let Some((_, start)) =
                                group_preview_order(emojis, id, &group, target_slot)
                            {
                                action.reorder = Some((group, start));
                            }
                        }
                    }
                }
            }

            // 批量框选：绘制选框
            if batch_mode {
                if let Some(rect) = *box_rect {
                    painter.rect_filled(
                        rect,
                        2.0,
                        egui::Color32::from_rgba_unmultiplied(
                            p.accent.r(),
                            p.accent.g(),
                            p.accent.b(),
                            28,
                        ),
                    );
                    painter.rect_stroke(
                        rect,
                        2.0,
                        egui::Stroke::new(1.0, p.accent),
                        egui::StrokeKind::Inside,
                    );
                }
            }

            // 拖动中：主窗口内用 egui Tooltip 层画被拖卡片（半透明背景 + 缩略图），随指针移动。
            // 光标下方已经不是本程序的窗口时（拖出主窗口，或拖拽让位后主窗口被别的窗口盖住），
            // egui 的预览会被窗口边界裁掉 / 被别的窗口挡住 —— 改用独立的置顶、鼠标穿透的
            // layered 小浮窗（core::drag_preview）显示同一张预览，跨窗口也能看见。
            // 判定按「光标下根窗口属于哪个进程」，不能按主窗口矩形：让位后主窗口仍在原位置。
            let preview_id = drag.as_ref().map(|d| d.id);
            if let Some(id) = preview_id {
                let cursor_px = crate::core::drag_preview::cursor_pos_px();
                let cursor_outside = crate::core::drag_yield::cursor_over_foreign_window();
                // 窗口内照旧用 egui 指针；出窗后 egui 可能已 PointerGone，用系统光标兜底
                let preview_pos = pointer.or_else(|| {
                    let ppp = ctx.pixels_per_point();
                    cursor_px.map(|(x, y)| egui::pos2(x as f32 / ppp, y as f32 / ppp))
                });
                if let Some(pos) = preview_pos {
                    // 拿起预览轻轻放大一点（时基弹簧，带一点回弹），给出「被拎起来」的手感
                    let lift = {
                        let spring = grid
                            .drag_lift
                            .get_or_insert_with(|| Spring::new(1.0));
                        if spring.step(DRAG_LIFT_SCALE, dt, DRAG_LIFT_SPRING) {
                            ctx.request_repaint();
                        }
                        spring.value
                    };
                    let ppp = ctx.pixels_per_point();
                    let size = (img_side + 12.0) * lift;
                    let dragged = emojis.iter().find(|e| e.id == id);
                    if cursor_outside {
                        // 出主窗口：切到置顶的 layered 小浮窗（卡片中心 = 系统光标 - 抓取偏移）
                        if let (Some((cx, cy)), Some(e)) = (cursor_px, dragged) {
                            let rel = e.thumb_path.as_deref().unwrap_or(&e.file_path);
                            crate::core::drag_preview::show(
                                &data_dir.join(rel),
                                (
                                    cx as f32 - grab_offset.x * ppp,
                                    cy as f32 - grab_offset.y * ppp,
                                ),
                                size * ppp,
                                img_side * lift * ppp,
                                radius as f32 * ppp,
                                p.card_bg,
                            );
                        } else {
                            crate::core::drag_preview::hide();
                        }
                    } else {
                        crate::core::drag_preview::hide();
                        let preview_thumb = dragged.and_then(|e| {
                            let rel = e.thumb_path.as_deref().unwrap_or(&e.file_path);
                            grid.atlas.get(&ctx, id, &data_dir.join(rel))
                        });
                        if let Some(thumb) = preview_thumb {
                            let layer = egui::LayerId::new(
                                egui::Order::Tooltip,
                                egui::Id::unique("grid_drag_preview"),
                            );
                            let painter = ctx.layer_painter(layer);
                            let card = Rect::from_center_size(
                                pos - *grab_offset,
                                egui::vec2(size, size),
                            );
                            // 抬升阴影：浅色主题生效（悬停档阴影），深色 / 樱花为 NONE 自动跳过
                            if p.card_shadow_hover.color.a() > 0 {
                                painter.add(p.card_shadow_hover.as_shape(card, radius));
                            }
                            painter.rect_filled(
                                card,
                                radius,
                                egui::Color32::from_rgba_unmultiplied(
                                    p.card_bg.r(),
                                    p.card_bg.g(),
                                    p.card_bg.b(),
                                    120,
                                ),
                            );
                            let img = Rect::from_min_size(
                                card.min + egui::vec2(6.0 * lift, 6.0 * lift),
                                egui::vec2(img_side * lift, img_side * lift),
                            );
                            // 拖动预览半透明（约 5 成不透明），避免完全盖住经过的分类行
                            draw_thumb(&painter, img, &thumb, egui::Color32::from_white_alpha(130));
                        }
                    }
                } else {
                    crate::core::drag_preview::hide();
                }
            } else {
                // 松手后清掉抬升弹簧，下次拿起重新从 1.0 弹起
                grid.drag_lift = None;
                crate::core::drag_preview::hide();
            }

            // 拖动中：指针旁提示松手会落到哪里（分类名 / 复制），并持续重绘
            if let Some(dragged) = drag.as_ref() {
                // 被拖卡片已经属于哪些分类（落在这些分类上时不该提示「加入」）
                let dragged_categories: Vec<i64> = emojis
                    .iter()
                    .find(|e| e.id == dragged.id)
                    .map(|e| e.category_ids.clone())
                    .unwrap_or_default();
                if let Some(pos) = pointer {
                    draw_drag_hint(
                        &ctx,
                        p,
                        pos,
                        sidebar_targets,
                        categories,
                        &dragged_categories,
                        "松开复制",
                    );
                }
                // 窗口外松手时 egui 可能收不到 drag_stopped：兜底也复制到剪贴板，
                // 保证「拖到窗口外松手」后仍能 Ctrl+V 粘贴。
                if !ctx.input(|i| i.pointer.primary_down()) {
                    if let Some(d) = drag.take() {
                        action.copy = Some((d.id, d.path));
                    }
                }
                ctx.request_repaint();
            }
            // 排序模式拖动同理：分类行高亮由 sidebar 按 sort_drag 显示
            if let Some(dragged_id) = *sort_drag {
                let group: Vec<i64> = if sort_drag_group.is_empty() {
                    vec![dragged_id]
                } else {
                    sort_drag_group.clone()
                };
                // 被拖组「全部成员都在」的分类：只有全部已在某分类里才提示「已在 X 中」
                let dragged_categories: Vec<i64> = emojis
                    .iter()
                    .filter(|e| group.contains(&e.id))
                    .map(|e| e.category_ids.clone())
                    .reduce(|acc, list| {
                        acc.into_iter()
                            .filter(|id| list.contains(id))
                            .collect()
                    })
                    .unwrap_or_default();
                if let Some(pos) = pointer {
                    draw_drag_hint(
                        &ctx,
                        p,
                        pos,
                        sidebar_targets,
                        categories,
                        &dragged_categories,
                        if group.len() > 1 {
                            "松开批量换位"
                        } else {
                            "松开换位"
                        },
                    );
                }
                // 拖到窗口外松手时清掉排序拖动状态，避免一直卡在拖动
                if !ctx.input(|i| i.pointer.primary_down()) {
                    *sort_drag = None;
                    sort_drag_group.clear();
                    grid.sort_drag_slot = None;
                }
                ctx.request_repaint();
            }

            // 动图播放、后台解码中、缩略图未加载完时，主动请求下一帧重绘。
            // （egui 只在有输入时重绘，鼠标静止时必须自己续帧）
            let waiting_anim =
                hovered_animated && playing.is_none() && now - grid.hover_since < 0.5;
            if playing.is_some()
                || pending_thumb
                || waiting_anim
                || grid.anim_loading.is_some()
                || hover_animating
                || select_animating
                || preview_animating
                || entry_animating
                || flip_animating
                || !grid.ghosts.is_empty()
            {
                ctx.request_repaint();
            }

            // 图集页数超过上限时淘汰最久未用的页（释放显存）
            grid.atlas.trim();

            // 记下本帧的布局快照：下一帧据此判断同视图重排 / 删除（ghost 用旧矩形）
            grid.prev_rects = cell_layout
                .iter()
                .filter_map(|(idx, rect)| emojis.get(*idx).map(|e| (e.id, *rect)))
                .collect();
            if grid.prev_ids != cur_ids {
                grid.prev_ids = cur_ids.clone();
            }
            grid.prev_view_key = Some(view_key.clone());
            grid.prev_layout_at = Some(now);
            grid.prev_scroll_y = Some(scroll_y);
            grid.prev_geom = Some(geometry);

            action
        })
        .inner
}

/// 空状态：颜文字，和图标风格呼应（不用系统 emoji）
fn empty_state(ui: &mut egui::Ui, p: &theme::Palette) {
    let rect = ui.max_rect();
    let center = rect.center();
    let painter = ui.painter();

    painter.text(
        center - egui::vec2(0.0, 54.0),
        egui::Align2::CENTER_CENTER,
        "(´･ω･`)",
        egui::FontId::proportional(30.0),
        p.text_secondary,
    );
    painter.text(
        center - egui::vec2(0.0, 6.0),
        egui::Align2::CENTER_CENTER,
        "这里空空的",
        egui::FontId::proportional(14.0),
        p.text_primary,
    );
    painter.text(
        center + egui::vec2(0.0, 20.0),
        egui::Align2::CENTER_CENTER,
        "点击右上角「导入」选文件 / 文件夹，或直接把表情包拖进窗口",
        egui::FontId::proportional(12.0),
        p.text_weak,
    );
}

/// 排序落位：取与「被拖卡片矩形」重叠面积最大的格子索引（最终位置语义）。
/// 没有重叠时退回最近格子；返回值是 remove 后可直接 insert 的索引。
fn sort_target_index(cells: &[(usize, Rect)], drag_rect: Rect, total: usize) -> usize {
    let mut best_area = 0.0f32;
    let mut best = cells.first().map(|(index, _)| *index).unwrap_or(0);
    for (emoji_index, rect) in cells {
        let inter = drag_rect.intersect(*rect);
        let area = inter.width().max(0.0) * inter.height().max(0.0);
        if area > best_area + 0.5 {
            best_area = area;
            best = *emoji_index;
        }
    }
    if best_area <= 0.5 {
        let center = drag_rect.center();
        let mut dist = f32::MAX;
        for (emoji_index, rect) in cells {
            let d = (rect.center() - center).length();
            if d < dist {
                dist = d;
                best = *emoji_index;
            }
        }
    }
    best.min(total.saturating_sub(1))
}

/// 带迟滞的排序落位。
///
/// 先按原规则 `sort_target_index` 取本轮重叠面积最大的格子；如果已经有「当前格」`current`，
/// 则只有当新格子比当前格子多出 `margin_frac` 个格子面积时才换过去——
/// 这样拖到两格交界处指针轻微抖动时，预览顺序不会在两边反复翻。
/// 完全没压在任何格子上时（面积 ≤ 0.5）退回原规则的最近格，不受迟滞影响。
fn sort_target_index_hysteretic(
    cells: &[(usize, Rect)],
    drag_rect: Rect,
    total: usize,
    current: Option<usize>,
    margin_frac: f32,
) -> usize {
    let best = sort_target_index(cells, drag_rect, total);
    let Some(current) = current else {
        return best;
    };
    if current == best || current >= total {
        return best;
    }
    let Some((_, current_rect)) = cells.iter().find(|(index, _)| *index == current) else {
        return best;
    };
    let Some((_, best_rect)) = cells.iter().find(|(index, _)| *index == best) else {
        return best;
    };
    let overlap = |rect: Rect| {
        let inter = drag_rect.intersect(rect);
        inter.width().max(0.0) * inter.height().max(0.0)
    };
    let best_area = overlap(*best_rect);
    if best_area <= 0.5 {
        return best;
    }
    let current_area = overlap(*current_rect);
    let cell_area = current_rect.width() * current_rect.height();
    if best_area > current_area + cell_area * margin_frac.max(0.0) {
        best
    } else {
        current
    }
}

/// 批量拖动预览：把拖动组从当前视图里取出，按锚点（按住的那张卡片）的落位插回去。
///
/// - `group`：本次一起拖动的卡片 id（批量拖动时是选中的同区卡片；单张拖动时只有锚点）
/// - `target_slot`：锚点卡片要落到的格子索引（最终位置语义；由调用方按落位规则 / 迟滞算好）
/// - 组内顺序保持当前视图顺序
/// - 返回 `(预览后的完整视图顺序, 整组在最终顺序里的起始索引)`；
///   置顶区与普通区互不越界，整组始终落在锚点所在的置顶/普通区域内。
fn group_preview_order(
    emojis: &[Emoji],
    anchor_id: i64,
    group: &[i64],
    target_slot: usize,
) -> Option<(Vec<i64>, usize)> {
    let total = emojis.len();
    let anchor = emojis.iter().find(|emoji| emoji.id == anchor_id)?;
    let pinned = anchor.is_pinned;
    // 拖动组按当前视图顺序排列，且只包含与锚点同置顶区域的卡片
    let block: Vec<i64> = emojis
        .iter()
        .filter(|emoji| emoji.is_pinned == pinned && group.contains(&emoji.id))
        .map(|emoji| emoji.id)
        .collect();
    if block.is_empty() {
        return None;
    }
    let anchor_rank = block
        .iter()
        .position(|id| *id == anchor_id)
        .unwrap_or(0);
    let pinned_count = emojis.iter().take_while(|emoji| emoji.is_pinned).count();
    let (group_lo, group_hi) = if pinned {
        (0, pinned_count)
    } else {
        (pinned_count, total)
    };
    let max_start = group_hi.saturating_sub(block.len()).max(group_lo);
    let start = target_slot
        .saturating_sub(anchor_rank)
        .clamp(group_lo, max_start);

    let mut order: Vec<i64> = emojis
        .iter()
        .map(|emoji| emoji.id)
        .filter(|id| !block.contains(id))
        .collect();
    for (offset, id) in block.iter().enumerate() {
        order.insert((start + offset).min(order.len()), *id);
    }
    Some((order, start))
}

/// 框选：按网格几何计算矩形内的卡片 id（只算当前可见行范围内）。
#[allow(clippy::too_many_arguments)]
fn box_ids(
    rect: Rect,
    origin: egui::Pos2,
    range: &std::ops::Range<usize>,
    cols: usize,
    left_pad: f32,
    cell_w: f32,
    cell_h: f32,
    gap: f32,
    emojis: &[Emoji],
) -> Vec<i64> {
    let mut ids = Vec::new();
    for row in range.clone() {
        for col in 0..cols {
            let index = row * cols + col;
            if index >= emojis.len() {
                break;
            }
            let x = origin.x + left_pad + col as f32 * (cell_w + gap);
            let y = origin.y + (row - range.start) as f32 * (cell_h + 10.0);
            let card = Rect::from_min_size(egui::pos2(x, y), egui::vec2(cell_w, cell_h));
            if card.intersects(rect) {
                ids.push(emojis[index].id);
            }
        }
    }
    ids
}

/// 指针是否落在某个侧栏分类行上
fn hit_drop_target(targets: &[(DropTarget, Rect)], pos: egui::Pos2) -> Option<DropTarget> {
    targets
        .iter()
        .find(|(_, rect)| rect.contains(pos))
        .map(|(target, _)| *target)
}

/// 分类显示名（拖放提示用）
fn target_name(target: DropTarget, categories: &[crate::core::db::Category]) -> String {
    match target {
        DropTarget::Uncategorized => "未分类".to_owned(),
        DropTarget::Category(id) => categories
            .iter()
            .find(|c| c.id == id)
            .map(|c| c.name.clone())
            .unwrap_or_else(|| "分类".to_owned()),
    }
}

/// 拖动中跟随指针的小提示：落在分类上显示「加入 XX」，否则显示 `fallback`
/// （普通模式=松开复制，排序模式=松开换位）。
///
/// `dragged_categories`：被拖卡片已经属于哪些分类。落在它**已经在的分类**上时
/// 不能提示「加入」（加入是空操作），改成「已在「X」中」并且不高亮。
fn draw_drag_hint(
    ctx: &egui::Context,
    p: &theme::Palette,
    pos: egui::Pos2,
    targets: &[(DropTarget, Rect)],
    categories: &[crate::core::db::Category],
    dragged_categories: &[i64],
    fallback: &str,
) {
    let target = hit_drop_target(targets, pos);
    let (label, on_target) = match target {
        // 「未分类」不是分类，落上去的含义是「从当前分类移出」
        Some(DropTarget::Uncategorized) => ("移出当前分类".to_owned(), true),
        // 已经在目标分类里：不提示「加入」，也不高亮（松手不会产生任何变化）
        Some(DropTarget::Category(id)) if dragged_categories.contains(&id) => (
            format!("已在「{}」中", target_name(target.unwrap(), categories)),
            false,
        ),
        Some(t) => (format!("加入 {}", target_name(t, categories)), true),
        None => (fallback.to_owned(), false),
    };

    let layer = egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("grid_drag_hint"));
    let painter = ctx.layer_painter(layer);
    let font = egui::FontId::proportional(12.0);
    let galley = painter.layout_no_wrap(label, font, p.text_primary);
    let padding = egui::vec2(10.0, 6.0);
    let size = galley.size() + padding * 2.0;
    // 放在指针下方（卡片半高约 84），避免压住跟随指针的缩略图
    let rect = Rect::from_min_size(pos + egui::vec2(14.0, 92.0), size);

    painter.rect_filled(rect, 6.0, p.bg_panel);
    painter.rect_stroke(
        rect,
        6.0,
        egui::Stroke::new(1.0, if on_target { p.accent } else { p.border }),
        egui::StrokeKind::Inside,
    );
    painter.galley(rect.min + padding, galley, p.text_primary);
}

/// RGBA 图 -> egui ColorImage
fn color_image(img: &image::RgbaImage) -> egui::ColorImage {
    egui::ColorImage::from_rgba_unmultiplied(
        [img.width() as usize, img.height() as usize],
        img.as_raw(),
    )
}

/// 用图集绘制缩略图（保持比例，居中在 `inner` 里）
fn draw_thumb(
    painter: &egui::Painter,
    inner: Rect,
    thumb: &crate::ui::atlas::ThumbRef,
    tint: Color32,
) {
    if thumb.size.x <= 0.0 || thumb.size.y <= 0.0 {
        return;
    }
    let scale = (inner.width() / thumb.size.x).min(inner.height() / thumb.size.y);
    let size = thumb.size * scale;
    let rect = Rect::from_center_size(inner.center(), size);
    painter.image(thumb.tex, rect, thumb.uv, tint);
}

/// 等比缩放绘制，居中在 `inner` 里
fn draw_fit(painter: &egui::Painter, inner: Rect, tex: &egui::TextureHandle) {
    draw_fit_tinted(painter, inner, tex, Color32::WHITE);
}

/// 同 `draw_fit`，但可指定着色（拖动预览用带 alpha 的白色做半透明）。
fn draw_fit_tinted(painter: &egui::Painter, inner: Rect, tex: &egui::TextureHandle, tint: Color32) {
    let [w, h] = tex.size();
    if w == 0 || h == 0 {
        return;
    }
    let scale = (inner.width() / w as f32).min(inner.height() / h as f32);
    let size = egui::vec2(w as f32 * scale, h as f32 * scale);
    let rect = Rect::from_center_size(inner.center(), size);
    painter.image(
        tex.id(),
        rect,
        Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
        tint,
    );
}


/// 名称按可用宽度截断（超出部分用省略号），结果按宽度缓存避免每帧测量。
fn display_name(
    cache: &mut HashMap<i64, (f32, String, String)>,
    painter: &egui::Painter,
    id: i64,
    name: &str,
    max_w: f32,
) -> String {
    if let Some((cached_w, cached_name, cached_display)) = cache.get(&id) {
        if (*cached_w - max_w).abs() < 0.5 && cached_name.as_str() == name {
            return cached_display.clone();
        }
    }

    let font = egui::FontId::proportional(12.0);
    let mut result = String::new();
    let mut truncated = false;
    for ch in name.chars() {
        let mut trial = result.clone();
        trial.push(ch);
        let galley = painter.layout_no_wrap(trial.clone(), font.clone(), Color32::WHITE);
        if galley.size().x > max_w {
            truncated = true;
            break;
        }
        result = trial;
    }
    if truncated {
        result.push('…');
    }
    if result.is_empty() {
        result.push('…');
    }

    cache.insert(id, (max_w, name.to_owned(), result.clone()));
    result
}

/// 解码一张动图（GIF / 动态 WebP）的全部帧。失败返回 None。
/// 纯解码、不建纹理，可安全地在后台线程调用。
fn decode_animation(path: &Path, ext: &str) -> Option<DecodedAnim> {
    use image::AnimationDecoder;

    let file = std::fs::File::open(path).ok()?;
    let reader = std::io::BufReader::new(file);

    let frames = if ext.eq_ignore_ascii_case("gif") {
        let decoder = image::codecs::gif::GifDecoder::new(reader).ok()?;
        collect_frames(decoder.into_frames())
    } else if ext.eq_ignore_ascii_case("webp") {
        let decoder = image::codecs::webp::WebPDecoder::new(reader).ok()?;
        collect_frames(decoder.into_frames())
    } else {
        return None;
    };

    if frames.is_empty() {
        return None;
    }
    let total_ms = frames.iter().map(|f| f.delay_ms).sum();
    Some(DecodedAnim { frames, total_ms })
}

/// 测试用：同步解码并构造播放器
#[cfg(test)]
fn load_animation(path: &Path, ext: &str, now: f64) -> Option<PlayingAnim> {
    decode_animation(path, ext).map(|decoded| PlayingAnim::from_decoded(decoded, now))
}

/// 逐帧收集（解码后就缩放到显示尺寸，降低内存峰值）。
/// 帧数超过上限时隔帧抽稀：保留的帧延迟相加，循环总时长不变。
fn collect_frames<I>(frames: I) -> Vec<AnimFrame>
where
    I: Iterator<Item = image::ImageResult<image::Frame>>,
{
    let mut kept: Vec<AnimFrame> = Vec::new();
    for frame in frames.flatten() {
        let (numer, denom) = frame.delay().numer_denom_ms();
        // numer/denom 就是毫秒数（GIF 常为 80/1，动态 WebP 为 70/1）。
        // 旧写法 numer*1000/denom 会把 80ms 算成 80 秒，动画几乎不动。
        let delay_ms = if denom > 0 {
            (u64::from(numer) / u64::from(denom)).max(20)
        } else {
            100
        };
        let resized = fit_image(frame.into_buffer(), ANIM_MAX);
        kept.push(AnimFrame {
            image: Arc::new(resized),
            delay_ms,
        });

        // 帧数过多时隔帧抽稀（总时长保持不变）
        if kept.len() > ANIM_MAX_FRAMES * 2 {
            let mut thinned = Vec::with_capacity(kept.len() / 2);
            let mut iter = kept.into_iter();
            while let Some(a) = iter.next() {
                if let Some(b) = iter.next() {
                    thinned.push(AnimFrame {
                        image: a.image,
                        delay_ms: a.delay_ms + b.delay_ms,
                    });
                } else {
                    thinned.push(a);
                }
            }
            kept = thinned;
        }
    }
    kept
}

/// 等比缩放到最长边 `max_side` 以内
fn fit_image(img: image::RgbaImage, max_side: u32) -> image::RgbaImage {
    let (w, h) = img.dimensions();
    if w <= max_side && h <= max_side {
        return img;
    }
    let scale = max_side as f32 / w.max(h) as f32;
    let nw = ((w as f32 * scale) as u32).max(1);
    let nh = ((h as f32 * scale) as u32).max(1);
    image::imageops::thumbnail(&img, nw, nh)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 用 target/test-emojis 的演示素材验证 GIF / 动态 WebP 都能解出多帧。
    /// 素材不存在时跳过（素材在 gitignore 里，可随时删除）。
    #[test]
    fn decodes_sample_animations() {
        let base = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("test-emojis");

        let gif_path = base.join("bounce.gif");
        if gif_path.exists() {
            let gif = load_animation(&gif_path, "gif", 0.0).expect("GIF 应能解码");
            assert!(
                gif.frames.len() > 1,
                "GIF 应有多帧，实际 {}",
                gif.frames.len()
            );
            assert!(gif.total_ms > 0);
            // 0.25s 后应已经切到后续帧（证明播放索引会随时间变化）
            assert_ne!(gif.index_at(0.0), gif.index_at(0.25));
        }

        let webp_path = base.join("spin.webp");
        if webp_path.exists() {
            let webp = load_animation(&webp_path, "webp", 0.0).expect("WebP 应能解码");
            assert!(
                webp.frames.len() > 1,
                "WebP 应有多帧，实际 {}",
                webp.frames.len()
            );
            assert!(webp.total_ms > 0);
            assert_ne!(webp.index_at(0.0), webp.index_at(0.25));
        }
    }

    /// 三格横排：0..100 / 110..210 / 220..320，格子间有 10px 间隙
    fn row_cells() -> Vec<(usize, egui::Rect)> {
        (0..3)
            .map(|i| {
                (
                    i,
                    egui::Rect::from_min_size(
                        egui::pos2(i as f32 * 110.0, 0.0),
                        egui::vec2(100.0, 100.0),
                    ),
                )
            })
            .collect()
    }

    fn drag_rect(cx: f32) -> egui::Rect {
        egui::Rect::from_center_size(egui::pos2(cx, 50.0), egui::vec2(100.0, 100.0))
    }

    #[test]
    fn sort_target_hysteresis_holds_near_boundary() {
        let cells = row_cells();
        // 原规则：重叠面积最大者；106 时第 1 格已多出 200px²
        assert_eq!(sort_target_index(&cells, drag_rect(104.0), 3), 0);
        assert_eq!(sort_target_index(&cells, drag_rect(106.0), 3), 1);
        // 没有当前格时，与带迟滞版本的结果完全一致
        assert_eq!(
            sort_target_index_hysteretic(&cells, drag_rect(106.0), 3, None, SORT_HYSTERESIS),
            1
        );
        // 当前在第 0 格：刚过中点（优势 200px² < 一格面积的 10%）先不换
        assert_eq!(
            sort_target_index_hysteretic(&cells, drag_rect(106.0), 3, Some(0), SORT_HYSTERESIS),
            0
        );
        // 再往右，优势超过死区后换到第 1 格
        assert_eq!(
            sort_target_index_hysteretic(&cells, drag_rect(115.0), 3, Some(0), SORT_HYSTERESIS),
            1
        );
        // 已换过去后，回到中点左侧一点仍留在第 1 格（反方向同样有死区）
        assert_eq!(
            sort_target_index_hysteretic(&cells, drag_rect(104.0), 3, Some(1), SORT_HYSTERESIS),
            1
        );
        // 继续往左移出死区才换回第 0 格
        assert_eq!(
            sort_target_index_hysteretic(&cells, drag_rect(99.0), 3, Some(1), SORT_HYSTERESIS),
            0
        );
    }

    #[test]
    fn sort_target_hysteresis_falls_back_when_no_overlap() {
        let cells = row_cells();
        let far = egui::Rect::from_center_size(egui::pos2(120.0, 500.0), egui::vec2(100.0, 100.0));
        let best = sort_target_index(&cells, far, 3);
        assert_eq!(best, 1); // 没有重叠时退回最近格
        assert_eq!(
            sort_target_index_hysteretic(&cells, far, 3, Some(0), SORT_HYSTERESIS),
            best
        );
        // 当前格索引越界时直接按原规则
        assert_eq!(
            sort_target_index_hysteretic(&cells, drag_rect(106.0), 3, Some(5), SORT_HYSTERESIS),
            1
        );
    }

    fn test_emoji(id: i64, pinned: bool) -> Emoji {
        Emoji {
            id,
            name: format!("e{id}"),
            file_path: format!("emojis/{id}.png"),
            thumb_path: None,
            file_ext: "png".to_owned(),
            file_hash: format!("{id}"),
            category_ids: Vec::new(),
            is_pinned: pinned,
            sort_order: id,
            use_count: 0,
        }
    }

    #[test]
    fn group_preview_order_uses_target_slot_and_respects_pinned_region() {
        let emojis = vec![
            test_emoji(1, true),
            test_emoji(2, true),
            test_emoji(3, false),
            test_emoji(4, false),
        ];
        // 单张普通卡：落到给定槽位；组内顺序保持当前视图顺序
        assert_eq!(
            group_preview_order(&emojis, 3, &[3], 3),
            Some((vec![1, 2, 4, 3], 3))
        );
        // 目标落在置顶区也只会被夹回普通区（置顶 / 普通互不越界）
        assert_eq!(
            group_preview_order(&emojis, 3, &[3], 0),
            Some((vec![1, 2, 3, 4], 2))
        );
        // 批量组（即使调用方传的组 id 顺序不同，也按当前视图顺序 3,4 插入）
        assert_eq!(
            group_preview_order(&emojis, 3, &[4, 3], 2),
            Some((vec![1, 2, 3, 4], 2))
        );
        assert_eq!(
            group_preview_order(&emojis, 3, &[3, 4], 0),
            Some((vec![1, 2, 3, 4], 2))
        );
    }

    #[test]
    fn progress_tween_is_time_based_and_retargets_continuously() {
        let dt = 1.0 / 60.0;
        let mut p = 0.0f32;
        // 淡入中途：4 帧后进度 = 用时 / 淡入时长
        for _ in 0..4 {
            assert!(approach_progress(&mut p, 1.0, dt, SELECT_FADE_IN));
        }
        let mid = p;
        assert!((mid - (4.0 / 60.0) / SELECT_FADE_IN).abs() < 1e-4);
        // 中途反转：从当前进度继续往回走，不跳回 0 或 1
        assert!(approach_progress(&mut p, 0.0, dt, SELECT_FADE_OUT));
        assert!(p < mid && p > 0.0);
        // 反向走满到 0 后报告已停；正向也最多到 1
        let mut guard = 0;
        while approach_progress(&mut p, 0.0, dt, SELECT_FADE_OUT) {
            guard += 1;
            assert!(guard < 60);
        }
        assert_eq!(p, 0.0);
        guard = 0;
        while approach_progress(&mut p, 1.0, dt, SELECT_FADE_IN) {
            guard += 1;
            assert!(guard < 60);
        }
        assert_eq!(p, 1.0);
        assert!(!approach_progress(&mut p, 1.0, dt, SELECT_FADE_IN));
    }

    #[test]
    fn smoothstep_and_alpha_are_bounded() {
        assert_eq!(smoothstep(0.0), 0.0);
        assert!((smoothstep(0.5) - 0.5).abs() < 1e-6);
        assert_eq!(smoothstep(1.0), 1.0);
        assert_eq!(smoothstep(-1.0), 0.0);
        assert_eq!(smoothstep(2.0), 1.0);
        assert_eq!(with_alpha(egui::Color32::WHITE, 0.0).a(), 0);
        assert_eq!(
            with_alpha(egui::Color32::WHITE, 999.0),
            egui::Color32::WHITE
        );
    }

    #[test]
    fn entry_motion_fades_in_rises_and_staggers_then_settles() {
        // 起始帧：完全透明、在下方 ENTRY_RISE 处
        assert_eq!(entry_motion(0.0, 0), (0.0, ENTRY_RISE));
        // 总时长到期：任意顺位的卡片都完全显示并回位
        let total = ENTRY_DURATION as f64 + ENTRY_STAGGER as f64 * ENTRY_STAGGER_STEPS as f64;
        for rank in [0usize, 1, ENTRY_STAGGER_STEPS, ENTRY_STAGGER_STEPS + 7, 100] {
            assert_eq!(entry_motion(total, rank), (1.0, 0.0));
        }
        // 错开：同一时刻第 0 张已开始淡入，第 1 张还没开始
        let half_step = ENTRY_STAGGER as f64 * 0.5;
        assert!(entry_motion(half_step, 0).0 > 0.0);
        assert_eq!(entry_motion(half_step, 1).0, 0.0);
        // 超过封顶数的卡片与最后一档完全同步（不会把总时长越拖越长）
        assert_eq!(
            entry_motion(0.15, ENTRY_STAGGER_STEPS),
            entry_motion(0.15, ENTRY_STAGGER_STEPS + 6)
        );
        // 单调：淡入只增、偏移只减，始终落在有效范围内，不回弹
        let mut prev = entry_motion(0.0, 3);
        for i in 1..=40 {
            let cur = entry_motion(i as f64 * 0.0125, 3);
            assert!(cur.0 >= prev.0 && cur.0 <= 1.0);
            assert!(cur.1 <= prev.1 && cur.1 >= 0.0);
            prev = cur;
        }
        assert_eq!(prev, (1.0, 0.0));
    }

    #[test]
    fn flip_seeds_only_moved_cards_and_keeps_old_centers() {
        // 2 列：旧 [A B / C D]，新 [B A / C D]（置顶后交换前两张）
        let a = egui::pos2(60.0, 60.0);
        let b = egui::pos2(180.0, 60.0);
        let c = egui::pos2(60.0, 180.0);
        let d = egui::pos2(180.0, 180.0);
        let prev = vec![(1, a), (2, b), (3, c), (4, d)];
        let cur = vec![(2, a), (1, b), (3, c), (4, d)];
        let seeds = flip_seeds(&prev, &cur);
        assert_eq!(seeds.len(), 2);
        // 弹簧从旧中心出发、目标由调用方取新 rect.center()
        assert!(seeds.contains(&(1, a)));
        assert!(seeds.contains(&(2, b)));
        // 顺序没变：不播种
        assert!(flip_seeds(&prev, &prev).is_empty());
        // 新滚进视野的卡（没有旧中心）不播种，不播「飞入」
        let cur2 = vec![(2, a), (3, b), (5, c), (4, d)];
        let seeds2 = flip_seeds(&prev, &cur2);
        assert!(!seeds2.iter().any(|(id, _)| *id == 5));
        assert!(seeds2.iter().any(|(id, _)| *id == 2));

        // 种子弹簧临界阻尼滑到新槽位、约 0.24s 停稳且不过冲
        let mut spring = SpringPos::new(b);
        let dt = 1.0 / 60.0;
        let mut t = 0.0f32;
        let mut guard = 0;
        while spring.step(a, dt, SORT_SPRING) {
            t += dt;
            guard += 1;
            assert!(guard < 120);
        }
        assert_eq!(spring.value(), a);
        assert!(t > 0.12 && t < 0.4, "settle took {t}s");
    }

    #[test]
    fn vanished_visible_reports_only_removed_and_previously_visible() {
        let mut prev_rects = HashMap::new();
        prev_rects.insert(1, Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(100.0, 100.0)));
        prev_rects.insert(2, Rect::from_min_size(egui::pos2(110.0, 0.0), egui::vec2(100.0, 100.0)));
        prev_rects.insert(3, Rect::from_min_size(egui::pos2(0.0, 110.0), egui::vec2(100.0, 100.0)));
        let prev_ids = vec![1, 2, 3, 4];
        // 删除 2（可见）与 4（上一帧不在可见区）
        let cur: HashSet<i64> = [1, 3].into_iter().collect();
        let gone = vanished_visible(&prev_ids, &prev_rects, &cur);
        assert_eq!(gone.len(), 1);
        assert_eq!(gone[0].0, 2);
        assert_eq!(gone[0].1.min, egui::pos2(110.0, 0.0));
        // 没有删除：空
        let same: HashSet<i64> = [1, 2, 3, 4].into_iter().collect();
        assert!(vanished_visible(&prev_ids, &prev_rects, &same).is_empty());
        // ghost 淡出曲线端点与单调性：从完全不透明到 0，尺寸从 1 缩到 1-GHOST_SHRINK
        let fade = |t: f32| 1.0 - smoothstep(t);
        assert!(fade(0.0) == 1.0 && fade(1.0) == 0.0);
        let mut last = 1.0;
        for i in 0..=20 {
            let v = fade(i as f32 / 20.0);
            assert!(v <= last + 1e-6 && (0.0..=1.0).contains(&v));
            last = v;
        }
        assert!(1.0 - GHOST_SHRINK * smoothstep(1.0) < 1.0);
    }
}
