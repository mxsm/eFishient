//! A single session's animation clock. This module never stores a pack ID or a clip name.
use serde::Deserialize;
use std::collections::HashSet;
use std::f64::consts::TAU;
use std::hash::{BuildHasher, DefaultHasher, Hash, Hasher, RandomState};
use std::sync::Arc;

pub const STOPPED_TIMEOUT: f64 = 60.0;
/// Whole seconds shown in the red lens. Use the same sub-tick tolerance as retirement.
pub fn stopped_countdown_at(elapsed: f64) -> u64 {
    (STOPPED_TIMEOUT - elapsed.clamp(0.0, STOPPED_TIMEOUT) - 1e-10).ceil() as u64
}

pub const TOOL_LOCAL: &str = "tool.local";
pub const TOOL_LOCAL_ATTENTION: &str = "tool.local.attention";

pub fn is_local_tool(slot: &str) -> bool {
    matches!(slot, TOOL_LOCAL | TOOL_LOCAL_ATTENTION)
}

pub struct ClipClock {
    pub period: f64,
    pub loops: bool,
    /// Screen pixels covered by one stride or wheel cycle at the current scale.
    pub stride: Option<f64>,
    /// A rolling gait steers through its U-turn instead of planting at the boundary.
    pub rolling: bool,
}

impl From<(f64, bool)> for ClipClock {
    fn from((period, loops): (f64, bool)) -> Self {
        Self {
            period,
            loops,
            stride: None,
            rolling: false,
        }
    }
}

const DEPTH_RATE: f64 = std::f64::consts::FRAC_PI_2 * 54.0 / 93.0;

/// Two parallel runs with a level entrance, a smooth grade, a level exit and
/// semicircular hairpins. One parameter unit spans each section. Wheel travel
/// uses physical arc length, while the route clock eases through a bank.
#[derive(Debug)]
struct RideCourse {
    span: [f64; 2],
    radius: f64,
    start: f64,
    invert: bool,
    initial_y: f64,
    offset: f64,
    samples: Vec<RideSample>,
    join_index: usize,
}

#[derive(Clone, Copy, Debug, Default)]
struct RideSample {
    parameter: f64,
    road: f64,
    /// Distance a straight-running bike would cover in the same elapsed time.
    clock: f64,
}

impl RideCourse {
    const SAMPLES: usize = 96;
    const JOIN: f64 = 0.5;

    fn through(position: (f64, f64), right: bool, downhill: bool, span: [f64; 2]) -> Self {
        let [w, h] = span;
        let r = (w * 0.10).min(h * 0.14).min(90.0);
        let x = position.0 * w;
        let start = if x < r {
            let a = (1.0 - x / r).clamp(0.0, 1.0).asin() / std::f64::consts::PI;
            3.0 + if right { 1.0 - a } else { a }
        } else if x > w - r {
            let a = ((x - w + r) / r).clamp(0.0, 1.0).asin() / std::f64::consts::PI;
            1.0 + if right { a } else { 1.0 - a }
        } else {
            let t = (x - r) / (w - 2.0 * r);
            if right { t } else { 3.0 - t }
        };
        let mut course = Self {
            span,
            radius: r,
            start,
            invert: right != downhill,
            initial_y: 0.0,
            offset: 0.0,
            samples: vec![RideSample::default()],
            join_index: 0,
        };
        course.initial_y = course.point(0.0).1;
        course.offset = position.1 * h - course.initial_y;
        let mut previous = course.point(0.0);
        let count = (Self::SAMPLES as f64 * (4.0 + Self::JOIN)) as usize;
        let mut samples: Vec<_> = (1..=count)
            .map(|i| i as f64 / Self::SAMPLES as f64)
            .collect();
        // A quadrant boundary changes parameter speed; never interpolate
        // across it in the distance table. Include the precise edge apex too.
        samples.extend(
            (0..20)
                .map(|i| f64::from(i) * 0.5 - start)
                .filter(|t| *t > 0.0 && *t < 4.0 + Self::JOIN),
        );
        samples.sort_by(f64::total_cmp);
        samples.dedup_by(|a, b| (*a - *b).abs() < 1e-12);
        let mut sample = RideSample::default();
        let speed = |turn: f64| 1.0 - 0.18 * turn * turn * (3.0 - 2.0 * turn);
        for t in samples {
            let p = course.point(t);
            let length = (p.0 - previous.0).hypot(p.1 - previous.1);
            sample.road += length;
            sample.clock += length * (1.0 / speed(p.2) + 1.0 / speed(previous.2)) * 0.5;
            sample.parameter = t;
            course.samples.push(sample);
            if (t - Self::JOIN).abs() < 1e-12 {
                course.join_index = course.samples.len() - 1;
            }
            previous = p;
        }
        course
    }

    /// Pixel position and fraction turned towards the viewer (1 at the apex).
    fn point(&self, parameter: f64) -> (f64, f64, f64) {
        let [w, h] = self.span;
        let r = self.radius;
        let u = (self.start + parameter).rem_euclid(4.0);
        let local = u.fract();
        let angle = std::f64::consts::PI * local;
        let turn = 1.0 - (2.0 * local - 1.0).abs();
        let (x, lane, turning) = match u as usize {
            0 => (r + (w - 2.0 * r) * local, -r, 0.0),
            1 => (w - r + r * angle.sin(), -r * angle.cos(), turn),
            2 => (w - r - (w - 2.0 * r) * local, r, 0.0),
            _ => (r - r * angle.sin(), r * angle.cos(), turn),
        };
        let grade = ((x / w - 0.24) / 0.50).clamp(0.0, 1.0);
        let rise = (grade * grade * (3.0 - 2.0 * grade) - 0.5) * (h * 0.38).min(w * 0.24);
        let mut y = h * 0.5
            + if self.invert {
                -lane - rise
            } else {
                lane + rise
            };
        if parameter < Self::JOIN && self.offset != 0.0 {
            // Join from the exact drop / dismount position. Scale the offset
            // by available headroom to keep the whole entrance inside the desk.
            let t = (parameter / Self::JOIN).clamp(0.0, 1.0);
            let fade = 1.0 - t * t * (3.0 - 2.0 * t);
            let room = if self.offset > 0.0 {
                (h - y) / (h - self.initial_y)
            } else {
                y / self.initial_y
            };
            y += self.offset * fade * room;
        }
        (x, y, turning)
    }

