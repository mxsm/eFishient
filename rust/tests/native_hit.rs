//! Opt-in Windows integration test. The witness window lives in this process.
//! The actual desktop EXE lives in another process on the same private desktop.
#![cfg(windows)]

use std::mem::size_of;
use std::path::Path;
use std::time::{Duration, Instant};
use std::{fs, thread};
use windows::Win32::Foundation::*;
use windows::Win32::System::StationsAndDesktops::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, PWSTR, w};

struct Desktop {
    test: HDESK,
    previous: HDESK,
}

impl Desktop {
    fn open(name: &HSTRING) -> windows::core::Result<Self> {
        unsafe {
            let previous = GetThreadDesktop(GetCurrentThreadId())?;
            let test = CreateDesktopW(
                name,
                PCWSTR::null(),
                None,
                DESKTOP_CONTROL_FLAGS(0),
                DESKTOP_CREATEWINDOW.0
                    | DESKTOP_READOBJECTS.0
                    | DESKTOP_WRITEOBJECTS.0
                    | DESKTOP_ENUMERATE.0,
                None,
            )?;
            let desktop = Self { test, previous };
            SetThreadDesktop(test)?;
            Ok(desktop)
        }
    }
}
impl Drop for Desktop {
    fn drop(&mut self) {
        unsafe {
            let _ = SetThreadDesktop(self.previous);
            let _ = CloseDesktop(self.test);
        }
    }
}

struct Witness(HWND);
impl Witness {
    fn open() -> windows::core::Result<Self> {
        unsafe {
            // BUTTON responds to hit testing. STATIC text controls are skipped by WindowFromPoint.
            Ok(Self(CreateWindowExW(
                WS_EX_TOOLWINDOW,
                w!("BUTTON"),
                w!("hit witness"),
                WS_POPUP | WS_VISIBLE,
                GetSystemMetrics(SM_XVIRTUALSCREEN),
                GetSystemMetrics(SM_YVIRTUALSCREEN),
                GetSystemMetrics(SM_CXVIRTUALSCREEN),
                GetSystemMetrics(SM_CYVIRTUALSCREEN),
                None,
                None,
                None,
                None,
            )?))
        }
    }
}
impl Drop for Witness {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

struct Child(PROCESS_INFORMATION);
impl Child {
    fn on_desktop(
        name: &str,
        pack: &Path,
        scenario: &Path,
        trace: &Path,
    ) -> windows::core::Result<Self> {
        let exe = env!("CARGO_BIN_EXE_efishient");
        // Windows filenames cannot contain quotes, and all four args here are files.
        let mut args: Vec<u16> = format!(
            "\"{exe}\" --pack \"{}\" --scenario \"{}\" --trace \"{}\" --exit-after-ms 20000",
            pack.display(),
            scenario.display(),
            trace.display()
        )
        .encode_utf16()
        .chain([0])
        .collect();
        let mut desktop: Vec<u16> = name.encode_utf16().chain([0]).collect();
        let info = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            lpDesktop: PWSTR(desktop.as_mut_ptr()),
            ..Default::default()
        };
        let mut process = PROCESS_INFORMATION::default();
        unsafe {
            CreateProcessW(
                &HSTRING::from(exe),
                Some(PWSTR(args.as_mut_ptr())),
                None,
                None,
                false,
                PROCESS_CREATION_FLAGS(0),
                None,
                PCWSTR::null(),
                &info,
                &mut process,
            )?;
            let _ = CloseHandle(process.hThread);
        }
        Ok(Self(process))
    }
}
impl Drop for Child {
    fn drop(&mut self) {
        unsafe {
            if let Ok(hwnd) = FindWindowW(w!("eFishient.Pet"), PCWSTR::null())
                && window_pid(hwnd) == self.0.dwProcessId
            {
                let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            if WaitForSingleObject(self.0.hProcess, 2000) == WAIT_TIMEOUT {
                // Only the child created by this test is eligible for cleanup.
                let _ = TerminateProcess(self.0.hProcess, 2);
                let _ = WaitForSingleObject(self.0.hProcess, 1000);
            }
            let _ = CloseHandle(self.0.hProcess);
        }
    }
}

fn window_pid(window: HWND) -> u32 {
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(window, Some(&mut pid));
    }
    pid
}

