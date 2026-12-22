//! 拖拽让位：开始拖卡片时把主窗口临时沉到 z 序最底，拖拽结束后恢复。
//!
//! 开始拖拽会激活主窗口，大窗口会盖住目标聊天窗口。沉底只改 z 序、不改变激活状态，
//! 鼠标 capture 仍在本窗口上，所以 winit / egui 继续收到移动与松手。
//! 同时提供「光标下的根窗口是否属于别的进程」的判定：主窗口沉底后，光标可能还在
//! 原窗口矩形内，但上面已经是别的窗口 —— 预览与自动粘贴都要按窗口归属判断，不能按矩形。

#[cfg(windows)]
mod imp {
    use windows::Win32::Foundation::{HWND, POINT};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetAncestor, GetCursorPos, GetWindowLongPtrW, GetWindowThreadProcessId, SetWindowPos,
        WindowFromPoint, GA_ROOT, GWL_EXSTYLE, HWND_BOTTOM, HWND_NOTOPMOST, HWND_TOPMOST, HWND_TOP,
        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WS_EX_TOPMOST,
    };

    /// 系统光标下最上层窗口的根窗口（顶层窗口）句柄；取不到返回 None。
    pub fn cursor_root_window() -> Option<isize> {
        let mut point = POINT::default();
        unsafe { GetCursorPos(&mut point) }.ok()?;
        let child = unsafe { WindowFromPoint(point) };
        if child.is_invalid() {
            return None;
        }
        let root = unsafe { GetAncestor(child, GA_ROOT) };
        let root = if root.is_invalid() { child } else { root };
        Some(root.0 as isize)
    }

    /// 光标下的根窗口是否属于别的进程（不是本程序的任何窗口）。
    /// 取不到窗口时保守返回 false：不切跨窗口预览、不自动粘贴。
    pub fn cursor_over_foreign_window() -> bool {
        let Some(root) = cursor_root_window() else {
            return false;
        };
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(HWND(root as _), Some(&mut pid)) };
        pid != 0 && pid != std::process::id()
    }

    /// 窗口当前是否带 WS_EX_TOPMOST。
    pub fn window_is_topmost(hwnd: isize) -> bool {
        let ex = unsafe { GetWindowLongPtrW(HWND(hwnd as _), GWL_EXSTYLE) };
        (ex & WS_EX_TOPMOST.0 as isize) != 0
    }

    /// 把主窗口临时沉到 z 序最底（不移动、不改尺寸、不抢焦点）。
    /// 置顶窗口先摘掉 topmost，否则永远压在别的窗口上面让不了位。
    pub fn sink_main_window(hwnd: isize) -> bool {
        let h = HWND(hwnd as _);
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        unsafe {
            if window_is_topmost(hwnd) {
                let _ = SetWindowPos(h, Some(HWND_NOTOPMOST), 0, 0, 0, 0, flags);
            }
            SetWindowPos(h, Some(HWND_BOTTOM), 0, 0, 0, 0, flags).is_ok()
        }
    }

    /// 拖拽结束恢复主窗口层级：平时回普通窗口最上，原先置顶则重新置顶；
    /// 带 SWP_NOACTIVATE，不抢走随后粘贴线程要激活的聊天窗口焦点。
    pub fn restore_main_window(hwnd: isize, always_on_top: bool) {
        let h = HWND(hwnd as _);
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        let after = if always_on_top { HWND_TOPMOST } else { HWND_TOP };
        unsafe {
            let _ = SetWindowPos(h, Some(after), 0, 0, 0, 0, flags);
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use windows::core::w;
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
        };

        /// 用一个屏外、不可见的小窗口验证 z 序操作：置顶窗口沉底后 topmost 被摘掉，
        /// 恢复置顶 / 普通两种结局都能回到对应状态。
        #[test]
        fn sink_clears_topmost_and_restore_reapplies_requested_level() {
            let hwnd = unsafe {
                CreateWindowExW(
                    WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                    w!("STATIC"),
                    w!("Emoji Archive drag_yield test"),
                    WS_POPUP,
                    -30000,
                    -30000,
                    8,
                    8,
                    None,
                    None,
                    None,
                    None,
                )
            }
            .expect("CreateWindowExW 失败");
            let raw = hwnd.0 as isize;
            assert!(window_is_topmost(raw), "测试窗口创建时应为置顶");

            assert!(sink_main_window(raw), "沉底应成功");
            assert!(!window_is_topmost(raw), "置顶窗口沉底后应失去 topmost");

            restore_main_window(raw, true);
            assert!(window_is_topmost(raw), "原先置顶：恢复后应重新置顶");

            assert!(sink_main_window(raw), "再次沉底应成功");
            assert!(!window_is_topmost(raw));
            restore_main_window(raw, false);
            assert!(!window_is_topmost(raw), "原先普通：恢复后不应变成置顶");

            unsafe {
                let _ = DestroyWindow(hwnd);
            }
        }
    }
}

#[cfg(windows)]
pub use imp::{
    cursor_over_foreign_window, cursor_root_window, restore_main_window, sink_main_window,
};

#[cfg(not(windows))]
pub fn cursor_root_window() -> Option<isize> {
    None
}

#[cfg(not(windows))]
pub fn cursor_over_foreign_window() -> bool {
    false
}

#[cfg(not(windows))]
pub fn window_is_topmost(_hwnd: isize) -> bool {
    false
}

#[cfg(not(windows))]
pub fn sink_main_window(_hwnd: isize) -> bool {
    false
}

#[cfg(not(windows))]
pub fn restore_main_window(_hwnd: isize, _always_on_top: bool) {}
