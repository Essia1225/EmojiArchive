//! 自动粘贴白名单配置：exe 同级 `autopaste_whitelist.txt` 是唯一数据源。
//!
//! 文件可直接手改，设置面板里的操作也写回同一个文件。每次松手判定、打开设置都重新读盘，
//! 所以手改后下一次松手立即生效，无需重启。
//!
//! 文本格式：
//! - `#` 开头的整行是注释，空行忽略
//! - `mode = whitelist`（默认，仅下方条目）或 `mode = any`（任意外部窗口都自动粘贴）
//! - 条目：`进程exe名 | 窗口类名 | 备注（可选）`；进程名/类名不区分大小写，`*` 为通配符

use std::path::{Path, PathBuf};

/// 白名单文件名（放在 exe 所在目录，跟便携版一起走）。
pub const FILE_NAME: &str = "autopaste_whitelist.txt";

/// 一条白名单：进程 exe + 根窗口类名（都支持 `*`）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AutoPasteRule {
    pub exe: String,
    pub class: String,
    /// 只用于列表和日志辨认，不参与匹配
    pub note: String,
}

impl AutoPasteRule {
    fn new(exe: &str, class: &str, note: &str) -> Self {
        Self {
            exe: clean_field(exe),
            class: clean_field(class),
            note: sanitize_note(note),
        }
    }
}

/// 整套自动粘贴规则。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AutoPasteRules {
    /// true = 任意窗口都自动粘贴（本程序自己的窗口仍由调用方排除）
    pub allow_any: bool,
    pub rules: Vec<AutoPasteRule>,
}

impl Default for AutoPasteRules {
    fn default() -> Self {
        Self::builtin()
    }
}

impl AutoPasteRules {
    /// 内置默认：仅 QQ / 微信（旧版微信也认）。白名单模式下只放行这些根窗口。
    pub fn builtin() -> Self {
        Self {
            allow_any: false,
            rules: vec![
                AutoPasteRule::new("QQ.exe", "Chrome_WidgetWin_1", "QQ"),
                AutoPasteRule::new("Weixin.exe", "Qt51514QWindowIcon", "微信"),
                AutoPasteRule::new("WeChat.exe", "Qt51514QWindowIcon", "微信"),
                AutoPasteRule::new("WeChat.exe", "WeChatMainWndForPC", "微信（旧版）"),
            ],
        }
    }

    /// 光标下的窗口（进程 exe 完整路径 + 根窗口类名）是否命中规则（单测断言用）。
    #[cfg(test)]
    pub fn allows(&self, exe_path: &str, class_name: &str) -> bool {
        self.matched_label(exe_path, class_name).is_some()
    }

    /// 命中时返回用于日志/提示的名字；未命中返回 None。
    pub fn matched_label(&self, exe_path: &str, class_name: &str) -> Option<String> {
        if self.allow_any {
            return Some("任意窗口".to_owned());
        }
        let exe = exe_basename(exe_path);
        self.rules.iter().find_map(|rule| {
            if field_matches(&rule.exe, exe) && field_matches(&rule.class, class_name) {
                let note = rule.note.trim();
                if note.is_empty() {
                    Some(exe.to_owned())
                } else {
                    Some(note.to_owned())
                }
            } else {
                None
            }
        })
    }

    /// 添加一条规则；同一 exe+class（不分大小写）已存在时返回 false，不重复添加。
    pub fn add(&mut self, exe: &str, class: &str, note: &str) -> bool {
        let exe_name = exe_basename(exe);
        if exe_name.is_empty() || clean_field(class).is_empty() {
            return false;
        }
        let duplicate = self
            .rules
            .iter()
            .any(|r| r.exe.eq_ignore_ascii_case(exe_name) && r.class.eq_ignore_ascii_case(class.trim()));
        if duplicate {
            return false;
        }
        self.rules.push(AutoPasteRule::new(exe_name, class, note));
        true
    }

    pub fn remove(&mut self, index: usize) -> bool {
        if index < self.rules.len() {
            self.rules.remove(index);
            true
        } else {
            false
        }
    }
}

/// 解析结果：规则 + 给人看的警告（无效行不会悄悄生效，也不会弄崩程序）。
#[derive(Clone, Debug)]
pub struct RuleSet {
    pub rules: AutoPasteRules,
    pub warnings: Vec<String>,
}