    fn sample_at(&self, clock: f64) -> (f64, f64) {
        let join = self.samples[self.join_index];
        let end = self.samples.last().unwrap();
        let lap_clock = end.clock - join.clock;
        let laps = ((clock - join.clock) / lap_clock).floor().max(0.0);
        let clock = clock - laps * lap_clock;
        let i = self
            .samples
            .partition_point(|sample| sample.clock <= clock)
            .clamp(1, self.samples.len() - 1);
        let a = self.samples[i - 1];
        let b = self.samples[i];
        let t = (clock - a.clock) / (b.clock - a.clock);
        (
            a.parameter + (b.parameter - a.parameter) * t,
            a.road + (b.road - a.road) * t + laps * (end.road - join.road),
        )
    }
}

#[derive(Clone, Debug)]
struct RideRoute {
    course: Arc<RideCourse>,
    clock: f64,
    road: f64,
    tangent: [f64; 2],
    turn: f64,
}

fn draw_thinking_seed() -> u64 {
    RandomState::new().hash_one(())
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ToolKind {
    Local,
    Network,
}

impl ToolKind {
    fn slot(self) -> &'static str {
        match self {
            Self::Local => TOOL_LOCAL,
            Self::Network => "tool.network",
        }
    }
}

/// The receiver publishes aggregate snapshots, with no per-call identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Observation {
    Working,
    Running(ToolKind),
    Completed(Option<ToolKind>),
    Waiting,
    Attention,
    AttentionWithLocalTool,
    Stopped,
    Offline,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Begin,
    Working,
    Wait,
    ToolStart { call: String, kind: ToolKind },
    ToolEnd { call: String },
    Attention,
    RequestInput,
    Resume,
    Stop,
    Offline,
    Delete,
    SwitchPack,
}

#[derive(Debug, PartialEq, Eq)]
enum Attention {
    Blocking,
    Input,
}

/// Schedule changes during one uninterrupted stretch of ordinary work.
#[derive(Debug, Default)]
struct WorkLeg {
    index: u64,
    remaining: f64,
    started_at: f64,
    passed_edge: bool,
}

impl WorkLeg {
    fn new(session: u32, bout: u64, index: u64, started_at: f64) -> Self {
        let mut hash = DefaultHasher::new();
        (session, bout, index).hash(&mut hash);
        Self {
            index,
            remaining: 12.0 + (hash.finish() % 11) as f64,
            started_at,
            passed_edge: false,
        }
    }
}

#[derive(Debug)]
pub struct Motion {
    base: &'static str,
    calls: Vec<(String, ToolKind)>,
    closed: HashSet<String>,
    attention: Option<Attention>,
    playing: &'static str,
    previous: &'static str,
    previous_phase: f64,
    slot_seconds: f64,
    session_seed: u32,
    walks_started: u64,
    work_leg: WorkLeg,
    waits_started: u64,
    thinking_seed: u64,
    local_seed: u32,
    local_bouts: u64,
    // The ordinal identifies a performance within the active pack, independent
    // of the observation clock. Freeze the outgoing choice while it settles.
    local_preference: Option<usize>,
    local_override: Option<usize>,
    switched_local: bool,
    suspended_local: Option<(f64, bool)>,
    phase: f64,
    completed_cycle: bool,
    finishing_tool: bool,
    visible: bool,
    x_angle: f64,
    y_angle: f64,
    walk_span: [f64; 2],
    last_stride_phase: f64,
    active_stride: Option<f64>,
    ride: Option<RideRoute>,
}

impl Motion {
    pub fn new() -> Self {
        Self::for_session("")
    }

    pub fn for_session(session: &str) -> Self {
        // Same UTF-16 FNV-1a as the original player's per-session cue variation.
        let seed = session.encode_utf16().fold(2166136261u32, |hash, ch| {
            (hash ^ u32::from(ch)).wrapping_mul(16777619)
        });
        Self {
            base: "waiting",
            calls: Vec::new(),
            closed: HashSet::new(),
            attention: None,
            playing: "waiting",
            previous: "offline",
            previous_phase: 0.0,
            slot_seconds: 0.0,
            session_seed: seed,
            walks_started: 0,
            work_leg: WorkLeg::default(),
            waits_started: 1,
            thinking_seed: draw_thinking_seed(),
            local_seed: draw_thinking_seed() as u32,
            local_bouts: 0,
            local_preference: None,
            local_override: None,
            switched_local: false,
            suspended_local: None,
            phase: 0.0,
            completed_cycle: false,
            finishing_tool: false,
            visible: true,
            x_angle: 1.83,
            y_angle: 1.57,
            walk_span: [0.0; 2],
            last_stride_phase: 0.0,
            active_stride: None,
            ride: None,
        }
    }

