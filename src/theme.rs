//! 视觉规范：可切换的调色板（Palette）+ 全局 Style。
//!
//! 设计目标：
//! - 配色集中管理，组件只引用当前 palette，不写死数值
//! - 预留多套风格预设，切换只换 Palette，不动界面代码

use eframe::egui;
use egui::Color32;

/// 一套完整配色。
#[allow(dead_code)] // accent_soft / pin 为后续功能预留
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub name: &'static str,
    pub bg_base: Color32,
    pub bg_panel: Color32,
    pub bg_card: Color32,
    pub bg_input: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_weak: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub border: Color32,
    pub pin: Color32,
    pub danger: Color32,
    /// 悬停底色（列表行 / 按钮）
    pub bg_hover: Color32,
    /// 选中底色（当前分类、勾选行）
    pub bg_selected: Color32,
    /// 文本选中底色（框选文字时）
    pub selection: Color32,
    /// 主区（网格）画布底色；深色 / 樱花与 bg_panel 相同
    pub canvas: Color32,
    /// 网格卡片专用底色（控件仍用 bg_card，两者分开以免改卡片连带改控件）
    pub card_bg: Color32,
    /// 卡片悬停时向 accent 混色的比例
    pub card_hover_tint: f32,
    /// 卡片常驻描边（透明 = 不描边）
    pub card_border: Color32,
    /// 卡片悬停描边
    pub card_border_hover: Color32,
    /// 卡片静止阴影（Shadow::NONE = 不画）
    pub card_shadow: egui::Shadow,
    /// 卡片悬停 / 抬升阴影
    pub card_shadow_hover: egui::Shadow,
}

// ---------------- 预设 ----------------

/// 默认：深色 zinc + 靛蓝强调
pub const DARK: Palette = Palette {
    name: "深色",
    bg_base: Color32::from_rgb(24, 24, 27),
    bg_panel: Color32::from_rgb(31, 31, 35),
    bg_card: Color32::from_rgb(39, 39, 42),
    bg_input: Color32::from_rgb(20, 20, 23),
    text_primary: Color32::from_rgb(244, 244, 245),
    text_secondary: Color32::from_rgb(161, 161, 170),
    text_weak: Color32::from_rgb(113, 113, 122),
    accent: Color32::from_rgb(99, 102, 241),
    accent_soft: Color32::from_rgba_premultiplied(99, 102, 241, 26),
    border: Color32::from_rgb(63, 63, 70),
    pin: Color32::from_rgb(251, 191, 36),
    danger: Color32::from_rgb(248, 113, 113),
    bg_hover: Color32::from_rgb(86, 101, 128),
    bg_selected: Color32::from_rgb(107, 122, 153),
    selection: Color32::from_rgb(75, 85, 99),
    canvas: Color32::from_rgb(31, 31, 35),
    card_bg: Color32::from_rgb(39, 39, 42),
    card_hover_tint: 0.16,
    card_border: Color32::TRANSPARENT,
    card_border_hover: Color32::TRANSPARENT,
    card_shadow: egui::Shadow::NONE,
    card_shadow_hover: egui::Shadow::NONE,
};

