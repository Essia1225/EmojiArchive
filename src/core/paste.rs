//! 拖到聊天窗口松手后的自动粘贴：激活目标窗口，再模拟 Ctrl+V。
//!
//! 前提是文件已经写进系统剪贴板（`clipboard::copy_as_hdrop`）。
//! 原生 OLE 拖出在微信/QQ（Qt 目标）上会被拒收，所以改成「松手复制 + 自动粘贴」：
//! 用户把卡片拖到聊天窗口上松手，程序把文件放进剪贴板并直接触发粘贴。
//!
//! 安全边界：是否自动粘贴由可编辑白名单决定（`core::autopaste`，exe 同级
//! `autopaste_whitelist.txt`；默认仅 QQ / 微信，也可在设置里添加当前窗口或切到任意窗口模式）。
//! 松手当帧由 `classify_cursor_target` 在恢复主窗口之前解析出目标句柄，粘贴线程只对
//! 这个已确定的句柄操作（`paste_to_window`），不再重新查光标；未命中的窗口只复制不注入。
//!
//! 诊断日志（2026-12-22 加入）：每次尝试会把 目标/前台/焦点窗口、类名与进程、
//! `SetForegroundWindow` 返回值、`SendInput` 注入数与 GetLastError 追加写到
//! 数据目录的 `paste_diag.log`，用来定位断点（前台没切过去 / 焦点不对 / 注入被过滤）。
//! 定位出原因后可以按需删掉日志或保留。

/// 追加一行带毫秒时间戳的诊断日志。主程序也用它记录「复制后是否判定为窗口外」。
pub fn append_diag(log_path: &std::path::Path, msg: &str) {
    use std::io::Write;
    let ts = chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path)
    {
        let _ = writeln!(f, "[{ts}] {msg}");
        let _ = f.flush();
    }
}

/// 松手瞬间对「光标下窗口」的判定结果。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AutoPasteDecision {
    /// 光标下是本程序的窗口（或取不到窗口）：只复制，不自动粘贴
    OwnApp,
    /// 别的应用的窗口，但没有命中当前自动粘贴规则：只复制，不注入按键
    Unsupported { desc: String },
    /// 命中规则（白名单条目，或任意窗口模式）：目标句柄已在松手当帧解析好，
    /// 粘贴线程不再重新查光标
    Supported {
        hwnd: isize,
        app: String,
        desc: String,
    },
}

impl AutoPasteDecision {
    /// 光标下是不是别的应用的窗口（本程序窗口为 false）。
    pub fn is_outside(&self) -> bool {
        !matches!(self, Self::OwnApp)
    }

    /// 会被自动粘贴时返回 (目标句柄, 命中的备注/应用名)。
    pub fn target(&self) -> Option<(isize, &str)> {
        match self {
            Self::Supported { hwnd, app, .. } => Some((*hwnd, app.as_str())),
            _ => None,
        }
    }

    /// 写进诊断日志的结论。
    pub fn summary(&self) -> String {
        match self {
            Self::OwnApp => "no auto-paste".to_owned(),
            Self::Unsupported { desc } => {
                format!("no auto-paste (unsupported target: {desc})")
            }
            Self::Supported { app, desc, .. } => {
                format!("spawn auto-paste ({app} target: {desc})")
            }
        }
    }
}

#[cfg(windows)]
mod imp {
    use std::path::Path;

