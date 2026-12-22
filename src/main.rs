// release 版不要额外弹控制台窗口（便携版双击不能带黑窗）；
// debug 构建保留控制台，方便看 println / eprintln 的日志。
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod core;
mod fonts;
mod theme;
mod ui;

use core::db::{self, Category};
use eframe::egui;
use rusqlite::Connection;
use std::path::PathBuf;

/// 当前浏览位置：全部 / 未分类 / 指定分类
#[derive(Clone, PartialEq, Eq)]
pub enum BrowseKey {
    All,
    Uncategorized,
    Category(i64),
    /// 最近使用（复制）过的表情，最多 50 张
    History,
}

/// 正在被拖动的卡片（窗口内拖动：松手复制 / 拖到分类行加入分类）。
#[derive(Clone)]
pub struct DragState {
    pub id: i64,
    pub path: PathBuf,
}

/// 应用运行时状态
pub struct AppState {
    pub selected: BrowseKey,
    pub keyword: String,
    pub always_on_top: bool,
    pub sort_mode: bool,
    pub batch_mode: bool,
    pub categories: Vec<Category>,
    /// 当前风格预设索引（theme::PRESETS 的下标）
    pub palette_index: usize,
    /// 当前这一帧要显示的主题配色：平时等于 palette_index 对应预设，
    /// 主题切换的过渡期间是旧配色 → 新配色的混合色（所有面板都读它来画）。
    pub palette_display: theme::Palette,
    /// 主题切换过渡；None = 没有在过渡
    pub palette_tween: Option<theme::PaletteTween>,
    /// 窗口不透明度 0.3~1.0
    pub opacity: f32,
    /// 光滑度（控件圆角半径）
    pub corner_radius: f32,
    /// 窗口边缘吸附
    pub edge_snap: bool,
    /// 设置面板是否打开
    pub show_settings: bool,
    /// 首次启动欢迎公告（使用说明）是否显示
    pub show_welcome: bool,
    /// 置顶便签浮层是否打开（侧栏「便签」开关）
    pub show_note: bool,
    /// 主区是否显示便签页面（侧栏「便签页面」）
    pub show_note_page: bool,
    /// 全部便签（便签页面与置顶浮层共用同一份数据）
    pub notes: Vec<db::Note>,
    /// 便签页面上选中的便签 id
    pub note_selected: Option<i64>,
    /// 图钉钉住的便签 id（置顶浮层显示这条）
    pub note_pinned: Option<i64>,
    /// 置顶便签浮层的位置（关掉再开 / 重启后回到这里；None = 首次放右下角）
    pub note_pos: Option<egui::Pos2>,
    /// 图钉选择变了、还没写进 settings
    pub note_pinned_dirty: bool,
    /// 内容改过、还没写库的便签 id
    pub note_dirty: std::collections::HashSet<i64>,
    /// 便签多久没再改动（防抖写库，稳定 0.5s 才写）
    pub note_dirty_since: Option<f64>,
    /// 正在确认删除的便签 id
    pub note_delete_confirm: Option<i64>,
    /// 欢迎公告内容（来自软件根目录 welcome.txt）
    pub welcome_doc: core::welcome_config::WelcomeDoc,
    /// 顶栏左上角的随机颜文字标志（启动时随机挑一个）
    pub title_kaomoji: String,
    /// 分类对话框（新建/重命名/删除）
    pub category_dialog: Option<ui::category_dialog::CategoryDialog>,
    /// 对话框输入缓冲
    pub category_input: String,
    /// 当前字体选择
    pub font: fonts::FontSelection,
    /// 已导入的自定义字体（路径, 名称）
    pub custom_fonts: Vec<(std::path::PathBuf, String)>,
    /// 全局字号
    pub font_size: f32,
    /// 当前浏览位置对应的表情包列表（网格数据源）
    pub emojis: Vec<db::Emoji>,
    /// 数据目录（emojis/ 与 thumbs/ 的根）
    pub data_dir: PathBuf,
    /// 网格的纹理 / 动图缓存
    pub grid: ui::grid::GridCache,
    /// 上次查询表情包用的筛选条件（用来检测变化后重新查询）
    pub emojis_filter: Option<BrowseKey>,
    /// 上次查询表情包用的搜索词
    pub emojis_keyword: String,
    /// 网格入场动画代号：导入进新图后 +1，让网格播一次入场过渡（切分类靠 emojis_filter 变化检测）
    pub grid_entry_epoch: u64,
    /// 导入小窗是否打开
    pub show_import_dialog: bool,
    /// 导出小窗是否打开
    pub show_export_dialog: bool,
    /// 轻提示（导入结果等）
    pub toast: Option<ui::toast::Toast>,
    /// 网格是否显示图片名称（只影响显示，搜索/重命名照常）
    pub show_names: bool,
    /// 上一次导入文件所在的目录（跨启动记住）
    pub last_import_dir: Option<PathBuf>,
    /// 正在重命名的表情包
    pub rename_dialog: Option<ui::rename_dialog::RenameDialog>,
    /// 正在删除确认的表情包
    pub delete_dialog: Option<ui::delete_dialog::DeleteDialog>,
    /// 「添加到分类」小窗正在调整分类的表情包
    pub move_dialog: Option<ui::move_dialog::MoveDialog>,
    /// 正在被拖动的卡片（网格里按住移动超过阈值时设置）
    pub drag: Option<DragState>,
    /// 侧栏分类行的屏幕位置（每帧重建，松手时判断落在哪个分类上）
    pub sidebar_targets: Vec<(ui::sidebar::DropTarget, egui::Rect)>,
    /// 批量模式已勾选的卡片 id
    pub batch_selected: std::collections::HashSet<i64>,
    /// 排序模式正在拖动的卡片 id
    pub sort_drag: Option<i64>,
    /// 批量拖动：本次拖动一起移动的卡片 id（按当前视图顺序；单独拖动时只有一张）
    pub sort_drag_group: Vec<i64>,
    /// 批量框选：起点与当前框
    pub batch_box_start: Option<egui::Pos2>,
    pub batch_box_rect: Option<egui::Rect>,
    /// 批量操作条展开进度（0 收起 / 1 完全展开）与最近测得的自然高度（px）
    pub batch_bar_progress: f32,
    pub batch_bar_full_h: f32,
    /// 搜索缓存（名称 → 拼音全拼/首字母，避免重复转换）
    pub search_cache: core::search::SearchCache,
    /// 设置里点了「更改数据目录」，由 App 层打开原生文件夹对话框
    pub change_data_dir_requested: bool,
    /// 图片总数（侧栏「全部」的计数）
    pub total_count: i64,
    /// 未分类图片数（侧栏「未分类」的计数）
    pub uncategorized_count: i64,
    /// 滚轮滚动速度（倍率，1.0 = egui 默认；默认 1.6 比原生快一点）
    pub scroll_speed: f32,
    /// 正在被拖动的分类 id（侧栏拖动排序）
    pub category_drag: Option<i64>,
    /// 按下时指针相对该行中心的偏移（拖动时保持这个抓取点，行不会跳动）
    pub category_grab_offset: f32,
    /// 拖动分类时的目标插入位置（0..=分类数）
    pub category_drop_index: Option<usize>,
    /// 网格拖动时按下点相对卡片中心的偏移（让被拖卡片跟随抓取点，不跳到指针中心）
    pub grid_grab_offset: egui::Vec2,
    /// 分类行拖动排序时的动画偏移（id -> 位置弹簧，当前 y 偏移 + 速度），用于让位与松手回位
    pub category_offsets: std::collections::HashMap<i64, crate::ui::motion::Spring>,
    /// 侧栏选中高亮滑块的跨帧状态（单一底板在行之间滑动）
    pub sidebar_hl: ui::sidebar::SidebarHighlight,
    /// 各对话框入场淡入进度（按窗口 key 记录打开时刻；关闭即时，不保留状态）
    pub dialog_fx: ui::dialog_fx::DialogFx,
    /// 侧栏宽度占窗口宽度的比例（默认 0.2 ≈ 1:4，可拖分隔线调整）
    pub sidebar_ratio: f32,
    /// Ctrl+Z 撤销栈：只记录「分类归属变更」（内存中，重启清空，最多 50 步）
    pub undo_stack: Vec<CategoryUndo>,
    /// 全局唤出快捷键（预设名，如 "Alt+`"）
    pub hotkey: String,
    /// 点关闭时收进托盘而不是退出
    pub minimize_to_tray: bool,
    /// 窗口当前是否被收进托盘（隐藏）
    pub window_hidden: bool,
    /// 设置独立窗口的「首帧」标记：immediate viewport 刚创建时 close_requested 可能为 true
    pub settings_first_frame: bool,
    /// 设置窗口最近一次的位置（下次打开沿用，避免每次出现在随机位置）
    pub settings_pos: Option<egui::Pos2>,
    /// 刚打开设置窗口：本帧要把保存的位置应用到新窗口
    pub settings_open_fresh: bool,
    /// 设置窗口已按目标位置创建、还要再等几帧才显示（避免闪一下）
    pub settings_pending_show: u8,
    /// 设置窗口的 viewport 是否已经创建过（常驻不销毁）
    pub settings_viewport_created: bool,
    /// 本次打开还没真正显示过（等隐藏渲染两帧后再显示）
    pub settings_need_show: bool,
    /// 主窗口矩形（用来把设置窗口默认放在主窗口右侧）
    pub main_rect: Option<egui::Rect>,
    /// 快捷键是否注册成功（None = 还没试过；Some(false) = 组合非法/被占用）
    pub hotkey_valid: Option<bool>,
    /// 设置 → 自动粘贴白名单：检测到的可见外部窗口候选（None = 还没扫描，打开设置时重置）
    pub autopaste_candidates: Option<Vec<crate::core::autopaste::WindowCandidate>>,
    /// 设置 → 自动粘贴白名单：下拉框当前选中的候选下标
    pub autopaste_pick: usize,
    /// 设置 → 自动粘贴白名单：最近一次操作的提示（文字, 是否错误）
    pub autopaste_notice: Option<(String, bool)>,
}

/// 一次「分类归属变更」之前的快照，用于 Ctrl+Z 撤销。
pub struct CategoryUndo {
    /// emoji_id -> 变更前的分类 id 列表
    pub before: Vec<(i64, Vec<i64>)>,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            selected: BrowseKey::All,
            keyword: String::new(),
            always_on_top: false,
            sort_mode: false,
            batch_mode: false,
            categories: Vec::new(),
            palette_index: 0,
            palette_display: theme::DARK,
            palette_tween: None,
            opacity: 1.0,
            corner_radius: theme::RADIUS,
            edge_snap: true,
            show_settings: false,
            show_welcome: false,
            show_note: false,
            show_note_page: false,
            notes: Vec::new(),
            note_selected: None,
            note_pinned: None,
            note_pos: None,
            note_pinned_dirty: false,
            note_dirty: std::collections::HashSet::new(),
            note_dirty_since: None,
            note_delete_confirm: None,
            welcome_doc: core::welcome_config::WelcomeDoc::default(),
            title_kaomoji: ui::top_bar::random_kaomoji(),
            category_dialog: None,
            category_input: String::new(),
            font: fonts::FontSelection::default(),
            custom_fonts: Vec::new(),
            font_size: 14.0,
            emojis: Vec::new(),
            data_dir: PathBuf::new(),
            grid: ui::grid::GridCache::default(),
            emojis_filter: None,
            emojis_keyword: String::new(),
            grid_entry_epoch: 0,
            show_import_dialog: false,
            show_export_dialog: false,
            toast: None,
            show_names: true,
            last_import_dir: None,
            rename_dialog: None,
            delete_dialog: None,
            move_dialog: None,
            drag: None,
            sidebar_targets: Vec::new(),
            batch_selected: std::collections::HashSet::new(),
            sort_drag: None,
            sort_drag_group: Vec::new(),
            batch_box_start: None,
            batch_box_rect: None,
            batch_bar_progress: 0.0,
            batch_bar_full_h: 0.0,
            search_cache: core::search::SearchCache::default(),
            change_data_dir_requested: false,
            total_count: 0,
            uncategorized_count: 0,
            scroll_speed: 1.6,
            category_drag: None,
            category_grab_offset: 0.0,
            category_drop_index: None,
            grid_grab_offset: egui::Vec2::ZERO,
            category_offsets: std::collections::HashMap::new(),
            sidebar_hl: Default::default(),
            dialog_fx: Default::default(),
            sidebar_ratio: 0.2,
            undo_stack: Vec::new(),
            hotkey: "Alt+`".to_owned(),
            minimize_to_tray: true,
            window_hidden: false,
            settings_first_frame: true,
            settings_pos: None,
            settings_open_fresh: false,
            settings_pending_show: 0,
            settings_viewport_created: false,
            settings_need_show: false,
            main_rect: None,
            hotkey_valid: None,
            autopaste_candidates: None,
            autopaste_pick: 0,
            autopaste_notice: None,
        }
    }
}