/// 浅色：白底 + 蓝灰，适合白天或喜欢清爽的
pub const LIGHT: Palette = Palette {
    name: "浅色",
    bg_base: Color32::from_rgb(250, 250, 251),
    bg_panel: Color32::from_rgb(240, 240, 243),
    bg_card: Color32::from_rgb(228, 228, 232),
    bg_input: Color32::from_rgb(255, 255, 255),
    text_primary: Color32::from_rgb(24, 24, 27),
    text_secondary: Color32::from_rgb(82, 82, 91),
    text_weak: Color32::from_rgb(161, 161, 170),
    accent: Color32::from_rgb(59, 130, 246),
    accent_soft: Color32::from_rgba_premultiplied(59, 130, 246, 30),
    border: Color32::from_rgb(212, 212, 216),
    pin: Color32::from_rgb(217, 119, 6),
    danger: Color32::from_rgb(220, 38, 38),
    // 浅色主题的交互底色必须也偏浅，否则深蓝灰块会压在浅色界面上，显得格格不入
    bg_hover: Color32::from_rgb(223, 228, 236),
    bg_selected: Color32::from_rgb(198, 210, 230),
    selection: Color32::from_rgb(186, 198, 218),
    // 浅色层次：侧栏 / 控件仍是 bg_panel，主区画布略提亮，卡片纯白浮起。
    canvas: Color32::from_rgb(245, 245, 247),
    card_bg: Color32::from_rgb(255, 255, 255),
    card_hover_tint: 0.05,
    card_border: Color32::from_rgb(228, 228, 231),
    // ≈ blend(#E4E4E7, accent #3B82F6, 0.35)
    card_border_hover: Color32::from_rgb(169, 194, 236),
    // 静止贴地 / 悬停抬升两档阴影；用带蓝的墨色而不是纯黑
    card_shadow: egui::Shadow {
        offset: [0, 1],
        blur: 3,
        spread: 0,
        color: Color32::from_rgba_unmultiplied_const(24, 24, 27, 20),
    },
    card_shadow_hover: egui::Shadow {
        offset: [0, 4],
        blur: 12,
        spread: 0,
        color: Color32::from_rgba_unmultiplied_const(24, 24, 27, 38),
    },
};

/// 樱花：深紫黑底 + 粉色强调（二次元向）
pub const SAKURA: Palette = Palette {
    name: "樱花",
    bg_base: Color32::from_rgb(26, 20, 26),
    bg_panel: Color32::from_rgb(36, 27, 36),
    bg_card: Color32::from_rgb(46, 34, 46),
    bg_input: Color32::from_rgb(21, 16, 21),
    text_primary: Color32::from_rgb(252, 240, 248),
    text_secondary: Color32::from_rgb(214, 178, 200),
    text_weak: Color32::from_rgb(150, 120, 140),
    accent: Color32::from_rgb(244, 114, 182),
    accent_soft: Color32::from_rgba_premultiplied(244, 114, 182, 30),
    border: Color32::from_rgb(74, 53, 72),
    pin: Color32::from_rgb(251, 191, 36),
    danger: Color32::from_rgb(248, 113, 113),
    bg_hover: Color32::from_rgb(74, 51, 72),
    bg_selected: Color32::from_rgb(93, 63, 90),
    selection: Color32::from_rgb(74, 51, 72),
    canvas: Color32::from_rgb(36, 27, 36),
    card_bg: Color32::from_rgb(46, 34, 46),
    card_hover_tint: 0.16,
    card_border: Color32::TRANSPARENT,
    card_border_hover: Color32::TRANSPARENT,
    card_shadow: egui::Shadow::NONE,
    card_shadow_hover: egui::Shadow::NONE,
};

/// 所有预设（顺序即切换顺序）
pub const PRESETS: [&Palette; 3] = [&DARK, &LIGHT, &SAKURA];
/// 两色按 t 线性混合（t=0 取 a，t=1 取 b）。
pub fn blend(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
    )
}

/// 按索引取预设（越界回退到第一个）
pub fn preset(index: usize) -> &'static Palette {
    PRESETS.get(index).copied().unwrap_or(&DARK)
}

/// 主题切换过渡时长（秒）。
pub const THEME_FADE_SECS: f64 = 0.28;

/// 一次主题过渡：从 `from` 渐变到当前 `palette_index` 对应的预设。
#[derive(Clone, Copy, Debug)]
pub struct PaletteTween {
    pub from: Palette,
    /// 过渡开始的 egui 时间（秒）
    pub start: f64,
}

