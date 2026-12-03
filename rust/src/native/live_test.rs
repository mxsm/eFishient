//! Opt-in native integration. This thread and all HWNDs use a private desktop.
//! The input is an in-memory fixture; no receiver, observer, tray or preferences are opened.
use super::*;
use crate::live_feed::Session;
use std::{fs, path::Path};
use windows::Win32::System::StationsAndDesktops::*;
use windows::Win32::System::Threading::GetCurrentThreadId;

struct PrivateDesktop {
    previous: HDESK,
    current: HDESK,
}

impl PrivateDesktop {
    fn new() -> windows::core::Result<Self> {
        unsafe {
            let previous = GetThreadDesktop(GetCurrentThreadId())?;
            let current = CreateDesktopW(
                &HSTRING::from(format!("eFishient-Live-Test-{}", std::process::id())),
                PCWSTR::null(),
                None,
                DESKTOP_CONTROL_FLAGS(0),
                DESKTOP_CREATEWINDOW.0
                    | DESKTOP_READOBJECTS.0
                    | DESKTOP_WRITEOBJECTS.0
                    | DESKTOP_ENUMERATE.0,
                None,
            )?;
            let guard = Self { previous, current };
            SetThreadDesktop(current)?;
            Ok(guard)
        }
    }
}

impl Drop for PrivateDesktop {
    fn drop(&mut self) {
        unsafe {
            let _ = SetThreadDesktop(self.previous);
            let _ = CloseDesktop(self.current);
        }
    }
}

fn windows_on_test_thread() -> Vec<(HWND, String)> {
    unsafe extern "system" fn collect(hwnd: HWND, lp: LPARAM) -> windows::core::BOOL {
        let mut buf = [0; 128];
        unsafe {
            let n = GetClassNameW(hwnd, &mut buf);
            if String::from_utf16_lossy(&buf[..n as usize]) == "eFishient.Pet"
                && IsWindowVisible(hwnd).as_bool()
            {
                let len = GetWindowTextW(hwnd, &mut buf);
                let rows = &mut *(lp.0 as *mut Vec<(HWND, String)>);
                rows.push((hwnd, String::from_utf16_lossy(&buf[..len as usize])));
            }
        }
        true.into()
    }
    let mut rows = vec![];
    unsafe {
        let _ = EnumThreadWindows(
            GetCurrentThreadId(),
            Some(collect),
            LPARAM((&mut rows as *mut Vec<_>) as isize),
        );
    }
    rows
}

fn sample(rows: Vec<Session>) -> Snapshot {
    Snapshot {
        rows,
        ports: vec![1],
        ..Default::default()
    }
}

#[test]
#[ignore = "exercises native session limit controls on a private desktop"]
fn limit_dialog_accepts_a_number_or_unlimited_and_can_be_cancelled() {
    use crate::native::session_limit::LimitDialog;
    let _desktop = PrivateDesktop::new().unwrap();
    unsafe {
        for (initial, text, command, expected) in [
            (None, "37", IDOK, Some(37)),
            (NonZeroU32::new(37), "0", IDOK, Some(0)),
            (None, "4294967295", IDOK, Some(u32::MAX)),
            (NonZeroU32::new(2), "3", IDCANCEL, None),
        ] {
            let dialog = LimitDialog::open(HWND::default(), initial).unwrap();
            let hwnd = FindWindowW(w!("#32770"), w!("会话显示设置")).unwrap();
            assert_eq!(
                GetDlgItemInt(hwnd, 100, None, false),
                initial.map_or(0, NonZeroU32::get)
            );
            for invalid in ["", "4294967296"] {
                SetDlgItemTextW(hwnd, 100, &HSTRING::from(invalid)).unwrap();
                SendMessageW(hwnd, WM_COMMAND, Some(WPARAM(IDOK.0 as usize)), None);
                assert!(!dialog.closed());
            }
            SetDlgItemTextW(hwnd, 100, &HSTRING::from(text)).unwrap();
            SendMessageW(hwnd, WM_COMMAND, Some(WPARAM(command.0 as usize)), None);
            assert!(dialog.closed());
            assert_eq!(dialog.submitted(), expected);
        }
    }
}

