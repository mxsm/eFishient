//! Opt-in since this test displays a real topmost window for one complete demonstration.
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
    Foundation::{HWND, RECT},
    UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext},
    UI::WindowsAndMessaging::{
        GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible,
    },
};

#[derive(Debug, Deserialize)]
struct Frame {
    event: String,
    scenario_ms: f64,
    session: String,
    slot: String,
    phase: f64,
    pack: String,
    x: f64,
    y: f64,
    screen_x: i32,
    screen_y: i32,
    right: bool,
    visible: bool,
    hwnd: usize,
    renderer: String,
}

struct Show(Child);

impl Drop for Show {
    fn drop(&mut self) {
        // Only our child is ever stopped, including after an assertion fails.
        if self.0.try_wait().ok().flatten().is_none() {
            let _ = self.0.kill();
        }
        let _ = self.0.wait();
    }
}

/// While the file is being written, an unterminated last row may still be incomplete.
fn frames(file: &Path) -> Vec<Frame> {
    let text = fs::read_to_string(file).unwrap_or_default();
    text.split_inclusive('\n')
        .filter(|s| s.ends_with('\n'))
        .filter_map(|line| {
            let entry: serde_json::Value = serde_json::from_str(line).unwrap();
            entry.get("session")?;
            Some(serde_json::from_value(entry).unwrap())
        })
        .collect()
}

#[test]
#[ignore = "shows the native desktop window for 21 seconds"]
fn native_switch_approval_resume_and_completion() {
    let project = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let assets = project.join("../assets");
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "efishient-replay-{}-{stamp}.jsonl",
        std::process::id()
    ));
    let mut demo = Show(
        Command::new(env!("CARGO_BIN_EXE_efishient"))
            .arg("--pack")
            .arg(assets.join("samples/walklight.json"))
            .arg("--pack")
            .arg(assets.join("packs/brasswing.json"))
            .arg("--scenario")
            .arg(project.join("scenarios/demo.json"))
            .arg("--trace")
            .arg(&path)
            .args(["--exit-after-ms", "21300"])
            .spawn()
            .unwrap(),
    );
    let pid = demo.0.id();
    let started = Instant::now();
    let mut checked_window = false;
    loop {
        if let Some(status) = demo.0.try_wait().unwrap() {
            assert!(
                status.success(),
                "desktop exited {status}; trace at {path:?}"
            );
            break;
        }
        assert!(
            started.elapsed() < Duration::from_secs(45),
            "desktop timed out; trace at {path:?}"
        );
        if !checked_window {
            let trace = frames(&path);
            // The approval pose is stationary. Its screen rectangle can be sampled
            // from Win32 without a race against the roaming position or moving the mouse.
            if let Some(sample) = trace
                .last()
                .filter(|f| f.slot == "attention" && (8200.0..10300.0).contains(&f.scenario_ms))
            {
                let hwnd = HWND(sample.hwnd as *mut _);
                let mut owner = 0;
                let mut rect = RECT::default();
                let mut text = [0; 256];
                unsafe {
                    GetWindowThreadProcessId(hwnd, Some(&mut owner));
                    assert_eq!(owner, pid);
                    assert!(IsWindowVisible(hwnd).as_bool());
                    // Compare actual screen pixels, including on 150% display scaling.
                    let previous =
                        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
                    let queried = GetWindowRect(hwnd, &mut rect);
                    SetThreadDpiAwarenessContext(previous);
                    queried.unwrap();
                    assert_eq!((rect.left, rect.top), (sample.screen_x, sample.screen_y));
                    assert!(rect.right > rect.left && rect.bottom > rect.top);
                    let count = GetWindowTextW(hwnd, &mut text) as usize;
                    assert_eq!(
                        String::from_utf16_lossy(&text[..count]),
                        "整理构建结果 · eFishient 演示"
                    );
                }
                checked_window = true;
            }
        }
        thread::sleep(Duration::from_millis(100));
    }
    let samples = frames(&path);
    assert!(
        checked_window,
        "never observed an actual approval window; trace at {path:?}"
    );
    assert!(
        samples.len() > 40,
        "too few displayed samples; trace at {path:?}"
    );
    let first = samples.first().unwrap();
    assert!(
        samples
            .iter()
            .all(|s| s.session == "efishient-demo-01" && s.hwnd == first.hwnd && s.visible)
    );
    assert!(samples.iter().all(|s| matches!(
        s.renderer.as_str(),
        "d3d11-directcomposition" | "layered-cpu"
    )));
    let swap_at = samples
        .iter()
        .position(|f| f.event == "switch_pack")
        .expect("missing pack change");
    let previous = &samples[swap_at - 1];
    let swap = &samples[swap_at];
    assert_eq!((&*previous.pack, &*swap.pack), ("walklight", "brasswing"));
    assert_eq!((&*previous.slot, &*swap.slot), ("tool.local", "tool.local"));
    assert_eq!(previous.right, swap.right);
    let dt = (swap.scenario_ms - previous.scenario_ms) / 1000.0;
    assert!((0.0..0.5).contains(&dt));
    // The two fixture clips each run for 1.5s. Wrapping across the last frame
    // is continuous too. Trace times are quantized to milliseconds.
    let error = (swap.phase - previous.phase - dt / 1.5 + 0.5).rem_euclid(1.0) - 0.5;
    assert!(
        error.abs() < 0.003,
        "phase reset on swap; {previous:?} → {swap:?}"
    );
    assert!((swap.x - previous.x).abs() <= 0.06 * dt + 0.001);
    assert!((swap.y - previous.y).abs() <= 0.06 * dt + 0.001);
    assert!(
        swap.screen_x != first.screen_x && swap.screen_y != first.screen_y,
        "expected diagonal movement"
    );

    let red = samples
        .iter()
        .position(|f| f.slot == "attention")
        .expect("missing approval");
    assert!(red > swap_at && (7999.0..8500.0).contains(&samples[red].scenario_ms));
    assert!(
        samples[red..]
            .iter()
            .take_while(|s| s.scenario_ms < 11000.0)
            .all(|s| {
                s.slot == "attention"
                    && s.screen_x == samples[red].screen_x
                    && s.screen_y == samples[red].screen_y
            })
    );
    let resumed = samples[red..]
        .iter()
        .position(|f| f.slot != "attention")
        .unwrap()
        + red;
    assert_eq!(samples[resumed].slot, "tool.local");
    assert!((10999.0..11500.0).contains(&samples[resumed].scenario_ms));
    let net = samples
        .iter()
        .position(|f| f.slot == "tool.network")
        .expect("missing short network tool");
    let wait = samples[net..]
        .iter()
        .find(|f| f.slot == "waiting")
        .expect("never settled to waiting");
    assert!(
        (17999.0..18500.0).contains(&wait.scenario_ms),
        "120ms call must finish its 1.5s cycle"
    );
    let stopped = samples
        .iter()
        .find(|f| f.slot == "stopped")
        .expect("missing completion");
    assert!((20099.0..20600.0).contains(&stopped.scenario_ms));
    eprintln!(
        "{} frames; {}; switch @{}ms, approval @{}ms, resume @{}ms, completion @{}ms",
        samples.len(),
        swap.renderer,
        swap.scenario_ms,
        samples[red].scenario_ms,
        samples[resumed].scenario_ms,
        stopped.scenario_ms
    );
    fs::remove_file(path).unwrap();
}
