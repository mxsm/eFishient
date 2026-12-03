mod avatar;
mod gpu;
mod label;
mod live;
pub(crate) mod live_tray;
use avatar::{Avatar, Platform, Scene};
pub use live::run_live;
mod session_limit;
mod stride;
mod surface;

use crate::{
    motion::{Action, Motion, Scenario},
    pack::{Pack, Page},
};
use gpu::Gpu;
use label::{Label, TitlePainter};
use serde_json::json;
use std::{
    cell::RefCell,
    fs::File,
    io::Write,
    mem::size_of,
    os::windows::ffi::OsStringExt,
    path::PathBuf,
    time::{Duration, Instant},
};
use surface::{Dib, HEIGHT, Placement, WIDTH, capture_pose, fade_from_pose, set_shape};

fn walk_span(bounds: RECT) -> [f64; 2] {
    [
        f64::from((bounds.right - bounds.left - WIDTH).max(1)),
        f64::from((bounds.bottom - bounds.top - HEIGHT).max(1)),
    ]
}

fn displayed_distance((length, [w, h]): (f64, [u32; 2])) -> f64 {
    let displayed = Placement::new([0, 0, w, h]);
    length * f64::from(displayed.w) / f64::from(w)
}

fn desktop_clock(pack: &Pack, motion: &Motion) -> crate::motion::ClipClock {
    let mut clock = crate::motion::ClipClock::from(pack.timing(motion));
    clock.stride = pack.cycle_distance(motion).map(displayed_distance);
    clock.rolling = pack.rolling(motion);
    clock
}
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::{ClientToScreen, SetWindowRgn},
        System::{
            Com::*,
            LibraryLoader::GetModuleHandleW,
            Threading::{
                CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateWaitableTimerExW, INFINITE,
                SetWaitableTimer, TIMER_ALL_ACCESS,
            },
        },
        UI::{
            Controls::{
                Dialogs::*, ICC_WIN95_CLASSES, INITCOMMONCONTROLSEX, InitCommonControlsEx,
                SetWindowTheme, TOOLTIPS_CLASSW, TTF_ABSOLUTE, TTF_TRACK, TTF_TRANSPARENT,
                TTM_ADDTOOLW, TTM_SETMARGIN, TTM_SETMAXTIPWIDTH, TTM_SETTIPBKCOLOR,
                TTM_SETTIPTEXTCOLOR, TTM_TRACKACTIVATE, TTM_TRACKPOSITION, TTS_ALWAYSTIP,
                TTS_NOPREFIX, TTTOOLINFOW, WM_MOUSELEAVE,
            },
            HiDpi::*,
            Input::KeyboardAndMouse::{
                ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
            },
            WindowsAndMessaging::*,
        },
    },
    core::{HSTRING, PCWSTR, PWSTR, w},
};

pub struct NativeOptions {
    pub trace: Option<PathBuf>,
    pub exit_after_ms: Option<u64>,
}
const CLASS: PCWSTR = w!("eFishient.Pet");
const PACK_FIRST: usize = 1000;
const CLIP_FIRST: usize = 16000;
const REPLAY: usize = 1;
const IMPORT: usize = 2;
const ATTENTION: usize = 3;
const RESUME: usize = 4;
const EXIT: usize = 5;
const AUTO: usize = 6;
const SELECT_SESSIONS: usize = 7;
const HIDE_SESSION: usize = 8;
const LOCAL_TOOL_FIRST: usize = 32;

struct Preview {
    clip: String,
    seconds: f64,
    ride: Option<Box<Motion>>,
    sync_ride_route: bool,
    last_advance: Instant,
}

impl Preview {
    fn new(pack: &Pack, clip: &str) -> Self {
        let ride = pack.roll_distance(clip).map(|_| {
            let mut motion = Motion::new();
            motion.apply(&Action::Working);
            Box::new(motion)
        });
        Self {
            clip: clip.into(),
            seconds: 0.0,
            ride,
            sync_ride_route: true,
            last_advance: Instant::now(),
        }
    }