/// 主题过渡用的缓入缓出（smoothstep，0..1）。
pub fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// 两色按存储的 RGBA 原值线性混合（t=0 取 a，t=1 取 b；含 alpha）。
/// egui 的 Color32 是预乘 alpha，直接混合通道即可正确淡入淡出（透明色也能混）。
pub fn mix_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let m = |p: u8, q: u8| (p as f32 + (q as f32 - p as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(
        m(a.r(), b.r()),
        m(a.g(), b.g()),
        m(a.b(), b.b()),
        m(a.a(), b.a()),
    )
}

/// 两个阴影逐项混合：偏移 / 模糊 / 扩散取整，颜色同步混合。
pub fn mix_shadow(a: egui::Shadow, b: egui::Shadow, t: f32) -> egui::Shadow {
    let t = t.clamp(0.0, 1.0);
    let mix_f = |x: f32, y: f32| x + (y - x) * t;
    egui::Shadow {
        offset: [
            mix_f(a.offset[0] as f32, b.offset[0] as f32).round() as i8,
            mix_f(a.offset[1] as f32, b.offset[1] as f32).round() as i8,
        ],
        blur: mix_f(a.blur as f32, b.blur as f32).round() as u8,
        spread: mix_f(a.spread as f32, b.spread as f32).round() as u8,
        color: mix_color(a.color, b.color, t),
    }
}

/// 两套配色逐字段线性混合（t=0 取 a，t=1 取 b）。
///
/// - 所有颜色走 `mix_color`（含 alpha）；
/// - 阴影走 `mix_shadow`（偏移 / 模糊 / 扩散取整、颜色同步）；
/// - `card_hover_tint` 等数值字段也一起插值，保证主题过渡时不会有一项「跳一下」。
pub fn mix_palette(a: &Palette, b: &Palette, t: f32) -> Palette {
    let t = t.clamp(0.0, 1.0);
    let mix_f = |x: f32, y: f32| x + (y - x) * t;
    let col = |x: Color32, y: Color32| mix_color(x, y, t);
    Palette {
        name: if t < 0.5 { a.name } else { b.name },
        bg_base: col(a.bg_base, b.bg_base),
        bg_panel: col(a.bg_panel, b.bg_panel),
        bg_card: col(a.bg_card, b.bg_card),
        bg_input: col(a.bg_input, b.bg_input),
        text_primary: col(a.text_primary, b.text_primary),
        text_secondary: col(a.text_secondary, b.text_secondary),
        text_weak: col(a.text_weak, b.text_weak),
        accent: col(a.accent, b.accent),
        accent_soft: col(a.accent_soft, b.accent_soft),
        border: col(a.border, b.border),
        pin: col(a.pin, b.pin),
        danger: col(a.danger, b.danger),
        bg_hover: col(a.bg_hover, b.bg_hover),
        bg_selected: col(a.bg_selected, b.bg_selected),
        selection: col(a.selection, b.selection),
        canvas: col(a.canvas, b.canvas),
        card_bg: col(a.card_bg, b.card_bg),
        card_hover_tint: mix_f(a.card_hover_tint, b.card_hover_tint),
        card_border: col(a.card_border, b.card_border),
        card_border_hover: col(a.card_border_hover, b.card_border_hover),
        card_shadow: mix_shadow(a.card_shadow, b.card_shadow, t),
        card_shadow_hover: mix_shadow(a.card_shadow_hover, b.card_shadow_hover, t),
    }
}

// ---------------- 间距节奏 ----------------

pub const SPACE_XS: f32 = 4.0;
pub const SPACE_SM: f32 = 8.0;
pub const SPACE_MD: f32 = 12.0;

/// 统一圆角（默认值）
pub const RADIUS: f32 = 8.0;

/// 弹窗尺寸约束：宽高都不超过主窗口（留 32px 边距），
/// 避免主窗口缩到最小时弹窗被屏幕裁切、按钮点不到。
pub fn dialog_size(ctx: &egui::Context, default_width: f32) -> (f32, f32) {
    let viewport = ctx.viewport_rect();
    let width = default_width.min((viewport.width() - 32.0).max(200.0));
    let max_height = (viewport.height() - 32.0).max(160.0);
    (width, max_height)
}

// ---------------- 应用 ----------------

/// 用指定调色板、圆角、字号重建全局 Style。
pub fn apply(ctx: &egui::Context, p: &Palette, radius: f32, font_size: f32) {
    let mut style = (*ctx.style_of(egui::Theme::Dark)).clone();
    // 浅色主题必须基于 light visuals：否则 egui 自带的深色默认值（阴影、分隔线、
    // 未覆盖的填充）会残留在浅色界面里，看起来「主题颜色不匹配」。
    let is_light = |c: Color32| (c.r() as u16 + c.g() as u16 + c.b() as u16) > 3 * 128;
    let mut visuals = if is_light(p.bg_base) {
        egui::Visuals::light()
    } else {
        egui::Visuals::dark()
    };
    let r = radius.round().clamp(0.0, 24.0) as u8;

    // 全局字号阶梯（正文 = font_size，其余按比例）
    style.text_styles = [
        (egui::TextStyle::Body, egui::FontId::proportional(font_size)),
        (
            egui::TextStyle::Button,
            egui::FontId::proportional(font_size),
        ),
        (
            egui::TextStyle::Heading,
            egui::FontId::proportional(font_size * 1.4),
        ),
        (
            egui::TextStyle::Small,
            egui::FontId::proportional(font_size * 0.85),
        ),
        (
            egui::TextStyle::Monospace,
            egui::FontId::monospace(font_size),
        ),
    ]
    .into();

    visuals.panel_fill = p.bg_panel;
    visuals.window_fill = p.bg_base;
    visuals.extreme_bg_color = p.bg_input;
    visuals.faint_bg_color = p.bg_card;
    visuals.override_text_color = Some(p.text_primary);

    // 控件圆角（由「光滑度」设置控制）
    visuals.widgets.noninteractive.corner_radius = egui::CornerRadius::same(r);
    visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(r);
    visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(r);
    visuals.widgets.active.corner_radius = egui::CornerRadius::same(r);

    // 交互态：静止 -> 悬停（微高亮）-> 按下/选中（更明显）。
    // 颜色来自当前主题，浅色主题下不会冒出深蓝灰块。
    visuals.widgets.inactive.bg_fill = p.bg_card;
    visuals.widgets.inactive.weak_bg_fill = p.bg_card;
    visuals.widgets.hovered.bg_fill = p.bg_hover;
    visuals.widgets.hovered.weak_bg_fill = p.bg_hover;
    visuals.widgets.active.bg_fill = p.bg_selected;
    visuals.widgets.active.weak_bg_fill = p.bg_selected;

    // 文字颜色主体由 override_text_color 控制；
    // fg_stroke 用于图标/线条（如窗口关闭 X），静止灰、悬停亮，给出反馈。
    visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0, p.text_primary);
    visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0, p.text_secondary);
    visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.0, p.text_primary);
    visuals.widgets.active.fg_stroke = egui::Stroke::new(1.0, p.text_primary);

    // 选中态：主题提供的底色 + 主文字色，保证对比度。
    // 注意：egui 的选中文字颜色取自 selection.stroke.color。
    visuals.selection.bg_fill = p.selection;
    visuals.selection.stroke = egui::Stroke::new(1.0, p.text_primary);

    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(SPACE_SM, 6.0);
    style.spacing.button_padding = egui::vec2(SPACE_MD, 5.0);
    style.spacing.interact_size.y = 28.0;

    ctx.set_style_of(egui::Theme::Dark, style);
    ctx.set_theme(egui::Theme::Dark);
}