    pub fn slot(&self) -> &'static str {
        self.playing
    }

    pub fn phase(&self) -> f64 {
        self.phase
    }

    pub fn previous_slot(&self) -> &'static str {
        self.previous
    }

    pub fn slot_seconds(&self) -> f64 {
        self.slot_seconds
    }

    pub fn stopped_remaining_seconds(&self) -> Option<u64> {
        match self.playing {
            "stopped" => Some(stopped_countdown_at(self.slot_seconds)),
            "lifecycle.retired" if self.visible => Some(0),
            _ => None,
        }
    }

    pub fn forge_transition(&self) -> Option<(&'static str, f64, f64)> {
        const DURATION: f64 = 0.18;
        let phase = match (self.previous, self.playing) {
            (TOOL_LOCAL, TOOL_LOCAL_ATTENTION) | (TOOL_LOCAL_ATTENTION, TOOL_LOCAL) => self.phase,
            (TOOL_LOCAL_ATTENTION, "attention") => self.previous_phase,
            _ => return None,
        };
        (self.slot_seconds < DURATION).then_some((
            self.previous,
            phase,
            self.slot_seconds / DURATION,
        ))
    }

    pub fn walk_seed_and_bout(&self) -> (u32, u64) {
        (self.session_seed, self.walks_started.saturating_sub(1))
    }

    pub fn work_leg(&self) -> u64 {
        self.work_leg.index
    }

    pub fn locomotion_age(&self) -> f64 {
        if self.playing == "working" {
            self.slot_seconds - self.work_leg.started_at
        } else {
            self.slot_seconds
        }
    }

    fn advance_work_leg(&mut self, elapsed: f64, rolling: bool, turned: bool) {
        self.work_leg.remaining -= elapsed;
        self.work_leg.passed_edge |= turned;
        // Finish a ride's U-turn and give the bike room to straighten before dismounting.
        if self.work_leg.remaining <= 0.0
            && (!rolling || self.work_leg.passed_edge)
            && (0.12..=0.88).contains(&self.position().0)
        {
            self.work_leg = WorkLeg::new(
                self.session_seed,
                self.walks_started,
                self.work_leg.index.wrapping_add(1),
                self.slot_seconds + elapsed,
            );
        }
    }

    pub fn waiting_variation(&self) -> f64 {
        (f64::from(self.session_seed % 1021) / 1021.0
            + (self.waits_started.saturating_sub(1) % 3) as f64 / 3.0)
            .fract()
    }

    pub fn thinking_seed(&self) -> u64 {
        self.thinking_seed
    }

    pub fn local_tool_choice(&self) -> (u32, u64, Option<usize>) {
        (
            self.local_seed,
            self.local_bouts.saturating_sub(1),
            self.local_override,
        )
    }

    pub fn local_tool_preference(&self) -> Option<usize> {
        self.local_preference
    }

    pub fn set_local_tool_preference(&mut self, preference: Option<usize>) {
        self.local_preference = preference;
        if is_local_tool(self.playing) || self.suspended_local.is_some() {
            self.local_override = preference;
        }
    }

    pub fn restart_local_performance(&mut self) {
        if let Some(saved) = &mut self.suspended_local {
            *saved = (0.0, false);
            return;
        }
        self.phase = 0.0;
        self.slot_seconds = 0.0;
        self.completed_cycle = false;
        self.switched_local = true;
    }

    pub fn switched_local(&self) -> bool {
        self.switched_local
    }

    /// A transport interruption can hide a wait while its original clock keeps running.
    pub fn resume_disconnected_wait(&mut self) {
        debug_assert_eq!(self.playing, "offline");
        self.visible = true;
        self.base = "waiting";
        self.change_slot("waiting");
    }

    pub fn horizontal_speed_fraction(&self) -> f64 {
        self.x_angle.sin().abs()
    }

    pub fn ride_turn_phase(&self) -> Option<f64> {
        self.ride.as_ref().map(|ride| ride.turn)
    }

    pub fn visible(&self) -> bool {
        self.visible
    }

    pub fn departing(&self) -> bool {
        matches!(self.playing, "lifecycle.retired" | "lifecycle.deleted")
    }

    /// A fresh snapshot can already be partway through a wait.
    pub fn sync_observed_age(&mut self, age: f64) {
        if self.playing == "waiting" {
            self.slot_seconds = age.max(0.0);
        }
    }

    pub fn sync_stopped_age(&mut self, age: f64, first_observation: bool) {
        if self.playing == "stopped" {
            self.slot_seconds = self.slot_seconds.max(age).min(STOPPED_TIMEOUT);
            if self.slot_seconds >= STOPPED_TIMEOUT {
                self.select("lifecycle.retired");
                if first_observation {
                    // This stop expired before the character was ever displayed.
                    self.phase = 1.0;
                    self.visible = false;
                }
            }
        }
    }

    /// Apply a change in aggregate receiver state independently of the replay's call stack.
    /// The caller debounces identical observations, including recurring recent-tool snapshots.
    pub fn observe(&mut self, observation: Observation) {
        if self.playing == "lifecycle.deleted"
            || (self.playing == "lifecycle.retired"
                && matches!(observation, Observation::Stopped | Observation::Offline))
        {
            return;
        }
        self.visible = true;
        match observation {
            Observation::Stopped => self.apply(&Action::Stop),
            Observation::Offline => self.apply(&Action::Offline),
            Observation::Attention | Observation::Working => {
                self.finishing_tool = false;
                self.base = if observation == Observation::Attention {
                    "attention"
                } else {
                    "working"
                };
                self.select(self.base);
            }
            Observation::AttentionWithLocalTool => {
                self.finishing_tool = false;
                self.base = "attention";
                self.select(TOOL_LOCAL_ATTENTION);
            }
            Observation::Running(kind) => {
                let slot = kind.slot();
                if self.finishing_tool && self.playing == slot && kind != ToolKind::Local {
                    self.phase = 0.0;
                    self.slot_seconds = 0.0;
                    self.completed_cycle = false;
                }
                self.base = "waiting";
                self.finishing_tool = false;
                self.select(slot);
            }
            Observation::Waiting | Observation::Completed(_) => {
                self.base = "waiting";
                if let Observation::Completed(Some(kind)) = observation {
                    self.select(kind.slot());
                } else if observation == Observation::Completed(None)
                    && !self.playing.starts_with("tool.")
                {
                    self.base = "working";
                }
                self.finishing_tool = self.playing.starts_with("tool.")
                    && self.playing != TOOL_LOCAL_ATTENTION
                    && !(self.completed_cycle && self.phase < 1e-10);
                if !self.finishing_tool {
                    self.select(self.base);
                }
            }
        }
    }

    pub fn position(&self) -> (f64, f64) {
        (
            (1.0 - self.x_angle.cos()) * 0.5,
            (1.0 - self.y_angle.cos()) * 0.5,
        )
    }

    pub fn facing_right(&self) -> bool {
        self.x_angle.sin() >= 0.0
    }

    pub fn set_walk_span(&mut self, span: [f64; 2]) {
        if self.walk_span != span {
            self.ride = None;
        }
        self.walk_span = span;
    }

    /// Transfer the displayed route without touching the receiving session's clocks or state.
    pub fn copy_route_from(&mut self, other: &Self) {
        self.x_angle = other.x_angle;
        self.y_angle = other.y_angle;
        self.walk_span = other.walk_span;
        self.ride.clone_from(&other.ride);
    }

    pub fn stride_phase(&self) -> f64 {
        if self.walk_span[0] > 0.0 && self.slot_seconds == 0.0 {
            self.last_stride_phase
        } else {
            self.phase
        }
    }

    /// Tangent in the desktop's pixel coordinates, including the new heading at a pivot.
    pub fn ground_direction(&self) -> [f64; 2] {
        if let Some(ride) = &self.ride {
            return ride.tangent;
        }
        let x = if self.facing_right() {
            self.walk_span[0]
        } else {
            -self.walk_span[0]
        };
        let y = self.y_angle.sin() * DEPTH_RATE * self.walk_span[1];
        let length = x.hypot(y).max(f64::EPSILON);
        [x / length, y / length]
    }

    /// Fit the final step into the actual distance remaining before the pivot.
    /// On exit use the same construction backwards. The authored entry contact
    /// is reached without reversing the feet or snapping to a particular frame.
    pub fn grounded_approach(&self, entry: f64) -> Option<f64> {
        let length = self.active_stride?;
        let zone = length * 1.3;
        if let Some(ride) = &self.ride {
            let width = self.walk_span[0];
            let x = self.position().0 * width;
            let right_edge = x > width / 2.0;
            let distance = (x.min(width - x) - ride.course.radius).max(0.0);
            return Some(self.match_turn_entry(
                entry,
                distance,
                length,
                right_edge == self.facing_right(),
            ));
        }
        let angle = self.x_angle.rem_euclid(std::f64::consts::PI);
        let approaching = angle > std::f64::consts::FRAC_PI_2;
        let edge_angle = angle.min(std::f64::consts::PI - angle);
        let remaining = (0.14_f64.asin().cos() - edge_angle.cos()).max(0.0);
        if self.walk_span[0] * remaining / 2.0 >= zone {
            return Some(self.phase);
        }
        let depth = remaining * DEPTH_RATE;
        let start = if approaching {
            self.y_angle
        } else {
            self.y_angle - depth
        };
        let distance = self.arc_length(start, depth);
        Some(self.match_turn_entry(entry, distance, length, approaching))
    }

    fn match_turn_entry(&self, entry: f64, distance: f64, length: f64, approaching: bool) -> f64 {
        let t = (1.0 - distance / (length * 1.3)).clamp(0.0, 1.0);
        let target = entry
            + if approaching {
                -distance / length
            } else {
                distance / length
            };
        let error = target - self.phase;
        (self.phase + (error - error.round()) * t * t * (3.0 - 2.0 * t)).rem_euclid(1.0)
    }

    /// Re-run an exhibition scenario in place, preserving the heading on both axes.
    pub fn restart_at_current_position(&mut self) {
        *self = Self {
            x_angle: self.x_angle,
            y_angle: self.y_angle,
            ride: self.ride.clone(),
            walk_span: self.walk_span,
            last_stride_phase: self.last_stride_phase,
            session_seed: self.session_seed,
            local_seed: self.local_seed,
            local_bouts: self.local_bouts,
            local_preference: self.local_preference,
            walks_started: self.walks_started,
            waits_started: self.waits_started,
            ..Self::new()
        };
    }

    /// Move the path's origin to the dropped point, retaining the current direction.
    pub fn set_position(&mut self, x: f64, y: f64) {
        self.ride = None;
        fn angle(value: f64, previous: f64) -> f64 {
            if !value.is_finite() {
                return previous;
            }
            let next = (1.0 - 2.0 * value.clamp(0.0, 1.0)).acos();
            if previous.sin() >= 0.0 {
                next
            } else {
                TAU - next
            }
        }
        self.x_angle = angle(x, self.x_angle);
        self.y_angle = angle(y, self.y_angle);
    }

    fn select(&mut self, slot: &'static str) {
        if self.playing != slot {
            self.change_slot(slot);
            if slot == "waiting" {
                self.thinking_seed = draw_thinking_seed();
            }
        }
    }

    fn change_slot(&mut self, slot: &'static str) {
        self.switched_local = false;
        self.previous = self.playing;
        self.previous_phase = self.phase;
        self.active_stride = None;
        self.playing = slot;
        self.slot_seconds = 0.0;
        if slot == "working" {
            self.walks_started = self.walks_started.wrapping_add(1);
            self.work_leg = WorkLeg::new(self.session_seed, self.walks_started, 0, 0.0);
        } else if slot == "waiting" {
            self.waits_started = self.waits_started.wrapping_add(1);
        }
        if is_local_tool(slot) {
            if is_local_tool(self.previous) {
                return;
            }
            self.local_override = self.local_preference;
            if let Some((phase, completed)) = self.suspended_local.take() {
                self.phase = phase;
                self.completed_cycle = completed;
                return;
            }
            self.local_bouts = self.local_bouts.wrapping_add(1);
        } else if matches!(slot, "offline" | "attention") {
            if is_local_tool(self.previous) {
                self.suspended_local = Some((self.phase, self.completed_cycle));
            }
        } else {
            self.suspended_local = None;
        }
        self.phase = 0.0;
        self.completed_cycle = false;
    }

    pub fn apply(&mut self, action: &Action) {
        if self.playing == "lifecycle.deleted" {
            return;
        }
        if self.playing == "lifecycle.retired" {
            match action {
                Action::Delete => {
                    // Promote an existing exit to a permanent one without replaying it.
                    self.playing = "lifecycle.deleted";
                    self.base = self.playing;
                    return;
                }
                Action::Stop | Action::Offline | Action::Resume => return,
                _ => {}
            }
        }
        match action {
            Action::Begin | Action::Stop | Action::Offline | Action::Delete => {
                self.calls.clear();
                self.closed.clear();
                self.attention = None;
                self.finishing_tool = false;
                self.base = match action {
                    Action::Stop => "stopped",
                    Action::Offline => "offline",
                    Action::Delete => "lifecycle.deleted",
                    _ => "waiting",
                };
                // Only a new state or turn can reset the retirement deadline.
                if self.playing != self.base || matches!(action, Action::Begin) {
                    self.visible = true;
                    if matches!(action, Action::Begin) && self.playing == "waiting" {
                        self.previous = "offline";
                        self.thinking_seed = draw_thinking_seed();
                        self.phase = 0.0;
                        self.slot_seconds = 0.0;
                        self.completed_cycle = false;
                    }
                }
            }
            Action::Working | Action::Wait => {
                self.base = if matches!(action, Action::Working) {
                    "working"
                } else {
                    "waiting"
                };
                self.visible = true;
                if self.base == "working" {
                    self.finishing_tool = false;
                }
            }
            Action::ToolStart { call, kind } => {
                if self.closed.contains(call) || self.calls.iter().any(|(id, _)| id == call) {
                    return;
                }
                self.calls.push((call.clone(), *kind));
                self.base = "waiting";
                self.finishing_tool = false;
                self.visible = true;
            }
            Action::ToolEnd { call } => {
                if !self.closed.insert(call.clone()) {
                    return;
                }
                let Some(index) = self.calls.iter().position(|(id, _)| id == call) else {
                    return;
                };
                let (_, kind) = self.calls.remove(index);
                // Retain only the outgoing visual. Logical calls have already finished.
                self.finishing_tool = self.calls.is_empty()
                    && self.attention.is_none()
                    && self.playing == kind.slot()
                    && !(self.completed_cycle && self.phase < 1e-10);
            }
            Action::Attention | Action::RequestInput => {
                self.attention = Some(if matches!(action, Action::RequestInput) {
                    Attention::Input
                } else {
                    Attention::Blocking
                });
                self.finishing_tool = false;
                self.visible = true;
            }
            Action::Resume => self.attention = None,
            // The host owns pack selection and resources. No clock or position reset.
            Action::SwitchPack => return,
        }
        if let Some(attention) = &self.attention {
            let local = self.calls.iter().any(|(_, kind)| *kind == ToolKind::Local);
            self.select(if *attention == Attention::Input && local {
                TOOL_LOCAL_ATTENTION
            } else {
                "attention"
            });
            if !local {
                self.suspended_local = None;
            }
        } else if let Some((_, kind)) = self.calls.last() {
            self.select(kind.slot());
        } else if !self.finishing_tool {
            self.select(self.base);
        }
    }

    fn roam(&mut self, seconds: f64, measure: bool) -> f64 {
        // Advance depth by horizontal travel, as in the original walker. Both
        // axes brake together for the front-facing pivot. Integrating |sin(x)|
        // exactly keeps the same route even when a render tick arrives late.
        let half_turn = std::f64::consts::PI;
        let distance = |angle: f64| {
            2.0 * (angle / half_turn).floor() + 1.0 - angle.rem_euclid(half_turn).cos()
        };
        let end = self.x_angle + seconds * TAU / 54.0;
        let traveled = distance(end) - distance(self.x_angle);
        let depth = traveled * DEPTH_RATE;
        let pixels = if measure {
            self.arc_length(self.y_angle, depth)
        } else {
            0.0
        };
        self.y_angle = (self.y_angle + depth).rem_euclid(TAU);
        self.x_angle = end.rem_euclid(TAU);
        pixels
    }

    fn roll(&mut self, clock_pixels: f64) -> f64 {
        let position = self.position();
        let right = self.facing_right();
        let downhill = self.y_angle.sin() >= 0.0;
        let route = self.ride.get_or_insert_with(|| RideRoute {
            course: Arc::new(RideCourse::through(
                position,
                right,
                downhill,
                self.walk_span,
            )),
            clock: 0.0,
            road: 0.0,
            tangent: [1.0, 0.0],
            turn: 0.0,
        });
        route.clock += clock_pixels;
        let (t, road) = route.course.sample_at(route.clock);
        let travel = road - route.road;
        route.road = road;
        let (x, y, turn) = route.course.point(t);
        let before = route.course.point(t - 1e-5);
        let after = route.course.point(t + 1e-5);
        let dx = after.0 - before.0;
        let dy = after.1 - before.1;
        let length = dx.hypot(dy).max(f64::EPSILON);
        route.tangent = [dx / length, dy / length];
        route.turn = turn;
        // Both modes share their exact screen position and outgoing facing.
        // The walking oscillator can take over at this coordinate immediately.
        let angle = |value: f64, span: f64, forward: bool| {
            let a = (1.0 - 2.0 * (value / span).clamp(0.0, 1.0)).acos();
            if forward { a } else { TAU - a }
        };
        self.x_angle = angle(x, self.walk_span[0], dx >= 0.0);
        self.y_angle = angle(y, self.walk_span[1], dy >= 0.0);
        travel
    }

    /// Integrate the screen-space tangent over depth angle. Whole periods are
    /// identical; even a resume after hours requires only bounded work.
    fn arc_length(&self, start: f64, depth: f64) -> f64 {
        let [width, height] = self.walk_span;
        let period = std::f64::consts::PI;
        let integrate = |start: f64, span: f64| {
            let n = (span / (period / 8.0)).ceil().max(1.0) as usize;
            let step = span / n as f64;
            (0..n)
                .map(|i| {
                    let mid = start + (i as f64 + 0.5) * step;
                    let half = step / 2.0;
                    let speed = |angle: f64| (width / DEPTH_RATE).hypot(height * angle.sin()) / 2.0;
                    // Two-node Gaussian quadrature.
                    half * (speed(mid - half / 3.0_f64.sqrt()) + speed(mid + half / 3.0_f64.sqrt()))
                })
                .sum::<f64>()
        };
        let whole = (depth / period).floor();
        let full = if whole > 0.0 {
            whole * integrate(0.0, period)
        } else {
            0.0
        };
        full + integrate(start, depth.rem_euclid(period))
    }

    pub fn advance<C: Into<ClipClock>>(&mut self, seconds: f64, timing: impl Fn(&Motion) -> C) {
        self.advance_with_roaming(seconds, true, timing);
    }

    pub fn advance_with_roaming<C: Into<ClipClock>>(
        &mut self,
        seconds: f64,
        allow_roaming: bool,
        timing: impl Fn(&Motion) -> C,
    ) {
        if !seconds.is_finite() || seconds < 0.0 || !self.visible {
            return;
        }
        let mut remaining = seconds;
        if self.finishing_tool {
            let period = timing(self).into().period;
            let to_rest = (1.0 - self.phase) * period.max(0.0);
            if to_rest <= remaining + 1e-10 {
                remaining = (remaining - to_rest).max(0.0);
                self.finishing_tool = false;
                self.select(self.base);
            }
        }
        if self.playing == "stopped" {
            let to_exit = STOPPED_TIMEOUT - self.slot_seconds;
            if remaining + 1e-10 >= to_exit {
                remaining = (remaining - to_exit).max(0.0);
                self.select("lifecycle.retired");
            }
        }
        let ClipClock {
            period,
            loops,
            stride,
            rolling,
        } = timing(self).into();
        let stride = stride.filter(|length| {
            length.is_finite()
                && *length >= 0.000_001
                && period.is_finite()
                && period > 0.0
                && self.walk_span[0] > 0.0
        });
        if self.active_stride.is_none() && stride.is_some() && self.slot_seconds > 0.0 {
            // A calibrated pack can replace a time-driven one mid-step.
            self.last_stride_phase = self.phase;
        }
        self.active_stride = stride;
        let mut travel = 0.0;
        if self.playing == "working" && allow_roaming {
            let was_right = self.facing_right();
            // Ease out of the planted pose without accruing steps in place.
            let launch = |time: f64| {
                const RAMP: f64 = 0.22;
                let t = (time / RAMP).min(1.0);
                RAMP * t * t * (1.0 - t / 3.0) + (time - RAMP).max(0.0)
            };
            let walk_time = if let Some(length) = stride {
                // At mid-screen, a flat stride covers its authored length in
                // its own clip period. Wider work areas take longer to cross.
                let peak = self.walk_span[0] * std::f64::consts::PI / 54.0;
                let cadence = length / period / peak;
                (launch(self.slot_seconds + remaining) - launch(self.slot_seconds)) * cadence
            } else {
                remaining
            };
            if rolling
                && let Some(length) = stride
                && self.walk_span[1] > 0.0
            {
                let clock_pixels =
                    (launch(self.slot_seconds + remaining) - launch(self.slot_seconds)) * length
                        / period;
                travel = self.roll(clock_pixels);
            } else {
                self.ride = None;
                travel = self.roam(walk_time, stride.is_some());
            }
            if self.walk_span[0] > 0.0 {
                self.advance_work_leg(remaining, rolling, self.facing_right() != was_right);
            }
        }
        self.slot_seconds += remaining;
        if let Some(length) = stride
            && self.playing == "working"
        {
            self.last_stride_phase = (self.last_stride_phase + travel / length).rem_euclid(1.0);
            self.phase = self.last_stride_phase;
            return;
        }
        let departing = self.departing();
        if departing && (!period.is_finite() || period <= 0.0) {
            self.visible = false;
            return;
        }
        if period.is_finite() && period > 0.0 {
            let next = self.phase + remaining / period;
            // A final frame may be held for a non-looping base clip. Real tool calls
            // keep repeating until they end; departure is always a single pass.
            if self.playing.starts_with("tool.") || (loops && !departing) {
                self.completed_cycle |= next >= 1.0 - 1e-10;
                self.phase = if (next.round() - next).abs() < 1e-10 {
                    0.0
                } else {
                    next.fract()
                };
            } else {
                self.phase = next.min(1.0);
                if departing && self.phase >= 1.0 - 1e-10 {
                    self.visible = false;
                }
            }
        }
    }
}

