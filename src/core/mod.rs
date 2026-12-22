//! 核心层（与 UI 解耦）。
//!
//! - `db`：SQLite 建表与分类/表情包 CRUD
//! - `file_manager`：文件复制、MD5 去重、缩略图
//! - `search`：名称 / 拼音全拼 / 拼音首字母搜索
//! - `clipboard`：Windows CF_HDROP 剪贴板复制
//! - `paste`：拖到 QQ / 微信窗口松手后自动粘贴（白名单校验 + 激活目标窗口 + Ctrl+V）
//! - `drag_yield`：拖拽让位（主窗口临时沉底 / 恢复）与光标下窗口归属判定
//! - `drag_out`：原生拖出（DoDragDrop，微信/QQ 上会被拒收，已回退保留）

pub mod autopaste;
pub mod clipboard;
pub mod config;
pub mod db;
/// 跨窗口拖拽预览（置顶、鼠标穿透的 layered 小浮窗）
pub mod drag_preview;
/// 拖拽让位（主窗口临时沉底 / 恢复）与光标下窗口归属判定
pub mod drag_yield;
pub mod export;
pub mod fs_watch;
pub mod file_manager;
pub mod import;
pub mod paste;
pub mod search;
pub mod shell;

// 原生拖出已回退：代码保留（含 COM 链路单测），重新启用时去掉 allow 并在 UI 接入。
#[allow(dead_code, unused_imports)]
pub mod drag_out;
pub mod welcome_config;

/// 系统托盘图标 + 全局快捷键（仅 Windows）
pub mod tray;