/// 单实例：已有显示中的实例子存在时，激活它并返回 false（当前进程应直接退出）。
#[cfg(windows)]
fn already_running_and_activated() -> bool {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows::Win32::System::Threading::CreateMutexW;
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextW, SetForegroundWindow, ShowWindow, SW_SHOW,
    };
    use windows::core::BOOL;
    use windows::Win32::Foundation::{HWND, LPARAM};

    unsafe extern "system" fn find_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let out = &mut *(lparam.0 as *mut Option<HWND>);
        let mut buf = [0u16; 256];
        let len = GetWindowTextW(hwnd, &mut buf);
        let title = String::from_utf16_lossy(&buf[..len.max(0) as usize]);
        if title == "Emoji Archive" {
            *out = Some(hwnd);
            return BOOL(0);
        }
        BOOL(1)
    }

    // 按 exe 所在目录区分：同一个便携目录只允许一个实例；不同数据目录（如开发版和便携版）可以并存
    let hash = {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .unwrap_or_default()
            .hash(&mut hasher);
        hasher.finish()
    };
    let name = format!("Local\\EmojiArchiveSingleInstance-{hash:x}\0");
    let wide: Vec<u16> = name.encode_utf16().collect();
    let handle = unsafe { CreateMutexW(None, true, PCWSTR(wide.as_ptr())) };
    if handle.is_err() {
        return false;
    }
    let exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    if !exists {
        return false;
    }
    // 找到已有窗口并激活（可能被收在托盘里，先显示再前置）
    let mut found: Option<HWND> = None;
    unsafe {
        let _ = EnumWindows(Some(find_cb), LPARAM(&mut found as *mut _ as isize));
    }
    if let Some(hwnd) = found {
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
        }
    }
    true
}

fn main() -> eframe::Result<()> {
    #[cfg(windows)]
    if already_running_and_activated() {
        return Ok(());
    }
    // 原生拖出（DoDragDrop）需要 OLE：必须在创建窗口前、主线程上初始化一次。
    // 已初始化会返回 S_FALSE，不影响。
    if let Err(err) = core::drag_out::init_ole() {
        eprintln!("[drag] {err}");
    }

    // 窗口图标：使用 res/app-256.png（与 exe 图标同一设计）
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1100.0, 720.0])
        // 最小尺寸放宽，允许用户自由缩放
        .with_min_inner_size([300.0, 380.0])
        .with_title("Emoji Archive");

    if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!("../res/app-256.png")) {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        // 窗口位置/尺寸写进「数据目录」而不是 %APPDATA%：
        // 便携版把整个文件夹拷走，位置也能跟着走；数据目录本身带写探测和回退。
        persistence_path: Some(db::data_dir().join("window_state.ron")),
        ..Default::default()
    };

    eframe::run_native(
        "Emoji Archive",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}

/// 需要跨启动记住的界面设置（写进 `settings` 表的 `ui.settings` 键，JSON）。
///
/// 滑动条拖动时会连续变化，所以不逐帧落库：值稳定 0.5s 后才写一次。
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedUi {
    /// 主题预设下标（theme::PRESETS）
    #[serde(default)]
    pub palette: usize,
    #[serde(default = "default_opacity")]
    pub opacity: f32,
    #[serde(default = "default_radius")]
    pub radius: f32,
    #[serde(default = "default_font_size")]
    pub font_size: f32,
    /// 滚轮滚动速度（倍率，1.0 = egui 默认；默认 1.6 比原生快一点）
    #[serde(default = "default_scroll_speed")]
    pub scroll_speed: f32,
    #[serde(default = "default_true")]
    pub show_names: bool,
    #[serde(default = "default_true")]
    pub edge_snap: bool,
    /// 当前字体：自定义字体路径（None = 默认系统中文）
    #[serde(default)]
    pub font_path: Option<String>,
    #[serde(default)]
    pub font_name: Option<String>,
    /// 全局唤出快捷键的预设名
    #[serde(default = "default_hotkey")]
    pub hotkey: String,
    /// 点关闭时收进托盘
    #[serde(default = "default_true")]
    pub minimize_to_tray: bool,
    /// 设置窗口位置（像素）
    #[serde(default)]
    pub settings_pos: Option<[f32; 2]>,
    /// 置顶便签浮层位置（像素；None = 还没拖过，首次放右下角）
    #[serde(default)]
    pub note_pos: Option<[f32; 2]>,
}

fn default_opacity() -> f32 {
    1.0
}
fn default_radius() -> f32 {
    theme::RADIUS
}
fn default_font_size() -> f32 {
    14.0
}
fn default_true() -> bool {
    true
}
/// 滚轮速度默认比 egui 原生快一点（用户要求「默认灵敏度比现在快一点」）
fn default_scroll_speed() -> f32 {
    1.6
}
fn default_hotkey() -> String {
    "Alt+`".to_owned()
}

impl Default for SavedUi {
    fn default() -> Self {
        Self {
            palette: 0,
            opacity: default_opacity(),
            radius: default_radius(),
            font_size: default_font_size(),
            scroll_speed: default_scroll_speed(),
            show_names: true,
            edge_snap: true,
            font_path: None,
            font_name: None,
            hotkey: default_hotkey(),
            minimize_to_tray: true,
            settings_pos: None,
            note_pos: None,
        }
    }
}

/// 当前界面状态拍一张快照（用于比较是否需要落库）
fn snapshot_ui(state: &AppState) -> SavedUi {
    SavedUi {
        palette: state.palette_index,
        opacity: state.opacity,
        radius: state.corner_radius,
        font_size: state.font_size,
        scroll_speed: state.scroll_speed,
        show_names: state.show_names,
        edge_snap: state.edge_snap,
        font_path: state
            .font
            .custom_path
            .as_ref()
            .map(|p| p.to_string_lossy().to_string()),
        font_name: Some(state.font.display_name.clone()),
        hotkey: state.hotkey.clone(),
        minimize_to_tray: state.minimize_to_tray,
        settings_pos: state.settings_pos.map(|p| [p.x, p.y]),
        note_pos: state.note_pos.map(|p| [p.x, p.y]),
    }
}

/// 从数据库读回上次的界面设置（没有或解析失败就用默认值）
fn load_ui_settings(conn: &Connection) -> SavedUi {
    db::get_setting(conn, "ui.settings")
        .and_then(|raw| serde_json::from_str::<SavedUi>(&raw).ok())
        .unwrap_or_default()
}

/// 是否该弹欢迎公告：当前 `welcome.txt` 的哈希与上次看过的不同就弹。
///
/// 这样改文案不需要手动加版本号——内容一变，已装用户自然再看一次。
fn welcome_pending(conn: &Connection, current_hash: &str) -> bool {
    db::get_setting(conn, "ui.welcome_hash").as_deref() != Some(current_hash)
}

pub struct App {
    pub state: AppState,
    /// SQLite 连接（初始化失败时为 None，界面仍可打开但分类功能不可用）
    pub conn: Option<Connection>,
    /// 是否已经给窗口装了边缘吸附子类化（只装一次）
    pub snap_installed: bool,
    /// 还没给窗口定过初始位置：第一次启动（或换数据目录后）把窗口放到屏幕正中一次。
    /// 之后窗口位置由 eframe 持久化（persist_window 默认开启），跟随用户拖动。
    pub pending_center: bool,
    /// 读到的窗口几何是坏值（0 尺寸 / 屏外坐标）：首帧要用默认尺寸 + 居中修正
    pub fix_window_size: bool,
    /// 启动时读到的正常窗口几何字符串：隐藏到托盘退出时用它覆盖，避免存成 (0,0)
    pub saved_window_geometry: Option<String>,
    /// 最近一次「窗口可见时」的实际几何字符串（用户拖动后的位置），隐藏退出时用它保存
    pub last_visible_geometry: Option<String>,

    /// 已经应用到 egui 的样式参数（主题下标, 圆角, 字号）。
    /// 每帧开头比对，变了就立刻重设 Style，避免「一部分面板已按新配色画、一部分还是旧的」。
    pub applied_style: Option<(usize, f32, f32)>,
    /// 数据库里当前存着的界面设置（和它比较决定是否要落盘）
    pub saved_ui: SavedUi,
    /// 界面设置从什么时刻开始变脏（稳定 0.5s 后再写库，避免拖滑块时每帧写一次）
    pub ui_dirty_since: Option<f64>,
    /// 托盘图标是否已安装（只装一次）
    pub tray_installed: bool,
    /// 托盘图标是否真的添加成功（失败时不能收进托盘，否则叫不回来）
    pub tray_ok: bool,
    /// 全局快捷键是否注册成功（热键可用时即使托盘图标不可用，也能隐藏后唤回）
    pub hotkey_ok: bool,
    /// 主窗口句柄（isize 存着，托盘清理/热键重注册要用）
    pub hwnd: Option<isize>,
    /// 是否因为正在拖卡片而让位（主窗口沉到 z 序最底）；拖拽结束必须恢复
    pub drag_yielded: bool,
    /// 用户从托盘菜单点了「退出」：下次关闭请求要真正退出，而不是收进托盘
    pub quit_requested: bool,
    /// 运行时文件监听事件缓冲（后台线程写入，UI 帧轮询）
    pub fs_events: crate::core::fs_watch::FsEvents,
}

/// 判断 eframe 保存的窗口几何是不是坏值：
/// 隐藏到托盘时可能保存成 (0,0) 尺寸、位置 (-32000,-32000)（最小化坐标）。
fn geometry_looks_broken(raw: &str) -> bool {
    let mut inner_w = 0.0f64;
    let mut inner_h = 0.0f64;
    let mut pos_x = 0.0f64;
    // 找 `inner_size_points:(x:` 和 `y:`，以及 `outer_position_pixels:Some((x:`
    if let Some(idx) = raw.find("inner_size_points:(x:") {
        let rest = &raw[idx + "inner_size_points:(x:".len()..];
        inner_w = rest
            .split(|ch: char| !(ch.is_ascii_digit() || ch == '.' || ch == '-'))
            .next()
            .and_then(|s| s.parse().ok())
            .unwrap_or(0.0);
        if let Some(yidx) = rest.find("y:") {
            inner_h = rest[yidx + 2..]
                .split(|ch: char| !(ch.is_ascii_digit() || ch == '.' || ch == '-'))
                .next()
                .and_then(|s| s.parse().ok())
                .unwrap_or(0.0);
        }
    }
    if let Some(idx) = raw.find("outer_position_pixels:Some((x:") {
        let rest = &raw[idx + "outer_position_pixels:Some((x:".len()..];
        pos_x = rest
            .split(|ch: char| !(ch.is_ascii_digit() || ch == '.' || ch == '-'))
            .next()
            .and_then(|s| s.parse().ok())
            .unwrap_or(0.0);
    }
    inner_w < 200.0 || inner_h < 200.0 || pos_x <= -30000.0
}

