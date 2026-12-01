//! Optional, data-driven performances layered over the five-state session clock.
use crate::motion::Motion;
use serde::Deserialize;
use std::collections::{BTreeMap, HashSet};

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Playback {
    gaits: Vec<Gait>,
    thinking: Thinking,
    departures: BTreeMap<String, String>,
    settles: BTreeMap<String, String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Gait {
    clip: String,
    turn: Option<String>,
    #[serde(default)]
    entry: f64,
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

const MAX_GAITS: usize = 64;

/// A deterministic shuffle bag per session. The bounded array avoids allocations
/// in the render loop and allows replaying or seeking to any bout independently.
fn permutation(seed: u32, bag: u64, length: usize) -> [usize; MAX_GAITS] {
    let mut state = bag.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ u64::from(seed);
    let mut order = std::array::from_fn(|i| i);
    for i in (1..length).rev() {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut value = state;
        value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        value ^= value >> 31;
        order.swap(i, (value % (i as u64 + 1)) as usize);
    }
    order
}

fn gait_index(seed: u32, bout: u64, length: usize) -> usize {
    if length == 1 {
        return 0;
    }
    if length == 2 {
        return ((bout & 1) ^ u64::from(seed & 1)) as usize;
    }
    let bag = bout / length as u64;
    let position = (bout % length as u64) as usize;
    let mut order = permutation(seed, bag, length);
    if position < 2 && bag > 0 && order[0] == permutation(seed, bag - 1, length)[length - 1] {
        order.swap(0, 1);
    }
    order[position]
}

impl Playback {
    pub fn validate(&self, exists: impl Fn(&str) -> bool) -> Result<(), String> {
        let reference = |name: &str| {
            if exists(name) {
                Ok(())
            } else {
                Err(format!("playback 引用了不存在的片段 {name}"))
            }
        };
        if self.gaits.len() > MAX_GAITS {
            return Err(format!("每个包最多支持 {MAX_GAITS} 种步态"));
        }
        let mut unique = HashSet::new();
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
        if self.gaits.is_empty() {
            return None;
        }
        let (seed, bout) = motion.walk_seed_and_bout();
        self.gaits.get(gait_index(seed, bout, self.gaits.len()))
    }

    /// Choose the underlying clock before advancing. Turn keyframes layer on top of
    /// the gait and must never replace its clock or restart the next stride.
    pub fn timing_clip(&self, motion: &Motion) -> Option<&str> {
        match motion.slot() {
            "working" => self.gait(motion).map(|g| g.clip.as_str()),
            _ if motion.departing() => self
                .departures
                .get(motion.previous_slot())
                .map(String::as_str),
            _ => None,
        }
    }

    pub fn select(
        &self,
        motion: &Motion,
        duration: impl Fn(&str) -> Option<f64>,
    ) -> Option<(&str, f64)> {
        match motion.slot() {
            "working" => {
                let gait = self.gait(motion)?;
                let phase = motion.phase();
                let Some(turn) = &gait.turn else {
                    return Some((&gait.clip, phase));
                };
                // Two short bands around the edge. Match the foot contact before
                // entering the nine-key pivot, then reverse it on the way out.
                let speed = motion.horizontal_speed_fraction();
                if speed < 0.14 {
                    return Some((turn, smooth(1.0 - speed / 0.14)));
                }
                let blend = smooth((0.22 - speed) / 0.08);
                let error = gait.entry - phase;
                let approach = (phase + (error - error.round()) * blend).rem_euclid(1.0);
                Some((&gait.clip, approach))
            }
            "waiting" => {
                let age = motion.slot_seconds();
                let settle_time = if let Some(clip) = self.settles.get(motion.previous_slot())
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
                        let index = (motion.thinking_choice() % clips.len() as u64) as usize;
                        let clip = &clips[index];
                        let seconds = duration(clip)?;
                        let phase = (age - settle_time).rem_euclid(seconds) / seconds;
                        return Some((clip, phase));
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
                        let idx = gait_index(seed, (bag * n + i) as u64, n);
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
    fn original_pack_loops_one_of_nine_thoughts_per_wait_and_uses_all_four_turns() {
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
            ])
        );
        let mut turns = HashSet::new();
        let mut m = Motion::for_session("walklight-animation-tour");
        for _ in 0..4 {
            m.apply(&Action::Working);
            m.set_position(1.0, 0.4);
            turns.insert(p.select(&m, |_| None).unwrap().0);
            m.apply(&Action::Wait);
            let (clip, phase) = p.select(&m, |_| Some(2.0)).unwrap();
            assert!(clips.iter().any(|id| id == clip));
            assert_eq!(phase, 0.0);
            for (seconds, phase) in [(0.5, 0.25), (1.5, 0.0), (7200.5, 0.25)] {
                m.observe(crate::motion::Observation::Waiting);
                m.advance(seconds, |_| (4.7, true));
                assert_eq!(p.select(&m, |_| Some(2.0)), Some((clip, phase)));
            }
        }
        assert_eq!(
            turns,
            HashSet::from([
                "turn_working",
                "turn_walk_patrol",
                "turn_walk_brisk",
                "turn_walk_scout"
            ])
        );
    }
}
