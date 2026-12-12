//! Interactive desktop test, addressing only the HWND created by this test.
#![cfg(windows)]

use serde::Deserialize;
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Child, Command},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use windows::Win32::{
    Foundation::{HWND, LPARAM, RECT, WPARAM},
    UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext},
    UI::WindowsAndMessaging::{
        GetWindowRect, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, SPI_GETWORKAREA,
        SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW, WM_CLOSE, WM_COMMAND,
    },
};

#[derive(Deserialize)]
struct Sample {
    ms: u64,
    hwnd: usize,
    clip: Option<String>,
    clip_phase: Option<f64>,
    preview: bool,
    screen_x: i32,
    screen_y: i32,
    right: bool,
    slot: String,
    session: String,
    visible: bool,
    renderer: String,
}

struct Exhibition {
    child: Child,
    trace: PathBuf,
}

impl Exhibition {
    fn start(scenario: &str, exit_after_ms: u64) -> Self {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let trace = std::env::temp_dir().join(format!(
            "efishient-native-library-{}-{nonce}.jsonl",
            std::process::id()
        ));
        let child = Command::new(env!("CARGO_BIN_EXE_efishient"))
            .args(["--pack", WALKLIGHT_PACK, "--scenario"])
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join(scenario))
            .arg("--trace")
            .arg(&trace)
            .arg("--exit-after-ms")
            .arg(exit_after_ms.to_string())
            .spawn()
            .unwrap();
        Self { child, trace }
    }

    #[track_caller]
    fn next(&mut self, test: impl Fn(&Sample) -> bool) -> Sample {
        let start = Instant::now();
        let mut checked = 0;
        loop {
            let text = fs::read_to_string(&self.trace).unwrap_or_default();
            if let Some(end) = text.rfind('\n') {
                for line in text[checked..=end].lines().rev() {
                    // Startup diagnostics are not displayed frames.
                    if let Ok(sample) = serde_json::from_str::<Sample>(line)
                        && test(&sample)
                    {
                        return sample;
                    }
                }
                checked = end + 1;
            }
            if let Some(exit) = self.child.try_wait().unwrap() {
                panic!("desktop exited {exit} before requested clip appeared");
            }
            assert!(
                start.elapsed() < Duration::from_secs(45),
                "no matching sample in {:?}",
                self.trace
            );
            thread::sleep(Duration::from_millis(12));
        }
    }

    fn post(&self, hwnd: HWND, message: u32, command: usize) {
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            assert_eq!(pid, self.child.id());
            PostMessageW(Some(hwnd), message, WPARAM(command), LPARAM(0)).unwrap();
        }
    }
}

impl Drop for Exhibition {
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
        }
        let _ = self.child.wait();
        let _ = fs::remove_file(&self.trace);
    }
}

const WALKLIGHT_PACK: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../assets/packs/walklight/pack.json"
);
const FIRST_CLIP_COMMAND: usize = 16000;
const FOLLOW_COMMAND: usize = 6;

fn clip_names() -> Vec<String> {
    let manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(WALKLIGHT_PACK).unwrap()).unwrap();
    let mut names = manifest["clips"]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect::<Vec<_>>();
    names.sort();
    names
}

#[test]
#[ignore = "displays the full animation library in a real Windows overlay"]
fn picks_every_clip_in_native_window_and_approval_interrupts_preview() {
    let names = clip_names();
    assert_eq!(
        names.len(),
        39,
        "update the coverage count when adding original performances"
    );
    let mut demo = Exhibition::start("scenarios/showcase.json", 30000);
    let first = demo.next(|s| s.visible && !s.preview);
    assert_eq!(first.session, "walklight-animation-tour");
    let hwnd = HWND(first.hwnd as *mut _);
    assert!(unsafe { IsWindowVisible(hwnd) }.as_bool());
    let mut last = first.ms;
    for (index, name) in names.iter().enumerate() {
        demo.post(hwnd, WM_COMMAND, FIRST_CLIP_COMMAND + index);
        let matching = |s: &Sample| {
            s.hwnd == first.hwnd && s.preview && s.visible && s.clip.as_ref() == Some(name)
        };
        let start = demo.next(|s| s.ms > last && matching(s));
        let later =
            demo.next(|s| s.ms > start.ms && matching(s) && s.clip_phase != start.clip_phase);
        last = later.ms;
    }
    demo.post(hwnd, WM_COMMAND, FOLLOW_COMMAND);
    let auto = demo.next(|s| s.ms > last && !s.preview && s.visible);
    assert_eq!(auto.session, first.session);
    let tool = names
        .iter()
        .position(|s| s.as_str() == "bellows_tool")
        .unwrap();
    demo.post(hwnd, WM_COMMAND, FIRST_CLIP_COMMAND + tool);
    let bellows =
        demo.next(|s| s.ms > auto.ms && s.preview && s.clip.as_deref() == Some("bellows_tool"));
    demo.post(hwnd, WM_COMMAND, 3); // explicit approval takes priority
    let alert = demo.next(|s| {
        s.ms > bellows.ms
            && !s.preview
            && s.slot == "attention"
            && s.clip.as_deref() == Some("attention")
    });
    demo.post(hwnd, WM_COMMAND, 4); // resume
    let resumed = demo.next(|s| s.ms > alert.ms && !s.preview && s.slot != "attention");
    assert!(resumed.visible);
    assert_eq!(resumed.hwnd, first.hwnd);
    // Replay the showcase to switch performances while the same local call runs.
    // Gallery previews use separate commands and do not exercise this path.
    demo.post(hwnd, WM_COMMAND, 1);
    last = resumed.ms;
    for (command, expected) in [
        (33, "local_tool"),
        (34, "bellows_tool"),
        (35, "ore_shovel_tool"),
        (33, "local_tool"),
    ] {
        demo.post(hwnd, WM_COMMAND, command);
        let active = demo.next(|s| {
            s.ms > last
                && !s.preview
                && s.slot == "tool.local"
                && s.clip.as_deref() == Some(expected)
        });
        assert_eq!(active.hwnd, first.hwnd);
        last = active.ms;
    }
    demo.post(hwnd, WM_CLOSE, 0);
    assert!(demo.child.wait().unwrap().success());
    eprintln!(
        "{} native clip previews advanced, returned to automatic playback, then interrupted bellows_tool for approval on {}.",
        names.len(),
        alert.renderer
    );
}