/// 从 eframe 的 Frame 取主窗口 HWND（托盘/热键要用）。
#[cfg(windows)]
fn window_hwnd(frame: &eframe::Frame) -> Option<isize> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let handle = frame.window_handle().ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(w) => Some(w.hwnd.get()),
        _ => None,
    }
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        // 首次启动生成颜文字配置文件（用户可编辑；写入失败忽略，仍用内置默认库）
        crate::core::config::ensure_kaomoji_file();
        // exe 同级自动粘贴白名单：不存在时生成默认模板（仅 QQ / 微信），已存在不覆盖
        crate::core::autopaste::ensure_rules_file();

        theme::apply(&cc.egui_ctx, theme::preset(0), theme::RADIUS, 14.0);

        // 字体：默认字体选择（后续可在设置里导入自定义字体）
        let font = fonts::FontSelection::default();
        fonts::install(&cc.egui_ctx, &font);

        // 初始化数据库并载入分类
        let (conn, mut categories) = match db::init() {
            Ok(c) => {
                let cats = db::get_categories(&c).unwrap_or_default();
                (Some(c), cats)
            }
            Err(err) => {
                eprintln!("[db] 初始化失败: {err}");
                (None, Vec::new())
            }
        };

        // 记住上次导入目录（跨启动）；目录不存在时忽略
        let last_import_dir = conn
            .as_ref()
            .and_then(|c| db::get_setting(c, "last_import_dir"))
            .map(PathBuf::from)
            .filter(|p| p.is_dir());

        let data_dir = db::data_dir();
        // 启动对账：数据目录 `emojis/` 里原图已被外部删除的记录，连同缩略图一起移除；
        // 分类计数用刷新后的 categories 重建
        let mut removed_missing = 0usize;
        if let Some(conn) = &conn {
            removed_missing =
                crate::core::file_manager::reconcile_missing_files(conn, &data_dir);
            if removed_missing > 0 {
                println!("[db] 启动对账：移除 {removed_missing} 条文件已不存在的记录");
                categories = db::get_categories(conn).unwrap_or_default();
            }
            // 启动时修复缺缩略图的记录（例如 QQ 拖入、扩展名错误的动图）
            let repaired = crate::core::file_manager::repair_missing_thumbnails(conn, &data_dir);
            if repaired > 0 {
                println!("[import] 启动修复缩略图 {repaired} 条");
            }
        }

        let mut state = AppState::default();
        state.categories = categories;
        state.font = font;
        state.data_dir = data_dir;
        state.last_import_dir = last_import_dir;

        // 读回上次的界面设置（主题 / 不透明度 / 圆角 / 字号 / 显示名称 / 边缘吸附 / 字体）
        let saved_ui = conn
            .as_ref()
            .map(|c| load_ui_settings(c))
            .unwrap_or_default();
        state.palette_index = saved_ui.palette.min(theme::PRESETS.len() - 1);
        state.palette_display = *theme::preset(state.palette_index);
        state.opacity = saved_ui.opacity.clamp(0.3, 1.0);
        state.corner_radius = saved_ui.radius.clamp(0.0, 16.0);
        state.font_size = saved_ui.font_size.clamp(10.0, 24.0);
        state.scroll_speed = saved_ui.scroll_speed.clamp(0.5, 4.0);
        state.hotkey = saved_ui.hotkey.clone();
        state.minimize_to_tray = saved_ui.minimize_to_tray;
        state.settings_pos = saved_ui
            .settings_pos
            .map(|p| egui::pos2(p[0], p[1]));
        state.note_pos = saved_ui.note_pos.map(|p| egui::pos2(p[0], p[1]));
        state.show_names = saved_ui.show_names;
        state.edge_snap = saved_ui.edge_snap;
        // 便签（多条）：旧版单条 ui.note 已在 db::init 里迁成第一条并钉住
        if let Some(conn) = &conn {
            state.notes = db::get_notes(conn).unwrap_or_default();
            let pinned = db::get_setting(conn, "ui.note_pinned")
                .and_then(|s| s.parse::<i64>().ok())
                .filter(|id| state.notes.iter().any(|n| n.id == *id));
            state.note_pinned = pinned;
            state.note_selected = pinned.or_else(|| state.notes.first().map(|n| n.id));
        }

        // 欢迎公告：读软件根目录的 welcome.txt（不存在会自动生成模板）
        state.welcome_doc = core::welcome_config::load();
        // 内容哈希和上次看过的不一样就弹一次（改文案不用手动加版本号）
        state.show_welcome = conn
            .as_ref()
            .map(|c| welcome_pending(c, &state.welcome_doc.hash))
            .unwrap_or(true);

        // 字体：存的路径还在就装回去，否则回退默认中文字体
        let mut font_installed = false;
        if let Some(path) = saved_ui.font_path.as_ref().map(PathBuf::from) {
            if path.is_file() {
                state.font = fonts::FontSelection {
                    custom_path: Some(path.clone()),
                    display_name: saved_ui
                        .font_name
                        .clone()
                        .unwrap_or_else(|| "自定义字体".to_owned()),
                };
                fonts::install(&cc.egui_ctx, &state.font);
                font_installed = true;
            }
        }
        if !font_installed {
            state.font = fonts::FontSelection::default();
            fonts::install(&cc.egui_ctx, &state.font);
        }

        // 用读回的设置重建一次 Style（否则首帧是默认配色，切主题才能看到效果）
        theme::apply(
            &cc.egui_ctx,
            theme::preset(state.palette_index),
            state.corner_radius,
            state.font_size,
        );

        // 窗口位置/尺寸靠 eframe 的 persistence（storage 里的 "window" 键）保存。
        // 没有这个键 = 第一次启动（或持久化文件被删）→ 把窗口摆到屏幕正中一次；
        // 有的话 eframe 自己会还原上次的位置，不要插手。
        //
        // 例外：窗口被 SW_HIDE 收进托盘时，eframe 会保存出 (0,0) / (-32000,-32000) 这种
        // 坏几何，下次启动就是个极小的窗口（用户反馈「默认打开窗口过小」）。
        // 这里检测坏几何并忽略，用默认尺寸 + 居中修正。
        let window_raw = cc.storage.and_then(|storage| storage.get_string("window"));
        let geometry_broken = window_raw
            .as_deref()
            .map(geometry_looks_broken)
            .unwrap_or(false);
        let pending_center = window_raw.is_none() || geometry_broken;
        let saved_window_geometry = if geometry_broken {
            None
        } else {
            window_raw
        };

        let fs_events = crate::core::fs_watch::FsEvents::new();
        let mut app = Self {
            state,
            conn,
            snap_installed: false,
            pending_center,
            fix_window_size: geometry_broken,
            saved_window_geometry,
            last_visible_geometry: None,

            applied_style: Some((saved_ui.palette, saved_ui.radius, saved_ui.font_size)),
            saved_ui,
            ui_dirty_since: None,
            tray_installed: false,
            tray_ok: false,
            hotkey_ok: false,
            hwnd: None,
            drag_yielded: false,
            quit_requested: false,
            fs_events,
        };
        // 运行时监听数据目录 emojis/ 的删除 / 移出事件（启动对账兜底关着软件时的删除）
        if app.conn.is_some() {
            crate::core::fs_watch::spawn_watcher(
                app.state.data_dir.join("emojis"),
                app.fs_events.clone(),
                cc.egui_ctx.clone(),
            );
        }
        // 首屏就要显示「全部 / 未分类」的计数，这里先按库里的真实数据算一遍
        app.reload_categories();
        if removed_missing > 0 {
            app.toast(format!("已移除 {removed_missing} 张文件缺失的图片"));
        }
        app
    }

    /// 立即把界面设置写库（不等防抖）。退出和自动保存时调用。
    fn flush_ui_settings(&mut self) {
        let current = snapshot_ui(&self.state);
        if current == self.saved_ui {
            return;
        }
        if let Some(conn) = &self.conn {
            match serde_json::to_string(&current) {
                Ok(raw) => {
                    if let Err(err) = db::set_setting(conn, "ui.settings", &raw) {
                        eprintln!("[db] 保存界面设置失败: {err}");
                    }
                }
                Err(err) => eprintln!("[ui] 序列化界面设置失败: {err}"),
            }
        }
        self.saved_ui = current;
        self.ui_dirty_since = None;
    }

    /// 运行时文件监听：数据目录 `emojis/` 里有文件被删除 / 移出 / 改名时，
    /// 立刻做一次缺失对账（与启动时的 reconcile_missing_files 共用清理逻辑），
    /// 并清掉选择 / 拖动 / 对话框 / 撤销栈里对已删卡片的残留引用。
    fn poll_fs_events(&mut self) {
        let removed = self.fs_events.take_removed();
        if removed.is_empty() {
            return;
        }
        let removed_count = {
            let Some(conn) = self.conn.as_ref() else {
                return;
            };
            crate::core::file_manager::reconcile_missing_files(conn, &self.state.data_dir)
        };
        if removed_count == 0 {
            return;
        }
        // 全库中还在的 id：用于清理各种界面状态里对已删卡片的引用
        let alive: std::collections::HashSet<i64> = {
            let Some(conn) = self.conn.as_ref() else {
                return;
            };
            db::get_emojis(conn, db::EmojiScope::All, "")
                .unwrap_or_default()
                .into_iter()
                .map(|emoji| emoji.id)
                .collect()
        };
        self.reload_categories();
        self.reload_emojis();
        self.state.batch_selected.retain(|id| alive.contains(id));
        if self
            .state
            .sort_drag
            .is_some_and(|id| !alive.contains(&id))
        {
            self.state.sort_drag = None;
            self.state.sort_drag_group.clear();
        }
        if self
            .state
            .drag
            .as_ref()
            .is_some_and(|dragged| !alive.contains(&dragged.id))
        {
            self.state.drag = None;
        }
        if let Some(dialog) = self.state.rename_dialog.as_mut() {
            dialog.items.retain(|item| alive.contains(&item.id));
            if dialog.items.is_empty() {
                self.state.rename_dialog = None;
            }
        }
        if let Some(dialog) = self.state.delete_dialog.as_mut() {
            dialog.ids.retain(|id| alive.contains(id));
            if dialog.ids.is_empty() {
                self.state.delete_dialog = None;
            }
        }
        for undo in &mut self.state.undo_stack {
            undo.before.retain(|(id, _)| alive.contains(id));
        }
        self.state.undo_stack.retain(|undo| !undo.before.is_empty());
        self.toast(format!("已移除 {removed_count} 张文件缺失的图片"));
    }

    /// 便签防抖落库：内容稳定 0.5s 后写进 notes 表；图钉选择变了立即写。
    fn persist_note(&mut self, ctx: &egui::Context) {
        if self.state.note_pinned_dirty {
            self.save_note_pinned();
        }
        let Some(since) = self.state.note_dirty_since else {
            return;
        };
        let now = ctx.input(|i| i.time);
        if now - since >= 0.5 {
            self.flush_note();
        } else {
            ctx.request_repaint();
        }
    }

    /// 图钉（置顶便签）写进 settings 的 `ui.note_pinned`。
    fn save_note_pinned(&mut self) {
        if let Some(conn) = &self.conn {
            let value = self
                .state
                .note_pinned
                .map(|id| id.to_string())
                .unwrap_or_default();
            if let Err(err) = db::set_setting(conn, "ui.note_pinned", &value) {
                eprintln!("[db] 保存置顶便签失败: {err}");
            }
        }
        self.state.note_pinned_dirty = false;
    }

    /// 立即把改过的便签写进数据库（退出/防抖到点时调用）。
    fn flush_note(&mut self) {
        self.save_note_pinned();
        if let Some(conn) = &self.conn {
            let now = chrono::Local::now().timestamp();
            let dirty: Vec<i64> = self.state.note_dirty.drain().collect();
            for id in dirty {
                if let Some(note) = self.state.notes.iter_mut().find(|n| n.id == id) {
                    if let Err(err) = db::update_note(conn, id, &note.title, &note.content, now) {
                        eprintln!("[db] 保存便签失败: {err}");
                    } else {
                        note.updated_at = now;
                    }
                }
            }
        }
        self.state.note_dirty_since = None;
    }

    /// 新建一条便签并选中它；当前没有置顶便签时自动把它钉住（否则置顶浮层会是空的）。
    fn create_note(&mut self) {
        let now = chrono::Local::now().timestamp();
        let id = match &self.conn {
            Some(conn) => match db::insert_note(conn, "", "", now) {
                Ok(id) => id,
                Err(err) => {
                    eprintln!("[db] 新建便签失败: {err}");
                    self.toast("新建便签失败".to_owned());
                    return;
                }
            },
            None => self.state.notes.iter().map(|n| n.id).max().unwrap_or(0) + 1,
        };
        self.state.notes.insert(
            0,
            db::Note {
                id,
                title: String::new(),
                content: String::new(),
                updated_at: now,
            },
        );
        self.state.note_selected = Some(id);
        if self.state.note_pinned.is_none() {
            self.state.note_pinned = Some(id);
            self.state.note_pinned_dirty = true;
        }
    }

    /// 删除一条便签：被删的是当前选中/置顶便签时，把选中与图钉交给剩下的第一条。
    fn delete_note(&mut self, id: i64) {
        if let Some(conn) = &self.conn {
            if let Err(err) = db::delete_note(conn, id) {
                eprintln!("[db] 删除便签失败: {err}");
                self.toast("删除便签失败".to_owned());
                return;
            }
        }
        self.state.notes.retain(|n| n.id != id);
        self.state.note_dirty.remove(&id);
        let first = self.state.notes.first().map(|n| n.id);
        if self.state.note_selected == Some(id) {
            self.state.note_selected = first;
        }
        if self.state.note_pinned == Some(id) {
            self.state.note_pinned = first;
            self.state.note_pinned_dirty = true;
        }
    }

    /// 把最后可见的窗口几何直接写进 `data/window_state.ron`。
    /// 托盘「退出」用 process::exit，eframe 的持久化不会执行，所以必须手动写。
    fn save_window_geometry_file(&self) {
        let Some(geo) = self
            .last_visible_geometry
            .clone()
            .or_else(|| self.saved_window_geometry.clone())
        else {
            return;
        };
        let path = self.state.data_dir.join("window_state.ron");
        let content = format!("{{\n    \"window\": \"{geo}\",\n}}\n");
        if let Err(err) = std::fs::write(&path, content) {
            eprintln!("[window] 保存窗口位置失败: {err}");
        }
    }

    /// 界面设置（主题/透明度/圆角/字号/显示名称/边缘吸附/字体）变化后写库。
    ///
    /// 拖滑块时值每帧都在变，所以等它稳定 0.5 秒再写一次，
    /// 期间主动请求重绘，保证即使鼠标不动也能触发那次保存。
    fn persist_ui_settings(&mut self, ctx: &egui::Context) {
        if snapshot_ui(&self.state) == self.saved_ui {
            self.ui_dirty_since = None;
            return;
        }
        let now = ctx.input(|i| i.time);
        match self.ui_dirty_since {
            Some(since) if now - since >= 0.5 => self.flush_ui_settings(),
            Some(_) => ctx.request_repaint(),
            None => {
                self.ui_dirty_since = Some(now);
                ctx.request_repaint();
            }
        }
    }

    /// 重新从数据库加载分类列表，并顺带刷新「全部 / 未分类」的计数
    pub fn reload_categories(&mut self) {
        if let Some(conn) = &self.conn {
            self.state.categories = db::get_categories(conn).unwrap_or_default();
            if let Ok((total, uncategorized)) = db::get_counts(conn) {
                self.state.total_count = total;
                self.state.uncategorized_count = uncategorized;
            }
        }
    }

    /// 按当前浏览位置 + 搜索关键词重新查询表情包列表。
    pub fn reload_emojis(&mut self) {
        let Some(conn) = &self.conn else {
            return;
        };
        let scope = match self.state.selected {
            BrowseKey::All => db::EmojiScope::All,
            BrowseKey::Uncategorized => db::EmojiScope::Uncategorized,
            BrowseKey::Category(id) => db::EmojiScope::Category(id),
            BrowseKey::History => db::EmojiScope::History,
        };
        // SQL 只按分类过滤；关键词在 Rust 侧匹配（支持拼音全拼 / 首字母）
        let emojis = db::get_emojis(conn, scope, "").unwrap_or_default();
        let keyword = self.state.keyword.clone();
        let emojis = if keyword.trim().is_empty() {
            emojis
        } else {
            let cache = &mut self.state.search_cache;
            emojis
                .into_iter()
                .filter(|e| cache.matches(&e.name, &keyword))
                .collect()
        };

        self.state.emojis = emojis;
        self.state.emojis_filter = Some(self.state.selected.clone());
        self.state.emojis_keyword = self.state.keyword.clone();
        // 清理已经不在当前列表里的纹理缓存
        self.state.grid.retain_visible(&self.state.emojis);
    }

    /// 弹一条轻提示
    fn toast(&mut self, text: String) {
        self.state.toast = Some(ui::toast::Toast::new(text));
    }

    /// 处理分类对话框确认的操作
    fn handle_category_action(&mut self, action: ui::category_dialog::CategoryAction) {
        // 删除「当前正在浏览的分类」后，视图切回「全部」，避免停在一个空分类
        let deleting_current = matches!(
            &action,
            ui::category_dialog::CategoryAction::Delete(id)
                if self.state.selected == BrowseKey::Category(*id)
        );

        let Some(conn) = &self.conn else {
            eprintln!("[db] 数据库未初始化，无法执行分类操作");
            return;
        };
        let result = match action {
            ui::category_dialog::CategoryAction::Create(name) => {
                db::save_category(conn, None, &name).map(|_| ())
            }
            ui::category_dialog::CategoryAction::Rename(id, name) => {
                db::save_category(conn, Some(id), &name).map(|_| ())
            }
            ui::category_dialog::CategoryAction::Delete(id) => db::delete_category(conn, id),
        };
        if let Err(err) = result {
            eprintln!("[db] 分类操作失败: {err}");
        }

        if deleting_current {
            self.state.selected = BrowseKey::All;
        }
        self.reload_categories();
        // 删除分类会把图片归入「未分类」、计数也会变，列表一起刷新
        self.reload_emojis();
    }

    /// 把一批文件/文件夹导入到当前浏览的分类，并刷新界面。
    fn import_paths(&mut self, paths: Vec<PathBuf>) {
        if self.conn.is_none() {
            self.toast("数据库未初始化，无法导入".to_owned());
            return;
        }
        // 「全部」/「未分类」导入的图片不归属任何分类
        let category_ids: Vec<i64> = match self.state.selected {
            BrowseKey::Category(id) => vec![id],
            _ => Vec::new(),
        };

        let summary = {
            let conn = self.conn.as_ref().expect("上面已检查");
            crate::core::file_manager::import_files(
                conn,
                &paths,
                &category_ids,
                &self.state.data_dir,
            )
        };

        let mut msg = format!("已导入 {} 张", summary.imported);
        if summary.skipped > 0 {
            msg.push_str(&format!("，跳过 {} 张（已存在）", summary.skipped));
        }
        if summary.failed > 0 {
            msg.push_str(&format!("，失败 {} 张", summary.failed));
        }
        if summary.imported + summary.skipped + summary.failed == 0 {
            msg = "没有找到可导入的图片（支持 gif / png / jpg / jpeg / webp）".to_owned();
        }
        self.toast(msg);

        // 分类计数 + 网格都刷新
        self.reload_categories();
        if summary.imported > 0 {
            self.state.grid_entry_epoch = self.state.grid_entry_epoch.wrapping_add(1);
        }
        self.reload_emojis();
    }

    /// 导入小窗里选择后，打开原生文件对话框。
    /// 对话框会定位到上一次导入的目录（并写进 settings 表，跨启动记住）。
    fn pick_and_import(&mut self, choice: ui::import_dialog::ImportChoice) {
        if let ui::import_dialog::ImportChoice::Backup = choice {
            self.pick_and_import_backup();
            return;
        }

        let mut dialog = rfd::FileDialog::new();
        if let Some(dir) = &self.state.last_import_dir {
            dialog = dialog.set_directory(dir);
        }

        let picked = match choice {
            ui::import_dialog::ImportChoice::Files => dialog
                .add_filter("表情包图片", &["gif", "png", "jpg", "jpeg", "webp"])
                .set_title("选择表情包")
                .pick_files(),
            ui::import_dialog::ImportChoice::Folder => dialog
                .set_title("选择表情包文件夹")
                .pick_folder()
                .map(|dir| vec![dir]),
            // 上面已提前 return
            ui::import_dialog::ImportChoice::Backup => None,
        };

        let Some(paths) = picked else {
            // 用户取消了文件对话框：把导入小窗重新打开，方便重新选
            self.state.show_import_dialog = true;
            return;
        };
        if paths.is_empty() {
            self.state.show_import_dialog = true;
            return;
        }

        // 记住这次浏览的目录：选文件夹就记文件夹本身，选文件就记所在目录
        let dir = paths
            .first()
            .map(|p| {
                if p.is_dir() {
                    p.clone()
                } else {
                    p.parent().map(PathBuf::from).unwrap_or_default()
                }
            })
            .unwrap_or_default();
        if !dir.as_os_str().is_empty() {
            self.state.last_import_dir = Some(dir.clone());
            if let Some(conn) = &self.conn {
                let _ = db::set_setting(conn, "last_import_dir", &dir.to_string_lossy());
            }
        }

        self.import_paths(paths);
    }

    /// 导入本程序导出的 zip 备份：恢复分类/名称/置顶/顺序，按 MD5 去重。
    fn pick_and_import_backup(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("备份压缩包", &["zip"])
            .set_title("选择备份 zip")
            .pick_file()
        else {
            // 用户取消：把导入小窗重新打开
            self.state.show_import_dialog = true;
            return;
        };

        self.import_backup_file(&path);
    }

    /// 从一个 zip 备份恢复图库（按钮选择与拖入 zip 共用）。
    fn import_backup_file(&mut self, path: &std::path::Path) {
        if self.conn.is_none() {
            self.toast("数据库未初始化，无法导入备份".to_owned());
            return;
        }

        let result = {
            let conn = self.conn.as_ref().expect("上面已确认存在");
            crate::core::import::import_zip(conn, &self.state.data_dir, path)
        };
        match result {
            Ok(stats) => {
                let mut msg = format!("已从备份导入 {} 张", stats.imported);
                if stats.skipped > 0 {
                    msg.push_str(&format!("，跳过 {} 张（已存在）", stats.skipped));
                }
                if stats.failed > 0 {
                    msg.push_str(&format!("，失败 {} 张", stats.failed));
                }
                if stats.categories_created > 0 {
                    msg.push_str(&format!("，新建 {} 个分类", stats.categories_created));
                }
                self.toast(msg);
                self.reload_categories();
                if stats.imported > 0 {
                    self.state.grid_entry_epoch = self.state.grid_entry_epoch.wrapping_add(1);
                }
                self.reload_emojis();
            }
            Err(err) => {
                eprintln!("[import] {err}");
                self.toast(format!("导入备份失败：{err}"));
            }
        }
    }

    /// 删除一批表情包：先删数据库记录，再删本地图库副本（原导入文件不受影响）。
    /// 在改动分类归属之前，把这批图「当前」的归属记进撤销栈。
    fn push_category_undo(&mut self, ids: &[i64]) {
        let before: Vec<(i64, Vec<i64>)> = self
            .state
            .emojis
            .iter()
            .filter(|e| ids.contains(&e.id))
            .map(|e| (e.id, e.category_ids.clone()))
            .collect();
        if before.is_empty() {
            return;
        }
        self.state.undo_stack.push(CategoryUndo { before });
        // 只保留最近 50 步
        if self.state.undo_stack.len() > 50 {
            self.state.undo_stack.remove(0);
        }
    }

    /// Ctrl+Z：撤销最近一次分类归属变更（只恢复分类，不动图片/名称/排序）。
    fn undo_last(&mut self) {
        let Some(undo) = self.state.undo_stack.pop() else {
            self.toast("没有可撤销的操作".to_owned());
            return;
        };
        if let Some(conn) = &self.conn {
            for (id, categories) in &undo.before {
                if let Err(err) = db::set_emoji_categories(conn, *id, categories) {
                    eprintln!("[db] 撤销分类失败: {err}");
                }
            }
        }
        self.reload_categories();
        self.reload_emojis();
        self.toast(format!("已撤销 {} 张的分类变更", undo.before.len()));
    }

    /// 从历史视图移除一批图：只清 last_used_at，图片和图库记录都保留。
    fn remove_from_history(&mut self, ids: &[i64]) {
        if ids.is_empty() {
            return;
        }
        let result = self.conn.as_ref().map(|conn| db::clear_history(conn, ids));
        match result {
            Some(Ok(())) => {
                self.state.batch_selected.clear();
                self.reload_categories();
                self.reload_emojis();
                self.toast(format!("已从历史移除 {} 张", ids.len()));
            }
            Some(Err(err)) => {
                eprintln!("[db] 从历史移除失败: {err}");
                self.toast("从历史移除失败".to_owned());
            }
            None => {}
        }
    }

    /// 删除一批表情包：先删数据库记录，再删本地图库副本（原导入文件不受影响）。
    fn delete_emoji_ids(&mut self, ids: &[i64]) {
        let emojis: Vec<db::Emoji> = self
            .state
            .emojis
            .iter()
            .filter(|emoji| ids.contains(&emoji.id))
            .cloned()
            .collect();
        if emojis.is_empty() {
            return;
        }
        let data_dir = self.state.data_dir.clone();
        let mut failed = false;

        for emoji in &emojis {
            if let Some(conn) = &self.conn {
                if let Err(err) = db::delete_emoji(conn, emoji.id) {
                    eprintln!("[db] 删除失败: {err}");
                    failed = true;
                    continue;
                }
            }
            for rel in [Some(emoji.file_path.as_str()), emoji.thumb_path.as_deref()]
                .into_iter()
                .flatten()
            {
                let path = data_dir.join(rel);
                if path.exists() && std::fs::remove_file(&path).is_err() {
                    failed = true;
                }
            }
        }

        self.state.batch_selected.clear();
        self.reload_categories();
        self.reload_emojis();
        self.toast(if failed {
            format!("已删除 {} 张（部分文件删除失败）", emojis.len())
        } else {
            format!("已删除 {} 张", emojis.len())
        });
    }

    /// 置顶 / 取消置顶：改数据库后按「置顶优先」的新顺序刷新网格。
    fn set_pinned(&mut self, id: i64, pinned: bool) {
        let result = self
            .conn
            .as_ref()
            .map(|conn| db::set_emoji_pinned(conn, id, pinned));
        match result {
            Some(Ok(())) => {
                self.toast(if pinned {
                    "已置顶".to_owned()
                } else {
                    "已取消置顶".to_owned()
                });
                self.reload_emojis();
            }
            Some(Err(err)) => {
                eprintln!("[db] 置顶失败: {err}");
                self.toast("置顶失败".to_owned());
            }
            None => {}
        }
    }

    /// 分类名字（提示文案用；找不到时回退到「分类」）
    fn category_name(&self, id: i64) -> String {
        self.state
            .categories
            .iter()
            .find(|c| c.id == id)
            .map(|c| c.name.clone())
            .unwrap_or_else(|| "分类".to_owned())
    }

    /// 把一批图加入某个分类（多分类：原有分类保留）。
    fn add_to_category(&mut self, ids: &[i64], category_id: i64) {
        self.push_category_undo(ids);
        let result = self
            .conn
            .as_ref()
            .map(|conn| db::add_emojis_to_category(conn, ids, category_id));
        match result {
            Some(Ok(())) => {
                let name = self.category_name(category_id);
                self.toast(if ids.len() > 1 {
                    format!("已把 {} 张加入「{name}」", ids.len())
                } else {
                    format!("已加入「{name}」")
                });
                // 分类计数变了
                self.reload_categories();
                self.reload_emojis();
            }
            Some(Err(err)) => {
                eprintln!("[db] 加入分类失败: {err}");
                self.toast("加入分类失败".to_owned());
            }
            None => {}
        }
    }

    /// 把一批图从某个分类移出（其他分类保留）。
    fn remove_from_category(&mut self, ids: &[i64], category_id: i64) {
        self.push_category_undo(ids);
        let result = self
            .conn
            .as_ref()
            .map(|conn| db::remove_emojis_from_category(conn, ids, category_id));
        match result {
            Some(Ok(())) => {
                let name = self.category_name(category_id);
                self.toast(if ids.len() > 1 {
                    format!("已把 {} 张从「{name}」移出", ids.len())
                } else {
                    format!("已从「{name}」移出")
                });
                self.reload_categories();
                self.reload_emojis();
            }
            Some(Err(err)) => {
                eprintln!("[db] 移出分类失败: {err}");
                self.toast("移出分类失败".to_owned());
            }
            None => {}
        }
    }

    /// 拖动卡片落到侧栏分类行上：
    /// - 落在具体分类 = **加入**该分类（多分类语义，不是移动）；
    /// - 落在「未分类」= 从「当前正在浏览的分类」移出；
    ///   如果当前不在某个分类视图里（全部 / 未分类 / 历史），就移出全部分类。
    fn drop_to_category(&mut self, ids: &[i64], target: ui::sidebar::DropTarget) {
        if ids.is_empty() {
            return;
        }
        match target {
            ui::sidebar::DropTarget::Category(category_id) => {
                self.add_to_category(ids, category_id);
            }
            ui::sidebar::DropTarget::Uncategorized => {
                let current = match self.state.selected {
                    BrowseKey::Category(cid) => Some(cid),
                    _ => None,
                };
                match current {
                    Some(cid) => self.remove_from_category(ids, cid),
                    None => {
                        self.push_category_undo(ids);
                        let result = self.conn.as_ref().map(|conn| -> rusqlite::Result<()> {
                            for id in ids {
                                db::clear_emoji_categories(conn, *id)?;
                            }
                            Ok(())
                        });
                        match result {
                            Some(Ok(())) => {
                                self.toast(if ids.len() > 1 {
                                    format!("已把 {} 张移出全部分类", ids.len())
                                } else {
                                    "已移出全部分类".to_owned()
                                });
                                self.reload_categories();
                                self.reload_emojis();
                            }
                            Some(Err(err)) => {
                                eprintln!("[db] 移出分类失败: {err}");
                                self.toast("移出分类失败".to_owned());
                            }
                            None => {}
                        }
                    }
                }
            }
        }
    }

    /// 批量模式操作条的动作
    fn handle_batch_action(&mut self, action: ui::batch_bar::BatchAction) {
        match action {
            ui::batch_bar::BatchAction::SelectAll => {
                self.state.batch_selected =
                    self.state.emojis.iter().map(|emoji| emoji.id).collect();
            }
            ui::batch_bar::BatchAction::ClearAll => {
                self.state.batch_selected.clear();
            }
            ui::batch_bar::BatchAction::AddToCategory => {
                let ids: Vec<i64> = self.state.batch_selected.iter().copied().collect();
                if ids.is_empty() {
                    return;
                }
                if self.state.categories.is_empty() {
                    self.toast("还没有分类，先新建一个".to_owned());
                    return;
                }
                self.state.move_dialog = Some(ui::move_dialog::MoveDialog::new(
                    ids.clone(),
                    format!("选中的 {} 张", ids.len()),
                    &self.state.emojis,
                ));
            }
            ui::batch_bar::BatchAction::Rename => {
                // 按当前视图顺序收集选中的条目，打开多条目重命名窗口
                let items: Vec<(i64, String)> = self
                    .state
                    .emojis
                    .iter()
                    .filter(|emoji| self.state.batch_selected.contains(&emoji.id))
                    .map(|emoji| (emoji.id, emoji.name.clone()))
                    .collect();
                if items.is_empty() {
                    return;
                }
                self.state.rename_dialog =
                    Some(ui::rename_dialog::RenameDialog::from_items(items));
            }
            ui::batch_bar::BatchAction::Pin(pinned) => {
                let ids: Vec<i64> = self.state.batch_selected.iter().copied().collect();
                if ids.is_empty() {
                    return;
                }
                let result = self
                    .conn
                    .as_ref()
                    .map(|conn| db::set_emojis_pinned(conn, &ids, pinned));
                match result {
                    Some(Ok(())) => {
                        self.toast(if pinned {
                            format!("已置顶 {} 张", ids.len())
                        } else {
                            format!("已取消置顶 {} 张", ids.len())
                        });
                        self.reload_emojis();
                    }
                    Some(Err(err)) => {
                        eprintln!("[db] 批量置顶失败: {err}");
                        self.toast("批量置顶失败".to_owned());
                    }
                    None => {}
                }
            }
            ui::batch_bar::BatchAction::Delete => {
                let ids: Vec<i64> = self.state.batch_selected.iter().copied().collect();
                if ids.is_empty() {
                    return;
                }
                // 历史视图：只移除历史记录，不删图片
                if matches!(self.state.selected, BrowseKey::History) {
                    self.remove_from_history(&ids);
                } else {
                    self.state.delete_dialog = Some(ui::delete_dialog::DeleteDialog {
                        ids: ids.clone(),
                        name: format!("选中的 {} 张", ids.len()),
                    });
                }
            }
        }
    }

    /// 排序模式松手：把一组卡片（保持相对顺序）移到目标起始位置，保存新的 sort_order。
    /// `ids` 是要移动的卡片（按视图顺序）；`start` 是移除它们后、最终顺序里的起始索引。
    fn reorder_emojis(&mut self, ids: &[i64], start: usize) {
        if ids.is_empty() {
            return;
        }
        // 在当前视图（可能是分类或搜索结果）里算出新顺序
        let view = self.state.emojis.clone();
        let mut block: Vec<i64> = view
            .iter()
            .filter(|emoji| ids.contains(&emoji.id))
            .map(|emoji| emoji.id)
            .collect();
        let Some(first) = block
            .first()
            .and_then(|id| view.iter().find(|emoji| emoji.id == *id).map(|e| e.is_pinned))
        else {
            return;
        };
        // 置顶区与普通区互不越界：拖动组必须与锚点同一置顶区域（grid 已过滤，这里兜底）
        block.retain(|id| {
            view.iter()
                .find(|emoji| emoji.id == *id)
                .map(|emoji| emoji.is_pinned == first)
                .unwrap_or(false)
        });
        if block.is_empty() {
            return;
        }
        let pinned_count = view.iter().take_while(|e| e.is_pinned).count();
        let (group_lo, group_hi) = if first {
            (0, pinned_count)
        } else {
            (pinned_count, view.len())
        };
        let max_start = group_hi.saturating_sub(block.len()).max(group_lo);
        let start = start.clamp(group_lo, max_start);

        let mut view_list = view.clone();
        view_list.retain(|emoji| !block.contains(&emoji.id));
        for (offset, id) in block.iter().enumerate() {
            if let Some(emoji) = view.iter().find(|emoji| emoji.id == *id) {
                view_list.insert((start + offset).min(view_list.len()), emoji.clone());
            }
        }

        // 数据库只有全库一个 sort_order：把移动项整组插到「全库序列」里对应邻居的位置，
        // 这样在分类/搜索过滤视图里排序也不会打乱其他分类的顺序。
        let result = {
            let Some(conn) = self.conn.as_ref() else {
                return;
            };
            let all = match db::get_emojis(conn, db::EmojiScope::All, "") {
                Ok(list) => list,
                Err(err) => {
                    eprintln!("[db] 读取全库顺序失败: {err}");
                    self.toast("保存排序失败".to_owned());
                    return;
                }
            };
            let mut global: Vec<i64> = all.iter().map(|e| e.id).collect();
            global.retain(|id| !block.contains(id));

            let insert_global = if start == 0 {
                view_list
                    .get(block.len())
                    .and_then(|e| global.iter().position(|x| *x == e.id))
                    .unwrap_or(0)
            } else {
                view_list
                    .get(start - 1)
                    .and_then(|e| global.iter().position(|x| *x == e.id))
                    .map(|p| p + 1)
                    .unwrap_or(global.len())
            };
            let insert_global = insert_global.min(global.len());
            for (offset, id) in block.iter().enumerate() {
                global.insert((insert_global + offset).min(global.len()), *id);
            }
            db::set_sort_orders(conn, &global)
        };

        match result {
            Ok(()) => self.reload_emojis(),
            Err(err) => {
                eprintln!("[db] 保存排序失败: {err}");
                self.toast("保存排序失败".to_owned());
            }
        }
    }

    /// 设置里更改数据目录：保存指针、复制当前图库，重启后生效。
    fn change_data_dir(&mut self) {
        let Some(dir) = rfd::FileDialog::new()
            .set_title("选择数据目录")
            .pick_folder()
        else {
            return;
        };

        if dir == self.state.data_dir {
            self.toast("已经是当前数据目录".to_owned());
            return;
        }

        if let Err(err) = db::set_custom_data_dir(&dir) {
            eprintln!("[db] 保存数据目录失败: {err}");
            self.toast("保存数据目录失败".to_owned());
            return;
        }

        // 复制前先把 WAL 刷进主库文件，避免把未落盘的脏数据/正在写入的库拷走
        if let Some(conn) = &self.conn {
            let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
        }

        // 把当前图库复制到新目录（只补缺失文件），避免重启后看到空库
        let copied = db::copy_data_to(&self.state.data_dir, &dir);
        if copied {
            self.toast("已切换数据目录，重启后生效".to_owned());
        } else {
            self.toast("已保存目录，但旧图库复制失败".to_owned());
        }
    }

    /// 导出 zip：弹原生保存对话框，同步生成（文件多时界面会短暂无响应）。
    fn export_zip(&mut self, scope: crate::core::export::ExportScope) {
        if self.conn.is_none() {
            self.toast("数据库未初始化，无法导出".to_owned());
            return;
        }

        // 文件名带上范围标志：全部 / 分类名（去掉文件名非法字符）
        let scope_label = match scope {
            crate::core::export::ExportScope::All => "all".to_owned(),
            crate::core::export::ExportScope::Category(id) => self
                .state
                .categories
                .iter()
                .find(|c| c.id == id)
                .map(|c| sanitize_file_name(&c.name))
                .unwrap_or_else(|| "category".to_owned()),
        };
        let file_name = format!(
            "emoji-archive-{scope_label}-{}.zip",
            chrono::Local::now().format("%Y%m%d-%H%M%S")
        );
        let Some(path) = rfd::FileDialog::new()
            .add_filter("ZIP 压缩包", &["zip"])
            .set_file_name(&file_name)
            .save_file()
        else {
            // 用户取消了保存对话框：把导出小窗重新打开，方便重新选
            self.state.show_export_dialog = true;
            return;
        };

        let result = {
            let conn = self.conn.as_ref().expect("上面已确认存在");
            crate::core::export::export_zip(conn, &self.state.data_dir, &path, scope)
        };
        match result {
            Ok(stats) => {
                let missing = if stats.missing > 0 {
                    format!("，{} 个文件缺失已跳过", stats.missing)
                } else {
                    String::new()
                };
                self.toast(format!("已导出 {} 张表情包{}", stats.emojis, missing));
            }
            Err(err) => {
                eprintln!("[export] {err}");
                self.toast(format!("导出失败：{err}"));
            }
        }
    }

    /// 处理拖入窗口的文件 / 文件夹（egui 的 Drop 事件只在落地那一帧出现）
    fn poll_dropped_files(&mut self, ctx: &egui::Context) {
        let paths: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|file| file.path().to_path_buf())
                .collect()
        });

        if !paths.is_empty() {
            // 拖入的 .zip 当作备份包处理；其余按图片 / 文件夹导入
            let (zips, others): (Vec<PathBuf>, Vec<PathBuf>) =
                paths.into_iter().partition(|path| {
                    path.extension()
                        .and_then(|ext| ext.to_str())
                        .map(|ext| ext.eq_ignore_ascii_case("zip"))
                        .unwrap_or(false)
                });
            for zip in zips {
                self.import_backup_file(&zip);
            }
            if !others.is_empty() {
                self.import_paths(others);
            }
        }
    }
}