/// 悬停 / 按压淡入用的快速缓出。
fn ease_out_quad(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t) * (1.0 - t)
}

/// 自绘胶囊按钮：完全控制悬停/选中背景，避免 egui 0.37 Atom 体系的默认边框。
///
/// - `selected`：选中态（实色蓝灰）
/// - `enabled`：false 时灰字、无交互、无背景（用于「导入/导出」占位）
pub fn pill_button(
    ui: &mut egui::Ui,
    label: &str,
    selected: bool,
    enabled: bool,
    p: &Palette,
) -> egui::Response {
    let font = egui::FontId::proportional(14.0);
    let padding = egui::vec2(10.0, 5.0);
    let size = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), p.text_secondary)
        .size()
        + padding * 2.0;

    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);

    // 悬停 / 选中 / 按压都按时长过渡（egui 动画管理器负责续帧）
    let hovered = enabled && response.hovered();
    let pressed = enabled && response.is_pointer_button_down_on();
    let hover_k = ui.ctx().animate_bool_with_time_and_easing(
        response.id.with("hover"),
        hovered && !selected,
        0.12,
        ease_out_quad,
    );
    let selected_k = ui.ctx().animate_bool_with_time_and_easing(
        response.id.with("selected"),
        enabled && selected,
        0.14,
        ease_out_quad,
    );
    let press_k = ui.ctx().animate_bool_with_time_and_easing(
        response.id.with("press"),
        pressed,
        0.08,
        ease_out_quad,
    );
    let mut fill = Color32::TRANSPARENT;
    fill = mix_color(fill, p.bg_hover, hover_k);
    fill = mix_color(fill, p.bg_selected, selected_k);
    let text_k = selected_k.max(hover_k);
    // 未选中也用偏亮的次级文字，避免整体发灰；悬停/选中时渐亮到主文字色
    let base_color = if !enabled {
        p.text_weak
    } else {
        mix_color(p.text_secondary, p.text_primary, text_k)
    };

    let painter = ui.painter();
    if fill.a() > 0 {
        // 按压时底色胶囊轻微收缩（文字不缩，避免文字发糊 / 抖动）
        let scale = 1.0 - 0.04 * press_k;
        let fill_rect = egui::Rect::from_center_size(rect.center(), rect.size() * scale);
        painter.rect_filled(fill_rect, 6.0, fill);
    }
    let galley = painter.layout_no_wrap(label.to_owned(), font, base_color);
    painter.galley(rect.center() - galley.size() / 2.0, galley, base_color);

    response
}