    use windows::core::PWSTR;
    use windows::Win32::Foundation::{CloseHandle, GetLastError, HWND, POINT, RECT};
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_FORMAT,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP,
        VIRTUAL_KEY, VK_CONTROL, VK_V,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetAncestor, GetClassNameW, GetCursorPos, GetForegroundWindow, GetGUIThreadInfo,
        GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, SetForegroundWindow,
        WindowFromPoint, GA_ROOT, GUITHREADINFO,
    };

    fn log_line(log_path: &Path, msg: &str) {
        super::append_diag(log_path, msg);
    }

    /// 窗口类名。
    fn window_class(hwnd: HWND) -> String {
        let mut class = [0u16; 256];
        let class_len = unsafe { GetClassNameW(hwnd, &mut class) };
        String::from_utf16_lossy(&class[..class_len.max(0) as usize])
    }

    /// 窗口标题。
    fn window_title(hwnd: HWND) -> String {
        let mut title = [0u16; 256];
        let title_len = unsafe { GetWindowTextW(hwnd, &mut title) };
        String::from_utf16_lossy(&title[..title_len.max(0) as usize])
    }

    /// 窗口的简短标识：句柄 / 类名 / 标题。
    fn brief(hwnd: HWND) -> String {
        if hwnd.is_invalid() {
            return "<null>".to_owned();
        }
        format!(
            "0x{:X} class={:?} title={:?}",
            hwnd.0 as usize,
            window_class(hwnd),
            window_title(hwnd)
        )
    }

    /// 进程的可执行文件路径（取不到为空串）。
    fn process_exe(pid: u32) -> String {
        let mut exe = String::new();
        if pid != 0 {
            unsafe {
                if let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                    let mut buf = [0u16; 512];
                    let mut len = buf.len() as u32;
                    if QueryFullProcessImageNameW(
                        handle,
                        PROCESS_NAME_FORMAT(0),
                        PWSTR(buf.as_mut_ptr()),
                        &mut len,
                    )
                    .is_ok()
                    {
                        exe = String::from_utf16_lossy(&buf[..len as usize]);
                    }
                    let _ = CloseHandle(handle);
                }
            }
        }
        exe
    }

    /// 窗口所属进程：pid / gui 线程 tid / exe 路径。
    fn process_info(hwnd: HWND) -> String {
        let mut pid = 0u32;
        let tid = unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        let exe = process_exe(pid);
        format!("pid={pid} tid={tid} exe={exe}")
    }

    /// 完整描述：简短标识 + 进程 + 屏幕外框。
    fn describe(hwnd: HWND) -> String {
        if hwnd.is_invalid() {
            return "<null>".to_owned();
        }
        let mut rect = RECT::default();
        let rect_text = unsafe { GetWindowRect(hwnd, &mut rect) }
            .map(|_| {
                format!(
                    "rect=({}, {})-({}, {})",
                    rect.left, rect.top, rect.right, rect.bottom
                )
            })
            .unwrap_or_else(|_| "rect=?".to_owned());
        format!("{} [{}] {rect_text}", brief(hwnd), process_info(hwnd))
    }

    /// 目标 GUI 线程此刻的激活 / 焦点 / 光标句柄（焦点不在输入框是最常见的断点之一）。
    fn focus_info(hwnd: HWND) -> String {
        unsafe {
            let tid = GetWindowThreadProcessId(hwnd, None);
            let mut info: GUITHREADINFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
            match GetGUIThreadInfo(tid, &mut info) {
                Ok(()) => format!(
                    "active={} focus={} caret={}",
                    brief(info.hwndActive),
                    brief(info.hwndFocus),
                    brief(info.hwndCaret)
                ),
                Err(err) => format!("GetGUIThreadInfo 失败：{err}"),
            }
        }
    }

    /// 松手当帧（主窗口仍在最底时）解析光标下的窗口并决定是否自动粘贴。
    /// 命中白名单时把目标句柄一并带回，粘贴线程直接用这个句柄，不再重新查光标。
    pub fn classify_cursor_target() -> super::AutoPasteDecision {
        let Some(root) = crate::core::drag_yield::cursor_root_window() else {
            return super::AutoPasteDecision::OwnApp;
        };
        let target = HWND(root as _);
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(target, Some(&mut pid)) };
        if pid == 0 || pid == std::process::id() {
            return super::AutoPasteDecision::OwnApp;
        }
        let exe = process_exe(pid);
        let class = window_class(target);
        let rules = crate::core::autopaste::load_rules().rules;
        let desc = describe(target);
        match rules.matched_label(&exe, &class) {
            Some(app) => super::AutoPasteDecision::Supported {
                hwnd: root,
                app,
                desc,
            },
            None => super::AutoPasteDecision::Unsupported { desc },
        }
    }

    /// 对松手时已解析好的目标窗口执行「激活 + Ctrl+V」；所有诊断信息写进 `log_path`。
    pub fn paste_to_window(target: isize, log_path: &Path) -> Result<(), String> {
        log_line(log_path, "===== paste attempt =====");
        let hwnd = HWND(target as _);
        if hwnd.is_invalid() {
            log_line(log_path, "目标窗口句柄为空");
            return Err("目标窗口句柄为空".to_owned());
        }
        log_line(log_path, &format!("target_window={}", describe(hwnd)));
        paste_to_hwnd(hwnd, log_path)
    }

    /// 诊断/自测入口：按当前光标找窗口后直接粘贴（不套用自动粘贴白名单）。
    /// 正常运行走 `paste_to_window(target, ...)` + `classify_cursor_target` 白名单。
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn paste_to_window_under_cursor(log_path: &Path) -> Result<(), String> {
        log_line(log_path, "===== paste attempt =====");
        unsafe {
            let mut point = POINT::default();
            if let Err(err) = GetCursorPos(&mut point) {
                log_line(log_path, &format!("GetCursorPos 失败：{err}"));
                return Err(format!("GetCursorPos 失败：{err}"));
            }
            log_line(log_path, &format!("cursor=({}, {})", point.x, point.y));
            let child = WindowFromPoint(point);
            if child.is_invalid() {
                log_line(log_path, "WindowFromPoint -> null（鼠标下没有窗口）");
                return Err("鼠标下没有窗口".to_owned());
            }
            // GetForegroundWindow 返回的是顶层窗口，WindowFromPoint 可能给子控件：
            // 先取根窗口再比较，否则两者永远不相等、白白等满重试循环。
            let root = GetAncestor(child, GA_ROOT);
            let target = if root.is_invalid() { child } else { root };
            log_line(log_path, &format!("point_window={}", describe(child)));
            if target != child {
                log_line(log_path, &format!("root_window={}", describe(target)));
            }
            paste_to_hwnd(target, log_path)
        }
    }

    /// 激活已经确定的目标窗口并发送 Ctrl+V。
    fn paste_to_hwnd(target: HWND, log_path: &Path) -> Result<(), String> {
        unsafe {
            let before = GetForegroundWindow();
            log_line(log_path, &format!("foreground_before={}", describe(before)));
            log_line(log_path, &format!("focus_before={}", focus_info(target)));

            if before != target {
                // 前台还停在本程序：先激活目标窗口，等系统完成切换再粘贴
                let ok = SetForegroundWindow(target);
                let err = GetLastError();
                log_line(
                    log_path,
                    &format!(
                        "SetForegroundWindow -> ok={} raw={} GetLastError={}",
                        ok.as_bool(),
                        ok.0,
                        err.0
                    ),
                );
                let mut waited_ms = 0u32;
                let mut foreground_now = GetForegroundWindow();
                for _ in 0..15 {
                    if foreground_now == target {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(10));
                    waited_ms += 10;
                    foreground_now = GetForegroundWindow();
                }
                log_line(
                    log_path,
                    &format!(
                        "foreground_after_wait: waited={waited_ms}ms matched={} {}",
                        foreground_now == target,
                        describe(foreground_now)
                    ),
                );
                // 再给目标窗口一点时间建立输入焦点
                std::thread::sleep(std::time::Duration::from_millis(30));
            } else {
                log_line(log_path, "foreground 已是目标窗口，无需激活");
            }

            log_line(
                log_path,
                &format!(
                    "foreground_before_send: matched={} {}",
                    GetForegroundWindow() == target,
                    describe(GetForegroundWindow())
                ),
            );
            log_line(log_path, &format!("focus_at_send={}", focus_info(target)));

            let result = send_ctrl_v(log_path);

            // 发送后稍等一下：前台 / 焦点有没有被目标窗口或别的窗口改变
            std::thread::sleep(std::time::Duration::from_millis(120));
            log_line(
                log_path,
                &format!(
                    "foreground_after_send: matched={} {}",
                    GetForegroundWindow() == target,
                    describe(GetForegroundWindow())
                ),
            );
            log_line(log_path, &format!("focus_after_send={}", focus_info(target)));
            log_line(log_path, &format!("send_result={result:?}"));
            result
        }
    }

    fn send_ctrl_v(log_path: &Path) -> Result<(), String> {
        unsafe {
            let inputs = [
                key_input(VK_CONTROL, false),
                key_input(VK_V, false),
                key_input(VK_V, true),
                key_input(VK_CONTROL, true),
            ];
            let sent = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
            let err = GetLastError();
            log_line(
                log_path,
                &format!(
                    "SendInput -> sent={sent}/{} GetLastError={}",
                    inputs.len(),
                    err.0
                ),
            );
            if sent == 0 {
                return Err("SendInput 没有注入任何按键".to_owned());
            }
            if (sent as usize) < inputs.len() {
                log_line(
                    log_path,
                    &format!(
                        "SendInput 只注入了 {sent}/{} 个事件（被 UIPI 或输入队列拦截）",
                        inputs.len()
                    ),
                );
            }
            Ok(())
        }
    }

    fn key_input(vk: VIRTUAL_KEY, up: bool) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: if up {
                        KEYEVENTF_KEYUP
                    } else {
                        KEYBD_EVENT_FLAGS(0)
                    },
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    }
}