    fn advance(
        &mut self,
        session: &mut Motion,
        pack: &Pack,
        dt: f64,
        span: [f64; 2],
        dragging: bool,
    ) {
        // A native menu can block the UI for seconds before the selection is made.
        // Only time since the selection belongs to this preview.
        if let Some(ride) = &mut self.ride {
            let now = Instant::now();
            let dt = dt.min((now - self.last_advance).as_secs_f64());
            self.last_advance = now;
            self.seconds += dt;
            // The preview owns its curve while the underlying session continues
            // observing real events. A drag changes the shared on-screen origin.
            if self.sync_ride_route || dragging {
                ride.copy_route_from(session);
            }
            self.sync_ride_route = dragging;
            ride.set_walk_span(span);
            ride.advance_with_roaming(dt, !dragging, |_| {
                let mut clock = crate::motion::ClipClock::from((
                    pack.clip_duration(&self.clip).unwrap_or(0.0),
                    true,
                ));
                clock.stride = pack.roll_distance(&self.clip).map(displayed_distance);
                clock.rolling = true;
                clock
            });
            session.copy_route_from(ride);
        } else {
            self.seconds += dt;
        }
    }

    /// The authored half-turn reaches a symmetrical head-on pose. Unwind it
    /// mirrored to complete the corner, as on the live route.
    fn rolling_turn(&self, pack: &Pack) -> Option<(f64, bool)> {
        if !pack.rolling_turn(&self.clip) {
            return None;
        }
        let t = (self.seconds / pack.clip_duration(&self.clip)?).rem_euclid(4.0);
        let phase = 1.0 - (t.rem_euclid(2.0) - 1.0).abs();
        Some((phase, !(1.0..3.0).contains(&t)))
    }

    fn phase(&self, pack: &Pack) -> f64 {
        let duration = pack.clip_duration(&self.clip).unwrap_or(1.0);
        let hold = if pack.clip_loops(&self.clip) {
            0.0
        } else {
            0.35
        };
        (self.seconds.rem_euclid(duration + hold) / duration).min(1.0)
    }

    /// Choosing the seated performance in the gallery runs its own retirement
    /// clock. The session beneath the preview keeps its actual stop deadline.
    fn seated_elapsed(&self, pack: &Pack) -> Option<f64> {
        pack.stopped_still_phase(&self.clip)?;
        let bloom = pack
            .countdown_departure()
            .and_then(|id| pack.clip_duration(id));
        Some(
            self.seconds
                .rem_euclid(crate::motion::STOPPED_TIMEOUT + bloom.unwrap_or(0.0) + 0.35),
        )
    }
}

enum Input {
    Menu,
    Next,
    Down(i32, i32),
    Up,
    Hover(Option<POINT>),
    Quit,
    MenuChoice(usize),
    UpdateBounds,
}
thread_local! { static INPUT:RefCell<Vec<(HWND, Input)>>=const {RefCell::new(Vec::new())}; }
fn queue(hwnd: HWND, i: Input) {
    INPUT.with(|q| q.borrow_mut().push((hwnd, i)))
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_RBUTTONUP | WM_CONTEXTMENU => {
            queue(hwnd, Input::Hover(None));
            queue(hwnd, Input::Menu);
        }
        WM_MOUSEMOVE if wp.0 & 1 == 0 => queue(
            hwnd,
            Input::Hover(Some(POINT {
                x: lp.0 as u16 as i16 as i32,
                y: (lp.0 >> 16) as u16 as i16 as i32,
            })),
        ),
        WM_MOUSELEAVE => queue(hwnd, Input::Hover(None)),
        WM_LBUTTONDBLCLK => queue(hwnd, Input::Next),
        WM_LBUTTONDOWN => {
            queue(hwnd, Input::Hover(None));
            unsafe {
                SetCapture(hwnd);
            }
            queue(
                hwnd,
                Input::Down(
                    (lp.0 as u16 as i16) as i32,
                    ((lp.0 >> 16) as u16 as i16) as i32,
                ),
            );
        }
        WM_LBUTTONUP => {
            let _ = unsafe { ReleaseCapture() };
            queue(hwnd, Input::Up);
        }
        WM_CAPTURECHANGED => queue(hwnd, Input::Up),
        WM_CLOSE => queue(hwnd, Input::Quit),
        WM_COMMAND => queue(hwnd, Input::MenuChoice(wp.0 & 0xffff)),
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE => queue(hwnd, Input::UpdateBounds),
        WM_ERASEBKGND => return LRESULT(1),
        _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
    LRESULT(0)
}