/// 把文本截到给定宽度内，超出部分用「…」代替（单行显示用）。
pub fn ellipsize(
    painter: &egui::Painter,
    text: &str,
    font: &egui::FontId,
    max_width: f32,
) -> String {
    let full = painter.layout_no_wrap(text.to_owned(), font.clone(), Color32::WHITE);
    if full.size().x <= max_width {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut end = chars.len();
    while end > 0 {
        let candidate: String = chars[..end].iter().collect::<String>() + "…";
        let galley = painter.layout_no_wrap(candidate.clone(), font.clone(), Color32::WHITE);
        if galley.size().x <= max_width {
            return candidate;
        }
        end -= 1;
    }
    "…".to_owned()
}

/// 自绘全宽列表项（侧栏分类用），右对齐显示附加计数。
///
/// `dragging`：有卡片正在被拖动时传 true；指针悬停在本行会显示拖放高亮
/// （淡蓝底 + 强调色描边），提示「松手放进这里」，与 `selected`（当前浏览）区分开。
pub fn list_item(
    ui: &mut egui::Ui,
    label: &str,
    count: Option<i64>,
    selected: bool,
    dragging: bool,
    draggable: bool,
    p: &Palette,
) -> egui::Response {
    list_item_impl(ui, label, count, selected, dragging, draggable, p, true)
}

/// 与 `list_item` 相同，但不画「选中」底色 —— 侧栏的所有行共用一块会滑动的选中高亮
/// （由 `sidebar` 统一绘制）；文字 / 计数的选中提亮照旧。
#[allow(clippy::too_many_arguments)]
pub fn list_item_flat(
    ui: &mut egui::Ui,
    label: &str,
    count: Option<i64>,
    selected: bool,
    dragging: bool,
    draggable: bool,
    p: &Palette,
) -> egui::Response {
    list_item_impl(ui, label, count, selected, dragging, draggable, p, false)
}

#[allow(clippy::too_many_arguments)]
fn list_item_impl(
    ui: &mut egui::Ui,
    label: &str,
    count: Option<i64>,
    selected: bool,
    dragging: bool,
    draggable: bool,
    p: &Palette,
    paint_selected_fill: bool,
) -> egui::Response {
    let height = 28.0;
    let width = ui.available_width();
    let sense = if draggable {
        egui::Sense::click_and_drag()
    } else {
        egui::Sense::click()
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), sense);

    paint_list_item_impl(
        ui,
        response.id,
        rect,
        label,
        count,
        selected,
        dragging,
        response.hovered(),
        response.contains_pointer(),
        p,
        paint_selected_fill,
    );
    response
}