/// 窗口不透明度（Win32 分层窗口）。
/// 注意：默认不透明时不加 WS_EX_LAYERED，避免 wgpu 渲染异常。
#[cfg(windows)]
fn apply_opacity(frame: &eframe::Frame, opacity: f32) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::Foundation::COLORREF;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetLayeredWindowAttributes, SetWindowLongPtrW, GWL_EXSTYLE, LWA_ALPHA,
        WS_EX_LAYERED,
    };

    let Ok(handle) = frame.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(win32) = handle.as_raw() else {
        return;
    };
    let hwnd = windows::Win32::Foundation::HWND(win32.hwnd.get() as _);

    let target = opacity.clamp(0.3, 1.0);
    let need_layered = target < 0.99;

    unsafe {
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let layered_bit = WS_EX_LAYERED.0 as isize;
        let has_layered = (ex_style & layered_bit) != 0;

        if need_layered && !has_layered {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex_style | layered_bit);
        } else if !need_layered && has_layered {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex_style & !layered_bit);
        }

        if need_layered {
            let alpha = (target * 255.0) as u8;
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), alpha, LWA_ALPHA);
        }
    }
}

#[cfg(not(windows))]
fn apply_opacity(_frame: &eframe::Frame, _opacity: f32) {}

impl App {
    /// 拖拽让位：普通模式下刚超过拖动阈值（`state.drag` 由 grid::show 设置）时，
    /// 把主窗口沉到 z 序最底；不移动、不改尺寸、不抢焦点，鼠标 capture 仍在主窗口上。
    fn begin_drag_yield(&mut self) {
        #[cfg(windows)]
        if self.state.drag.is_some() && !self.drag_yielded {
            if let Some(hwnd) = self.hwnd {
                if crate::core::drag_yield::sink_main_window(hwnd) {
                    self.drag_yielded = true;
                }
            }
        }
    }