fn probe(name: &str, scenario: &Path, trace: &Path) -> Result<(), Box<dyn std::error::Error>> {
    // The test thread creates no user windows until it has moved to the private desktop.
    unsafe {
        let _ = SetProcessDPIAware();
    }
    let _desktop = Desktop::open(&HSTRING::from(name))?;
    let witness = Witness::open()?;
    let pack = Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets/packs/walklight/pack.json");
    let child = Child::on_desktop(name, &pack, scenario, trace)?;
    let start = Instant::now();
    let mut last = String::from("waiting for the pet window");
    while start.elapsed() < Duration::from_secs(60) {
        unsafe {
            let mut event = MSG::default();
            while PeekMessageW(&mut event, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&event);
                DispatchMessageW(&event);
            }
            if WaitForSingleObject(child.0.hProcess, 0) == WAIT_OBJECT_0 {
                let mut exit = 0;
                GetExitCodeProcess(child.0.hProcess, &mut exit)?;
                return Err(format!("desktop exited {exit}: {last}").into());
            }
            if let Ok(pet) = FindWindowW(w!("eFishient.Pet"), PCWSTR::null()) {
                if window_pid(pet) != child.0.dwProcessId {
                    return Err("wrong pet process".into());
                }
                let mut r = RECT::default();
                GetWindowRect(pet, &mut r)?;
                let hit = |x, y| {
                    WindowFromPoint(POINT {
                        x: r.left + x,
                        y: r.top + y,
                    })
                };
                // The open brass loop passes clicks through, even within the plaque's bounds.
                let middle = (r.right - r.left) / 2;
                let torso = (r.bottom - r.top) * 3 / 5;
                let (corner, margin, loop_hole, title, body) = (
                    hit(1, 1),
                    hit(6, torso),
                    hit(middle, 7),
                    hit(middle, 25),
                    hit(middle, torso),
                );
                last = format!(
                    "origin=({},{}), witness={:?}/{}, pet={:?}/{}, corner={corner:?}, margin={margin:?}, loop_hole={loop_hole:?}, title={title:?}, body={body:?}",
                    r.left,
                    r.top,
                    witness.0,
                    window_pid(witness.0),
                    pet,
                    child.0.dwProcessId
                );
                if [corner, margin, loop_hole] == [witness.0; 3] && pet == title && pet == body {
                    assert_ne!(window_pid(corner), window_pid(body));
                    println!("{last}");
                    return Ok(());
                }
            }
        }
        thread::sleep(Duration::from_millis(35));
    }
    Err(format!("cross-process hit test timed out: {last}").into())
}

#[test]
#[ignore = "creates a private Windows desktop and starts the actual GUI"]
fn transparent_pixels_hit_another_process() {
    let name = format!("eFishient-Hit-{}", std::process::id());
    let scenario = std::env::temp_dir().join(format!("{name}.json"));
    let trace = std::env::temp_dir().join(format!("{name}.jsonl"));
    fs::write(&scenario, r#"{"session":"hit-probe","title":"Hit test","duration_ms":30000,"events":[{"at_ms":0,"event":"begin"},{"at_ms":0,"event":"wait"}]}"#).unwrap();
    let result = probe(&name, &scenario, &trace);
    if let Ok(log) = fs::read_to_string(&trace)
        && let Some(line) = log.lines().next()
    {
        println!("Renderer trace: {line}");
    }
    let _ = fs::remove_file(&scenario);
    let _ = fs::remove_file(&trace);
    result.unwrap();
}