/// 在给定矩形上画一个列表项（不分配布局），但不画选中底色（由侧栏的统一高亮滑块负责）。
/// 单独拆出来是为了做「拖动排序时其他行平滑让位」：
/// 行位置由调用方按动画偏移算好后，只借用这里的绘制。
#[allow(clippy::too_many_arguments)]
pub fn paint_list_item_flat(
    ui: &mut egui::Ui,
    anim_id: egui::Id,
    rect: egui::Rect,
    label: &str,
    count: Option<i64>,
    selected: bool,
    dragging: bool,
    hovered: bool,
    contains_pointer: bool,
    p: &Palette,
) {
    paint_list_item_impl(
        ui,
        anim_id,
        rect,
        label,
        count,
        selected,
        dragging,
        hovered,
        contains_pointer,
        p,
        false,
    );
}

#[allow(clippy::too_many_arguments)]
fn paint_list_item_impl(
    ui: &mut egui::Ui,
    anim_id: egui::Id,
    rect: egui::Rect,
    label: &str,
    count: Option<i64>,
    selected: bool,
    dragging: bool,
    hovered: bool,
    contains_pointer: bool,
    p: &Palette,
    paint_selected_fill: bool,
) {
    // 拖拽时 hovered 可能被拖动的源控件抢走，用指针位置直接判断
    let drop_hover = dragging && contains_pointer;
    let ctx = ui.ctx();
    // 选中 / 投放目标 / 悬停 三种底色分别按时长过渡，自由叠加互不跳变
    let sel_k = ctx.animate_bool_with_time_and_easing(
        anim_id.with("sel"),
        selected,
        0.14,
        ease_out_quad,
    );
    let drop_k = ctx.animate_bool_with_time_and_easing(
        anim_id.with("drop"),
        drop_hover,
        0.12,
        ease_out_quad,
    );
    let hover_k = ctx.animate_bool_with_time_and_easing(
        anim_id.with("hover"),
        hovered && !selected && !drop_hover,
        0.12,
        ease_out_quad,
    );
    let active_k = sel_k.max(drop_k).max(hover_k);
    let mut fill = Color32::TRANSPARENT;
    fill = mix_color(fill, p.bg_hover, hover_k);
    // 拖放目标：介于悬停与选中之间的底色，和「当前选中」区分
    fill = mix_color(fill, blend(p.bg_hover, p.bg_selected, 0.5), drop_k);
    if paint_selected_fill {
        fill = mix_color(fill, p.bg_selected, sel_k);
    }

    let painter = ui.painter();
    if fill.a() > 0 {
        painter.rect_filled(rect, 6.0, fill);
    }

    // 拖放目标额外描一圈强调色，扫一眼就知道松手会落到这行
    if drop_k > 0.002 {
        painter.rect_stroke(
            rect,
            6.0,
            egui::Stroke::new(1.0, mix_color(Color32::TRANSPARENT, p.accent, drop_k)),
            egui::StrokeKind::Inside,
        );
    }

    let font = egui::FontId::proportional(14.0);
    let text_color = mix_color(p.text_secondary, p.text_primary, active_k);
    // 名字过长时截断：窄侧栏下不能压到右边的计数
    let count_space = if count.is_some() { 46.0 } else { 0.0 };
    let label_width = (rect.width() - 10.0 - count_space).max(16.0);
    let shown = ellipsize(painter, label, &font, label_width);
    painter.text(
        rect.left_center() + egui::vec2(10.0, 0.0),
        egui::Align2::LEFT_CENTER,
        shown,
        font,
        text_color,
    );

    if let Some(c) = count {
        // 计数和分类名用同一套配色逻辑：选中/悬停时提亮，平时用次级灰。
        // 字号 13px，别压成几乎看不见的小灰字（用户明确要求数字要清楚）。
        painter.text(
            rect.right_center() - egui::vec2(10.0, 0.0),
            egui::Align2::RIGHT_CENTER,
            c.to_string(),
            egui::FontId::proportional(13.0),
            text_color,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_cards_get_dedicated_raised_tokens() {
        // 浅色：卡片比画布亮，且只有卡片这一层加了描边和阴影
        assert!(LIGHT.card_bg.r() > LIGHT.canvas.r());
        assert!(LIGHT.card_border.a() > 0);
        assert!(LIGHT.card_shadow.color.a() > 0);
        assert!(LIGHT.card_shadow_hover.color.a() > LIGHT.card_shadow.color.a());
        // 卡片专用底色不能直接复用 bg_card，否则会连带改掉控件底色
        assert_ne!(LIGHT.card_bg, LIGHT.bg_card);
    }

    #[test]
    fn darker_themes_keep_flat_cards() {
        for p in [&DARK, &SAKURA] {
            assert_eq!(p.card_bg, p.bg_card);
            assert_eq!(p.canvas, p.bg_panel);
            assert_eq!(p.card_hover_tint, 0.16);
            assert_eq!(p.card_border.a(), 0);
            assert_eq!(p.card_border_hover.a(), 0);
            assert_eq!(p.card_shadow, egui::Shadow::NONE);
            assert_eq!(p.card_shadow_hover, egui::Shadow::NONE);
        }
    }

    #[test]
    fn mix_palette_hits_both_ends_and_blends_all_channels() {
        // 两端分别等于起点与终点（含阴影 / 数值字段）
        let start = mix_palette(&DARK, &LIGHT, 0.0);
        let end = mix_palette(&DARK, &LIGHT, 1.0);
        assert_eq!(start.bg_panel, DARK.bg_panel);
        assert_eq!(start.accent, DARK.accent);
        assert_eq!(start.card_shadow, DARK.card_shadow);
        assert_eq!(start.name, DARK.name);
        assert_eq!(end.bg_panel, LIGHT.bg_panel);
        assert_eq!(end.card_shadow, LIGHT.card_shadow);
        assert!((end.card_hover_tint - LIGHT.card_hover_tint).abs() < 1e-6);
        assert_eq!(end.name, LIGHT.name);
        // 中点：颜色按通道线性，alpha、悬停混色比例、阴影模糊值也一起过渡
        let mid = mix_palette(&DARK, &LIGHT, 0.5);
        assert_eq!(mid.bg_base, Color32::from_rgb(137, 137, 139));
        assert_eq!(mid.accent_soft.a(), (26 + 30) / 2);
        assert!((mid.card_hover_tint - 0.105).abs() < 1e-6);
        assert_eq!(mid.card_shadow.blur, 2); // 0 → 3 的中点 1.5 四舍五入
        assert_eq!(mid.card_shadow_hover.blur, 6); // 0 → 12 的中点
        // 缓动端点
        assert_eq!(ease_in_out(0.0), 0.0);
        assert_eq!(ease_in_out(1.0), 1.0);
        assert!((ease_in_out(0.5) - 0.5).abs() < 1e-6);
    }
}