fn submenu(parent: HMENU, name: &str) -> windows::core::Result<HMENU> {
    unsafe {
        let child = CreatePopupMenu()?;
        let label = HSTRING::from(name.replace('&', "&&"));
        if let Err(e) = AppendMenuW(parent, MF_POPUP, child.0 as usize, &label) {
            let _ = DestroyMenu(child);
            return Err(e);
        }
        Ok(child)
    }
}

fn local_tool_menu(
    parent: HMENU,
    pack: &Pack,
    label: &str,
    first: usize,
) -> windows::core::Result<()> {
    let child = submenu(parent, label)?;
    let checked = |index| {
        if pack.local_tool_preference == index {
            MF_CHECKED
        } else {
            MF_STRING
        }
    };
    unsafe {
        AppendMenuW(child, checked(None), first, w!("每次随机"))?;
        for (index, tool) in pack.local_tools().iter().enumerate() {
            let name = HSTRING::from(pack.clip_label(&tool.clip).replace('&', "&&"));
            AppendMenuW(child, checked(Some(index)), first + 1 + index, &name)?;
        }
    }
    Ok(())
}

fn menu(
    hwnd: HWND,
    packs: &[Pack],
    selected: usize,
    preview: Option<&Preview>,
    live: bool,
) -> windows::core::Result<usize> {
    unsafe {
        let menu = CreatePopupMenu()?;
        let result = (|| {
            for (idx, p) in packs.iter().enumerate() {
                let flags = if selected == idx {
                    MF_CHECKED
                } else {
                    MF_UNCHECKED
                };
                let name = HSTRING::from(p.name.replace('&', "&&"));
                AppendMenuW(menu, MF_STRING | flags, PACK_FIRST + idx, &name)?;
            }
            AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null())?;
            let actions = submenu(menu, "预览动作")?;
            AppendMenuW(
                actions,
                if preview.is_none() {
                    MF_CHECKED
                } else {
                    MF_STRING
                },
                AUTO,
                if live {
                    w!("跟随 Codex 会话")
                } else {
                    w!("跟随自动展演")
                },
            )?;
            AppendMenuW(actions, MF_SEPARATOR, 0, PCWSTR::null())?;
            let pack = &packs[selected];
            if pack.local_tools().len() > 1 {
                local_tool_menu(menu, pack, "本地工具动作", LOCAL_TOOL_FIRST)?;
            }
            let mut groups = std::collections::BTreeMap::new();
            for (index, clip) in pack.clip_names().enumerate() {
                let group = pack.clip_group(clip);
                let child = match groups.entry(group) {
                    std::collections::btree_map::Entry::Occupied(entry) => *entry.get(),
                    std::collections::btree_map::Entry::Vacant(entry) => {
                        *entry.insert(submenu(actions, group)?)
                    }
                };
                let checked = preview.is_some_and(|p| p.clip == clip);
                let label = HSTRING::from(pack.clip_label(clip).replace('&', "&&"));
                AppendMenuW(
                    child,
                    if checked { MF_CHECKED } else { MF_STRING },
                    CLIP_FIRST + index,
                    &label,
                )?;
            }
            let commands: &[(usize, &str)] = if live {
                &[
                    (IMPORT, "载入动画包…"),
                    (SELECT_SESSIONS, "选择显示的会话…"),
                    (HIDE_SESSION, "隐藏这个会话"),
                    (EXIT, "退出 eFishient"),
                ]
            } else {
                &[
                    (IMPORT, "载入动画包…"),
                    (REPLAY, "从头播放展演"),
                    (ATTENTION, "模拟等待确认"),
                    (RESUME, "模拟恢复执行"),
                    (EXIT, "退出 Rust 原型"),
                ]
            };
            for &(id, name) in commands {
                AppendMenuW(menu, MF_STRING, id, &HSTRING::from(name))?;
            }
            let mut pt = POINT::default();
            GetCursorPos(&mut pt)?;
            let _ = SetForegroundWindow(hwnd);
            Ok(TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
                pt.x,
                pt.y,
                None,
                hwnd,
                None,
            )
            .0 as usize)
        })();
        let _ = DestroyMenu(menu);
        result
    }
}

