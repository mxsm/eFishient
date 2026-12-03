//! Optional, data-driven performances layered over the five-state session clock.
use crate::motion::{Motion, TOOL_LOCAL, is_local_tool};
use serde::Deserialize;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashSet};

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Playback {
    gaits: Vec<Gait>,
    #[serde(rename = "localTools")]
    local_tools: Vec<LocalTool>,
    thinking: Thinking,
    #[serde(skip)]
    thought_order: RefCell<ThoughtOrder>,
    departures: BTreeMap<String, String>,
    settles: BTreeMap<String, String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocalTool {
    pub clip: String,
    #[serde(default, deserialize_with = "present_value")]
    pub attention: Option<String>,
    #[serde(default, deserialize_with = "present_value")]
    pub settle: Option<String>,
    #[serde(default, deserialize_with = "present_value")]
    pub departure: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Gait {
    clip: String,
    turn: Option<String>,
    #[serde(default)]
    entry: f64,
    #[serde(default, deserialize_with = "present_value")]
    stride: Option<Stride>,
    /// Source pixels traveled during one complete wheel animation cycle.
    #[serde(default, rename = "rollDistance", deserialize_with = "present_value")]
    roll_distance: Option<f64>,
}

impl Gait {
    /// Sample the same authored edge turn in ordinary work and a pinned riding preview.
    fn pose(&self, motion: &Motion) -> (&str, f64) {
        let distance_driven = self.stride.is_some() || self.roll_distance.is_some();
        let phase = if distance_driven {
            motion.stride_phase()
        } else {
            motion.phase()
        };
        let Some(turn) = &self.turn else {
            return (&self.clip, phase);
        };
        if self.roll_distance.is_some()
            && let Some(turning) = motion.ride_turn_phase()
        {
            return if turning > 0.0 {
                (turn, turning)
            } else {
                (
                    &self.clip,
                    motion.grounded_approach(self.entry).unwrap_or(phase),
                )
            };
        }
        let speed = motion.horizontal_speed_fraction();
        if speed < 0.14 {
            return (turn, smooth(1.0 - speed / 0.14));
        }
        if distance_driven && let Some(approach) = motion.grounded_approach(self.entry) {
            return (&self.clip, approach);
        }
        let blend = smooth((0.22 - speed) / 0.08);
        let error = self.entry - phase;
        let approach = (phase + (error - error.round()) * blend).rem_euclid(1.0);
        (&self.clip, approach)
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Stride {
    pub length: f64,
    pub contacts: Vec<[f64; 2]>,
    #[serde(default, deserialize_with = "present_value")]
    pub turn_contacts: Option<Vec<[f64; 2]>>,
}

// Optional metadata may be omitted. If supplied, it must be a typed JSON value.
pub(crate) fn present_value<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    input: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(input).map(Some)
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Thinking {
    Random(Vec<String>),
    Scheduled(Vec<Stage>),
}

impl Default for Thinking {
    fn default() -> Self {
        Self::Random(Vec::new())
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stage {
    start: f64,
    period: Option<f64>,
    cues: Vec<Cue>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Cue {
    at: f64,
    #[serde(default)]
    jitter: f64,
    #[serde(default)]
    offset: usize,
    choices: Vec<Choice>,
    once: Option<Choice>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Choice {
    clip: String,
    duration: f64,
}

fn smooth(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

const MAX_PERFORMANCES: usize = 64;

const SHUFFLE_STEP: u64 = 0x9e37_79b9_7f4a_7c15;

fn draw_index(state: &mut u64, length: usize) -> usize {
    *state = state.wrapping_add(SHUFFLE_STEP);
    let mut value = *state;
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((value ^ (value >> 31)) % length as u64) as usize
}

/// Recreate any round directly, including the handover from the previous round.
fn shuffle_round(order: &mut [usize], seed: u64, round: u64) {
    for (i, slot) in order.iter_mut().enumerate() {
        *slot = i;
    }
    if order.len() == 2 {
        order.rotate_left((seed & 1) as usize);
        return;
    }
    let round_seed = |n: u64| n.wrapping_mul(SHUFFLE_STEP) ^ seed;
    let mut state = round_seed(round);
    for i in (1..order.len()).rev() {
        order.swap(i, draw_index(&mut state, i + 1));
    }
    // The first Fisher–Yates draw fixes the last item. Swapping the first
    // two leaves that last item intact for the next round's boundary check.
    if order.len() >= 3
        && round > 0
        && order[0] == draw_index(&mut round_seed(round - 1), order.len())
    {
        order.swap(0, 1);
    }
}

fn performance_index(seed: u32, bout: u64, length: usize) -> usize {
    let mut order = [0; MAX_PERFORMANCES];
    shuffle_round(&mut order[..length], u64::from(seed), bout / length as u64);
    order[(bout % length as u64) as usize]
}

#[derive(Debug, Default)]
struct ThoughtOrder {
    round: Option<(u64, u64)>,
    indices: Vec<usize>,
}

impl ThoughtOrder {
    fn for_round(&mut self, seed: u64, round: u64, count: usize) -> &[usize] {
        if self.round != Some((seed, round)) {
            self.indices.resize(count, 0);
            shuffle_round(&mut self.indices, seed, round);
            self.round = Some((seed, round));
        }
        &self.indices
    }
}

impl Playback {
    pub fn local_tools(&self) -> &[LocalTool] {
        &self.local_tools
    }

    pub fn local_tool(&self, motion: &Motion) -> Option<&LocalTool> {
        if self.local_tools.is_empty() {
            return None;
        }
        let (seed, bout, fixed) = motion.local_tool_choice();
        let n = self.local_tools.len();
        Some(
            &self.local_tools[fixed
                .filter(|i| *i < n)
                .unwrap_or_else(|| performance_index(seed, bout, n))],
        )
    }

    fn outgoing_departure(&self, motion: &Motion) -> Option<&str> {
        let from = motion.previous_slot();
        if is_local_tool(from)
            && let Some(tool) = self.local_tool(motion)
        {
            if from == TOOL_LOCAL {
                return tool.departure.as_deref();
            }
            if tool.attention.is_some()
                && let Some(clip) = self.departure(from)
            {
                return Some(clip);
            }
            return self.departure("attention");
        }
        self.departure(from)
    }

    pub fn outgoing_settle(&self, motion: &Motion) -> Option<&str> {
        let from = motion.previous_slot();
        if from == TOOL_LOCAL
            && let Some(tool) = self.local_tool(motion)
        {
            return tool.settle.as_deref();
        }
        self.settles.get(from).map(String::as_str)
    }

    pub fn departure(&self, from: &str) -> Option<&str> {
        self.departures.get(from).map(String::as_str)
    }

    pub fn validate_strides(
        &self,
        dimensions: impl Fn(&str) -> (usize, [u32; 2]),
    ) -> Result<(), String> {
        for gait in &self.gaits {
            let (count, [width, _]) = dimensions(&gait.clip);
            if let Some(distance) = gait.roll_distance
                && (gait.stride.is_some()
                    || count < 2
                    || distance <= 0.0
                    || distance > 2.0 * f64::from(width))
            {
                return Err(format!("步态 {} 的车轮滚动距离无效", gait.clip));
            }
            let Some(stride) = &gait.stride else { continue };
            let valid = |clip: &str, points: &[[f64; 2]]| {
                let (n, [w, h]) = dimensions(clip);
                points.len() == n
                    && points.iter().all(|[x, y]| {
                        (0.0..f64::from(w)).contains(x) && (0.0..f64::from(h)).contains(y)
                    })
            };
            let valid_cycle = stride.length > 0.0
                && stride.length <= f64::from(width) * 2.0
                && count >= 2
                && count.is_multiple_of(2);
            if !valid_cycle
                || !valid(&gait.clip, &stride.contacts)
                || !match (&gait.turn, &stride.turn_contacts) {
                    (Some(clip), Some(points)) => valid(clip, points),
                    (None, None) => true,
                    _ => false,
                }
            {
                return Err(format!("步态 {} 的步幅或支撑点无效", gait.clip));
            }
        }
        Ok(())
    }

    pub fn stride(&self, motion: &Motion) -> Option<(&str, Option<&str>, f64, &Stride)> {
        let gait = self.gait(motion)?;
        Some((
            &gait.clip,
            gait.turn.as_deref(),
            gait.entry,
            gait.stride.as_ref()?,
        ))
    }

    pub fn cycle_distance(&self, motion: &Motion) -> Option<(&str, f64)> {
        let gait = self.gait(motion)?;
        let distance = gait
            .roll_distance
            .or_else(|| gait.stride.as_ref().map(|s| s.length))?;
        Some((&gait.clip, distance))
    }

    pub fn rolling(&self, motion: &Motion) -> bool {
        self.gait(motion).is_some_and(|g| g.roll_distance.is_some())
    }

    pub fn rolling_turn(&self, clip: &str) -> bool {
        self.gaits
            .iter()
            .any(|g| g.roll_distance.is_some() && g.turn.as_deref() == Some(clip))
    }

    pub fn roll_distance(&self, clip: &str) -> Option<f64> {
        self.gaits.iter().find(|g| g.clip == clip)?.roll_distance
    }

    pub fn rolling_pose(&self, clip: &str, motion: &Motion) -> Option<(&str, f64)> {
        let gait = self
            .gaits
            .iter()
            .find(|g| g.clip == clip && g.roll_distance.is_some())?;
        Some(gait.pose(motion))
    }

    pub fn validate(&self, exists: impl Fn(&str) -> bool) -> Result<(), String> {
        let reference = |name: &str| {
            if exists(name) {
                Ok(())
            } else {
                Err(format!("playback 引用了不存在的片段 {name}"))
            }
        };
        if self.gaits.len() > MAX_PERFORMANCES {
            return Err(format!("每个包最多支持 {MAX_PERFORMANCES} 种步态"));
        }
        let mut unique = HashSet::new();
        if self.local_tools.len() > MAX_PERFORMANCES {
            return Err(format!("每个包最多支持 {MAX_PERFORMANCES} 种本地工具动作"));
        }
        for tool in &self.local_tools {
            reference(&tool.clip)?;
            if !unique.insert(&tool.clip) {
                return Err(format!("本地工具动作 {} 重复", tool.clip));
            }
            for clip in [&tool.attention, &tool.settle, &tool.departure]
                .into_iter()
                .flatten()
            {
                reference(clip)?;
            }
        }
        unique.clear();
        for g in &self.gaits {
            reference(&g.clip)?;
            if !unique.insert(&g.clip) || !(0.0..=1.0).contains(&g.entry) {
                return Err(format!("步态 {} 的片段重复或转身相位无效", g.clip));
            }
            if let Some(turn) = &g.turn {
                reference(turn)?;
            }
        }
        for (slot, target) in self.departures.iter().chain(&self.settles) {
            if !matches!(
                slot.as_str(),
                "working"
                    | "waiting"
                    | "attention"
                    | "stopped"
                    | "offline"
                    | "tool.local"
                    | "tool.local.attention"
                    | "tool.network"
            ) {
                return Err(format!("playback 里的状态槽 {slot} 无效"));
            }
            reference(target)?;
        }
        let stages = match &self.thinking {
            Thinking::Random(clips) => {
                let mut seen = HashSet::new();
                for clip in clips {
                    reference(clip)?;
                    if !seen.insert(clip) {
                        return Err(format!("思考片段 {clip} 重复"));
                    }
                }
                return Ok(());
            }
            Thinking::Scheduled(stages) => stages,
        };
        let mut previous = None;
        for (i, stage) in stages.iter().enumerate() {
            if !stage.start.is_finite()
                || stage.start < 0.0
                || previous.is_some_and(|p| p >= stage.start)
            {
                return Err("思考阶段的开始时间须为递增的非负秒数".into());
            }
            previous = Some(stage.start);
            if stage.period.is_some_and(|p| !p.is_finite() || p <= 0.0) {
                return Err("思考重复周期须为正数".into());
            }
            let limit = stage
                .period
                .or_else(|| stages.get(i + 1).map(|s| s.start - stage.start));
            let mut prior = None;
            for cue in &stage.cues {
                if !cue.at.is_finite()
                    || !cue.jitter.is_finite()
                    || cue.at < 0.0
                    || cue.jitter < 0.0
                    || prior.is_some_and(|p| p >= cue.at)
                    || cue.choices.is_empty()
                {
                    return Err(
                        "思考提示需按开始时间排列，抖动为非负秒数，每条至少有一个片段".into(),
                    );
                }
                prior = Some(cue.at);
                for choice in cue.choices.iter().chain(cue.once.as_ref()) {
                    reference(&choice.clip)?;
                    if !choice.duration.is_finite()
                        || choice.duration <= 0.0
                        || limit
                            .is_some_and(|end| cue.at + cue.jitter + choice.duration > end + 1e-8)
                    {
                        return Err(format!("思考片段 {} 时长无效或跨越指定阶段", choice.clip));
                    }
                }
            }
        }
        Ok(())
    }

    fn gait(&self, motion: &Motion) -> Option<&Gait> {
        if motion.slot() != "working" || self.gaits.is_empty() {
            return None;
        }
        let (seed, bout) = motion.walk_seed_and_bout();
        let initial = &self.gaits[performance_index(seed, bout, self.gaits.len())];
        let leg = motion.work_leg();
        if leg == 0 {
            return Some(initial);
        }
        let rolling_count = self
            .gaits
            .iter()
            .filter(|g| g.roll_distance.is_some())
            .count();
        if rolling_count == 0 || rolling_count == self.gaits.len() {
            return Some(initial);
        }
        let rolling = initial.roll_distance.is_some() ^ (leg % 2 == 1);
        let count = if rolling {
            rolling_count
        } else {
            self.gaits.len() - rolling_count
        };
        let choice = performance_index(seed, bout.wrapping_add(leg / 2), count);
        self.gaits
            .iter()
            .filter(|g| g.roll_distance.is_some() == rolling)
            .nth(choice)
    }

    /// Choose the underlying clock before advancing. Turn keyframes layer on top of
    /// the gait and must never replace its clock or restart the next stride.
    pub fn timing_clip(&self, motion: &Motion) -> Option<&str> {
        match motion.slot() {
            "working" => self.gait(motion).map(|g| g.clip.as_str()),
            slot if is_local_tool(slot) => self.local_tool(motion).map(|tool| tool.clip.as_str()),
            _ if motion.departing() => self.outgoing_departure(motion),
            _ => None,
        }
    }

    pub fn select(
        &self,
        motion: &Motion,
        duration: impl Fn(&str) -> Option<f64>,
    ) -> Option<(&str, f64)> {
        match motion.slot() {
            "working" => self.gait(motion).map(|gait| gait.pose(motion)),
            "waiting" => {
                let age = motion.slot_seconds();
                let settle_time = if let Some(clip) = self.outgoing_settle(motion)
                    && let Some(seconds) = duration(clip)
                {
                    if age < seconds {
                        return Some((clip, age / seconds));
                    }
                    seconds
                } else {
                    0.0
                };
                let stages = match &self.thinking {
                    Thinking::Random(clips) => {
                        if clips.is_empty() {
                            return None;
                        }
                        // A whole round has the same length in every order. Seek
                        // straight to it when a session is first seen mid-wait.
                        let period = clips.iter().map(|id| duration(id)).sum::<Option<f64>>()?;
                        let elapsed = age - settle_time;
                        let round = (elapsed / period).floor() as u64;
                        let mut time = elapsed % period;
                        let mut cache = self.thought_order.borrow_mut();
                        let order = cache.for_round(motion.thinking_seed(), round, clips.len());
                        for (position, &index) in order.iter().enumerate() {
                            let clip = &clips[index];
                            let seconds = duration(clip)?;
                            if time < seconds || position + 1 == order.len() {
                                return Some((clip, (time / seconds).min(1.0)));
                            }
                            time -= seconds;
                        }
                        return None;
                    }
                    Thinking::Scheduled(stages) => stages,
                };
                let stage = stages.iter().rev().find(|s| age >= s.start)?;
                let elapsed = age - stage.start;
                let (time, lap) = stage.period.map_or((elapsed, 0), |p| {
                    (elapsed.rem_euclid(p), (elapsed / p).floor() as u64)
                });
                let variation = motion.waiting_variation();
                for cue in &stage.cues {
                    let t = time - cue.at - variation * cue.jitter;
                    if t < 0.0 {
                        break;
                    }
                    let n = cue.choices.len();
                    let idx = (((variation * n as f64) as usize + cue.offset % n) % n
                        + (lap % n as u64) as usize)
                        % n;
                    let once = cue
                        .once
                        .as_ref()
                        .filter(|_| lap == (variation * 3.0).floor() as u64);
                    let choice = once.unwrap_or(&cue.choices[idx]);
                    if t < choice.duration {
                        return Some((&choice.clip, t / choice.duration));
                    }
                }
                None
            }
            _ if motion.departing() => self.timing_clip(motion).map(|id| (id, motion.phase())),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::motion::{Action, ToolKind};
    use serde_json::json;

    #[test]
    fn each_stride_bag_contains_every_gait_and_never_repeats_across_bags() {
        for seed in [0, 11, 1111] {
            for n in [2, 3, 4, 16, 64] {
                let mut prev = None;
                for bag in 0..10 {
                    let mut chosen = HashSet::new();
                    for i in 0..n {
                        let idx = performance_index(seed, (bag * n + i) as u64, n);
                        assert!(chosen.insert(idx));
                        assert_ne!(prev, Some(idx));
                        prev = Some(idx);
                    }
                    assert_eq!(chosen.len(), n);
                }
            }
        }
    }

    #[test]
    fn thought_ages_roll_forward_through_all_three_stages_and_one_rare_gesture() {
        let p: Playback = serde_json::from_value(json!({"thinking":[
            {"start":0,"cues":[{"at":2,"choices":[{"clip":"early","duration":2}]}]},
            {"start":15,"cues":[{"at":2,"choices":[{"clip":"middle","duration":2}]}]},
            {"start":45,"period":18,"cues":[{"at":2,"choices":[{"clip":"late","duration":2}],
                 "once":{"clip":"rare","duration":2}}]}
        ]}))
        .unwrap();
        p.validate(|_| true).unwrap();
        let mut motion = Motion::for_session("课题");
        let mut last = 0.0;
        let mut delayed = Vec::new();
        for (at, expected) in [
            (3.0, Some("early")),
            (18.0, Some("middle")),
            (48.0, None),
            (66.0, None),
            (84.0, None),
            (102.0, Some("late")),
        ] {
            motion.advance(at - last, |_| (1.0, true));
            last = at;
            let (clip, phase) = p.select(&motion, |_| None).unwrap();
            if let Some(id) = expected {
                assert_eq!(clip, id);
            } else {
                delayed.push(clip);
            }
            assert_eq!(phase, 0.5);
        }
        assert_eq!(delayed.iter().filter(|s| **s == "rare").count(), 1);
        motion.apply(&Action::Attention);
        assert_eq!(p.select(&motion, |_| None), None);
        assert_eq!(motion.slot_seconds(), 0.0);
    }

    #[test]
    fn terminal_capture_and_tool_settle_follow_the_actual_outgoing_slot() {
        let p: Playback = serde_json::from_value(json!({
            "gaits":[{"clip":"walkA","turn":"pivot","entry":0.25}],
            "departures":{"tool.local":"breakUp"},"settles":{"tool.local":"coolDown"},
            "thinking":["ponder"]
        }))
        .unwrap();
        assert!(p.validate(|name| name != "breakUp").is_err());
        let mut m = Motion::new();
        m.apply(&Action::Working);
        m.set_position(0.0, 0.5);
        assert_eq!(p.select(&m, |_| None), Some(("pivot", 1.0)));
        let start = Action::ToolStart {
            call: "1".into(),
            kind: ToolKind::Local,
        };
        m.apply(&start);
        m.advance(0.12, |_| (1.0, true));
        m.apply(&Action::ToolEnd { call: "1".into() });
        m.advance(0.97, |_| (1.0, true));
        let (slot, phase) = p.select(&m, |_| Some(0.18)).unwrap();
        assert_eq!(slot, "coolDown");
        assert!((phase - 0.5).abs() < 1e-7);
        m.advance(0.14, |_| (1.0, true));
        let (slot, phase) = p
            .select(&m, |id| Some(if id == "coolDown" { 0.18 } else { 0.5 }))
            .unwrap();
        assert_eq!(slot, "ponder");
        assert!((phase - 0.1).abs() < 1e-7);
        m.apply(&Action::Attention);
        assert_eq!(p.select(&m, |_| None), None);
        m.apply(&Action::Resume);
        m.apply(&Action::ToolStart {
            call: "2".into(),
            kind: ToolKind::Local,
        });
        m.apply(&Action::Delete);
        assert_eq!(p.timing_clip(&m), Some("breakUp"));
        assert_eq!(p.select(&m, |_| None), Some(("breakUp", 0.0)));
    }

    #[test]
    fn random_thinking_requires_unique_existing_clips() {
        for invalid in [json!(["a", "a"]), json!(["a", "missing"])] {
            let p: Playback = serde_json::from_value(json!({"thinking":invalid})).unwrap();
            assert!(p.validate(|name| name == "a").is_err());
        }
        assert_eq!(Playback::default().select(&Motion::new(), |_| None), None);
    }

    #[test]
    fn original_pack_shuffles_every_thought_during_a_wait_and_uses_each_gaits_turn() {
        let manifest: serde_json::Value =
            serde_json::from_str(include_str!("../../assets/packs/walklight/pack.json")).unwrap();
        let p: Playback = serde_json::from_value(manifest["playback"].clone()).unwrap();
        p.validate(|id| manifest["clips"].get(id).is_some())
            .unwrap();
        let Thinking::Random(clips) = &p.thinking else {
            panic!("expected a list of thinking clips");
        };
        assert_eq!(
            clips.iter().map(String::as_str).collect::<HashSet<_>>(),
            HashSet::from([
                "blink",
                "glance",
                "tap",
                "temple",
                "stretch",
                "think_balance",
                "think_angle",
                "think_thread",
                "think_fold",
                "think_dual_revolvers",
            ])
        );
        let mut turns = HashSet::new();
        let mut m = Motion::for_session("walklight-animation-tour");
        for _ in 0..p.gaits.len() {
            m.apply(&Action::Working);
            m.set_position(1.0, 0.4);
            turns.insert(p.select(&m, |_| None).unwrap().0);
            m.apply(&Action::Wait);
            let duration = |id: &str| {
                let c = &manifest["clips"][id];
                Some(c["frames"].as_array()?.len() as f64 / c["fps"].as_f64()?)
            };
            let mut previous = None;
            let mut start = 0.0;
            for _ in 0..3 {
                let mut played = HashSet::new();
                for _ in clips {
                    m.sync_observed_age(start + 0.000_001);
                    let (clip, phase) = p.select(&m, duration).unwrap();
                    assert!(phase < 0.000_01);
                    assert!(played.insert(clip));
                    assert_ne!(previous, Some(clip));
                    let seconds = duration(clip).unwrap();
                    m.sync_observed_age(start + seconds / 2.0);
                    assert!((p.select(&m, duration).unwrap().1 - 0.5).abs() < 1e-9);
                    previous = Some(clip);
                    start += seconds;
                }
                assert_eq!(played.len(), clips.len());
                m.observe(crate::motion::Observation::Waiting);
            }
            m.apply(&Action::Attention);
            assert!(p.select(&m, duration).is_none());
            m.apply(&Action::Resume);
        }
        assert_eq!(
            turns,
            HashSet::from([
                "turn_working",
                "turn_walk_patrol",
                "turn_walk_brisk",
                "turn_walk_scout",
                "turn_ride_tomahawk",
            ])
        );
    }

    #[test]
    fn continuous_work_changes_between_riding_and_walking_after_clear_stretches() {
        let manifest: serde_json::Value =
            serde_json::from_str(include_str!("../../assets/packs/walklight/pack.json")).unwrap();
        let pack: Playback = serde_json::from_value(manifest["playback"].clone()).unwrap();
        let mut motion = Motion::for_session("walklight-tomahawk-cruise");
        motion.set_walk_span([1280.0, 640.0]);
        motion.apply(&Action::Working);
        assert!(pack.rolling(&motion));
        let mut rolling = true;
        let mut rounded_edge = false;
        let mut changes = 0;
        let mut walks = HashSet::new();
        let mut last_change = 0.0;
        for _ in 0..18_000 {
            let right = motion.facing_right();
            motion.advance(1.0 / 60.0, |m| {
                let mut clock = crate::motion::ClipClock::from((1.0, true));
                clock.stride = pack.cycle_distance(m).map(|(_, length)| length);
                clock.rolling = pack.rolling(m);
                clock
            });
            rounded_edge |= right != motion.facing_right();
            let next = pack.rolling(&motion);
            if rolling != next {
                assert!(motion.slot_seconds() - last_change >= 11.99);
                assert!((0.12..=0.88).contains(&motion.position().0));
                if rolling {
                    assert!(rounded_edge);
                    walks.insert(pack.timing_clip(&motion).unwrap());
                }
                last_change = motion.slot_seconds();
                changes += 1;
                rolling = next;
                rounded_edge = false;
            }
        }
        assert!(changes >= 4 && walks.len() >= 2);
        motion.apply(&Action::Wait);
        assert!(!pack.rolling(&motion));
        motion.apply(&Action::Working);
        assert_eq!(motion.work_leg(), 0);
    }

    #[test]
    fn mixed_duration_thoughts_switch_at_the_boundary_and_seek_without_replaying() {
        for count in [1, 2, 65] {
            let ids: Vec<_> = (1..=count).map(|n| n.to_string()).collect();
            let playback: Playback = serde_json::from_value(json!({"thinking": ids})).unwrap();
            let seconds = |id: &str| id.parse::<f64>().ok();
            let mut m = Motion::new();
            let mut start = 0.0;
            let mut last = None;
            for _ in 0..2 {
                let mut seen = HashSet::new();
                for _ in 0..count {
                    m.sync_observed_age(start);
                    let (id, phase) = playback.select(&m, seconds).unwrap();
                    assert_eq!(phase, 0.0);
                    assert!(seen.insert(id));
                    if count > 1 {
                        assert_ne!(last, Some(id));
                    }
                    let length = seconds(id).unwrap();
                    m.sync_observed_age(start + length - 0.25);
                    assert_eq!(
                        playback.select(&m, seconds),
                        Some((id, (length - 0.25) / length))
                    );
                    last = Some(id);
                    start += length;
                }
            }
            m.sync_observed_age(7200.5);
            let sought = playback.select(&m, seconds).unwrap();
            m.sync_observed_age(0.0);
            assert_eq!(playback.select(&m, seconds).unwrap().1, 0.0);
            m.advance(7200.5, |_| (1.0, true));
            assert_eq!(playback.select(&m, seconds), Some(sought));
        }
    }
}
