//! Interactive desktop test, addressing only the HWND created by this test.
#![cfg(windows)]

use serde::Deserialize;
use std::{
    fs,
    path::PathBuf,
    process::{Child, Command},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    UI::WindowsAndMessaging::{
        GetWindowThreadProcessId, IsWindowVisible, PostMessageW, WM_CLOSE, WM_COMMAND,
    },
};

#[derive(Deserialize)]
struct Sample {
    ms: u64,
    hwnd: usize,
    clip: Option<String>,
    clip_phase: Option<f64>,
    preview: bool,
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
    fn next(&mut self, test: impl Fn(&Sample) -> bool) -> Sample {
        let start = Instant::now();
        loop {
            let text = fs::read_to_string(&self.trace).unwrap_or_default();
            for line in text
                .split_inclusive('\n')
                .rev()
                .filter(|line| line.ends_with('\n'))
            {
                // Startup diagnostics and incomplete rows are not displayed frames.
                if let Ok(sample) = serde_json::from_str::<Sample>(line)
                    && test(&sample)
                {
                    return sample;
                }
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

#[test]
#[ignore = "displays the full animation library in a real Windows overlay"]
fn picks_every_clip_in_native_window_and_approval_interrupts_preview() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let pack = root.join("../assets/packs/walklight/pack.json");
    let manifest: serde_json::Value = serde_json::from_slice(&fs::read(&pack).unwrap()).unwrap();
    let mut names = manifest["clips"]
        .as_object()
        .unwrap()
        .keys()
        .collect::<Vec<_>>();
    names.sort();
    assert_eq!(
        names.len(),
        36,
        "update the coverage count when adding original performances"
    );
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let trace = std::env::temp_dir().join(format!(
        "efishient-native-library-{}-{nonce}.jsonl",
        std::process::id()
    ));
    let child = Command::new(env!("CARGO_BIN_EXE_efishient"))
        .arg("--pack")
        .arg(pack)
        .arg("--scenario")
        .arg(root.join("scenarios/showcase.json"))
        .arg("--trace")
        .arg(&trace)
        .args(["--exit-after-ms", "30000"])
        .spawn()
        .unwrap();
    let mut demo = Exhibition { child, trace };
    let first = demo.next(|s| s.visible && !s.preview);
    assert_eq!(first.session, "walklight-animation-tour");
    let hwnd = HWND(first.hwnd as *mut _);
    assert!(unsafe { IsWindowVisible(hwnd) }.as_bool());
    let mut last = first.ms;
    for (index, name) in names.iter().enumerate() {
        demo.post(hwnd, WM_COMMAND, 16000 + index);
        let matching = |s: &Sample| {
            s.hwnd == first.hwnd && s.preview && s.visible && s.clip.as_ref() == Some(name)
        };
        let start = demo.next(|s| s.ms > last && matching(s));
        let later =
            demo.next(|s| s.ms > start.ms && matching(s) && s.clip_phase != start.clip_phase);
        last = later.ms;
    }
    demo.post(hwnd, WM_COMMAND, 6); // return to session playback
    let auto = demo.next(|s| s.ms > last && !s.preview && s.visible);
    assert_eq!(auto.session, first.session);
    let tool = names
        .iter()
        .position(|s| s.as_str() == "bellows_tool")
        .unwrap();
    demo.post(hwnd, WM_COMMAND, 16000 + tool);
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
    for (command, expected) in [(33, "local_tool"), (34, "bellows_tool"), (33, "local_tool")] {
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