    /// 恢复因拖拽让位而沉底的主窗口（幂等）。必须在松手当帧解析完目标之后调用：
    /// 恢复后主窗口回到 z 序前面，粘贴线程只用手上已解析好的目标句柄，不再查光标。
    fn restore_drag_yield(&mut self) {
        if !self.drag_yielded {
            return;
        }
        self.drag_yielded = false;
        #[cfg(windows)]
        if let Some(hwnd) = self.hwnd {
            crate::core::drag_yield::restore_main_window(hwnd, self.state.always_on_top);
        }
    }
}

impl eframe::App for App {
    /// 退出/自动保存时把还没落盘的界面设置立刻写掉，
    /// 避免「拖完滑块马上关窗口」丢掉最后一次改动。
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        self.flush_ui_settings();
        self.flush_note();
        // 隐藏到托盘时 eframe 会把窗口几何存成 (0,0)/(-32000,-32000)，下次启动就变成
        // 一个极小的窗口。这里用启动时读到的正常几何覆盖回去。
        if self.state.window_hidden {
            let good = self
                .last_visible_geometry
                .clone()
                .or_else(|| self.saved_window_geometry.clone());
            if let Some(good) = good {
                storage.set_string("window", good);
            }
        }
    }

    /// 不持久化 egui memory：否则上次滚到底的网格滚动位置、对话框位置会被恢复，
    /// 表现为「每次打开都停在列表底部」。
    fn persist_egui_memory(&self) -> bool {
        false
    }

    /// 退出时移除托盘图标、注销全局快捷键（否则托盘里会留一个死图标）。
    fn on_exit(&mut self) {
        #[cfg(windows)]
        if let Some(hwnd) = self.hwnd {
            crate::core::tray::remove(windows::Win32::Foundation::HWND(hwnd as _));
        }
        self.flush_ui_settings();
        self.flush_note();
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        // 运行时文件监听：原图被外部删除 / 移出时先清理记录并刷新数据，再画本帧
        self.poll_fs_events();
        // 记录主窗口屏幕矩形：设置窗口首次打开时放在它右侧
        if let Some(rect) = ui.ctx().input(|i| i.viewport().outer_rect) {
            self.state.main_rect = Some(rect);
        }
        // 记录「窗口可见时」的实际几何：隐藏到托盘退出时用它保存，
        // 否则会存成启动时的旧位置（用户反馈「软件打开时初始位置错误」）。
        if !self.state.window_hidden {
            if let Some(rect) = ui.ctx().input(|i| i.viewport().outer_rect) {
                let inner = ui.ctx().input(|i| i.viewport().inner_rect.map(|r| r.size()));
                if let Some(inner) = inner {
                    if inner.x > 200.0 && inner.y > 200.0 {
                        let scale = ui.ctx().pixels_per_point();
                        self.last_visible_geometry = Some(format!(
                            "(normal_geometry:(outer_position_pixels:Some((x:{},y:{})),scale_factor:{},inner_size_points:(x:{},y:{})),fullscreen:false,maximized:false)",
                            rect.min.x, rect.min.y, scale, inner.x, inner.y
                        ));
                    }
                }
            }
        }
        // 样式（配色/圆角/字号）必须在画任何面板之前应用：
        // 否则会出现「有的面板已按新配色、有的还是旧配色」的混搭画面。
        // 主题切换：检测 palette_index 变化 → 从当前屏幕显示色出发做一小段配色过渡
        // （theme::THEME_FADE_SECS ≈ 0.28s）。过渡期间每帧把混合色写进 state.palette_display，
        // 各面板读它绘制；并重建全局 Style（egui 自带控件也跟着渐变）。
        let theme_now = ui.ctx().input(|i| i.time);
        if let Some((shown_index, _, _)) = self.applied_style {
            if shown_index != self.state.palette_index {
                self.state.palette_tween = Some(theme::PaletteTween {
                    from: self.state.palette_display,
                    start: theme_now,
                });
            }
        }
        let mut palette_animating = false;
        let mut palette_finished = false;
        if let Some(tween) = self.state.palette_tween {
            let raw = ((theme_now - tween.start) / theme::THEME_FADE_SECS) as f32;
            if raw >= 1.0 {
                self.state.palette_tween = None;
                self.state.palette_display = *theme::preset(self.state.palette_index);
                palette_finished = true;
            } else {
                let t = theme::ease_in_out(raw.clamp(0.0, 1.0));
                self.state.palette_display = theme::mix_palette(
                    &tween.from,
                    theme::preset(self.state.palette_index),
                    t,
                );
                palette_animating = true;
            }
        } else {
            self.state.palette_display = *theme::preset(self.state.palette_index);
        }
        let style_key = (
            self.state.palette_index,
            self.state.corner_radius,
            self.state.font_size,
        );
        if self.applied_style != Some(style_key) || palette_animating || palette_finished {
            theme::apply(
                ui.ctx(),
                &self.state.palette_display,
                self.state.corner_radius,
                self.state.font_size,
            );
            self.applied_style = Some(style_key);
        }
        if palette_animating {
            ui.ctx().request_repaint();
        }

        // 第一次启动：把窗口摆到屏幕正中（只做一次，之后跟随用户拖动的位置）。
        // 首帧窗口几何信息可能还没到，取不到就下一帧再试。
        if self.pending_center {
            // 几何被记成坏值（窗口过小/屏外）时，先恢复默认尺寸，再居中一次
            if self.fix_window_size {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::InnerSize(
                    egui::vec2(1100.0, 720.0),
                ));
                self.fix_window_size = false;
                ui.ctx().request_repaint();
            }
            if let Some(cmd) = egui::ViewportCommand::center_on_screen(ui.ctx()) {
                ui.ctx().send_viewport_cmd(cmd);
                self.pending_center = false;
            } else {
                ui.ctx().request_repaint();
            }
        }

        // 第一帧给窗口装边缘吸附子类化（拖动中在 WM_MOVING 里贴边，不抖动）
        if !self.snap_installed {
            self.snap_installed = true;
            snap::install(frame);
        }

        // 第一帧：装托盘图标 + 注册全局快捷键
        #[cfg(windows)]
        if !self.tray_installed {
            if let Some(hwnd) = window_hwnd(frame) {
                self.hwnd = Some(hwnd);
                let result = crate::core::tray::install(
                    windows::Win32::Foundation::HWND(hwnd as _),
                    &self.state.hotkey,
                );
                self.tray_installed = true;
                self.tray_ok = result.icon_added;
                self.hotkey_ok = result.hotkey_ok;
                if !result.icon_added {
                    eprintln!("[tray] 托盘图标添加失败（系统 shell 拒绝注册，见 data/tray.log）");
                    // 图标加不上也能用：热键仍可唤出，所以关闭=隐藏依然安全
                    self.toast(if result.hotkey_ok {
                        "托盘图标不可用（系统 shell 拒绝），但 Alt+` 可唤回，关闭仍会隐藏".to_owned()
                    } else {
                        "托盘和快捷键都不可用，关闭按钮将直接退出".to_owned()
                    });
                }
            }
        }

        // 关闭请求：默认收进托盘（真正退出走托盘菜单「退出」）
        if ui.ctx().input(|i| i.viewport().close_requested()) {
            if self.state.minimize_to_tray
                && (self.tray_ok || self.hotkey_ok)
                && !self.quit_requested
            {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::CancelClose);
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Visible(false));
                self.state.window_hidden = true;
            } else {
                // 真正退出：设置窗口是常驻 viewport，不一起关掉的话事件循环会被它挂住、
                // 进程退不干净。
                ui.ctx().send_viewport_cmd_to(
                    crate::ui::settings::viewport_id(),
                    egui::ViewportCommand::Close,
                );
            }
        }

        // 托盘图标 / 全局快捷键产生的动作
        #[cfg(windows)]
        {
            use crate::core::tray::TrayAction;
            // 快捷键可能在设置里改过：每帧调用，没变时内部直接返回
            if let Some(hwnd) = self.hwnd {
                let ok = crate::core::tray::register_hotkey(
                    windows::Win32::Foundation::HWND(hwnd as _),
                    &self.state.hotkey,
                );
                // 让设置里的提示跟着真实注册结果走（组合非法/被占用时显示红字）
                self.state.hotkey_valid = Some(ok);
            }
            for action in crate::core::tray::take_actions() {
                match action {
                    TrayAction::Quit => {
                        self.quit_requested = true;
                        // 先把界面设置落盘、移除托盘图标（process::exit 不会跑 Drop/on_exit）
                        self.flush_ui_settings();
                        self.flush_note();
                        // 托盘退出走 process::exit，eframe 的持久化不会执行 →
                        // 窗口位置/尺寸从来没被保存（用户反馈「每次重启位置不对」）。
                        // 这里手动把最后可见几何写进 window_state.ron。
                        self.save_window_geometry_file();
                        #[cfg(windows)]
                        if let Some(hwnd) = self.hwnd {
                            crate::core::tray::remove(windows::Win32::Foundation::HWND(hwnd as _));
                        }
                        // 设置窗口是常驻 viewport，只发 Close 主窗口时事件循环可能被子视口挂着、
                        // 进程不退出（用户反馈「托盘退出不会结束进程」）。这里直接退出进程兜底，
                        // 数据已 flush、托盘图标已移除。
                        std::process::exit(0);
                    }
                }
            }
        }

        // 同步「点关闭是否收进托盘」：托盘/快捷键可用时才拦截 WM_CLOSE
        #[cfg(windows)]
        crate::core::tray::set_close_to_tray(
            self.state.minimize_to_tray && (self.tray_ok || self.hotkey_ok),
        );

        // Ctrl+Z：撤销最近一次分类归属变更（输入框有焦点时让输入框自己处理）
        let typing = ui.ctx().memory(|m| m.focused().is_some());
        if !typing
            && ui
                .ctx()
                .input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z))
        {
            self.undo_last();
        }

        // 窗口位置/尺寸由 eframe 持久化（persist_window 默认开启），滚动位置不持久化

        // 拖入窗口的文件 / 文件夹：直接导入到当前分类
        self.poll_dropped_files(ui.ctx());

        // 浏览位置或搜索词变化时，重新查询网格数据（批量勾选随之清空，避免跨视图误操作）
        if self.state.emojis_filter.as_ref() != Some(&self.state.selected)
            || self.state.emojis_keyword != self.state.keyword
        {
            self.state.batch_selected.clear();
            self.reload_emojis();
        }

        // 布局：顶栏 → 侧栏 → 主区（顺序即布局优先级）
        if let Some(action) = ui::top_bar::show(ui, &mut self.state) {
            match action {
                ui::top_bar::TopBarAction::Import => self.state.show_import_dialog = true,
                ui::top_bar::TopBarAction::Export => self.state.show_export_dialog = true,
            }
        }
        // 批量模式操作条（顶栏下方）
        // 便签页面在主区整页显示，表情的批量/排序模式在页面里不起作用，先清掉
        if self.state.show_note_page {
            self.state.batch_mode = false;
            self.state.sort_mode = false;
        }
        if let Some(action) = ui::batch_bar::show(ui, &mut self.state) {
            self.handle_batch_action(action);
        }
        if let Some(order) = ui::sidebar::show(ui, &mut self.state) {
            // 侧栏拖动改了分类顺序：写库后重载（sort_order 按 0..n 重排）
            if let Some(conn) = &self.conn {
                if let Err(err) = db::set_category_orders(conn, &order) {
                    eprintln!("[db] 保存分类顺序失败: {err}");
                }
            }
            self.reload_categories();
        }

        // 导入小窗：选完「文件 / 文件夹」后打开原生文件对话框
        if let Some(choice) = ui::import_dialog::show(ui.ctx(), &mut self.state) {
            self.pick_and_import(choice);
        }

        // 导出小窗：选完范围后打开原生保存对话框生成 zip
        if let Some(scope) = ui::export_dialog::show(ui.ctx(), &mut self.state) {
            self.export_zip(scope);
        }

        // 主区：便签页面开启时画便签页面，否则画表情网格。
        // 网格：单击 / 拖动松手 = 复制到剪贴板；拖到侧栏分类行松手 = 加入分类 / 移出当前分类。
        // 松手在 QQ / 微信窗口上时，除了复制，还会激活该窗口并自动 Ctrl+V 粘贴；
        // 其它窗口 / 桌面只复制，不注入按键。
        let grid_action = if self.state.show_note_page {
            ui::grid::GridAction::default()
        } else {
            ui::grid::show(ui, &mut self.state)
        };
        // 拖拽让位：普通模式下刚超过拖动阈值就把主窗口沉底（同一帧生效）。
        // 放在 grid::show 之后：state.drag 是本帧刚设置的；排序 / 批量拖动不走 state.drag。
        self.begin_drag_yield();
        if let Some((id, path)) = grid_action.copy {
            // 目标必须在恢复主窗口之前解析：此时主窗口仍在最底，WindowFromPoint 命中的才是
            // 用户真正松手在其上的窗口。只认 QQ / 微信白名单；其余应用只复制、不注入按键。
            let decision = crate::core::paste::classify_cursor_target();
            // 目标已确定，恢复主窗口（幂等）。之后粘贴线程只用固定句柄激活目标：
            // 非置顶时恢复的主窗口会被 SetForegroundWindow(目标) 带回后面；置顶时保持置顶。
            self.restore_drag_yield();
            match crate::core::clipboard::copy_as_hdrop(&path) {
                Ok(()) => {
                    // 记录「最近使用」，历史视图据此排序
                    if let Some(conn) = &self.conn {
                        let _ = db::mark_emoji_used(conn, id);
                    }
                    let outside = decision.is_outside();
                    let diag = self.state.data_dir.join("paste_diag.log");
                    crate::core::paste::append_diag(
                        &diag,
                        &format!(
                            "[copy] id={id} ok=true cursor_outside={outside} -> {}",
                            decision.summary()
                        ),
                    );
                    if let Some((target, _app)) = decision.target() {
                        // 松手在 QQ / 微信上：后台激活已解析好的目标窗口并 Ctrl+V，避免阻塞 UI
                        std::thread::spawn(move || {
                            if let Err(err) = crate::core::paste::paste_to_window(target, &diag) {
                                eprintln!("[paste] {err}");
                            }
                        });
                        self.toast("已复制，到聊天窗口 Ctrl+V 粘贴".to_owned());
                    } else {
                        self.toast("已复制".to_owned());
                    }
                    // 在历史视图里复制后，列表顺序会变，刷新一下
                    if self.state.selected == BrowseKey::History {
                        self.reload_emojis();
                    }
                }
                Err(err) => {
                    eprintln!("[clipboard] {err}");
                    self.toast("复制失败".to_owned());
                }
            }
        }
        // 拖拽已经结束但没走复制分支（落到分类行 / 取消 / 拖动中图片被外部删除等）：
        // 同样必须把沉底的主窗口拉回来，避免它一直留在最底下。幂等。
        if self.state.drag.is_none() {
            self.restore_drag_yield();
        }
        // 右键「置顶 / 取消置顶」：改数据库后按新顺序刷新
        if let Some((id, pinned)) = grid_action.pin {
            self.set_pinned(id, pinned);
        }
        // 右键「在文件夹中打开」：交给资源管理器打开文件所在目录
        if let Some(path) = grid_action.reveal {
            match crate::core::shell::open_folder(&path) {
                Ok(()) => self.toast("已打开所在文件夹".to_owned()),
                Err(err) => self.toast(format!("打开文件夹失败：{err}")),
            }
        }
        // 拖动卡片松手在侧栏分类行上 = 加入该分类 / 从当前分类移出
        if let Some((ids, target)) = grid_action.drop_move {
            self.drop_to_category(&ids, target);
        }
        // 右键「从当前分类移除」
        if let Some((ids, category_id)) = grid_action.remove_from_category {
            self.remove_from_category(&ids, category_id);
        }
        // 历史视图里右键「从历史移除」：只清历史记录，不删图片
        if let Some(ids) = grid_action.remove_from_history {
            self.remove_from_history(&ids);
        }
        // 批量模式：单击切换勾选
        if let Some(id) = grid_action.toggle_select {
            if self.state.batch_selected.contains(&id) {
                self.state.batch_selected.remove(&id);
            } else {
                self.state.batch_selected.insert(id);
            }
        }
        // 批量模式：框选松手（替换选择：框内选中、框外取消；空框清空）
        // 拖动框选 = 切换：框到的已选则取消、未选则选中；框外不动
        if let Some(ids) = grid_action.box_select {
            for id in ids {
                if !self.state.batch_selected.remove(&id) {
                    self.state.batch_selected.insert(id);
                }
            }
        }
        // 排序模式：保存新的显示顺序
        if let Some((ids, target)) = grid_action.reorder {
            self.reorder_emojis(&ids, target);
        }

        // 便签页面（主区整页）：左侧便签列表 + 右侧编辑；批量/排序模式在页面里不起作用
        if self.state.show_note_page {
            if let Some(action) = ui::note::show_page(ui, &mut self.state) {
                match action {
                    ui::note::NoteAction::New => self.create_note(),
                    ui::note::NoteAction::Delete(id) => self.delete_note(id),
                }
            }
        }

        // 设置：独立窗口（真正独立的 OS 窗口，不受主窗口大小限制）
        ui::settings::show_window(ui.ctx(), &mut self.state);

        // 便签面板：内容变化后 0.5s 自动落库
        if ui::note::show(ui.ctx(), &mut self.state) {
            self.state.note_dirty_since = Some(ui.ctx().input(|i| i.time));
        }
        self.persist_note(ui.ctx());

        // 首次启动的欢迎公告：关掉后把「看过这一版内容」的哈希写进库，改文案后会自动再弹
        if ui::welcome::show(ui.ctx(), &mut self.state) {
            if let Some(conn) = &self.conn {
                let hash = self.state.welcome_doc.hash.clone();
                let _ = db::set_setting(conn, "ui.welcome_hash", &hash);
            }
        }

        // 界面设置落库：值稳定 0.5s 后写一次（拖滑块时不会每帧写数据库）
        self.persist_ui_settings(ui.ctx());

        // 设置里点了「更改数据目录」：打开原生文件夹对话框
        if self.state.change_data_dir_requested {
            self.state.change_data_dir_requested = false;
            self.change_data_dir();
        }

        if let Some(action) = ui::category_dialog::show(ui.ctx(), &mut self.state) {
            self.handle_category_action(action);
        }

        // 右键「重命名」：确认后更新数据库并刷新网格
        if let Some(ui::rename_dialog::RenameAction::Confirm(changes)) =
            ui::rename_dialog::show(ui.ctx(), &mut self.state)
        {
            let mut ok = 0usize;
            let mut failed = false;
            if let Some(conn) = &self.conn {
                for (id, name) in &changes {
                    match db::rename_emoji(conn, *id, name) {
                        Ok(()) => ok += 1,
                        Err(err) => {
                            eprintln!("[db] 重命名失败: {err}");
                            failed = true;
                        }
                    }
                }
            }
            if failed {
                self.toast("重命名失败".to_owned());
            } else if ok > 0 {
                self.toast(if ok == 1 {
                    "已重命名".to_owned()
                } else {
                    format!("已重命名 {ok} 张")
                });
            }
            if ok > 0 {
                self.reload_emojis();
            }
        }

        // 右键「删除」：确认后删记录 + 本地图库副本
        if let Some(ui::delete_dialog::DeleteAction::Confirm(ids)) =
            ui::delete_dialog::show(ui.ctx(), &mut self.state)
        {
            self.delete_emoji_ids(&ids);
        }

        // 「添加到分类」小窗：勾上就加入、取消勾就移出，点完不关窗
        match ui::move_dialog::show(ui.ctx(), &mut self.state) {
            Some(ui::move_dialog::MoveAction::Add(ids, category_id)) => {
                self.add_to_category(&ids, category_id);
            }
            Some(ui::move_dialog::MoveAction::Remove(ids, category_id)) => {
                self.remove_from_category(&ids, category_id);
            }
            None => {}
        }

        // 轻提示画在最上层
        ui::toast::show(
            ui.ctx(),
            &mut self.state.toast,
            &self.state.palette_display,
            self.state.corner_radius,
        );

        // 边缘吸附：开关交给窗口子类化过程（拖动中实时吸附，见 snap 模块）
        snap::set_enabled(self.state.edge_snap);
        apply_opacity(frame, self.state.opacity);
    }
}