#[derive(Debug, Deserialize)]
struct Cue {
    at_ms: u64,
    #[serde(flatten)]
    action: Action,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    pub session: String,
    pub title: String,
    duration_ms: u64,
    events: Vec<Cue>,
    #[serde(skip)]
    elapsed: f64,
    #[serde(skip)]
    next: usize,
}

impl Scenario {
    pub fn parse(input: &str) -> Result<Self, String> {
        let scene: Self = serde_json::from_str(input).map_err(|e| e.to_string())?;
        if scene.session.trim().is_empty() || scene.title.trim().is_empty() {
            return Err("录像需要会话 ID 和标题".into());
        }
        if scene.duration_ms == 0 || scene.events.is_empty() {
            return Err("录像需要正时长和至少一个事件".into());
        }
        let mut previous = 0;
        for cue in &scene.events {
            if cue.at_ms < previous || cue.at_ms > scene.duration_ms {
                return Err("录像事件时间须顺序排列且位于录像时长内".into());
            }
            if let Action::ToolStart { call, .. } | Action::ToolEnd { call } = &cue.action
                && call.trim().is_empty()
            {
                return Err("工具事件需要调用 ID".into());
            }
            previous = cue.at_ms;
        }
        Ok(scene)
    }

    pub fn elapsed_seconds(&self) -> f64 {
        self.elapsed
    }