#[test]
#[ignore = "counts visible Win32 session windows on a private desktop"]
fn display_limit_replaces_a_waiting_window_for_input_and_refills_after_deletion() {
    let _desktop = PrivateDesktop::new().unwrap();
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets/samples/walklight.json");
    let mut rows = ["waiting", "working", "waiting"]
        .into_iter()
        .enumerate()
        .map(|(i, state)| {
            let id = format!("session-{i}");
            Session {
                title: id.clone(),
                id,
                state: state.into(),
                ..Default::default()
            }
        })
        .collect::<Vec<_>>();
    let mut stage = 0;
    let mut working_hwnd = None;
    run_live_inner(
        vec![Pack::load(&manifest).unwrap()],
        NativeOptions {
            trace: None,
            exit_after_ms: Some(5000),
        },
        Platform::init().unwrap(),
        None,
        NonZeroU32::new(2),
        || {
            let views = windows_on_test_thread();
            assert!(views.len() <= 2, "too many windows: {views:?}");
            if stage == 0 {
                stage = 1;
                return Some(Ok(sample(rows.clone())));
            }
            if views.len() != 2 {
                return None;
            }
            let working = views
                .iter()
                .find(|(_, name)| name == "session-1")
                .unwrap()
                .0;
            assert_eq!(*working_hwnd.get_or_insert(working), working);
            let has_waiter = views.iter().any(|(_, name)| name == "session-0");
            match stage {
                1 if has_waiter => {
                    stage = 2;
                    rows[2].state = "attention".into();
                    Some(Ok(sample(rows.clone())))
                }
                2 if !has_waiter => {
                    stage = 3;
                    let mut next = sample(rows[..2].to_vec());
                    next.deleted.push(rows[2].id.clone());
                    Some(Ok(next))
                }
                3 if has_waiter => {
                    stage = 4;
                    unsafe { PostQuitMessage(0) };
                    None
                }
                _ => None,
            }
        },
    )
    .unwrap();
    assert_eq!(stage, 4);
}

#[test]
#[ignore = "switches a real running local tool from the Windows avatar menu"]
fn live_local_tool_choice_switches_without_entering_gallery_or_losing_approval() {
    let _desktop = PrivateDesktop::new().unwrap();
    let manifest =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets/packs/walklight/pack.json");
    let mut pack = Pack::load(&manifest).unwrap();
    let pump = pack
        .local_tools()
        .iter()
        .position(|t| t.clip == "bellows_tool")
        .unwrap();
    let forge = pack
        .local_tools()
        .iter()
        .position(|t| t.clip == "local_tool")
        .unwrap();
    pack.local_tool_preference = Some(pump);
    let trace = std::env::temp_dir().join(format!(
        "efishient-live-bellows-{}.jsonl",
        std::process::id()
    ));
    let running = Session {
        id: "tool-choice".into(),
        title: "local".into(),
        turn: "one".into(),
        state: "working".into(),
        tool_kind: "local".into(),
        observation: "running_tool".into(),
        ..Default::default()
    };
    let mut next = Instant::now();
    let mut step = 0;
    run_live_inner(
        vec![pack],
        NativeOptions {
            trace: Some(trace.clone()),
            exit_after_ms: Some(8500),
        },
        Platform::init().unwrap(),
        None,
        None,
        || {
            if Instant::now() < next {
                return None;
            }
            let mut event = running.clone();
            let delay = match step {
                0 => 250,
                1 | 2 => {
                    let hwnd = windows_on_test_thread()[0].0;
                    let index = if step == 1 { forge } else { pump };
                    unsafe {
                        PostMessageW(
                            Some(hwnd),
                            WM_COMMAND,
                            WPARAM(LOCAL_TOOL_FIRST + 1 + index),
                            LPARAM(0),
                        )
                        .unwrap();
                    }
                    250
                }
                3 => {
                    event.state = "attention".into();
                    250
                }
                4 => 250,
                5 => {
                    event.state = "waiting".into();
                    event.tool_kind.clear();
                    event.observation.clear();
                    2800
                }
                _ => {
                    unsafe { PostQuitMessage(0) };
                    return None;
                }
            };
            step += 1;
            next = Instant::now() + Duration::from_millis(delay);
            Some(Ok(sample(vec![event])))
        },
    )
    .unwrap();
    let text = fs::read_to_string(&trace).unwrap();
    fs::remove_file(trace).unwrap();
    let rows: Vec<_> = text
        .lines()
        .map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap())
        .filter(|r| r["event"] == "session")
        .collect();
    let mut clips = Vec::new();
    for row in &rows {
        assert_eq!(row["preview"], false);
        let clip = row["clip"].as_str().unwrap();
        if clips.last() != Some(&clip) {
            clips.push(clip);
        }
    }
    assert!(
        clips.starts_with(&[
            "bellows_tool",
            "local_tool",
            "bellows_tool",
            "attention",
            "bellows_tool"
        ]),
        "unexpected live poses: {clips:?}"
    );
    assert_eq!(rows.last().unwrap()["slot"], "waiting");
    assert!(!clips.contains(&"settle_local"));
}