/// 配置文件路径：exe 所在目录（与 exe 同级；开发时是 `target\debug\`，High 副本是副本目录，便携版是便携目录）。
pub fn autopaste_file() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join(FILE_NAME)))
        .unwrap_or_else(|| PathBuf::from(FILE_NAME))
}

/// 取路径里的 exe 文件名（去掉目录）。
pub fn exe_basename(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path).trim()
}

fn field_matches(pattern: &str, value: &str) -> bool {
    let p = pattern.trim();
    p == "*" || (!p.is_empty() && p.eq_ignore_ascii_case(value.trim()))
}

fn clean_field(s: &str) -> String {
    s.trim()
        .trim_matches('"')
        .replace(['|', '\r', '\n'], "")
        .trim()
        .to_owned()
}

fn sanitize_note(note: &str) -> String {
    note.trim().replace(['|', '\r', '\n'], " ").trim().to_owned()
}

/// 解析白名单文本。`mode` 指令可出现在任意位置（后者覆盖前者）；未知模式仅警告、不改变当前模式。
pub fn parse_rules(text: &str) -> RuleSet {
    let mut rules = AutoPasteRules {
        allow_any: false,
        rules: Vec::new(),
    };
    let mut warnings = Vec::new();
    for (idx, raw) in text.lines().enumerate() {
        let line_no = idx + 1;
        let line = raw.trim_start_matches('\u{feff}').trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with("//") {
            continue;
        }
        let lower = line.to_ascii_lowercase();
        if lower == "any" || lower == "*" {
            rules.allow_any = true;
            continue;
        }
        let is_mode_keyword = lower.starts_with("mode")
            && line[4..]
                .chars()
                .next()
                .is_none_or(|c| c.is_whitespace() || c == '=' || c == ':');
        if is_mode_keyword {
            let value = line[4..]
                .trim_start_matches(|c: char| c.is_whitespace() || c == '=' || c == ':')
                .trim()
                .to_ascii_lowercase();
            match value.as_str() {
                "any" => rules.allow_any = true,
                "whitelist" => rules.allow_any = false,
                _ => warnings.push(format!(
                    "第 {line_no} 行：未知模式「{value}」，应为 whitelist 或 any，已忽略"
                )),
            }
            continue;
        }
        let mut parts = line.splitn(3, '|');
        let exe = parts.next().unwrap_or("").trim().trim_matches('"').trim();
        let class = parts.next().unwrap_or("").trim().trim_matches('"').trim();
        let note = parts.next().unwrap_or("").trim();
        if exe.is_empty() || class.is_empty() {
            warnings.push(format!(
                "第 {line_no} 行：格式应为「进程exe名 | 窗口类名 | 备注」，已忽略：{line}"
            ));
            continue;
        }
        let duplicate = rules
            .rules
            .iter()
            .any(|r| r.exe.eq_ignore_ascii_case(exe) && r.class.eq_ignore_ascii_case(class));
        if !duplicate {
            rules.rules.push(AutoPasteRule::new(exe, class, note));
        }
    }
    RuleSet { rules, warnings }
}

/// 把规则写成带说明的模板文本（设置面板保存与首次生成共用）。
pub fn render_rules(rules: &AutoPasteRules) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    out.push_str("# Emoji Archive 自动粘贴白名单\n");
    out.push_str("#\n");
    out.push_str("# 拖卡片在窗口上松手时，软件会激活该窗口并发送 Ctrl+V 自动粘贴。\n");
    out.push_str("# 修改本文件后下一次松手立即生效，无需重启软件。\n");
    out.push_str("#\n");
    out.push_str("# 【模式】whitelist = 仅下方列出的窗口自动粘贴（默认，仅 QQ / 微信）\n");
    out.push_str("#         any       = 任意窗口都自动粘贴（本程序自己的窗口除外）\n");
    let _ = writeln!(
        out,
        "mode = {}",
        if rules.allow_any { "any" } else { "whitelist" }
    );
    out.push_str("#\n");
    out.push_str("# 【条目】每行一个窗口： 进程exe名 | 窗口类名 | 备注（可选）\n");
    out.push_str("#   - 进程名和类名都不区分大小写；备注只用于辨认，不参与匹配\n");
    out.push_str("#   - 类名写 * 表示该进程的所有窗口（例：notepad.exe | * | 记事本）\n");
    out.push_str("#   - 以 # 开头的行是注释；白名单模式下删光条目 = 不向任何窗口自动粘贴\n");
    out.push_str("#   - 设置 → 自动粘贴白名单里可以检测当前窗口并一键添加，改动同样写回本文件\n");
    out.push_str("#\n");
    if rules.rules.is_empty() {
        out.push_str("# （当前没有任何条目）\n");
    }
    for rule in &rules.rules {
        let exe = clean_field(&rule.exe);
        let class = clean_field(&rule.class);
        let note = sanitize_note(&rule.note);
        if exe.is_empty() || class.is_empty() {
            continue;
        }
        if note.is_empty() {
            let _ = writeln!(out, "{exe} | {class}");
        } else {
            let _ = writeln!(out, "{exe} | {class} | {note}");
        }
    }
    out
}