#[cfg(windows)]
pub use imp::{classify_cursor_target, paste_to_window};
// 诊断自测入口：正常运行时不再调用（自动粘贴走 paste_to_window + 白名单）
#[cfg(all(test, windows))]
#[allow(unused_imports)]
pub use imp::paste_to_window_under_cursor;

#[cfg(not(windows))]
pub fn classify_cursor_target() -> AutoPasteDecision {
    AutoPasteDecision::OwnApp
}

#[cfg(not(windows))]
pub fn paste_to_window(_target: isize, _log_path: &std::path::Path) -> Result<(), String> {
    Err("自动粘贴仅在 Windows 上支持".to_owned())
}

#[cfg(not(windows))]
pub fn paste_to_window_under_cursor(_log_path: &std::path::Path) -> Result<(), String> {
    Err("自动粘贴仅在 Windows 上支持".to_owned())
}

#[cfg(all(test, windows))]
mod diag_tests {
    //! 手动诊断：验证 `SetForegroundWindow + SendInput Ctrl+V` 这套在自己进程的
    //! EDIT 控件上到底管不管用（排除 QQ / 微信 / 浏览器自绘输入框的干扰）。
    //! 运行：`cargo test -j 1 paste_selftest -- --ignored --nocapture`
    //! 注意：会开一个 560×260 的小窗口约 1.5 秒，并临时覆盖系统剪贴板（写入测试文字）。
    use super::*;
    use std::time::{Duration, Instant};