#[test]
#[ignore = "exercises the shipped combined sprites in an isolated native viewport"]
fn waiting_input_and_local_forge_share_one_window_and_clock() {
    let _desktop = PrivateDesktop::new().unwrap();
    let manifest =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets/packs/walklight/pack.json");
    let mut pack = Pack::load(&manifest).unwrap();
    pack.local_tool_preference = Some(0);
    let period = pack.clip_duration("local_tool").unwrap();
    assert_eq!(pack.clip_duration("local_tool_attention"), Some(period));
    let trace =
        std::env::temp_dir().join(format!("efishient-forge-test-{}.jsonl", std::process::id()));
    let title = "边打铁，边举手";
    let steps = [
        (
            "working",
            "local",
            "running_tool",
            "tool.local",
            "local_tool",
        ),
        (
            "attention",
            "local",
            "running_tool",
            "tool.local.attention",
            "local_tool_attention",
        ),
        (
            "working",
            "local",
            "running_tool",
            "tool.local",
            "local_tool",
        ),
        (
            "attention",
            "local",
            "running_tool",
            "tool.local.attention",
            "local_tool_attention",
        ),
        ("attention", "", "", "attention", "attention"),
        ("waiting", "", "", "waiting", ""),
    ];
    let mut next = Instant::now();
    let mut index = 0;
    let mut window = None;
    run_live_inner(
        vec![pack],
        NativeOptions {
            trace: Some(trace.clone()),
            exit_after_ms: Some(7000),
        },
        Platform::init().unwrap(),
        None,
        None,
        || {
            if Instant::now() < next {
                return None;
            }
            if index > 0 {
                let views = windows_on_test_thread();
                let [(hwnd, name)] = views.as_slice() else {
                    panic!("expected one isolated pet window, got {views:?}");
                };
                assert_eq!(name, title);
                assert_eq!(*window.get_or_insert(*hwnd), *hwnd);
            }
            let Some(&(state, kind, observation, _, _)) = steps.get(index) else {
                unsafe { PostQuitMessage(0) };
                return None;
            };
            index += 1;
            next = Instant::now() + Duration::from_millis(320);
            Some(Ok(sample(vec![Session {
                id: "forge-test".into(),
                title: title.into(),
                turn: "one".into(),
                state: state.into(),
                tool_kind: kind.into(),
                observation: observation.into(),
                ..Default::default()
            }])))
        },
    )
    .unwrap();
    let text = fs::read_to_string(&trace).unwrap();
    fs::remove_file(&trace).unwrap();
    let mut rows = text
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .filter(|line| line["event"] == "session");
    let mut first_ms = 0.0;
    for (index, (state, kind, observation, slot, clip)) in steps.into_iter().enumerate() {
        let row = rows.next().unwrap();
        assert_eq!(row["state"], state);
        assert_eq!(row["tool_kind"], kind);
        assert_eq!(row["observation"], observation);
        assert_eq!(row["slot"], slot);
        assert_eq!(row["visible"], true);
        if !clip.is_empty() {
            assert_eq!(row["clip"], clip);
        }
        let ms = row["ms"].as_f64().unwrap();
        if index == 0 {
            first_ms = ms;
        } else if index < 4 {
            let expected = ((ms - first_ms) / 1000.0 / period).fract();
            assert!(
                (row["phase"].as_f64().unwrap() - expected).abs() < 0.015,
                "{row}"
            );
        }
    }
}