/// Read physical screen pixels even when the desktop is scaled above 100%.
fn window_and_work_area(hwnd: HWND) -> (RECT, RECT) {
    let mut rect = RECT::default();
    let mut area = RECT::default();
    unsafe {
        let previous = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let window_result = GetWindowRect(hwnd, &mut rect);
        let area_result = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some((&mut area as *mut RECT).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        SetThreadDpiAwarenessContext(previous);
        window_result.unwrap();
        area_result.unwrap();
    }
    (rect, area)
}

#[test]
#[ignore = "rides the preview to the edge of the Windows work area"]
fn cruise_menu_rides_from_waiting_turns_at_the_edge_and_returns_to_follow() {
    const RIDE: &str = "ride_tomahawk";
    const TURN: &str = "turn_ride_tomahawk";
    let mut demo = Exhibition::start("tests/support/waiting.json", 90000);
    let waiting = demo.next(|s| s.visible && !s.preview && s.slot == "waiting");
    let hwnd = HWND(waiting.hwnd as *mut _);
    let (start, area) = window_and_work_area(hwnd);
    let edge_x = if waiting.right {
        area.right - (start.right - start.left)
    } else {
        area.left
    };
    let direction = if waiting.right { 1 } else { -1 };
    let index = clip_names().iter().position(|name| name == RIDE).unwrap();
    demo.post(hwnd, WM_COMMAND, FIRST_CLIP_COMMAND + index);
    let riding = |s: &Sample, clip| {
        s.hwnd == waiting.hwnd
            && s.visible
            && s.preview
            && s.slot == "waiting"
            && s.clip.as_deref() == Some(clip)
    };
    let outbound = demo.next(|s| {
        riding(s, RIDE) && s.right == waiting.right && (s.screen_x - start.left) * direction >= 24
    });
    assert!((window_and_work_area(hwnd).0.left - start.left) * direction >= 24);

    let entry = demo.next(|s| s.ms > outbound.ms && riding(s, TURN) && s.right == waiting.right);
    let pivot = demo.next(|s| {
        s.ms > entry.ms
            && riding(s, TURN)
            && s.right != waiting.right
            && (s.screen_x - edge_x).abs() <= 2
    });
    let inward = demo.next(|s| {
        s.ms > pivot.ms
            && riding(s, RIDE)
            && s.right != waiting.right
            && (edge_x - s.screen_x) * direction >= 24
    });
    assert!((edge_x - window_and_work_area(hwnd).0.left) * direction >= 24);
    assert!(
        (inward.screen_y - pivot.screen_y).abs() >= 8,
        "the bike should leave the hairpin on the return lane"
    );

    demo.post(hwnd, WM_COMMAND, FOLLOW_COMMAND);
    let follow = demo.next(|s| s.ms > inward.ms && s.visible && !s.preview);
    assert_eq!(follow.session, waiting.session);
    assert_eq!(follow.slot, "waiting");
    assert_eq!(follow.right, inward.right);
    let last_ride = demo.next(|s| s.ms < follow.ms && riding(s, RIDE));
    assert!((follow.screen_x - last_ride.screen_x).abs() <= 3);
    let parked = demo.next(|s| s.ms >= follow.ms + 100 && s.visible && !s.preview);
    assert_eq!(parked.screen_x, follow.screen_x);
    assert_eq!(window_and_work_area(hwnd).0.left, follow.screen_x);
    demo.post(hwnd, WM_CLOSE, 0);
    assert!(demo.child.wait().unwrap().success());
}