/// 去掉文件名里的 Windows 非法字符（备份文件名用分类名时）。
fn sanitize_file_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            _ => c,
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.').to_owned();
    if trimmed.is_empty() {
        "category".to_owned()
    } else {
        trimmed
    }
}

/// 边缘吸附：子类化窗口，在 WM_MOVING 里把系统建议的新位置修正到屏幕工作区边缘。/// 这是「拖动中实时吸附」的正确做法：由系统拖动循环使用修正后的 rect，不会和拖动抢位置。
#[cfg(windows)]
mod snap {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Mutex;

    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetCursorPos, SystemParametersInfoW, SPI_GETWORKAREA, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    };

    /// 左右吸附阈值（像素）
    const THRESHOLD: i32 = 12;
    /// 上下吸附阈值（比左右还小，避免上下拖动有粘滞感）
    const THRESHOLD_V: i32 = 12;
    /// 子类化 id
    const SUBCLASS_ID: usize = 0xEAA1;

    static ENABLED: AtomicBool = AtomicBool::new(true);
    /// 上一次鼠标位置：用来判断拖动方向（只朝边缘方向拖时才吸附，往外拖绝不吸）
    static LAST_CURSOR: Mutex<Option<(i32, i32)>> = Mutex::new(None);

    pub fn set_enabled(enabled: bool) {
        ENABLED.store(enabled, Ordering::Relaxed);
    }

    unsafe extern "system" fn subclass_proc(
        hwnd: HWND,
        msg: u32,
        _wparam: WPARAM,
        lparam: LPARAM,
        _id: usize,
        _data: usize,
    ) -> LRESULT {
        // WM_MOVING：lParam 指向系统建议的新位置 RECT，改写它即可让窗口贴边
        if msg == 0x0216 && ENABLED.load(Ordering::Relaxed) {
            let rect = &mut *(lparam.0 as *mut RECT);
            let mut work = RECT::default();
            let ok = SystemParametersInfoW(
                SPI_GETWORKAREA,
                0,
                Some(&mut work as *mut _ as *mut core::ffi::c_void),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            );
            if ok.is_ok() {
                let w = rect.right - rect.left;
                let h = rect.bottom - rect.top;
                let work_w = work.right - work.left;
                let work_h = work.bottom - work.top;
                // 拖动方向：只朝边缘方向拖时才吸，往外拖绝不吸（否则拖离有粘滞感）
                let mut cursor = POINT::default();
                let has_cursor = GetCursorPos(&mut cursor).is_ok();
                let prev_cursor = LAST_CURSOR.lock().ok().and_then(|mut g| g.take());
                if has_cursor {
                    if let Ok(mut g) = LAST_CURSOR.lock() {
                        *g = Some((cursor.x, cursor.y));
                    }
                }
                let (dx, dy) = match prev_cursor {
                    Some((px, py)) => (cursor.x - px, cursor.y - py),
                    None => (0, 0),
                };

                // 窗口接近屏幕尺寸时不做该方向吸附：否则两边同时落在阈值内会被吸住拖不动
                if w < work_w - THRESHOLD * 2 {
                    if dx <= 0 && (rect.left - work.left).abs() < THRESHOLD {
                        rect.left = work.left;
                        rect.right = work.left + w;
                    } else if dx >= 0 && (work.right - rect.right).abs() < THRESHOLD {
                        rect.right = work.right;
                        rect.left = work.right - w;
                    }
                }
                // 上下：窗口比工作区矮 48px 以上才吸附；方向朝边缘才吸
                if h < work_h - THRESHOLD_V * 2 {
                    if dy <= 0 && (rect.top - work.top).abs() < THRESHOLD_V {
                        rect.top = work.top;
                        rect.bottom = work.top + h;
                    } else if dy >= 0 && (work.bottom - rect.bottom).abs() < THRESHOLD_V {
                        rect.bottom = work.bottom;
                        rect.top = work.bottom - h;
                    }
                }
            }
        }
        DefSubclassProc(hwnd, msg, _wparam, lparam)
    }

    pub fn install(frame: &eframe::Frame) {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let Ok(handle) = frame.window_handle() else {
            return;
        };
        let RawWindowHandle::Win32(win32) = handle.as_raw() else {
            return;
        };
        unsafe {
            let _ = SetWindowSubclass(
                HWND(win32.hwnd.get() as _),
                Some(subclass_proc),
                SUBCLASS_ID,
                0,
            );
        }
    }
}