fn load_rules_from(path: &Path) -> RuleSet {
    match std::fs::read_to_string(path) {
        Ok(text) => parse_rules(&text),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => RuleSet {
            rules: AutoPasteRules::builtin(),
            warnings: Vec::new(),
        },
        Err(err) => RuleSet {
            rules: AutoPasteRules::builtin(),
            warnings: vec![format!("读取白名单失败，暂用内置默认：{err}")],
        },
    }
}

fn save_rules_to(path: &Path, rules: &AutoPasteRules) -> Result<(), String> {
    std::fs::write(path, render_rules(rules)).map_err(|err| format!("写入白名单失败：{err}"))
}

fn ensure_rules_file_at(path: &Path) {
    if path.exists() {
        return;
    }
    let _ = std::fs::write(path, render_rules(&AutoPasteRules::builtin()));
}

/// 读取 exe 同级的白名单。文件不存在/读不了 → 内置默认（仅 QQ / 微信）；
/// 文件存在但为空/只有注释 → 白名单为空（尊重用户清空）。
pub fn load_rules() -> RuleSet {
    load_rules_from(&autopaste_file())
}

/// 把规则写回 exe 同级的白名单（设置面板的添加/移除/切模式/恢复默认都走这里）。
pub fn save_rules(rules: &AutoPasteRules) -> Result<(), String> {
    save_rules_to(&autopaste_file(), rules)
}

/// 首次启动时生成带说明的默认白名单；已存在则不覆盖（保留用户编辑）。
pub fn ensure_rules_file() {
    ensure_rules_file_at(&autopaste_file());
}

/// 设置页「检测当前窗口」的候选项：一个可见的外部顶层窗口。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowCandidate {
    pub hwnd: isize,
    pub title: String,
    /// 进程 exe 完整路径
    pub exe: String,
    /// 进程 exe 文件名（写进白名单的字段）
    pub exe_name: String,
    /// 窗口类名（写进白名单的字段）
    pub class: String,
}

impl WindowCandidate {
    /// 写进白名单备注的短名字（窗口标题，过长截断；无标题用 exe 名）。
    pub fn note(&self) -> String {
        let title = self.title.trim();
        if title.is_empty() {
            self.exe_name.clone()
        } else {
            shorten(title, 24)
        }
    }

    /// 设置页下拉列表里的显示文本：窗口标题 — exe 名。
    pub fn display_label(&self) -> String {
        let title = self.title.trim();
        if title.is_empty() {
            self.exe_name.clone()
        } else {
            format!("{} — {}", shorten(title, 16), self.exe_name)
        }
    }
}

fn shorten(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let prefix: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{prefix}…")
    } else {
        prefix
    }
}

#[cfg(windows)]
mod window_scan {
    use super::WindowCandidate;