    use windows::core::w;
    use windows::Win32::Foundation::{
        GetLastError, GlobalFree, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM, HANDLE,
    };
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    use windows::Win32::System::Ole::CF_UNICODETEXT;
    use windows::Win32::Graphics::Gdi::UpdateWindow;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetWindowRect,
        GetCursorPos, GetForegroundWindow, GetWindowTextW, PeekMessageW, RegisterClassW,
        SetCursorPos, SetForegroundWindow, ShowWindow, TranslateMessage, ES_MULTILINE, MSG,
        PM_REMOVE, SW_SHOW, WINDOW_EX_STYLE, WINDOW_STYLE, WNDCLASSW, WS_BORDER, WS_CHILD,
        WS_OVERLAPPEDWINDOW, WS_VISIBLE,
    };

    // 项目用的 windows 0.62 没有导出 SetFocus 自由函数，自己声明一下（user32 标准导出）。
    #[link(name = "user32")]
    extern "system" {
        fn SetFocus(hwnd: *mut core::ffi::c_void) -> *mut core::ffi::c_void;
    }

    unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
    }

    /// 往剪贴板写一段文本（CF_UNICODETEXT）。自测用。
    fn set_clipboard_text(text: &str) -> Result<(), String> {
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes = wide.len() * 2;
        unsafe {
            OpenClipboard(None).map_err(|e| format!("OpenClipboard: {e}"))?;
            let res = (|| -> Result<(), String> {
                EmptyClipboard().map_err(|e| format!("EmptyClipboard: {e}"))?;
                let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes)
                    .map_err(|e| format!("GlobalAlloc: {e}"))?;
                let ptr = GlobalLock(hmem);
                if ptr.is_null() {
                    let _ = GlobalFree(Some(hmem));
                    return Err("GlobalLock 失败".to_owned());
                }
                std::ptr::copy_nonoverlapping(wide.as_ptr() as *const u8, ptr as *mut u8, bytes);
                let _ = GlobalUnlock(hmem);
                let handle = HANDLE(hmem.0);
                match SetClipboardData(CF_UNICODETEXT.0 as u32, Some(handle)) {
                    Ok(_) => Ok(()),
                    Err(e) => {
                        let _ = GlobalFree(Some(hmem));
                        Err(format!("SetClipboardData: {e}"))
                    }
                }
            })();
            let _ = CloseClipboard();
            res
        }
    }

    #[test]
    #[ignore = "手动诊断：开自己的 EDIT 窗口 + 临时改剪贴板；cargo test paste_selftest -- --ignored --nocapture"]
    fn paste_selftest_into_own_edit_control() {
        let log = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("data")
            .join("paste_selftest.log");
        let text = format!("PASTE_SELFTEST_{}", std::process::id());
        set_clipboard_text(&text).expect("写剪贴板失败");
        super::append_diag(&log, &format!("===== selftest start, clipboard={text} ====="));

        unsafe {
            let hinstance = HINSTANCE(GetModuleHandleW(None).expect("GetModuleHandleW").0);
            let class_name = w!("EmojiArchivePasteDiag");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(wnd_proc),
                hInstance: hinstance,
                lpszClassName: class_name,
                ..Default::default()
            };
            let atom = RegisterClassW(&wc);
            assert_ne!(atom, 0, "RegisterClassW 失败");
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                class_name,
                w!("Emoji Archive paste self-test"),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                400,
                200,
                560,
                260,
                None,
                None,
                Some(hinstance),
                None,
            )
            .expect("CreateWindowExW 失败");
            let edit = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("EDIT"),
                w!(""),
                WS_CHILD | WS_VISIBLE | WS_BORDER | WINDOW_STYLE(ES_MULTILINE as u32),
                10,
                10,
                520,
                190,
                Some(hwnd),
                None,
                Some(hinstance),
                None,
            )
            .expect("CreateWindowExW EDIT 失败");
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = UpdateWindow(hwnd);
            let foreground_ok = SetForegroundWindow(hwnd);
            let foreground_err = GetLastError();
            SetFocus(edit.0);
            let mut r = RECT::default();
            let rect_res = GetWindowRect(edit, &mut r);
            let cx = (r.left + r.right) / 2;
            let cy = (r.top + r.bottom) / 2;
            let cursor_res = SetCursorPos(cx, cy);
            let cursor_err = GetLastError();
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let fg = GetForegroundWindow();
            super::append_diag(
                &log,
                &format!(
                    "selftest: hwnd=0x{:X} edit=0x{:X} rect_ok={} rect=({},{})-({},{}) \
                     foreground_ok={} err={} GetForegroundWindow=0x{:X} \
                     SetCursorPos({cx},{cy})={:?} err={} cursor_now=({},{})",
                    hwnd.0 as usize,
                    edit.0 as usize,
                    rect_res.is_ok(),
                    r.left,
                    r.top,
                    r.right,
                    r.bottom,
                    foreground_ok.as_bool(),
                    foreground_err.0,
                    fg.0 as usize,
                    cursor_res.is_ok(),
                    cursor_err.0,
                    pt.x,
                    pt.y
                ),
            );

            // 后台线程稍等一下再跑粘贴；主线程负责泵消息，让 EDIT 能收到 WM_PASTE
            let log_path = log.clone();
            let worker = std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(250));
                paste_to_window_under_cursor(&log_path)
            });

            // 泵消息约 1.5 秒（期间编辑框处理 Ctrl+V → WM_PASTE → 修改文本）
            let deadline = Instant::now() + Duration::from_millis(1500);
            while Instant::now() < deadline {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            let result = worker.join().expect("粘贴线程 panic");

            let mut buf = [0u16; 512];
            let len = GetWindowTextW(edit, &mut buf);
            let got = String::from_utf16_lossy(&buf[..len.max(0) as usize]);
            super::append_diag(
                &log,
                &format!("===== selftest end: result={result:?} edit_text={got:?} ====="),
            );
            println!("paste result: {result:?}; edit text: {got:?}");
            let _ = DestroyWindow(hwnd);
            assert_eq!(
                got, text,
                "Ctrl+V 没有进入自测 EDIT 控件（详见 data/paste_selftest.log）"
            );
        }
    }
}
