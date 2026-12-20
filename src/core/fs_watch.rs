//! 运行时监听数据目录 `emojis/` 的删除 / 移出 / 改名事件（Windows）。
//!
//! 后台线程用 `ReadDirectoryChangesW` 阻塞等待文件名变化事件，发生删除或改名移走时
//! 把被移除文件的相对名字收集进共享缓冲，并调用 `egui::Context::request_repaint`
//! 唤醒主线程。主线程在 UI 帧里取走事件，复用启动对账 `reconcile_missing_files`
//! 清理缺失记录与缩略图。
//!
//! 只监听 `emojis/` 这一层（不递归子目录）；`thumbs/` 里单独删缩略图不算删原图。

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// 主线程每帧轮询的「文件被移除」事件缓冲（进程内共享，后台线程写入）
#[derive(Clone, Default)]
pub struct FsEvents {
    removed: Arc<Mutex<Vec<String>>>,
}

impl FsEvents {
    pub fn new() -> Self {
        Self::default()
    }

    /// 取走累积的移除事件（相对 `emojis/` 的文件名；空字符串表示缓冲区溢出，建议全量对账）
    pub fn take_removed(&self) -> Vec<String> {
        let mut guard = self.removed.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *guard)
    }

    fn push_removed(&self, name: String) {
        let mut guard = self.removed.lock().unwrap_or_else(|e| e.into_inner());
        guard.push(name);
    }
}

/// 启动目录监听线程（只监听 `emojis_dir` 直接子项的文件名变化：删除 / 移出 / 改名）。
pub fn spawn_watcher(emojis_dir: PathBuf, events: FsEvents, ctx: eframe::egui::Context) {
    #[cfg(windows)]
    {
        let spawned = std::thread::Builder::new()
            .name("emoji-archive-fs-watch".to_owned())
            .spawn(move || watch_loop(emojis_dir, events, ctx));
        if let Err(err) = spawned {
            eprintln!("[watch] 启动目录监听线程失败: {err}");
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (emojis_dir, events, ctx);
    }
}

#[cfg(windows)]
fn watch_loop(dir: PathBuf, events: FsEvents, ctx: eframe::egui::Context) {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, ReadDirectoryChangesW, FILE_ACTION_REMOVED, FILE_ACTION_RENAMED_OLD_NAME,
        FILE_FLAG_BACKUP_SEMANTICS, FILE_LIST_DIRECTORY, FILE_NOTIFY_CHANGE_FILE_NAME,
        FILE_NOTIFY_INFORMATION, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
        OPEN_EXISTING,
    };

    // 目录句柄：FILE_LIST_DIRECTORY + 共享读写删 + BACKUP_SEMANTICS 才能打开目录
    let wide: Vec<u16> = dir
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let handle = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            FILE_LIST_DIRECTORY.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            None,
        )
    };
    let handle = match handle {
        Ok(handle) => handle,
        Err(err) => {
            eprintln!("[watch] 无法打开目录监听 {}: {err}", dir.display());
            return;
        }
    };

    // 用 u32 缓冲保证按 FILE_NOTIFY_INFORMATION 读取时获得 4 字节对齐
    let mut buffer = vec![0u32; 4096]; // 16 KB
    loop {
        let mut returned = 0u32;
        let result = unsafe {
            ReadDirectoryChangesW(
                handle,
                buffer.as_mut_ptr().cast(),
                (buffer.len() * std::mem::size_of::<u32>()) as u32,
                false,
                FILE_NOTIFY_CHANGE_FILE_NAME,
                Some(&mut returned),
                None,
                None,
            )
        };
        if let Err(err) = result {
            eprintln!("[watch] ReadDirectoryChangesW 失败，停止监听: {err}");
            break;
        }
        if returned == 0 {
            // 缓冲区溢出时事件会丢：发一个空标记让主线程做一次全量缺失对账兜底
            events.push_removed(String::new());
            ctx.request_repaint();
            continue;
        }

        let mut offset = 0usize;
        let mut any = false;
        while offset + std::mem::size_of::<FILE_NOTIFY_INFORMATION>() <= returned as usize {
            let info =
                unsafe { &*(buffer.as_ptr().add(offset / 4) as *const FILE_NOTIFY_INFORMATION) };
            let action = info.Action.0;
            // 删除文件，或者改名/移出文件夹时的旧名字
            if action == FILE_ACTION_REMOVED.0 || action == FILE_ACTION_RENAMED_OLD_NAME.0 {
                let chars = (info.FileNameLength / 2) as usize;
                let name = unsafe {
                    std::slice::from_raw_parts(info.FileName.as_ptr(), chars)
                };
                events.push_removed(String::from_utf16_lossy(name));
                any = true;
            }
            if info.NextEntryOffset == 0 {
                break;
            }
            offset += info.NextEntryOffset as usize;
            if offset == 0 || offset >= returned as usize {
                break;
            }
        }
        if any {
            ctx.request_repaint();
        }
    }
    unsafe {
        let _ = CloseHandle(handle);
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn wait_event(events: &FsEvents, pred: impl Fn(&str) -> bool) -> bool {
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            let names = events.take_removed();
            if names.iter().any(|n| pred(n)) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        false
    }

    /// 真实调用 ReadDirectoryChangesW：文件被删除、被改名（移出）时都要上报旧名字。
    #[test]
    fn watcher_reports_deleted_and_renamed_files() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("test-temp")
            .join(format!("watch-{stamp}"));
        std::fs::create_dir_all(&dir).unwrap();

        let events = FsEvents::new();
        let ctx = eframe::egui::Context::default();
        spawn_watcher(dir.clone(), events.clone(), ctx);
        // 等监听线程打开目录句柄并进入 ReadDirectoryChangesW
        std::thread::sleep(Duration::from_millis(300));

        std::fs::write(dir.join("a.gif"), b"a").unwrap();
        std::thread::sleep(Duration::from_millis(150));
        std::fs::remove_file(dir.join("a.gif")).unwrap();
        assert!(
            wait_event(&events, |n| n == "a.gif"),
            "删除应产生移除事件"
        );

        std::fs::write(dir.join("b.gif"), b"b").unwrap();
        std::thread::sleep(Duration::from_millis(150));
        std::fs::rename(dir.join("b.gif"), dir.join("b2.gif")).unwrap();
        assert!(
            wait_event(&events, |n| n == "b.gif"),
            "改名 / 移出应产生旧名字移除事件"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