    use windows::core::{BOOL, PWSTR};
    use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM};
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_FORMAT,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible,
    };

    fn process_exe(pid: u32) -> String {
        let mut exe = String::new();
        if pid == 0 {
            return exe;
        }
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
        exe
    }

    fn inspect_window(hwnd: HWND) -> Option<WindowCandidate> {
        unsafe {
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            // 本程序自己的主窗 / 设置 / 便签浮层不进入候选
            if pid == 0 || pid == std::process::id() {
                return None;
            }
            let mut title_buf = [0u16; 512];
            let title_len = GetWindowTextW(hwnd, &mut title_buf);
            let title =
                String::from_utf16_lossy(&title_buf[..title_len.max(0) as usize]).trim().to_owned();
            if title.is_empty() {
                return None;
            }
            let mut class_buf = [0u16; 256];
            let class_len = GetClassNameW(hwnd, &mut class_buf);
            let class = String::from_utf16_lossy(&class_buf[..class_len.max(0) as usize]);
            if class.is_empty() {
                return None;
            }
            let exe = process_exe(pid);
            let exe_name = super::exe_basename(&exe).to_owned();
            if exe_name.is_empty() {
                return None;
            }
            Some(WindowCandidate {
                hwnd: hwnd.0 as isize,
                title,
                exe,
                exe_name,
                class,
            })
        }
    }

    unsafe extern "system" fn collect_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        unsafe {
            if IsWindowVisible(hwnd).as_bool() {
                let out = &mut *(lparam.0 as *mut Vec<WindowCandidate>);
                if let Some(candidate) = inspect_window(hwnd) {
                    // 同一个「exe + 窗口类」只列一次（多个同款窗口添加结果相同）
                    let duplicate = out.iter().any(|item: &WindowCandidate| {
                        item.exe_name.eq_ignore_ascii_case(&candidate.exe_name)
                            && item.class.eq_ignore_ascii_case(&candidate.class)
                    });
                    if !duplicate {
                        out.push(candidate);
                    }
                }
            }
        }
        BOOL(1)
    }

    /// 枚举当前可见、有标题的外部顶层窗口；按「exe + 窗口类」去重，按 exe 名排序。
    pub fn list_candidate_windows() -> Vec<WindowCandidate> {
        let mut list: Vec<WindowCandidate> = Vec::new();
        unsafe {
            let _ = EnumWindows(Some(collect_cb), LPARAM(&mut list as *mut _ as isize));
        }
        list.sort_by(|a, b| {
            a.exe_name
                .to_ascii_lowercase()
                .cmp(&b.exe_name.to_ascii_lowercase())
                .then_with(|| a.title.cmp(&b.title))
        });
        list
    }
}

/// 枚举当前可见的外部顶层窗口（设置页「添加当前窗口」的候选列表）。
#[cfg(windows)]
pub fn list_candidate_windows() -> Vec<WindowCandidate> {
    window_scan::list_candidate_windows()
}

