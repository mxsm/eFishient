use super::{Pack, Window, local_tool_menu, session_limit::LimitDialog};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    cell::Cell,
    collections::HashSet,
    env, fs, io,
    mem::size_of,
    num::NonZeroU32,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use windows::{
    Win32::{
        Foundation::*,
        System::Threading::{CreateMutexW, EVENT_MODIFY_STATE, OpenEventW},
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::{HSTRING, w},
};

const TRAY_MESSAGE: u32 = WM_APP + 19;
// Keep the window class and mutex stable so upgrades activate an existing tray.
const TRAY_CLASS: windows::core::PCWSTR = w!("StackLamp.Rust.LiveTray");
thread_local! {
    static REQUEST_MENU: Cell<bool> = const { Cell::new(false) };
    static EXIT_REQUEST: Cell<bool> = const { Cell::new(false) };
    static RESTORE_ICON: Cell<bool> = const { Cell::new(false) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
}

pub struct Instance(HANDLE);
impl Drop for Instance {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}
pub fn acquire_instance() -> Result<Option<Instance>, String> {
    unsafe {
        let handle = CreateMutexW(None, false, w!("Local\\StackLamp.Rust.Live"))
            .map_err(|e| e.to_string())?;
        let exists = GetLastError() == ERROR_ALREADY_EXISTS;
        let guard = Instance(handle);
        if !exists {
            return Ok(Some(guard));
        }
        for _ in 0..30 {
            if let Ok(hwnd) = FindWindowW(TRAY_CLASS, None) {
                let _ = PostMessageW(Some(hwnd), WM_CONTEXTMENU, WPARAM(0), LPARAM(-1));
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Ok(None)
    }
}

unsafe extern "system" fn tray_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg != 0 && TASKBAR_CREATED.get() == msg {
        RESTORE_ICON.set(true);
        return LRESULT(0);
    }
    match msg {
        TRAY_MESSAGE if matches!(lparam.0 as u32, WM_LBUTTONUP | WM_RBUTTONUP) => {
            REQUEST_MENU.set(true)
        }
        WM_CONTEXTMENU => REQUEST_MENU.set(true),
        WM_CLOSE => EXIT_REQUEST.set(true),
        _ => return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
    LRESULT(0)
}

pub enum TrayAction {
    Toggle(String),
    SetLimit(Option<NonZeroU32>),
    LocalTool(usize, Option<usize>),
    Exit,
}

pub struct LiveTray {
    limit_dialog: Option<LimitDialog>,
    window: Window,
    icon: HICON,
    registered: bool,
    retry: Instant,
}
impl LiveTray {
    pub fn new(instance: HINSTANCE) -> Result<Self, String> {
        unsafe {
            TASKBAR_CREATED.set(RegisterWindowMessageW(w!("TaskbarCreated")));
            let class = WNDCLASSW {
                lpfnWndProc: Some(tray_proc),
                hInstance: instance,
                lpszClassName: TRAY_CLASS,
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 {
                return Err(windows::core::Error::from_thread().to_string());
            }
            let window = Window(
                CreateWindowExW(
                    WS_EX_TOOLWINDOW,
                    TRAY_CLASS,
                    w!("eFishient · Codex 会话"),
                    WS_POPUP,
                    0,
                    0,
                    0,
                    0,
                    None,
                    None,
                    Some(instance),
                    None,
                )
                .map_err(|e| e.to_string())?,
            );
            let icon = CreateIconFromResourceEx(
                include_bytes!("../../../assets/icons/tray.png"),
                true,
                0x30000,
                32,
                32,
                LR_DEFAULTCOLOR,
            )
            .or_else(|_| CopyIcon(LoadIconW(None, IDI_APPLICATION)?))
            .map_err(|e| e.to_string())?;
            let mut tray = Self {
                limit_dialog: None,
                window,
                icon,
                registered: false,
                retry: Instant::now(),
            };
            tray.register();
            Ok(tray)
        }
    }
    pub fn hwnd(&self) -> HWND {
        self.window.0
    }
    pub fn handles_dialog_message(&self, message: &MSG) -> bool {
        self.limit_dialog
            .as_ref()
            .is_some_and(|d| d.handles(message))
    }
    fn data(&self) -> NOTIFYICONDATAW {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd(),
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_TIP | NIF_ICON,
            uCallbackMessage: TRAY_MESSAGE,
            hIcon: self.icon,
            ..Default::default()
        };
        for (dst, src) in data
            .szTip
            .iter_mut()
            .zip("eFishient · 选择 Codex 会话".encode_utf16())
        {
            *dst = src;
        }
        data
    }
    fn register(&mut self) {
        self.registered = unsafe { Shell_NotifyIconW(NIM_ADD, &self.data()).as_bool() };
        self.retry = Instant::now() + Duration::from_secs(3);
    }
    pub fn poll(
        &mut self,
        sessions: &[(String, String)],
        hidden: &HashSet<String>,
        limit: Option<NonZeroU32>,
        packs: &[Pack],
    ) -> Vec<TrayAction> {
        if RESTORE_ICON.replace(false) || (!self.registered && Instant::now() >= self.retry) {
            self.register();
        }
        if EXIT_REQUEST.replace(false) {
            return vec![TrayAction::Exit];
        }
        if let Some(dialog) = self.limit_dialog.take_if(|d| d.closed())
            && let Some(value) = dialog.submitted()
        {
            return vec![TrayAction::SetLimit(NonZeroU32::new(value))];
        }
        if !REQUEST_MENU.replace(false) {
            return vec![];
        }
        self.show_menu(sessions, hidden, limit, packs)
            .into_iter()
            .collect()
    }
    fn show_menu(
        &mut self,
        sessions: &[(String, String)],
        hidden: &HashSet<String>,
        limit: Option<NonZeroU32>,
        packs: &[Pack],
    ) -> Option<TrayAction> {
        unsafe {
            let menu = CreatePopupMenu().ok()?;
            let result = (|| -> windows::core::Result<Option<TrayAction>> {
                let current = limit.map_or_else(|| "不限".into(), |n| format!("{n} 个"));
                let label = HSTRING::from(format!("最多显示的会话数（{current}）…"));
                AppendMenuW(menu, MF_STRING, 2, &label)?;
                let first_tool = sessions.len() + 3;
                let choices: Vec<_> = packs
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| p.local_tools().len() > 1)
                    .collect();
                let mut tool_commands = Vec::new();
                for &(index, pack) in &choices {
                    let label = if choices.len() == 1 {
                        "本地工具动作".into()
                    } else {
                        format!("本地工具动作 · {}", pack.name)
                    };
                    local_tool_menu(menu, pack, &label, first_tool + tool_commands.len())?;
                    tool_commands.push(TrayAction::LocalTool(index, None));
                    tool_commands.extend(
                        (0..pack.local_tools().len())
                            .map(|i| TrayAction::LocalTool(index, Some(i))),
                    );
                }
                AppendMenuW(menu, MF_SEPARATOR, 0, None)?;
                AppendMenuW(
                    menu,
                    MF_DISABLED | MF_STRING,
                    0,
                    if sessions.is_empty() {
                        w!("等待 Codex 会话…")
                    } else {
                        w!("选择显示的 Codex 会话")
                    },
                )?;
                for (index, (id, title)) in sessions.iter().enumerate() {
                    let short = id
                        .chars()
                        .rev()
                        .take(8)
                        .collect::<Vec<_>>()
                        .into_iter()
                        .rev()
                        .collect::<String>();
                    let text = HSTRING::from(format!(
                        "{}  ·  {short}",
                        title.replace('&', "&&").replace(['\r', '\n', '\t'], " ")
                    ));
                    let check = if hidden.contains(id) {
                        MF_UNCHECKED
                    } else {
                        MF_CHECKED
                    };
                    AppendMenuW(menu, MF_STRING | check, index + 3, &text)?;
                }
                AppendMenuW(menu, MF_SEPARATOR, 0, None)?;
                AppendMenuW(menu, MF_STRING, 1, w!("退出 eFishient"))?;
                let mut cursor = POINT::default();
                GetCursorPos(&mut cursor)?;
                let _ = SetForegroundWindow(self.hwnd());
                let choice = TrackPopupMenu(
                    menu,
                    TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
                    cursor.x,
                    cursor.y,
                    None,
                    self.hwnd(),
                    None,
                )
                .0;
                let _ = PostMessageW(Some(self.hwnd()), WM_NULL, WPARAM(0), LPARAM(0));
                Ok(match choice {
                    1 => Some(TrayAction::Exit),
                    2 => {
                        if let Some(dialog) = &self.limit_dialog {
                            dialog.activate();
                        } else {
                            self.limit_dialog = Some(LimitDialog::open(self.hwnd(), limit)?);
                        }
                        None
                    }
                    n if n as usize >= first_tool => {
                        tool_commands.into_iter().nth(n as usize - first_tool)
                    }
                    n if n >= 3 => sessions
                        .get((n - 3) as usize)
                        .map(|s| TrayAction::Toggle(s.0.clone())),
                    _ => None,
                })
            })();
            let _ = DestroyMenu(menu);
            result.unwrap_or_else(|e| {
                let _ = MessageBoxW(
                    Some(self.hwnd()),
                    &HSTRING::from(e.to_string()),
                    w!("会话显示设置"),
                    MB_OK | MB_ICONERROR,
                );
                None
            })
        }
    }
}
impl Drop for LiveTray {
    fn drop(&mut self) {
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.data());
            let _ = DestroyIcon(self.icon);
        }
    }
}

fn local_app_data() -> io::Result<PathBuf> {
    env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .ok_or_else(|| io::Error::other("找不到 LOCALAPPDATA"))
}
fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::other("找不到设置目录"))?;
    fs::create_dir_all(dir)?;
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let result = fs::write(&tmp, bytes).and_then(|_| fs::rename(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

#[derive(Serialize, Deserialize)]
struct DisplaySettings {
    max_sessions: Option<NonZeroU32>,
}

fn display_path() -> io::Result<PathBuf> {
    Ok(local_app_data()?.join("eFishient/rust-display.json"))
}

fn read_limit(path: &Path) -> Option<NonZeroU32> {
    let bytes = fs::read(path).ok()?;
    serde_json::from_slice::<DisplaySettings>(&bytes)
        .ok()?
        .max_sessions
}

pub fn load_limit() -> Option<NonZeroU32> {
    read_limit(&display_path().ok()?)
}

fn write_limit(path: &Path, max_sessions: Option<NonZeroU32>) -> io::Result<()> {
    atomic_write(
        path,
        &serde_json::to_vec(&DisplaySettings { max_sessions })?,
    )
}

pub fn save_limit(limit: Option<NonZeroU32>) -> io::Result<()> {
    write_limit(&display_path()?, limit)
}

#[cfg(test)]
mod settings_tests {
    use super::*;

    #[test]
    fn limit_defaults_to_unlimited_and_round_trips_without_changing_hidden_sessions() {
        let dir =
            env::temp_dir().join(format!("efishient-display-settings-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("rust-display.json");
        let hidden = dir.join("rust-hidden.json");
        fs::write(&hidden, br#"["chosen-to-hide"]"#).unwrap();
        assert_eq!(read_limit(&path), None);
        for invalid in [
            "{}",
            "broken",
            r#"{"max_sessions":0}"#,
            r#"{"max_sessions":-1}"#,
        ] {
            fs::write(&path, invalid).unwrap();
            assert_eq!(read_limit(&path), None);
        }
        for limit in [NonZeroU32::new(37), NonZeroU32::new(u32::MAX), None] {
            write_limit(&path, limit).unwrap();
            assert_eq!(read_limit(&path), limit);
        }
        assert_eq!(fs::read(&hidden).unwrap(), br#"["chosen-to-hide"]"#);
        fs::remove_file(path).unwrap();
        fs::remove_file(hidden).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}

pub fn load_hidden() -> HashSet<String> {
    let Ok(app_data) = local_app_data() else {
        return HashSet::new();
    };
    for product in ["eFishient", "StackLamp"] {
        if let Ok(data) = fs::read(app_data.join(product).join("rust-hidden.json"))
            && let Ok(ids) = serde_json::from_slice(&data)
        {
            return ids;
        }
    }
    fs::read_to_string(app_data.join("StackLamp/desktop.settings"))
        .unwrap_or_default()
        .trim_start_matches('\u{feff}')
        .lines()
        .filter_map(|s| s.strip_prefix("hidden="))
        .filter_map(|v| STANDARD.decode(v.trim()).ok())
        .filter_map(|v| String::from_utf8(v).ok())
        .collect()
}
pub fn save_hidden(hidden: &HashSet<String>) -> Result<(), String> {
    let mut ids = hidden.iter().collect::<Vec<_>>();
    ids.sort();
    let path = local_app_data()
        .map_err(|e| e.to_string())?
        .join("eFishient/rust-hidden.json");
    atomic_write(&path, &serde_json::to_vec(&ids).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())
}

#[derive(Default)]
pub struct WidgetStatus {
    previous: Option<serde_json::Value>,
    last_write: Option<Instant>,
}
impl WidgetStatus {
    pub fn update(&mut self, online: bool, selected: &[(String, String)]) {
        let Ok(app_data) = local_app_data() else {
            return;
        };
        // Installed lock-screen providers share these files with the classic desktop.
        let dir = app_data.join("StackLamp");
        // The existing GUI owns publication whenever it is running.
        if let Ok(event) = unsafe {
            OpenEventW(
                EVENT_MODIFY_STATE,
                false,
                w!("Local\\StackLamp.Walklight.Activate"),
            )
        } {
            let _ = unsafe { CloseHandle(event) };
            return;
        }
        let enabled = fs::read_to_string(dir.join("desktop.settings"))
            .unwrap_or_default()
            .trim_start_matches('\u{feff}')
            .lines()
            .filter_map(|line| line.strip_prefix("lockwidget="))
            .next_back()
            == Some("1");
        let file = dir.join("lock-widget.json");
        if !enabled && self.previous.is_none() && !file.exists() {
            return;
        }
        let mut summary = json!({"v":1,"online":enabled&&online,"enabled":enabled,"working":0,"attention":0,"waiting":0,"stopped":0});
        if enabled && online {
            let mut kind: Option<&str> = None;
            for (state, tool) in selected {
                if !matches!(
                    state.as_str(),
                    "attention" | "working" | "waiting" | "stopped"
                ) {
                    continue;
                }
                summary[state] = json!(summary[state].as_u64().unwrap_or(0) + 1);
                if state == "working" {
                    kind = Some(match kind {
                        None => tool.as_str(),
                        Some(k) if k == tool => k,
                        Some(_) => "",
                    });
                }
            }
            if let Some(k @ ("local" | "network")) = kind {
                summary["toolKind"] = json!(k);
            }
        }
        if self.previous.as_ref() == Some(&summary)
            && (!enabled
                || self
                    .last_write
                    .is_some_and(|v| v.elapsed() < Duration::from_secs(15)))
        {
            return;
        }
        let mut record = summary.clone();
        record["updatedUtc"] = json!(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs()
        );
        if atomic_write(&file, record.to_string().as_bytes()).is_ok() {
            self.previous = Some(summary);
            self.last_write = Some(Instant::now());
        }
    }
}
impl Drop for WidgetStatus {
    fn drop(&mut self) {
        if self.previous.is_some() {
            self.update(false, &[]);
        }
    }
}