fn pick(hwnd: HWND) -> Option<PathBuf> {
    let mut name = [0u16; 32768];
    let filter: Vec<u16> = "动画包清单 (*.json)\0*.json\0\0".encode_utf16().collect();
    let mut dlg = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        lpstrFile: PWSTR(name.as_mut_ptr()),
        nMaxFile: name.len() as u32,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrTitle: w!("载入动画包"),
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    if !unsafe { GetOpenFileNameW(&mut dlg) }.as_bool() {
        return None;
    }
    let end = name.iter().position(|c| *c == 0)?;
    Some(std::ffi::OsString::from_wide(&name[..end]).into())
}

fn work_area() -> windows::core::Result<RECT> {
    let mut r = RECT::default();
    unsafe {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some((&mut r as *mut RECT).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )?;
    }
    Ok(r)
}

fn reduced_motion() -> bool {
    let mut enabled = 1i32;
    unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&mut enabled as *mut i32).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok()
            && enabled == 0
    }
}

struct Window(HWND);

// The tooltip control borrows the nul-terminated title until its window is destroyed.
struct Tooltip {
    window: Window,
    _text: Vec<u16>,
    tool: TTTOOLINFOW,
    visible: bool,
}
impl Tooltip {
    fn for_label(
        owner: HWND,
        instance: HINSTANCE,
        title: &str,
        label: &Label,
    ) -> windows::core::Result<Option<Self>> {
        if !label.truncated {
            return Ok(None);
        }
        unsafe {
            let config = INITCOMMONCONTROLSEX {
                dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
                dwICC: ICC_WIN95_CLASSES,
            };
            if !InitCommonControlsEx(&config).as_bool() {
                return Err(windows::core::Error::from_thread());
            }
            let window = Window(CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_NOACTIVATE,
                TOOLTIPS_CLASSW,
                PCWSTR::null(),
                WS_POPUP | WINDOW_STYLE(TTS_ALWAYSTIP | TTS_NOPREFIX),
                0,
                0,
                0,
                0,
                Some(owner),
                None,
                Some(instance),
                None,
            )?);
            let mut text: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
            let info = TTTOOLINFOW {
                // The V2 prefix works with both the built-in and themed common controls.
                cbSize: std::mem::offset_of!(TTTOOLINFOW, lpReserved) as u32,
                uFlags: TTF_TRACK | TTF_ABSOLUTE | TTF_TRANSPARENT,
                hwnd: owner,
                uId: 1,
                rect: label.bounds,
                lpszText: PWSTR(text.as_mut_ptr()),
                ..Default::default()
            };
            // Common controls only honor custom tooltip colors with theming disabled.
            let _ = SetWindowTheme(window.0, w!(""), w!(""));
            let margin = RECT {
                left: 10,
                top: 7,
                right: 10,
                bottom: 7,
            };
            SendMessageW(
                window.0,
                TTM_SETMARGIN,
                None,
                Some(LPARAM((&margin as *const RECT) as isize)),
            );
            SendMessageW(window.0, TTM_SETTIPBKCOLOR, Some(WPARAM(0x00d6edf8)), None);
            SendMessageW(
                window.0,
                TTM_SETTIPTEXTCOLOR,
                Some(WPARAM(0x00382822)),
                None,
            );
            SendMessageW(
                window.0,
                TTM_SETMAXTIPWIDTH,
                Some(WPARAM(0)),
                Some(LPARAM(226)),
            );
            if SendMessageW(
                window.0,
                TTM_ADDTOOLW,
                Some(WPARAM(0)),
                Some(LPARAM((&info as *const TTTOOLINFOW) as isize)),
            )
            .0 == 0
            {
                return Err(windows::core::Error::new(E_FAIL, "无法注册标题悬停提示"));
            }
            Ok(Some(Self {
                window,
                _text: text,
                tool: info,
                visible: false,
            }))
        }
    }
    fn hover(&mut self, point: Option<POINT>) {
        let rect = self.tool.rect;
        let inside = point.is_some_and(|p| {
            (rect.left..rect.right).contains(&p.x) && (rect.top..rect.bottom).contains(&p.y)
        });
        if inside == self.visible {
            return;
        }
        let hwnd = self.window.0;
        let info = LPARAM((&self.tool as *const TTTOOLINFOW) as isize);
        unsafe {
            SendMessageW(
                hwnd,
                TTM_TRACKACTIVATE,
                Some(WPARAM(inside as usize)),
                Some(info),
            );
            self.visible = inside;
            if inside {
                let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: self.tool.hwnd,
                    ..Default::default()
                });
                let mut origin = POINT::default();
                if ClientToScreen(self.tool.hwnd, &mut origin).as_bool() {
                    self.position(origin);
                }
            }
        }
    }
    fn position(&self, origin: POINT) {
        let mut popup = RECT::default();
        if unsafe { GetWindowRect(self.window.0, &mut popup) }.is_err() {
            return;
        }
        let width = popup.right - popup.left;
        let height = popup.bottom - popup.top;
        let rect = self.tool.rect;
        let mut x = origin.x + (rect.left + rect.right - width) / 2;
        let mut y = origin.y + rect.bottom + 5;
        if let Ok(area) = work_area() {
            x = x.clamp(area.left, (area.right - width).max(area.left));
            y = y.clamp(area.top, (area.bottom - height).max(area.top));
        }
        let pos = u32::from(x as u16) | (u32::from(y as u16) << 16);
        unsafe {
            SendMessageW(
                self.window.0,
                TTM_TRACKPOSITION,
                None,
                Some(LPARAM(pos as isize)),
            )
        };
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

struct Apartment;

// An ordinary 16 ms Win32 message timeout may be rounded to a second
// scheduler tick (~31 ms). Use a private high-resolution timer where available.
struct FrameWait {
    timer: Option<HANDLE>,
    deadline: Option<(Duration, Instant)>,
}
impl FrameWait {
    fn new() -> Self {
        Self {
            timer: unsafe {
                CreateWaitableTimerExW(
                    None,
                    PCWSTR::null(),
                    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                    TIMER_ALL_ACCESS.0,
                )
            }
            .ok(),
            deadline: None,
        }
    }

    fn wait(&mut self, frame_start: Instant, interval: Duration) {
        // Keep the previous deadline on early input, advance it on a normal tick,
        // and start fresh after a long pause or a change to the idle refresh rate.
        // A small scheduler delay then has no effect on subsequent 60 Hz frames.
        let deadline = match self.deadline {
            Some((period, due)) if period == interval && frame_start < due => due,
            Some((period, due)) if period == interval && frame_start - due < interval => {
                due + interval
            }
            _ => frame_start + interval,
        };
        self.deadline = Some((interval, deadline));
        let rest = deadline.saturating_duration_since(Instant::now());
        if rest.is_zero() {
            return;
        }
        unsafe {
            if let Some(timer) = self.timer {
                let due = -((rest.as_nanos() / 100).max(1) as i64);
                if SetWaitableTimer(timer, &due, 0, None, None, false).is_ok() {
                    MsgWaitForMultipleObjectsEx(
                        Some(&[timer]),
                        INFINITE,
                        QS_ALLINPUT,
                        MWMO_INPUTAVAILABLE,
                    );
                    return;
                }
            }
            MsgWaitForMultipleObjectsEx(
                None,
                rest.as_millis() as u32,
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            );
        }
    }
}
impl Drop for FrameWait {
    fn drop(&mut self) {
        if let Some(handle) = self.timer {
            let _ = unsafe { CloseHandle(handle) };
        }
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

fn layer_style(hwnd: HWND) -> windows::core::Result<()> {
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        SetWindowLongPtrW(
            hwnd,
            GWL_EXSTYLE,
            ((ex & !WS_EX_NOREDIRECTIONBITMAP.0) | WS_EX_LAYERED.0) as isize,
        );
        SetWindowRgn(hwnd, None, false);
        SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER | SWP_FRAMECHANGED,
        )
    }
}

fn win<T>(r: windows::core::Result<T>) -> Result<T, String> {
    r.map_err(|e| e.to_string())
}

pub fn run(
    mut packs: Vec<Pack>,
    mut scenario: Scenario,
    options: NativeOptions,
) -> Result<(), String> {
    if packs.is_empty() {
        return Err("至少需要一个动画包".to_owned());
    }
    let mut trace = options
        .trace
        .map(File::create)
        .transpose()
        .map_err(|e| e.to_string())?;
    let platform = Platform::init()?;
    let mut bounds = win(work_area())?;
    let mut reduce = reduced_motion();
    let mut avatar = Avatar::new(&platform, &scenario.title, bounds, &mut trace)?;
    let hwnd = avatar.hwnd();
    let mut motion = Motion::for_session(&scenario.session);
    let mut selected = 0;
    let mut drag = None;
    let mut last_record = None;
    let mut last_sample = 0u128;
    let mut frame_wait = FrameWait::new();
    let mut pending_pack = None;
    let mut cycle_start_pack = 0;
    let mut preview: Option<Preview> = None;
    let started = Instant::now();
    let mut last = started;
    let mut held = false;
    let winerr = |message: String| unsafe {
        let _ = MessageBoxW(
            Some(hwnd),
            &HSTRING::from(message),
            w!("动画包"),
            MB_OK | MB_ICONERROR,
        );
    };
    loop {
        let mut msg = MSG::default();
        while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
            if msg.message == WM_QUIT {
                return Ok(());
            }
            unsafe {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        let now = Instant::now();
        let mut dt = (now - last).as_secs_f64();
        last = now;
        let elapsed = started.elapsed().as_millis();
        if options
            .exit_after_ms
            .is_some_and(|end| elapsed >= end as u128)
        {
            return Ok(());
        }
        for (_, input) in INPUT.with(|q| std::mem::take(&mut *q.borrow_mut())) {
            let command = match input {
                Input::Hover(point) => {
                    avatar.hover(point);
                    continue;
                }
                Input::Down(x, y) => {
                    drag = Some((x, y));
                    continue;
                }
                Input::Up => {
                    drag = None;
                    continue;
                }
                Input::Quit => return Ok(()),
                Input::UpdateBounds => {
                    bounds = win(work_area())?;
                    reduce = reduced_motion();
                    continue;
                }
                Input::Next => PACK_FIRST + (selected + 1) % packs.len(),
                Input::MenuChoice(id) => id,
                Input::Menu => {
                    let choice = win(menu(hwnd, &packs, selected, preview.as_ref(), false))?;
                    last = Instant::now();
                    dt = 0.0;
                    choice
                }
            };
            match command {
                EXIT => return Ok(()),
                REPLAY => {
                    scenario.reset();
                    motion = Motion::for_session(&scenario.session);
                    selected = cycle_start_pack;
                    pending_pack = None;
                    held = false;
                    preview = None;
                    avatar.invalidate();
                }
                AUTO => preview = None,
                id if (LOCAL_TOOL_FIRST
                    ..=LOCAL_TOOL_FIRST + packs[selected].local_tools().len())
                    .contains(&id) =>
                {
                    packs[selected].local_tool_preference = (id - LOCAL_TOOL_FIRST).checked_sub(1);
                    preview = None;
                }
                ATTENTION => {
                    preview = None;
                    motion.apply(&Action::Attention);
                    held = true;
                }
                RESUME => {
                    preview = None;
                    motion.apply(&Action::Resume);
                    held = false;
                }
                IMPORT => {
                    if motion.departing() {
                        continue;
                    }
                    if let Some(path) = pick(hwnd) {
                        let imported = Pack::load(&path).map(|pack| {
                            let i = packs
                                .iter()
                                .position(|p| p.id == pack.id)
                                .unwrap_or(packs.len());
                            if i == packs.len() {
                                packs.push(pack)
                            } else {
                                packs[i] = pack
                            }
                            i
                        });
                        match imported {
                            Ok(i) => {
                                selected = i;
                                cycle_start_pack = i;
                                pending_pack = None;
                                preview = None;
                                avatar.invalidate();
                            }
                            Err(e) => winerr(e),
                        }
                    }
                    last = Instant::now();
                    dt = 0.0;
                }
                i if i >= CLIP_FIRST && !motion.departing() => {
                    if let Some(clip) = packs[selected].clip_names().nth(i - CLIP_FIRST)
                        && (!matches!(
                            motion.slot(),
                            "attention" | crate::motion::TOOL_LOCAL_ATTENTION
                        ) || packs[selected].roll_distance(clip).is_none())
                    {
                        preview = Some(Preview::new(&packs[selected], clip));
                    }
                }
                i if i >= PACK_FIRST && i - PACK_FIRST < packs.len() => {
                    cycle_start_pack = i - PACK_FIRST;
                    preview = None;
                    if motion.departing() {
                        pending_pack = Some(i - PACK_FIRST)
                    } else {
                        selected = i - PACK_FIRST;
                        pending_pack = None;
                    }
                }
                _ => {}
            }
        }
        if scenario.finished() && !held && preview.is_none() {
            scenario.reset();
            motion.restart_at_current_position();
            selected = pending_pack.take().unwrap_or(cycle_start_pack);
        }
        motion.set_walk_span(walk_span(bounds));
        packs[selected].sync_local_preference(&mut motion);
        if let Some(preview) = &mut preview {
            preview.advance(
                &mut motion,
                &packs[selected],
                dt,
                walk_span(bounds),
                drag.is_some(),
            );
        } else if held {
            motion.advance(dt, |m| desktop_clock(&packs[selected], m));
        } else {
            scenario.advance(
                dt,
                &mut motion,
                &mut selected,
                packs.len(),
                drag.is_none(),
                |idx, m| desktop_clock(&packs[idx], m),
            );
        }
        // A stopped session can resume within the same replay, including mid-bloom.
        if !motion.departing()
            && let Some(index) = pending_pack.take()
        {
            selected = index;
        }
        let avatar::Presented {
            at,
            visual,
            stopped_remaining,
        } = avatar.render(
            &mut motion,
            Scene {
                packs: &packs,
                selected,
                preview: preview.as_ref(),
                bounds,
                reduce,
                drag,
            },
            &mut trace,
        )?;
        let current = &packs[selected];
        let (x, y) = motion.position();
        let shown = avatar.shown;
        if let Some(f) = &mut trace {
            let record = (motion.slot(), selected, shown);
            if last_record != Some(record) || elapsed - last_sample >= 12 {
                let event = match last_record {
                    None => "start",
                    Some(previous) if previous.1 != selected => "switch_pack",
                    Some(previous) if previous.0 != motion.slot() => "state",
                    _ => "frame",
                };
                writeln!(f,"{}",json!({"event":event,"ms":elapsed,"scenario_ms":(1000.0*scenario.elapsed_seconds()).round(),
                    "session":scenario.session,"title":scenario.title,"slot":motion.slot(),"phase":motion.phase(),"pack":current.id,"x":x,"y":y,
                    "clip":visual.map(|v|v.0),"clip_phase":visual.map(|v|v.1),"preview":preview.is_some(),"stopped_remaining":stopped_remaining,
                    "screen_x":at.x,"screen_y":at.y,"w":WIDTH,"h":HEIGHT,"right":motion.facing_right(),"visible":shown,
                    "hwnd":hwnd.0 as usize,"renderer":avatar.renderer()})).map_err(|e|e.to_string())?;
                last_record = Some(record);
                last_sample = elapsed;
            }
        }
        // Wake early on input; account for drawing/presentation time in the frame budget.
        frame_wait.wait(now, Duration::from_secs_f64(1.0 / 60.0));
    }
}