#[test]
#[ignore = "rides and interrupts a waiting session's preview on a private Windows desktop"]
fn live_cruise_menu_moves_the_window_until_follow_or_approval() {
    let _desktop = PrivateDesktop::new().unwrap();
    let manifest =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets/packs/walklight/pack.json");
    let pack = Pack::load(&manifest).unwrap();
    let cruise = CLIP_FIRST
        + pack
            .clip_names()
            .position(|id| id == "ride_tomahawk")
            .unwrap();
    let trace = std::env::temp_dir().join(format!(
        "efishient-live-cruise-{}.jsonl",
        std::process::id()
    ));
    let mut row = Session {
        id: "cruise-preview".into(),
        title: "Waiting rider".into(),
        state: "waiting".into(),
        turn: "one".into(),
        ..Default::default()
    };
    let mut stage = 0;
    let mut window = None;
    let mut checkpoint = (0, 0);
    let mut changed_at = Instant::now();
    run_live_inner(
        vec![pack],
        NativeOptions {
            trace: Some(trace.clone()),
            exit_after_ms: Some(12000),
        },
        Platform::init().unwrap(),
        None,
        None,
        || {
            if stage == 0 {
                stage = 1;
                return Some(Ok(sample(vec![row.clone()])));
            }
            let views = windows_on_test_thread();
            let (hwnd, title) = views.first()?;
            assert_eq!(views.len(), 1);
            assert_eq!(title, &row.title);
            assert_eq!(*window.get_or_insert(*hwnd), *hwnd);
            let mut rect = RECT::default();
            unsafe { GetWindowRect(*hwnd, &mut rect).unwrap() };
            let position = (rect.left, rect.top);
            let moved = (position.0 - checkpoint.0).abs() >= 16;
            let settled = changed_at.elapsed() >= Duration::from_millis(150);
            let send = |message, value| unsafe {
                SendMessageW(*hwnd, message, Some(WPARAM(value)), Some(LPARAM(0)));
            };
            match stage {
                1 => send(WM_COMMAND, cruise),
                2 if moved => send(WM_LBUTTONDOWN, 1),
                3 if settled => {} // Remember the drag position after the down message.
                4 if settled => {
                    assert_eq!(position, checkpoint);
                    send(WM_LBUTTONUP, 0);
                }
                5 if moved => send(WM_COMMAND, AUTO),
                6 if settled => {
                    assert_eq!(position, checkpoint);
                    send(WM_COMMAND, cruise);
                }
                7 if moved => {
                    row.state = "attention".into();
                    stage += 1;
                    checkpoint = position;
                    changed_at = Instant::now();
                    return Some(Ok(sample(vec![row.clone()])));
                }
                8 if settled => {
                    assert_eq!(position, checkpoint);
                    send(WM_COMMAND, cruise); // An outstanding approval keeps its pose.
                }
                9 if settled => {
                    assert_eq!(position, checkpoint);
                    unsafe { PostQuitMessage(0) };
                }
                _ => return None,
            }
            stage += 1;
            checkpoint = position;
            changed_at = Instant::now();
            None
        },
    )
    .unwrap();
    let log = fs::read_to_string(&trace).unwrap();
    fs::remove_file(trace).unwrap();
    assert_eq!(stage, 10, "preview stopped at interaction stage {stage}");
    let frames = log
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .filter(|r| r["event"] == "session")
        .collect::<Vec<_>>();
    let mut endings = Vec::new();
    for row in &frames {
        assert_eq!(row["session"], "cruise-preview");
        assert_eq!(row["turn"], "one");
        assert_eq!(row["hwnd"], window.unwrap().0 as usize);
        if row["preview"] == true {
            assert_eq!(row["slot"], "waiting");
            assert!(matches!(
                row["clip"].as_str(),
                Some("ride_tomahawk" | "turn_ride_tomahawk")
            ));
        }
    }
    for pair in frames
        .windows(2)
        .filter(|r| r[0]["preview"] == true && r[1]["preview"] == false)
    {
        for field in ["screen_x", "screen_y", "right"] {
            assert_eq!(pair[0][field], pair[1][field], "handoff changed {field}");
        }
        endings.push(pair[1]["slot"].as_str().unwrap());
    }
    assert_eq!(endings, ["waiting", "attention"]);
    assert_eq!(frames.last().unwrap()["clip"], "attention");
}

