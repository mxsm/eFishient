use super::{
    live_tray::{
        LiveTray, TrayAction, WidgetStatus, load_hidden, load_limit, save_hidden, save_limit,
    },
    *,
};
use crate::{
    live_feed::{Feed, Snapshot},
    live_session::{LiveSession, LiveSessions},
};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::num::NonZeroU32;

struct Walker {
    avatar: Avatar,
    title: String,
    drag: Option<(i32, i32)>,
    preview: Option<Preview>,
    last_trace: Option<TraceState>,
}

#[derive(PartialEq)]
struct TraceState {
    state: &'static str,
    slot: &'static str,
    clip: String,
    observation: String,
    turn: String,
    tool_kind: String,
    pack: usize,
    shown: bool,
    preview: bool,
    ride_position: Option<[i32; 2]>,
    stopped_remaining: Option<u64>,
}

fn record(trace: &mut Option<File>, event: serde_json::Value) -> Result<(), String> {
    if let Some(file) = trace {
        writeln!(file, "{event}").map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn toggle(id: String, hidden: &mut HashSet<String>, hwnd: HWND) {
    if !hidden.remove(&id) {
        hidden.insert(id);
    }
    if let Err(e) = save_hidden(hidden) {
        unsafe {
            let _ = MessageBoxW(
                Some(hwnd),
                &HSTRING::from(e),
                w!("保存会话选择"),
                MB_OK | MB_ICONERROR,
            );
        }
    }
}

// Low-discrepancy positions spread new arrivals over both axes. Moving,
// hiding or finishing one session never rearranges the other windows.
fn initial_coordinate(mut n: u64, base: u64) -> f64 {
    let mut place = 1.0;
    let mut fraction = 0.0;
    while n > 0 {
        place /= base as f64;
        fraction += (n % base) as f64 * place;
        n /= base;
    }
    0.07 + 0.86 * fraction
}

pub fn run_live(packs: Vec<Pack>, options: NativeOptions) -> Result<(), String> {
    let platform = Platform::init()?;
    let tray = LiveTray::new(platform.instance)?;
    let feed = Feed::start()?;
    run_live_inner(packs, options, platform, Some(tray), load_limit(), || {
        feed.try_recv()
    })
}

fn run_live_inner(
    mut packs: Vec<Pack>,
    options: NativeOptions,
    platform: Platform,
    mut tray: Option<LiveTray>,
    mut limit: Option<NonZeroU32>,
    mut sample: impl FnMut() -> Option<Result<Snapshot, String>>,
) -> Result<(), String> {
    if packs.is_empty() {
        return Err("至少需要一个动画包".into());
    }
    let mut trace = options
        .trace
        .map(File::create)
        .transpose()
        .map_err(|e| e.to_string())?;
    let mut hidden = tray.as_ref().map(|_| load_hidden()).unwrap_or_default();
    let mut widget = tray.as_ref().map(|_| WidgetStatus::default());
    let mut last_widget = None;
    let mut choices = Vec::new();
    let mut registry = LiveSessions::default();
    let mut online = false;
    let mut connection = None;
    let mut bounds = win(work_area())?;
    let mut reduce = reduced_motion();
    let mut walkers = BTreeMap::<String, Walker>::new();
    let mut limited_ids: Option<HashSet<String>> = None;
    let mut placed = HashSet::<String>::new();
    let mut arrival_index = 1u64;
    let mut skins = HashMap::<String, usize>::new();
    let started = Instant::now();
    let mut last = started;
    let mut timer = FrameWait::new();
    loop {
        let mut message = MSG::default();
        while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
            if message.message == WM_QUIT {
                return Ok(());
            }
            if tray
                .as_ref()
                .is_some_and(|tray| tray.handles_dialog_message(&message))
            {
                continue;
            }
            unsafe {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        let now = Instant::now();
        let t = (now - started).as_secs_f64();
        if options
            .exit_after_ms
            .is_some_and(|ms| (now - started).as_millis() >= ms as u128)
        {
            return Ok(());
        }
        let dt = (now - last).as_secs_f64();
        last = now;
        // Advance the preceding state before applying the latest atomic snapshots.
        // A menu, sleep or delayed UI frame must not age a just-arrived approval.
        for (id, row) in &mut registry.sessions {
            let pack = &packs[skins.get(id).copied().unwrap_or(0)];
            pack.sync_local_preference(&mut row.motion);
            let allow_roaming = walkers
                .get(id)
                .is_none_or(|w| w.preview.is_none() && w.drag.is_none());
            row.motion.set_walk_span(walk_span(bounds));
            row.motion
                .advance_with_roaming(dt, allow_roaming, |m| desktop_clock(pack, m));
        }
        let mut rescan = false;
        while let Some(sample) = sample() {
            rescan = true;
            match sample {
                Ok(snapshot) => {
                    online = true;
                    if connection.as_ref() != Some(&snapshot.ports) {
                        record(
                            &mut trace,
                            json!({"mode":"live","event":"connected","ports":snapshot.ports,"ms":(now-started).as_millis()}),
                        )?;
                        connection = Some(snapshot.ports.clone());
                    }
                    registry.apply(&snapshot, t);
                }
                Err(e) => {
                    // Empty ports mark a failed connection; None also covers first launch.
                    if connection.as_ref().is_none_or(|ports| !ports.is_empty()) {
                        record(
                            &mut trace,
                            json!({"mode":"live","event":"disconnected","detail":e,"ms":(now-started).as_millis()}),
                        )?;
                    }
                    connection = Some(vec![]);
                    online = false;
                    registry.disconnect(t);
                }
            }
        }
        let before = registry.sessions.len();
        registry.prune(t);
        let mut refresh_selection = rescan || before != registry.sessions.len();
        if refresh_selection {
            choices = registry
                .sessions
                .iter()
                .filter(|(_, s)| !s.deleted())
                .map(|(id, s)| (id.clone(), s.title.clone()))
                .collect();
            placed.retain(|id| registry.sessions.contains_key(id));
            skins.retain(|id, _| registry.sessions.contains_key(id));
        }
        if let Some(tray) = &mut tray {
            for action in tray.poll(&choices, &hidden, limit, &packs) {
                match action {
                    TrayAction::Exit => return Ok(()),
                    TrayAction::LocalTool(pack, preference) => {
                        packs[pack].local_tool_preference = preference;
                        for (id, w) in &mut walkers {
                            if skins.get(id).copied().unwrap_or(0) == pack
                                && registry.sessions.get(id).is_some_and(|row| {
                                    crate::motion::is_local_tool(row.motion.slot())
                                })
                            {
                                w.preview = None;
                            }
                        }
                    }
                    TrayAction::Toggle(id) => {
                        toggle(id, &mut hidden, tray.hwnd());
                        refresh_selection = true;
                        last_widget = None;
                    }
                    TrayAction::SetLimit(chosen) if chosen != limit => match save_limit(chosen) {
                        Ok(()) => {
                            limit = chosen;
                            refresh_selection = true;
                        }
                        Err(e) => unsafe {
                            let _ = MessageBoxW(
                                Some(tray.hwnd()),
                                &HSTRING::from(e.to_string()),
                                w!("保存会话显示设置"),
                                MB_OK | MB_ICONERROR,
                            );
                        },
                    },
                    TrayAction::SetLimit(_) => {}
                }
            }
        }
        for (hwnd, input) in INPUT.with(|q| std::mem::take(&mut *q.borrow_mut())) {
            if matches!(input, Input::UpdateBounds) {
                bounds = win(work_area())?;
                reduce = reduced_motion();
                continue;
            }
            let Some((id, walker)) = walkers.iter_mut().find(|(_, w)| w.avatar.hwnd() == hwnd)
            else {
                continue;
            };
            let selected = skins.get(id).copied().unwrap_or(0);
            let command = match input {
                Input::Hover(point) => {
                    walker.avatar.hover(point);
                    continue;
                }
                Input::Quit => HIDE_SESSION,
                Input::Down(x, y) => {
                    walker.drag = Some((x, y));
                    continue;
                }
                Input::Up => {
                    walker.drag = None;
                    continue;
                }
                Input::Next => PACK_FIRST + (selected + 1) % packs.len(),
                Input::MenuChoice(command) => command,
                Input::Menu => win(menu(hwnd, &packs, selected, walker.preview.as_ref(), true))?,
                Input::UpdateBounds => continue,
            };
            let row = registry.sessions.get(id);
            match command {
                command
                    if (LOCAL_TOOL_FIRST
                        ..=LOCAL_TOOL_FIRST + packs[selected].local_tools().len())
                        .contains(&command) =>
                {
                    packs[selected].local_tool_preference =
                        (command - LOCAL_TOOL_FIRST).checked_sub(1);
                    walker.preview = None;
                }
                EXIT => return Ok(()),
                HIDE_SESSION if tray.is_some() => {
                    if !hidden.contains(id) {
                        toggle(id.clone(), &mut hidden, hwnd);
                        refresh_selection = true;
                        last_widget = None;
                    }
                }
                SELECT_SESSIONS if let Some(tray) = &tray => {
                    let _ = unsafe {
                        PostMessageW(Some(tray.hwnd()), WM_CONTEXTMENU, WPARAM(0), LPARAM(-1))
                    };
                }
                AUTO => walker.preview = None,
                IMPORT if !row.is_some_and(LiveSession::departing) => {
                    if let Some(path) = pick(hwnd) {
                        match Pack::load(&path) {
                            Ok(pack) => {
                                let i = packs
                                    .iter()
                                    .position(|p| p.id == pack.id)
                                    .unwrap_or(packs.len());
                                // A departing character retains its own version until the bloom ends.
                                if registry.sessions.iter().any(|(other, r)| {
                                    r.departing() && skins.get(other).copied().unwrap_or(0) == i
                                }) {
                                    unsafe {
                                        let _ = MessageBoxW(
                                            Some(hwnd),
                                            w!("这个动画包正在播放退场，请稍后再载入。"),
                                            w!("动画包"),
                                            MB_OK,
                                        );
                                    }
                                    continue;
                                }
                                if i == packs.len() {
                                    packs.push(pack);
                                } else {
                                    packs[i] = pack;
                                }
                                skins.insert(id.clone(), i);
                                for (other, w) in &mut walkers {
                                    if skins.get(other).copied().unwrap_or(0) == i {
                                        w.preview = None;
                                        w.avatar.invalidate();
                                    }
                                }
                            }
                            Err(e) => unsafe {
                                let _ = MessageBoxW(
                                    Some(hwnd),
                                    &HSTRING::from(e),
                                    w!("动画包"),
                                    MB_OK | MB_ICONERROR,
                                );
                            },
                        }
                    }
                }
                i if i >= CLIP_FIRST => {
                    if row.is_some_and(|r| r.state != "attention" && !r.departing())
                        && let Some(clip) = packs[selected].clip_names().nth(i - CLIP_FIRST)
                    {
                        walker.preview = Some(Preview::new(&packs[selected], clip));
                    }
                }
                i if i >= PACK_FIRST
                    && i - PACK_FIRST < packs.len()
                    && !row.is_some_and(LiveSession::departing) =>
                {
                    walker.preview = None;
                    skins.insert(id.clone(), i - PACK_FIRST);
                }
                _ => {}
            }
        }
        // A visible exit can finish between receiver snapshots and free a slot.
        if refresh_selection
            || (limited_ids.is_some()
                && walkers.keys().any(|id| {
                    !registry
                        .sessions
                        .get(id)
                        .is_some_and(|row| row.presentable(t))
                }))
        {
            limited_ids = limit.and_then(|cap| {
                registry.limited_ids(cap, t, &hidden, |id| walkers.contains_key(id))
            });
        }
        let selected_for_desktop = |id: &String| {
            !hidden.contains(id) && limited_ids.as_ref().is_none_or(|ids| ids.contains(id))
        };
        for id in walkers.keys().filter(|id| {
            !selected_for_desktop(id)
                || !registry.sessions.get(*id).is_some_and(|r| r.presentable(t))
        }) {
            record(
                &mut trace,
                json!({"mode":"live","event":"hidden","session":id,"visible":false,"ms":(now-started).as_millis()}),
            )?;
        }
        walkers.retain(|id, _| {
            selected_for_desktop(id) && registry.sessions.get(id).is_some_and(|r| r.presentable(t))
        });
        for (id, row) in &mut registry.sessions {
            if !selected_for_desktop(id) || !row.presentable(t) {
                continue;
            }
            // Don't materialize a previously hidden/unseen window just for a departure.
            if row.departing() && !walkers.contains_key(id) {
                continue;
            }
            if placed.insert(id.clone()) {
                row.motion.set_position(
                    initial_coordinate(arrival_index, 2),
                    initial_coordinate(arrival_index, 3),
                );
                arrival_index += 1;
            }
            let walker = match walkers.entry(id.clone()) {
                std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
                std::collections::btree_map::Entry::Vacant(e) => e.insert(Walker {
                    avatar: Avatar::new(&platform, &row.title, bounds, &mut trace)?,
                    title: row.title.clone(),
                    drag: None,
                    preview: None,
                    last_trace: None,
                }),
            };
            if walker.title != row.title {
                walker.avatar.rename(&platform, &row.title)?;
                walker.title.clone_from(&row.title);
                walker.last_trace = None;
            }
            if row.state == "attention" || row.departing() {
                walker.preview = None;
            }
            let selected = skins.get(id).copied().unwrap_or(0);
            if let Some(p) = &mut walker.preview {
                p.advance(
                    &mut row.motion,
                    &packs[selected],
                    dt,
                    walk_span(bounds),
                    walker.drag.is_some(),
                );
            }
            let avatar::Presented {
                at,
                visual,
                stopped_remaining,
            } = walker.avatar.render(
                &mut row.motion,
                Scene {
                    packs: &packs,
                    selected,
                    preview: walker.preview.as_ref(),
                    bounds,
                    reduce,
                    drag: walker.drag,
                },
                &mut trace,
            )?;
            if trace.is_some() {
                let clip = visual.map_or("", |v| v.0);
                let key = TraceState {
                    state: row.state,
                    slot: row.motion.slot(),
                    clip: clip.into(),
                    observation: row.observation.clone(),
                    turn: row.turn.clone(),
                    tool_kind: row.tool_kind.clone(),
                    pack: selected,
                    shown: walker.avatar.shown,
                    preview: walker.preview.is_some(),
                    ride_position: walker
                        .preview
                        .as_ref()
                        .and_then(|p| p.ride.as_ref())
                        .map(|_| [at.x, at.y]),
                    stopped_remaining,
                };
                if walker.last_trace.as_ref() != Some(&key) {
                    let (x, y) = row.motion.position();
                    record(
                        &mut trace,
                        json!({"mode":"live","event":"session","ms":(now-started).as_millis(),
                       "session":id,"turn":row.turn,"title":row.title,"state":row.state,"slot":row.motion.slot(),"phase":row.motion.phase(),
                       "tool_kind":row.tool_kind,"observation":row.observation,"pack":packs[selected].id,"clip":clip,"clip_phase":visual.map(|v|v.1),
                       "preview":walker.preview.is_some(),"visible":walker.avatar.shown,"stopped_remaining":stopped_remaining,
                       "x":x,"y":y,"screen_x":at.x,"screen_y":at.y,"right":row.motion.facing_right(),"hwnd":walker.avatar.hwnd().0 as usize,
                       "renderer":walker.avatar.renderer()}),
                    )?;
                    walker.last_trace = Some(key);
                }
            }
        }
        if let Some(widget) = &mut widget
            && last_widget.is_none_or(|s: f64| t - s >= 1.0)
        {
            let summary = registry
                .sessions
                .iter()
                .filter(|(id, r)| !hidden.contains(*id) && r.presentable(t) && !r.deleted())
                .map(|(_, r)| (r.state.to_string(), r.tool_kind.clone()))
                .collect::<Vec<_>>();
            widget.update(online, &summary);
            last_widget = Some(t);
        }
        let frame = if walkers.is_empty() {
            Duration::from_millis(100)
        } else {
            Duration::from_secs_f64(1.0 / 60.0)
        };
        timer.wait(now, frame);
    }
}

#[cfg(test)]
#[path = "live_test.rs"]
mod tests;