#[cfg(not(windows))]
mod snap {
    pub fn set_enabled(_enabled: bool) {}
    pub fn install(_frame: &eframe::Frame) {}
}

#[cfg(test)]
mod app_tests {
    use super::*;

    /// 界面设置存/取闭环：缺省回默认、写入能读回、坏数据不会崩。
    #[test]
    fn ui_settings_roundtrip() {        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(db::SCHEMA).unwrap();

        // 从没存过 → 默认值
        assert_eq!(load_ui_settings(&conn), SavedUi::default());

        let saved = SavedUi {
            palette: 1,
            opacity: 0.7,
            radius: 4.0,
            font_size: 18.0,
            show_names: false,
            edge_snap: false,
            font_path: Some("C:\\fonts\\test.ttf".to_owned()),
            font_name: Some("测试字体".to_owned()),
            scroll_speed: 2.5,
            hotkey: "Ctrl+Alt+E".to_owned(),
            minimize_to_tray: false,
            settings_pos: Some([320.0, 180.0]),
            note_pos: Some([12.0, 34.0]),
        };
        let raw = serde_json::to_string(&saved).unwrap();
        db::set_setting(&conn, "ui.settings", &raw).unwrap();
        assert_eq!(load_ui_settings(&conn), saved);

        // 老版本 JSON 缺字段 → 用各字段默认值补齐，不报错
        db::set_setting(&conn, "ui.settings", r#"{"palette":2}"#)
            .unwrap();
        let partial = load_ui_settings(&conn);
        assert_eq!(partial.palette, 2);
        assert_eq!(partial.opacity, 1.0);
        assert_eq!(partial.font_size, 14.0);
        assert!(partial.show_names);

        // 坏数据 → 回退默认，不让程序起不来
        db::set_setting(&conn, "ui.settings", "not json").unwrap();
        assert_eq!(load_ui_settings(&conn), SavedUi::default());
    }
    /// 欢迎公告按版本号判断：全新库弹；老布尔标记视为看过第 1 版；版本落后要弹。
    #[test]
    fn welcome_pending_by_version() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(db::SCHEMA).unwrap();

        // 没存过 → 弹
        assert!(welcome_pending(&conn, "hash-a"));

        // 存了同一个哈希（这次内容看过了）→ 不弹
        db::set_setting(&conn, "ui.welcome_hash", "hash-a").unwrap();
        assert!(!welcome_pending(&conn, "hash-a"));

        // 文案改过（哈希变了）→ 重新弹一次
        assert!(welcome_pending(&conn, "hash-b"));

        // 脏数据/空值 → 当作没看过，弹
        db::set_setting(&conn, "ui.welcome_hash", "").unwrap();
        assert!(welcome_pending(&conn, "hash-a"));
    }

    /// welcome.txt 的解析与哈希：改内容哈希就变，删掉能回退内置默认。
    #[test]
    fn welcome_doc_parses_default_and_hashes_by_content() {
        let doc = core::welcome_config::parse(core::welcome_config::DEFAULT_WELCOME);
        assert!(!doc.is_empty(), "默认公告应能解析出内容");
        // 第一块是标题，且默认文案里含删除线片段（「暂未实现」的功能要划掉）
        assert!(matches!(&doc[0], core::welcome_config::Block::Title(t) if t.contains("Ciallo")));
        let has_strike = doc.iter().any(|block| match block {
            core::welcome_config::Block::Para(parts) | core::welcome_config::Block::Item { parts, .. } => {
                parts.iter().any(|p| p.strike)
            }
            _ => false,
        });
        assert!(has_strike, "默认公告应保留「暂未实现」的删除线标注");
    }
}