#[test]
#[ignore = "exercises live Win32 windows on a private desktop with an isolated feed"]
fn live_windows_reconcile_titles_approval_state_and_stopped_retention() {
    let _desktop = PrivateDesktop::new().unwrap();
    let small = Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets/samples/walklight.json");
    let pack = Pack::load(&small).unwrap();
    let forge = CLIP_FIRST + pack.clip_names().position(|id| id == "forge").unwrap();
    let stop_and_exit = Duration::from_secs_f64(1.0 + pack.clip_duration("bloom").unwrap());
    let platform = Platform::init().unwrap();
    let trace =
        std::env::temp_dir().join(format!("efishient-live-test-{}.jsonl", std::process::id()));
    let mut a = Session {
        id: "test-a".into(),
        title: "相同标题".into(),
        state: "working".into(),
        observation: "running_tool".into(),
        tool_kind: "local".into(),
        turn: "A".into(),
        ..Default::default()
    };
    let mut b = Session {
        id: "test-b".into(),
        title: a.title.clone(),
        state: "waiting".into(),
        turn: "B".into(),
        subagent: true,
        ..Default::default()
    };
    let c = Session {
        id: "test-c".into(),
        title: a.title.clone(),
        state: "working".into(),
        observation: "running_tool".into(),
        tool_kind: "network".into(),
        turn: "C".into(),
        subagent: true,
        ..Default::default()
    };
    let mut stage = 0;
    let mut first_handles = Vec::new();
    let mut active = None;
    let mut ended_at = None;
    let mut preview_at = None;
    run_live_inner(
        vec![pack],
        NativeOptions {
            trace: Some(trace.clone()),
            exit_after_ms: Some(9000),
        },
        platform,
        None,
        None,
        || {
            let views = windows_on_test_thread();
            match stage {
                0 => {}
                1 if views.len() == 3 && views.iter().all(|(_, s)| s == "相同标题") => {
                    first_handles = views.iter().map(|(h, _)| *h).collect();
                    assert_eq!(
                        first_handles
                            .iter()
                            .map(|h| h.0)
                            .collect::<HashSet<_>>()
                            .len(),
                        3
                    );
                    a.title = "已改名的会话".into();
                    a.state = "attention".into();
                    a.tool_kind.clear();
                    a.observation.clear();
                    b.state = "stopped".into();
                    b.age = Some(59.0);
                    ended_at = Some(Instant::now());
                }
                2 if views.len() == 3 && views.iter().any(|(_, s)| s == &a.title) => {
                    assert!(views.iter().all(|(h, _)| first_handles.contains(h)));
                    active = views.iter().find(|(_, s)| s == &a.title).map(|(h, _)| *h);
                    stage += 1;
                    // A SessionEnd can remove the row while its desktop window is still sitting.
                    return Some(Ok(sample(vec![a.clone(), c.clone()])));
                }
                3 if views.len() == 2
                    && views.iter().any(|(h, _)| Some(*h) == active)
                    && ended_at.unwrap().elapsed() >= stop_and_exit =>
                {
                    a.state = "working".into();
                    a.observation = "running_tool".into();
                    a.tool_kind = "network".into();
                    b.state = "waiting".into();
                    b.turn = "new-B".into();
                    b.age = Some(0.);
                }
                4 if views.len() == 3 && views.iter().any(|(h, _)| Some(*h) == active) => {
                    a.tool_kind.clear();
                    a.observation.clear();
                }
                5 => {
                    queue(active.unwrap(), Input::MenuChoice(forge));
                    preview_at = Some(Instant::now());
                    stage += 1;
                    return None;
                }
                6 if preview_at.unwrap().elapsed() >= Duration::from_millis(350) => {
                    queue(active.unwrap(), Input::MenuChoice(AUTO));
                    stage += 1;
                    unsafe {
                        PostQuitMessage(0);
                    }
                    return None;
                }
                _ => return None,
            }
            stage += 1;
            Some(Ok(sample(vec![a.clone(), b.clone(), c.clone()])))
        },
    )
    .unwrap();
    let frames = fs::read_to_string(&trace).unwrap();
    let rows = frames
        .lines()
        .map(|s| serde_json::from_str::<serde_json::Value>(s).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        stage, 7,
        "private windows did not complete the expected lifecycle; trace {trace:?}"
    );
    let slots = rows
        .iter()
        .filter(|v| v["session"] == "test-a" && v["event"] == "session")
        .filter_map(|v| v["slot"].as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        slots,
        [
            "tool.local",
            "attention",
            "tool.network",
            "working",
            "working"
        ]
    );
    let preview = rows
        .iter()
        .find(|r| r["session"] == "test-a" && r["preview"] == true)
        .unwrap();
    let resumed = rows
        .iter()
        .rev()
        .find(|r| r["session"] == "test-a")
        .unwrap();
    assert_eq!(preview["clip"], "forge");
    assert_eq!(resumed["clip"], "step");
    assert_eq!(preview["screen_x"], resumed["screen_x"]);
    assert_eq!(preview["screen_y"], resumed["screen_y"]);
    assert_ne!(preview["phase"], resumed["phase"]);
    let lifecycle: Vec<_> = rows.iter().filter(|v| v["session"] == "test-b").collect();
    let steps: Vec<_> = lifecycle
        .iter()
        .map(|v| v["slot"].as_str().unwrap_or("hidden"))
        .collect();
    assert_eq!(
        steps,
        [
            "waiting",
            "stopped",
            "lifecycle.retired",
            "hidden",
            "waiting"
        ]
    );
    let retiring = lifecycle[2];
    assert_eq!(retiring["state"], "stopped");
    assert_eq!(retiring["clip"], "bloom");
    assert_eq!(retiring["visible"], true);
    assert_eq!(retiring["hwnd"], lifecycle[1]["hwnd"]);
    let sibling: Vec<_> = rows.iter().filter(|v| v["session"] == "test-c").collect();
    assert_eq!(sibling.len(), 1);
    assert_eq!(sibling[0]["slot"], "tool.network");
    assert_eq!(sibling[0]["visible"], true);
    assert!(!rows.iter().any(|v| v["slot"] == "lifecycle.deleted"));
    println!(
        "Private desktop verified one parent and two subagent HWNDs, independent exit and revival, and uninterrupted sibling activity."
    );
    fs::remove_file(trace).unwrap();
}