#[cfg(not(windows))]
pub fn list_candidate_windows() -> Vec<WindowCandidate> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_whitelist_only_allows_qq_and_wechat() {
        let rules = AutoPasteRules::builtin();
        assert!(!rules.allow_any);
        assert_eq!(
            rules.matched_label(r"D:\Program Files\Tencent\QQNT\QQ.exe", "Chrome_WidgetWin_1"),
            Some("QQ".to_owned())
        );
        assert_eq!(
            rules.matched_label(
                r"C:\Program Files\Tencent\Weixin\Weixin.exe",
                "Qt51514QWindowIcon"
            ),
            Some("微信".to_owned())
        );
        assert_eq!(
            rules.matched_label(
                r"C:\Program Files\Tencent\WeChat\WeChat.exe",
                "WeChatMainWndForPC"
            ),
            Some("微信（旧版）".to_owned())
        );
        assert!(rules.allows(r"C:\Tencent\QQ\Bin\qq.exe", "chrome_widgetwin_1"));

        // 同样用 Chrome_WidgetWin_1 的浏览器 / 本 DSH 窗口不命中
        assert!(!rules.allows(
            r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
            "Chrome_WidgetWin_1"
        ));
        assert!(!rules.allows(
            r"D:\Program Files\DeepSeek Harness\DeepSeek Harness.exe",
            "Chrome_WidgetWin_1"
        ));
        assert!(!rules.allows(r"C:\Windows\explorer.exe", "WorkerW"));
        assert!(!rules.allows(r"D:\emoji-archive.exe", "Window Class"));
        // 进程名对但类名不对不命中
        assert!(!rules.allows(r"C:\Tencent\QQ.exe", "TXGuiFoundation"));
        assert!(!rules.allows("", ""));
    }

    #[test]
    fn parse_reads_mode_entries_notes_and_reports_bad_lines() {
        let parsed = parse_rules(
            "# 注释\n\
             \n\
             mode = whitelist\n\
             Notepad.exe | Notepad | 记事本\n\
             custom.exe|CustomClass\n\
             notepad.exe | notepad\n\
             bad line without separator\n\
             \n\
             mode = ANY\n\
             extra.exe | SomeClass | 额外\n",
        );
        assert!(parsed.rules.allow_any, "后面的 mode = ANY 覆盖前面的 whitelist");
        assert_eq!(
            parsed.rules.rules,
            vec![
                AutoPasteRule::new("Notepad.exe", "Notepad", "记事本"),
                AutoPasteRule::new("custom.exe", "CustomClass", ""),
                AutoPasteRule::new("extra.exe", "SomeClass", "额外"),
            ],
            "重复条目被合并（不区分大小写），无备注条目允许"
        );
        assert_eq!(parsed.warnings.len(), 1);
        assert!(parsed.warnings[0].contains("第 7 行"));

        let bad_mode = parse_rules("mode = sometimes\nQQ.exe | Chrome_WidgetWin_1 | QQ\n");
        assert!(!bad_mode.rules.allow_any);
        assert_eq!(bad_mode.rules.rules.len(), 1);
        assert_eq!(bad_mode.warnings.len(), 1);
        assert!(bad_mode.warnings[0].contains("未知模式"));
    }

    #[test]
    fn empty_whitelist_blocks_everything_unless_mode_is_any() {
        let empty = parse_rules("# 只有注释\n\n");
        assert!(!empty.rules.allow_any);
        assert!(empty.rules.rules.is_empty());
        assert!(!empty.rules.allows("QQ.exe", "Chrome_WidgetWin_1"));
        assert!(!empty.rules.allows("anything.exe", "Whatever"));

        let any = parse_rules("mode = any\n");
        assert!(any.rules.allow_any && any.rules.rules.is_empty());
        assert_eq!(
            any.rules.matched_label(r"C:\Windows\notepad.exe", "Notepad"),
            Some("任意窗口".to_owned())
        );

        let bare_any = parse_rules("any\n");
        assert!(bare_any.rules.allow_any);
    }

    #[test]
    fn star_wildcards_customize_process_or_class() {
        let parsed = parse_rules("notepad.exe | * | 记事本\n* | Chrome_WidgetWin_1 | 所有 Chromium 窗口\n");
        let rules = parsed.rules;
        assert!(parsed.warnings.is_empty());
        assert!(rules.allows(r"C:\Windows\System32\notepad.exe", "Notepad"));
        assert!(rules.allows(r"C:\Windows\System32\notepad.exe", "OtherClass"));
        assert!(!rules.allows(r"C:\Windows\explorer.exe", "Notepad"));
        assert!(rules.allows(r"C:\msedge.exe", "Chrome_WidgetWin_1"));
        assert!(rules.allows(r"D:\DeepSeek Harness.exe", "Chrome_WidgetWin_1"));
        assert!(!rules.allows(r"C:\msedge.exe", "Notepad"));
    }

    #[test]
    fn render_and_parse_roundtrip_and_file_basics() {
        let builtin = AutoPasteRules::builtin();
        let text = render_rules(&builtin);
        let parsed = parse_rules(&text);
        assert!(parsed.warnings.is_empty());
        assert_eq!(parsed.rules, builtin, "默认模板写出去再读回来应完全一致");
        assert!(text.contains("mode = whitelist"));

        let mut custom = parsed.rules;
        assert!(custom.add(r"D:\Program Files\App\My App.exe", "MyClass", "我的 应用|标题\n换行"));
        assert!(!custom.add(r"C:\somewhere\my app.exe", "myclass", "重复"), "重复添加返回 false");
        let reparsed = parse_rules(&render_rules(&custom));
        assert_eq!(reparsed.rules, custom, "备注里的竖线/换行被清洗后仍能往返");
        assert_eq!(custom.remove(0), true);
        assert_eq!(custom.rules.len(), builtin.rules.len());

        // 真实的文件读写：不存在的路径先按内置默认，ensure 生成模板后可读回
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-temp/autopaste_rules");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("autopaste_whitelist.txt");
        let missing = load_rules_from(&path);
        assert_eq!(missing.rules, AutoPasteRules::builtin());
        ensure_rules_file_at(&path);
        let loaded = load_rules_from(&path);
        assert_eq!(loaded.rules, AutoPasteRules::builtin());
        assert!(loaded.warnings.is_empty());
        std::fs::write(&path, "mode = any\n").unwrap();
        assert!(load_rules_from(&path).rules.allow_any);
        save_rules_to(&path, &AutoPasteRules::builtin()).unwrap();
        assert_eq!(load_rules_from(&path).rules, AutoPasteRules::builtin());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