    pub fn finished(&self) -> bool {
        self.elapsed >= self.duration_ms as f64 / 1000.0
    }

    pub fn reset(&mut self) {
        self.next = 0;
        self.elapsed = 0.0;
    }

    /// Integrate up to each cue before applying it, independent of timer cadence.
    /// The next segment samples the newly selected pack's clip duration.
    pub fn advance<C: Into<ClipClock>>(
        &mut self,
        seconds: f64,
        motion: &mut Motion,
        pack_index: &mut usize,
        pack_count: usize,
        allow_roaming: bool,
        timing: impl Fn(usize, &Motion) -> C,
    ) {
        if !seconds.is_finite() || seconds < 0.0 || pack_count == 0 {
            return;
        }
        let end = self.elapsed + seconds;
        let mut cursor = self.elapsed;
        while let Some(cue) = self.events.get(self.next) {
            let at = cue.at_ms as f64 / 1000.0;
            if at > end + 1e-10 {
                break;
            }
            motion.advance_with_roaming((at - cursor).max(0.0), allow_roaming, |slot| {
                timing(*pack_index, slot)
            });
            if matches!(cue.action, Action::SwitchPack) {
                if motion.slot() != "lifecycle.deleted" && !(motion.departing() && motion.visible())
                {
                    *pack_index = (*pack_index + 1) % pack_count;
                }
            } else {
                motion.apply(&cue.action);
            }
            self.next += 1;
            cursor = at;
        }
        motion.advance_with_roaming((end - cursor).max(0.0), allow_roaming, |slot| {
            timing(*pack_index, slot)
        });
        self.elapsed = end;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEMO: &str = include_str!("../scenarios/demo.json");
    fn clock(_: &Motion) -> (f64, bool) {
        (1.0, true)
    }
    fn tool(call: &str, kind: ToolKind) -> Action {
        Action::ToolStart {
            call: call.into(),
            kind,
        }
    }
    fn end(call: &str) -> Action {
        Action::ToolEnd { call: call.into() }
    }
    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-8, "{a} vs {b}");
    }

    #[test]
    fn each_wait_keeps_its_shuffle_seed_until_the_next_wait_or_turn() {
        let mut m = Motion::for_session("one-session");
        let mut fresh_wait = false;
        let mut fresh_turn = false;
        for _ in 0..8 {
            let previous = m.thinking_seed();
            m.apply(&Action::Working);
            m.apply(&Action::Wait);
            let choice = m.thinking_seed();
            fresh_wait |= choice != previous;
            m.advance(180.0, clock);
            m.apply(&Action::Wait);
            m.apply(&Action::SwitchPack);
            assert_eq!(m.thinking_seed(), choice);

            m.apply(&Action::Begin);
            fresh_turn |= m.thinking_seed() != choice;
        }
        assert!(fresh_wait && fresh_turn);
    }

    #[test]
    fn planted_phase_tracks_pixels_holds_for_tools_and_reanchors_after_a_drag_or_resize() {
        let timing = |m: &Motion| ClipClock {
            period: 1.0,
            loops: true,
            stride: (m.slot() == "working").then_some(70.0),
            rolling: false,
        };
        let mut m = Motion::new();
        m.set_walk_span([1600.0, 0.0]);
        m.apply(&Action::Working);
        let x = m.position().0;
        m.advance(2.7, timing);
        close(m.phase(), ((m.position().0 - x) * 1600.0 / 70.0).fract());
        let phase = m.phase();
        let position = m.position();
        m.advance_with_roaming(1.0, false, timing);
        assert_eq!(m.position(), position);
        close(m.phase(), phase);
        m.set_walk_span([2100.0, 900.0]);
        m.set_position(0.25, 0.6);
        let dropped = m.position();
        m.advance(0.0, timing);
        close(m.phase(), phase);
        m.observe(Observation::Running(ToolKind::Local));
        m.advance(1.43, timing);
        assert_eq!(m.position(), dropped);
        close(m.phase(), 0.43);
        m.observe(Observation::Working);
        m.advance(0.0, timing);
        close(m.phase(), phase);
    }

    #[test]
    fn diagonal_ground_distance_is_independent_of_render_cadence_at_a_turn() {
        let timing = |_: &Motion| ClipClock {
            period: 1.0,
            loops: true,
            stride: Some(85.0),
            rolling: false,
        };
        let run = |slices: usize| {
            let mut m = Motion::new();
            m.set_walk_span([2200.0, 980.0]);
            m.set_position(0.99, 0.45);
            m.apply(&Action::Working);
            for _ in 0..slices {
                m.advance(4.5 / slices as f64, timing);
            }
            m
        };
        let full = run(1);
        let divided = run(1200);
        close(full.position().0, divided.position().0);
        close(full.position().1, divided.position().1);
        assert!((full.phase() - divided.phase()).abs() < 1e-6);
        assert!(!full.facing_right());
    }

    fn ride_clock(_: &Motion) -> ClipClock {
        ClipClock {
            period: 1.0,
            loops: true,
            stride: Some(141.0),
            rolling: true,
        }
    }

    #[test]
    fn riding_crosses_level_and_sloped_runs_and_keeps_moving_through_both_hairpins() {
        let [w, h] = [1580.0, 820.0];
        let mut m = Motion::new();
        m.set_walk_span([w, h]);
        m.set_position(0.42, 0.54);
        m.apply(&Action::Working);
        m.advance(35.0, ride_clock);
        let mut flat = [0, 0];
        let mut sloped = [0, 0];
        let mut apex = [false, false];
        let mut last = m.position();
        let mut tangent = m.ground_direction();
        let mut wheel = m.phase();
        for _ in 0..(60 * 34) {
            m.advance(1.0 / 60.0, ride_clock);
            let position = m.position();
            let next = m.ground_direction();
            let distance = ((position.0 - last.0) * w).hypot((position.1 - last.1) * h);
            let wheel_distance = (m.phase() - wheel).rem_euclid(1.0) * 141.0;
            assert!((wheel_distance - distance).abs() < 0.015);
            assert!((1.88..2.40).contains(&distance), "distance {distance}");
            assert!(next[0] * tangent[0] + next[1] * tangent[1] > 0.995);
            assert!((0.0..=1.0).contains(&position.0) && (0.0..=1.0).contains(&position.1));
            let turn = m.ride_turn_phase().unwrap();
            if turn > 0.98 {
                assert!((1.90..1.96).contains(&distance), "apex speed {distance}");
                assert!(next[1].abs() > 0.995);
                let toward_right_edge = position.0 > 0.5;
                let gap = if toward_right_edge {
                    1.0 - position.0
                } else {
                    position.0
                };
                assert!(gap * w < 0.1);
                apex[usize::from(toward_right_edge)] = true;
            } else if turn == 0.0 {
                assert!((2.30..2.40).contains(&distance), "cruise speed {distance}");
                if next[1].abs() < 1e-6 {
                    flat[usize::from(m.facing_right())] += 1;
                } else if next[1].abs() > 0.35 {
                    sloped[usize::from(next[1] > 0.0)] += 1;
                }
            }
            last = position;
            tangent = next;
            wheel = m.phase();
        }
        assert_eq!(apex, [true, true]);
        assert!(flat.into_iter().chain(sloped).all(|samples| samples >= 30));
    }

    #[test]
    fn a_ride_reanchors_after_a_drop_or_resize_and_hands_its_position_back_to_walking() {
        for span in [[1600.0, 800.0], [540.0, 1200.0], [1.0, 1.0]] {
            for (x, y) in [(0.0, 0.0), (1.0, 1.0), (0.03, 0.8), (0.44, 0.52)] {
                let mut m = Motion::new();
                m.apply(&Action::Working);
                m.set_walk_span(span);
                m.set_position(x, y);
                m.advance(0.0, ride_clock);
                close(m.position().0, x);
                close(m.position().1, y);
                m.advance(0.52, ride_clock);
                let riding = m.position();
                m.set_walk_span([span[1], span[0]]);
                m.advance(0.0, ride_clock);
                close(m.position().0, riding.0);
                close(m.position().1, riding.1);
                m.advance_with_roaming(3.0, false, ride_clock);
                close(m.position().0, riding.0);
                close(m.position().1, riding.1);
                m.advance(0.0, clock);
                assert!(m.ride_turn_phase().is_none());
                close(m.position().0, riding.0);
                close(m.position().1, riding.1);
            }
        }
        let simulate = |slices| {
            let mut m = Motion::new();
            m.apply(&Action::Working);
            m.set_walk_span([1530.0, 806.0]);
            for _ in 0..slices {
                m.advance(75.0 / f64::from(slices), ride_clock);
            }
            m
        };
        let whole = simulate(1);
        let divided = simulate(4500);
        close(whole.position().0, divided.position().0);
        close(whole.position().1, divided.position().1);
        close(whole.phase(), divided.phase());
    }

    #[test]
    fn short_tool_finishes_its_cycle_and_uses_remaining_time_for_wait() {
        let mut m = Motion::new();
        m.apply(&tool("a", ToolKind::Local));
        m.advance(0.12, clock);
        m.apply(&end("a"));
        m.apply(&Action::Wait);
        m.advance(0.87, clock);
        assert_eq!(m.slot(), "tool.local");
        m.advance(0.51, clock);
        assert_eq!(m.slot(), "waiting");
        close(m.phase(), 0.5);
    }

    #[test]
    fn tool_cycles_and_settling_hold_position_until_walking_resumes() {
        for kind in [ToolKind::Local, ToolKind::Network] {
            let mut motion = Motion::new();
            motion.apply(&Action::Working);
            motion.advance(3.0, clock);
            let anchor = motion.position();
            let direction = motion.facing_right();

            motion.apply(&tool("call", kind));
            motion.advance(20.25, clock);
            assert_eq!(motion.position(), anchor);
            assert_eq!(motion.facing_right(), direction);
            close(motion.phase(), 0.25);
            motion.apply(&end("call"));
            motion.advance(0.5, clock);
            assert_eq!(motion.slot(), kind.slot());
            close(motion.phase(), 0.75);
            assert_eq!(motion.position(), anchor);
            motion.advance(0.5, clock);
            assert_eq!(motion.slot(), "waiting");
            assert_eq!(motion.position(), anchor);

            motion.apply(&Action::Working);
            motion.advance(0.5, clock);
            let mut walking = Motion::new();
            walking.apply(&Action::Working);
            walking.advance(3.5, clock);
            close(motion.position().0, walking.position().0);
            close(motion.position().1, walking.position().1);
            assert_ne!(motion.position(), anchor);
        }
    }

    #[test]
    fn concurrent_calls_and_approval_interrupt_without_stale_tail() {
        let mut m = Motion::new();
        m.apply(&tool("a", ToolKind::Local));
        m.apply(&tool("b", ToolKind::Network));
        m.advance(13.4, clock);
        assert_eq!(m.slot(), "tool.network");
        m.apply(&end("b"));
        assert_eq!(m.slot(), "tool.local");
        m.apply(&end("a"));
        m.apply(&Action::Attention);
        m.advance(20.0, clock);
        assert_eq!(m.slot(), "attention");
        m.apply(&tool("c", ToolKind::Network));
        assert_eq!(m.slot(), "attention");
        m.apply(&Action::Resume);
        assert_eq!(m.slot(), "tool.network");
        m.apply(&end("a"));
        assert_eq!(m.slot(), "tool.network");
    }

    #[test]
    fn stopped_lens_counts_remaining_seconds_until_bloom_and_clears_on_resume() {
        let mut m = Motion::new();
        assert_eq!(m.stopped_remaining_seconds(), None);
        m.apply(&Action::Stop);
        assert_eq!(
            m.stopped_remaining_seconds(),
            Some(STOPPED_TIMEOUT.ceil() as u64)
        );
        m.sync_stopped_age(STOPPED_TIMEOUT - 3.0, true);
        assert_eq!(m.stopped_remaining_seconds(), Some(3));
        for _ in 0..60 {
            m.advance(1.0 / 60.0, clock);
        }
        assert_eq!(m.stopped_remaining_seconds(), Some(2));
        m.sync_stopped_age(STOPPED_TIMEOUT - 3.0, false);
        m.apply(&Action::Stop);
        assert_eq!(m.stopped_remaining_seconds(), Some(2));
        m.advance(1.99, clock);
        assert_eq!(m.stopped_remaining_seconds(), Some(1));
        m.advance(0.01, clock);
        assert_eq!(m.slot(), "lifecycle.retired");
        assert_eq!(m.stopped_remaining_seconds(), Some(0));
        m.observe(Observation::Working);
        assert_eq!(m.stopped_remaining_seconds(), None);
        m.observe(Observation::Stopped);
        m.apply(&Action::Delete);
        assert_eq!(m.stopped_remaining_seconds(), None);
    }

    #[test]
    fn stopped_plays_one_seated_departure_at_the_deadline_then_can_resume() {
        let mut m = Motion::new();
        m.apply(&Action::Stop);
        m.advance(59.0, clock);
        m.apply(&Action::Stop);
        assert_eq!(m.slot(), "stopped");
        m.advance(1.0, clock);
        assert!(m.departing() && m.visible());
        assert_eq!(m.previous_slot(), "stopped");
        assert_eq!(m.phase(), 0.0);
        m.advance(0.6, clock);
        m.observe(Observation::Stopped);
        m.apply(&Action::Stop);
        close(m.phase(), 0.6);
        m.advance(0.4, clock);
        assert!(!m.visible());
        m.observe(Observation::Stopped);
        m.advance(60.0, clock);
        assert!(!m.visible());
        m.apply(&Action::Begin);
        assert_eq!(m.slot(), "waiting");
        assert!(m.visible());
    }

    #[test]
    fn resuming_cancels_a_stop_but_a_real_deletion_remains_terminal() {
        let mut m = Motion::new();
        for seconds in [59.9, 60.25] {
            m.observe(Observation::Stopped);
            m.advance(seconds, clock);
            m.observe(Observation::Working);
            m.advance(10.0, clock);
            assert_eq!(m.slot(), "working");
            assert!(m.visible());
        }
        m.apply(&Action::Stop);
        m.advance(60.4, clock);
        close(m.phase(), 0.4);
        m.apply(&Action::Delete);
        assert_eq!(m.slot(), "lifecycle.deleted");
        assert_eq!(m.previous_slot(), "stopped");
        close(m.phase(), 0.4);
        m.advance(0.59, clock);
        assert!(m.visible());
        m.advance(0.01, clock);
        m.apply(&Action::Begin);
        assert!(!m.visible());
        let mut missing = Motion::new();
        missing.apply(&Action::Stop);
        missing.advance(STOPPED_TIMEOUT, |_| (0.0, false));
        assert!(!missing.visible());
        missing.apply(&Action::Begin);
        missing.apply(&Action::Delete);
        missing.advance(0.0, |_| (0.0, false));
        assert!(!missing.visible());
    }

    #[test]
    fn drag_clamps_and_both_axes_move_with_a_continuous_turn() {
        let mut m = Motion::new();
        m.set_position(1.1, -0.1);
        assert_eq!(m.position(), (1.0, 0.0));
        m.apply(&Action::Working);
        m.advance(0.01, clock);
        let (x, y) = m.position();
        assert!(x < 1.0 && y > 0.0 && 1.0 - x < 0.00001);
        assert!(!m.facing_right());
        m.set_position(1.0, 0.5);
        m.advance(0.01, clock);
        assert!((m.position().1 - 0.5).abs() < 1e-6);
        m.set_position(0.4, 0.6);
        close(m.position().0, 0.4);
        close(m.position().1, 0.6);
        assert!(!m.facing_right());
        m.restart_at_current_position();
        close(m.position().0, 0.4);
        close(m.position().1, 0.6);
        assert!(!m.facing_right());
        assert_eq!(m.slot(), "waiting");
    }

    #[test]
    fn replays_independently_of_cadence_across_different_clip_durations() {
        let run = |steps: &[f64]| {
            let mut scenario = Scenario::parse(DEMO).unwrap();
            let mut m = Motion::new();
            let mut pack = 0;
            for dt in steps {
                scenario.advance(*dt, &mut m, &mut pack, 2, true, |i, _| {
                    (1.0 + i as f64, true)
                });
            }
            (m.slot(), m.phase(), m.position(), pack)
        };
        let one = run(&[6.3]);
        let many = run(&[0.1; 63]);
        assert_eq!((one.0, one.3), ("tool.local", 1));
        assert_eq!(one.0, many.0);
        close(one.1, many.1);
        close(one.2.0, many.2.0);
        close(one.2.1, many.2.1);
    }

    #[test]
    fn swap_at_an_event_keeps_exact_phase_position_and_session_identity() {
        let mut s = Scenario::parse(DEMO).unwrap();
        let mut m = Motion::new();
        let mut index = 0;
        let timing = |p, _: &Motion| (1.0 + p as f64, true);
        s.advance(4.999, &mut m, &mut index, 2, true, timing);
        assert_eq!(index, 0);
        let mut reference = Motion::new();
        reference.apply(&Action::Working);
        reference.advance(1.4, clock);
        reference.apply(&tool("compile-01", ToolKind::Local));
        reference.advance(3.6, clock);
        s.advance(0.001, &mut m, &mut index, 2, true, timing);
        assert_eq!(index, 1);
        assert_eq!(m.slot(), reference.slot());
        close(m.phase(), reference.phase());
        close(m.position().0, reference.position().0);
        close(m.position().1, reference.position().1);
        assert_eq!(s.session, "efishient-demo-01");
        s.advance(0.2, &mut m, &mut index, 2, true, timing);
        close(m.phase(), 0.7);
        s.advance(2.8, &mut m, &mut index, 2, true, timing);
        assert_eq!(m.slot(), "attention");
        s.advance(3.0, &mut m, &mut index, 2, true, timing);
        assert_eq!(m.slot(), "tool.local");
    }
}
