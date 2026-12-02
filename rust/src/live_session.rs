//! Each receiver row owns one motion clock, keyed by the complete Codex session ID.
use std::collections::{BTreeMap, HashSet, VecDeque};
use std::num::NonZeroU32;

use crate::live_feed::{Session, Snapshot, priority};
use crate::motion::{Action, Motion, Observation, STOPPED_TIMEOUT, ToolKind};

const MISSING_GRACE: f64 = 2.5;
// 'age' is truncated to whole seconds by the receiver.
const SOURCE_CLOCK_SLOP: f64 = 1.1;

fn reading(row: &Session) -> Option<(&'static str, Observation)> {
    let kind = match row.tool_kind.as_str() {
        "local" => Some(ToolKind::Local),
        "network" => Some(ToolKind::Network),
        _ => None,
    };
    Some(match row.state.as_str() {
        "working" if row.observation == "recent_tool" => ("working", Observation::Completed(kind)),
        "working" => (
            "working",
            kind.map_or(Observation::Working, Observation::Running),
        ),
        "attention" if kind == Some(ToolKind::Local) && row.observation == "running_tool" => {
            ("attention", Observation::AttentionWithLocalTool)
        }
        "attention" => ("attention", Observation::Attention),
        "waiting" => ("waiting", Observation::Waiting),
        "stopped" => ("stopped", Observation::Stopped),
        "offline" => ("offline", Observation::Offline),
        _ => return None,
    })
}

#[derive(Debug)]
pub struct LiveSession {
    pub title: String,
    pub state: &'static str,
    pub observation: String,
    pub tool_kind: String,
    pub turn: String,
    pub motion: Motion,
    previous_reading: Option<Observation>,
    previous_turns: VecDeque<String>,
    latest_source_time: Option<f64>,
    wait_since: Option<f64>,
    retire_at: Option<f64>,
    missing_until: Option<f64>,
    deleted: bool,
}

impl LiveSession {
    fn new(id: &str) -> Self {
        Self {
            title: "未命名会话".into(),
            state: "offline",
            observation: String::new(),
            tool_kind: String::new(),
            turn: String::new(),
            motion: Motion::for_session(id),
            previous_reading: None,
            previous_turns: VecDeque::new(),
            latest_source_time: None,
            wait_since: None,
            retire_at: None,
            missing_until: None,
            deleted: false,
        }
    }

    pub fn presentable(&self, now: f64) -> bool {
        self.motion.visible()
            && (self.retire_at.is_some()
                || self.missing_until.is_none_or(|deadline| now < deadline))
    }

    pub fn departing(&self) -> bool {
        self.motion.departing() && self.motion.visible()
    }

    pub fn deleted(&self) -> bool {
        self.deleted
    }

    fn observe(&mut self, row: &Session, state: &'static str, signal: Observation, now: f64) {
        let age = row.age.map(|age| age.max(0.0));
        let source_time = age.map(|age| now - age);
        let older = source_time
            .zip(self.latest_source_time)
            .is_some_and(|(incoming, previous)| incoming + SOURCE_CLOCK_SLOP < previous);
        let new_turn = !row.turn.is_empty() && !self.turn.is_empty() && row.turn != self.turn;
        let stop_changed = self.retire_at.is_some() != (signal == Observation::Stopped);
        if (older && (new_turn || stop_changed))
            || (new_turn && self.previous_turns.contains(&row.turn))
        {
            return;
        }
        if new_turn {
            self.previous_turns
                .push_back(std::mem::take(&mut self.turn));
            if self.previous_turns.len() > 8 {
                self.previous_turns.pop_front();
            }
            self.motion.apply(&Action::Begin);
            self.previous_reading = None;
            self.wait_since = None;
            self.retire_at = None;
            self.latest_source_time = None;
        }
        if !row.turn.is_empty() {
            self.turn.clone_from(&row.turn);
        }
        if !row.title.trim().is_empty() && (row.title != "未命名会话" || self.title == "未命名会话")
        {
            self.title.clone_from(&row.title);
        }
        self.missing_until = None;
        // Once a Stop is known, loss of a live reading cannot cancel its deadline.
        if signal == Observation::Offline && self.retire_at.is_some() {
            return;
        }
        self.state = state;
        self.observation.clone_from(&row.observation);
        self.tool_kind.clone_from(&row.tool_kind);
        if let Some(t) = source_time {
            self.latest_source_time = Some(self.latest_source_time.map_or(t, |old| old.max(t)));
        }
        let changed = self.previous_reading != Some(signal);
        if changed {
            let reconnecting_wait = signal == Observation::Waiting
                && self.previous_reading == Some(Observation::Offline)
                && self.motion.previous_slot() == "waiting";
            // A later state start means the receiver saw a new wait while disconnected.
            if reconnecting_wait
                && self
                    .wait_since
                    .zip(row.state_age)
                    .is_some_and(|(start, age)| now - age > start + SOURCE_CLOCK_SLOP)
            {
                self.wait_since = None;
            }
            if reconnecting_wait && self.wait_since.is_some() {
                self.motion.resume_disconnected_wait();
            } else {
                self.motion.observe(signal);
            }
        }
        if signal == Observation::Waiting {
            let discovering = self.previous_reading.is_none()
                || self.previous_reading == Some(Observation::Offline);
            let seconds = row
                .state_age
                .or(if discovering { age } else { None })
                .unwrap_or(0.0);
            let start = *self.wait_since.get_or_insert(now - seconds);
            if changed && self.motion.slot() == "waiting" {
                self.motion.sync_observed_age(now - start);
            }
        } else {
            self.wait_since = None;
        }
        if signal == Observation::Stopped {
            let stopped_age = row.state_age.or(age).unwrap_or(0.0);
            let candidate = now + STOPPED_TIMEOUT - stopped_age;
            // Duplicate Stop events and second-resolution ages cannot extend the wait.
            let deadline = self.retire_at.map_or(candidate, |old| old.min(candidate));
            self.retire_at = Some(deadline);
            self.motion.sync_stopped_age(
                STOPPED_TIMEOUT + now - deadline,
                self.previous_reading.is_none(),
            );
        } else if signal != Observation::Offline {
            self.retire_at = None;
        }
        self.previous_reading = Some(signal);
    }

    fn disconnected(&mut self) {
        if self.deleted || self.retire_at.is_some() {
            return;
        }
        if self.previous_reading != Some(Observation::Offline) {
            self.motion.observe(Observation::Offline);
        }
        self.previous_reading = Some(Observation::Offline);
        self.state = "offline";
        self.observation.clear();
        self.tool_kind.clear();
    }
}

#[derive(Default)]
pub struct LiveSessions {
    pub sessions: BTreeMap<String, LiveSession>,
    tombstones: HashSet<String>,
    latest_poll: Option<f64>,
}

impl LiveSessions {
    // None means all eligible sessions fit. A window keeps its place among peers.
    pub fn limited_ids(
        &self,
        limit: NonZeroU32,
        now: f64,
        hidden: &HashSet<String>,
        already_shown: impl Fn(&str) -> bool,
    ) -> Option<HashSet<String>> {
        let count = limit.get() as usize;
        if self.sessions.len() <= count {
            return None;
        }
        let mut candidates = Vec::new();
        for (id, row) in &self.sessions {
            if hidden.contains(id) || !row.presentable(now) {
                continue;
            }
            let shown = already_shown(id);
            if row.departing() && !shown {
                continue;
            }
            let rank = if row.deleted() {
                u8::MAX
            } else {
                priority(row.state)
            };
            candidates.push((rank, !shown, id));
        }
        if candidates.len() <= count {
            return None;
        }
        let (selected, _, _) = candidates.select_nth_unstable(count);
        Some(selected.iter().map(|(_, _, id)| (*id).clone()).collect())
    }

    fn accept_time(&mut self, now: f64) -> bool {
        if !now.is_finite() || self.latest_poll.is_some_and(|t| now < t) {
            return false;
        }
        self.latest_poll = Some(now);
        true
    }

    pub fn apply(&mut self, snapshot: &Snapshot, now: f64) {
        if !self.accept_time(now) {
            return;
        }
        for id in &snapshot.deleted {
            if self.tombstones.insert(id.clone())
                && let Some(old) = self.sessions.get_mut(id)
            {
                // Never materialize a long-gone session just to show a tombstone.
                if old.presentable(now) {
                    old.deleted = true;
                    old.retire_at = None;
                    old.missing_until = None;
                    old.motion.apply(&Action::Delete);
                } else {
                    self.sessions.remove(id);
                }
            }
        }
        let mut present = HashSet::new();
        for row in &snapshot.rows {
            if self.tombstones.contains(&row.id) || !present.insert(row.id.as_str()) {
                continue;
            }
            if let Some((state, signal)) = reading(row) {
                self.sessions
                    .entry(row.id.clone())
                    .or_insert_with(|| LiveSession::new(&row.id))
                    .observe(row, state, signal, now);
            }
        }
        for (id, session) in &mut self.sessions {
            if !session.deleted && !present.contains(id.as_str()) {
                session.missing_until.get_or_insert(now + MISSING_GRACE);
            }
        }
        self.prune(now);
    }

    pub fn disconnect(&mut self, now: f64) {
        if self.accept_time(now) {
            for session in self.sessions.values_mut() {
                session.disconnected();
            }
        }
    }

    pub fn prune(&mut self, now: f64) {
        self.sessions.retain(|_, session| {
            // A Stop followed by SessionEnd still gets its full wait and exit clip.
            (!session.deleted && session.missing_until.is_none()) || session.presentable(now)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, turn: &str, state: &str, observation: &str, kind: &str, age: f64) -> Session {
        Session {
            id: id.into(),
            title: "相同标题".into(),
            state: state.into(),
            observation: observation.into(),
            turn: turn.into(),
            tool_kind: kind.into(),
            age: Some(age),
            ..Default::default()
        }
    }

    fn snapshot(rows: &[Session], deleted: &[&str]) -> Snapshot {
        Snapshot {
            rows: rows.to_vec(),
            deleted: deleted.iter().map(|id| id.to_string()).collect(),
            ..Default::default()
        }
    }

    fn tick(s: &mut LiveSessions, id: &str, seconds: f64) {
        s.sessions
            .get_mut(id)
            .unwrap()
            .motion
            .advance(seconds, |_| (1.0, true));
    }

    #[test]
    fn a_display_limit_keeps_visible_peers_and_respects_hidden_or_departing_sessions() {
        let mut registry = LiveSessions::default();
        let rows = [
            row("a", "1", "working", "", "", 0.0),
            row("b", "1", "waiting", "", "", 0.0),
            row("c", "1", "working", "", "", 0.0),
            row("d", "1", "attention", "", "", 0.0),
        ];
        registry.apply(&snapshot(&rows, &[]), 0.0);
        let two = NonZeroU32::new(2).unwrap();
        let shown = |id: &str| matches!(id, "b" | "c");
        let ids = |names: &[&str]| names.iter().map(|s| s.to_string()).collect::<HashSet<_>>();
        assert_eq!(
            registry.limited_ids(two, 0.0, &ids(&[]), shown),
            Some(ids(&["c", "d"]))
        );
        assert_eq!(
            registry.limited_ids(two, 0.0, &ids(&["d"]), shown),
            Some(ids(&["a", "c"]))
        );
        assert_eq!(
            registry.limited_ids(two, 0.0, &ids(&["c", "d"]), shown),
            None
        );
        registry.apply(&snapshot(&rows[..3], &["d"]), 1.0);
        assert_eq!(
            registry.limited_ids(two, 1.0, &ids(&[]), shown),
            Some(ids(&["a", "c"]))
        );
        assert_eq!(registry.limited_ids(two, 1.0, &ids(&["a"]), shown), None);
        assert_eq!(registry.sessions.len(), 4);
    }

    #[test]
    fn same_named_sessions_keep_independent_state_and_running_tools_do_not_restart() {
        let mut registry = LiveSessions::default();
        let a = row(
            "id-with-tail",
            "one",
            "working",
            "running_tool",
            "local",
            0.0,
        );
        let mut b = row("different-tail", "two", "waiting", "open_turn", "", 48.0);
        registry.apply(&snapshot(&[a.clone(), b.clone()], &[]), 50.0);
        assert_eq!(registry.sessions[&b.id].motion.slot_seconds(), 48.0);
        tick(&mut registry, &a.id, 0.42);
        b.title = "新会话名".into();
        registry.apply(&snapshot(&[a.clone(), b.clone()], &[]), 50.42);
        assert_eq!(registry.sessions[&a.id].motion.phase(), 0.42);
        assert_eq!(registry.sessions[&a.id].motion.slot(), "tool.local");
        assert_eq!(registry.sessions[&b.id].motion.slot(), "waiting");
        assert_eq!(registry.sessions[&b.id].title, "新会话名");
    }

    #[test]
    fn pending_question_selects_the_raised_hand_with_or_without_a_running_hammer() {
        let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../assets/packs/walklight/pack.json");
        let mut pack = crate::pack::Pack::load(&manifest).unwrap();
        pack.local_tool_preference = Some(0);
        let mut registry = LiveSessions::default();
        for (state, observed, kind, clip) in [
            ("working", "running_tool", "local", "local_tool"),
            ("attention", "running_tool", "local", "local_tool_attention"),
            ("attention", "pending_input", "", "attention"),
            ("attention", "running_tool", "local", "local_tool_attention"),
            ("working", "running_tool", "local", "local_tool"),
        ] {
            let current = row("viewer", "turn", state, observed, kind, 0.0);
            registry.apply(&snapshot(&[current], &[]), 1.0);
            let motion = &mut registry.sessions.get_mut("viewer").unwrap().motion;
            pack.sync_local_preference(motion);
            assert_eq!(pack.presentation(motion).unwrap().0, clip);
            tick(&mut registry, "viewer", 0.5);
        }
    }

    #[test]
    fn completed_tool_gets_one_cycle_until_approval_preempts_current_frame() {
        let mut registry = LiveSessions::default();
        let recent = row("id", "turn", "working", "recent_tool", "network", 0.0);
        let wait = row("id", "turn", "waiting", "", "", 0.0);
        let running = row("id", "turn", "working", "running_tool", "local", 0.0);
        let attention = row("id", "turn", "attention", "", "", 0.0);
        let apply = |registry: &mut LiveSessions, r: &Session, time| {
            registry.apply(&snapshot(std::slice::from_ref(r), &[]), time)
        };
        apply(&mut registry, &recent, 0.0);
        tick(&mut registry, "id", 0.85);
        assert_eq!(registry.sessions["id"].motion.slot(), "tool.network");
        tick(&mut registry, "id", 0.16);
        apply(&mut registry, &recent, 1.01);
        assert_eq!(registry.sessions["id"].motion.slot(), "waiting");
        apply(&mut registry, &running, 2.0);
        tick(&mut registry, "id", 0.2);
        apply(&mut registry, &wait, 2.2);
        assert_eq!(registry.sessions["id"].motion.slot(), "tool.local");
        apply(&mut registry, &attention, 2.21);
        assert_eq!(registry.sessions["id"].motion.slot(), "attention");
        tick(&mut registry, "id", 1.2);
        assert_eq!(registry.sessions["id"].motion.slot(), "attention");
        apply(&mut registry, &running, 3.5);
        assert_eq!(registry.sessions["id"].motion.slot(), "tool.local");
    }

    #[test]
    fn each_stopped_lens_uses_its_own_deadline_across_snapshots_and_reconnects() {
        let mut registry = LiveSessions::default();
        let mut parent = row("parent", "t", "stopped", "", "", 1.0);
        parent.state_age = Some(18.0);
        let child = row("child", "c", "stopped", "", "", 3.0);
        registry.apply(&snapshot(&[parent.clone(), child.clone()], &[]), 100.0);
        let left = |registry: &LiveSessions, id: &str| {
            registry.sessions[id].motion.stopped_remaining_seconds()
        };
        assert_eq!(left(&registry, "parent"), Some(42));
        assert_eq!(left(&registry, "child"), Some(57));
        registry.disconnect(103.0);
        tick(&mut registry, "parent", 3.0);
        tick(&mut registry, "child", 3.0);
        registry.apply(&snapshot(&[parent, child], &[]), 103.0);
        assert_eq!(left(&registry, "parent"), Some(39));
        assert_eq!(left(&registry, "child"), Some(54));
        registry.apply(
            &snapshot(&[row("child", "new", "working", "", "", 0.0)], &[]),
            103.1,
        );
        assert_eq!(left(&registry, "child"), None);
        assert_eq!(left(&registry, "parent"), Some(39));
    }

    #[test]
    fn stop_age_survives_missing_row_and_disconnect_and_a_new_turn_revives_it() {
        let mut registry = LiveSessions::default();
        let old = row("id", "done", "stopped", "closed_turn", "", 75.0);
        registry.apply(&snapshot(std::slice::from_ref(&old), &[]), 100.0);
        assert!(!registry.sessions["id"].presentable(100.0));
        registry.disconnect(101.0);
        assert!(!registry.sessions["id"].presentable(101.0));
        let next = row("id", "fresh", "working", "", "", 0.0);
        registry.apply(&snapshot(std::slice::from_ref(&next), &[]), 101.1);
        assert!(registry.sessions["id"].presentable(101.1));
        registry.apply(&snapshot(&[old], &[]), 102.0);
        assert_eq!(registry.sessions["id"].motion.slot(), "working");
        let ended = row("id", "fresh", "stopped", "", "", 57.0);
        registry.apply(&snapshot(&[ended], &[]), 180.0);
        registry.apply(&snapshot(&[], &[]), 180.1);
        registry.disconnect(182.0);
        assert!(registry.sessions["id"].presentable(182.99));
        tick(&mut registry, "id", 3.25);
        registry.prune(183.25);
        assert!(registry.sessions["id"].presentable(183.25));
        assert_eq!(registry.sessions["id"].motion.slot(), "lifecycle.retired");
        assert_eq!(registry.sessions["id"].motion.previous_slot(), "stopped");
        assert!(!registry.sessions["id"].deleted());
        tick(&mut registry, "id", 0.75);
        registry.prune(184.0);
        assert!(registry.sessions.is_empty());
    }

    #[test]
    fn timed_exit_accepts_new_activity_or_upgrades_to_a_permanent_deletion_in_place() {
        let mut registry = LiveSessions::default();
        let stopped = row("id", "turn", "stopped", "", "", 59.0);
        registry.apply(&snapshot(std::slice::from_ref(&stopped), &[]), 100.0);
        tick(&mut registry, "id", 1.4);
        registry.apply(&snapshot(std::slice::from_ref(&stopped), &[]), 101.4);
        assert_eq!(registry.sessions["id"].motion.slot(), "lifecycle.retired");
        assert!((registry.sessions["id"].motion.phase() - 0.4).abs() < 1e-8);
        let active = row("id", "turn", "working", "", "", 0.0);
        registry.apply(&snapshot(std::slice::from_ref(&active), &[]), 101.5);
        assert_eq!(registry.sessions["id"].motion.slot(), "working");
        assert!(!registry.sessions["id"].departing());
        registry.apply(&snapshot(std::slice::from_ref(&stopped), &[]), 101.6);
        assert_eq!(registry.sessions["id"].motion.slot(), "working");

        registry.apply(&snapshot(&[stopped], &[]), 170.0);
        tick(&mut registry, "id", 1.4);
        registry.apply(&snapshot(&[], &["id"]), 171.4);
        assert!(registry.sessions["id"].deleted());
        assert!((registry.sessions["id"].motion.phase() - 0.4).abs() < 1e-8);
        tick(&mut registry, "id", 0.61);
        registry.apply(&snapshot(&[active], &[]), 172.01);
        assert!(registry.sessions.is_empty());
    }

    #[test]
    fn disappeared_row_has_grace_and_only_explicit_tombstones_play_a_departure_once() {
        let mut registry = LiveSessions::default();
        let a = row("active", "turn", "working", "running_tool", "local", 0.0);
        let second = row("detached", "", "waiting", "", "", 0.0);
        registry.apply(&snapshot(&[a.clone(), second], &["already-deleted"]), 0.0);
        assert_eq!(registry.sessions.len(), 2);
        registry.apply(&snapshot(std::slice::from_ref(&a), &[]), 1.0);
        registry.prune(3.49);
        assert!(!registry.sessions["detached"].departing());
        registry.prune(3.50);
        assert!(!registry.sessions.contains_key("detached"));
        registry.apply(&snapshot(std::slice::from_ref(&a), &["active"]), 4.0);
        assert!(registry.sessions["active"].departing());
        assert_eq!(
            registry.sessions["active"].motion.previous_slot(),
            "tool.local"
        );
        tick(&mut registry, "active", 0.4);
        registry.apply(&snapshot(&[], &["active"]), 4.4);
        assert_eq!(registry.sessions["active"].motion.phase(), 0.4);
        tick(&mut registry, "active", 0.6);
        registry.prune(5.0);
        registry.apply(&snapshot(&[a], &[]), 6.0);
        assert!(registry.sessions.is_empty());
    }

    #[test]
    fn lost_connection_and_reconnect_keep_the_current_wait_bout_clock() {
        let mut registry = LiveSessions::default();
        let waiting = row("id", "a", "waiting", "", "", 40.0);
        registry.apply(&snapshot(std::slice::from_ref(&waiting), &[]), 100.0);
        let choice = registry.sessions["id"].motion.thinking_seed();
        registry.apply(&snapshot(std::slice::from_ref(&waiting), &[]), 100.5);
        assert_eq!(registry.sessions["id"].motion.thinking_seed(), choice);
        registry.disconnect(101.0);
        assert_eq!(registry.sessions["id"].state, "offline");
        // Delayed older snapshot must not overturn the disconnect.
        registry.apply(&snapshot(std::slice::from_ref(&waiting), &[]), 100.9);
        assert_eq!(registry.sessions["id"].state, "offline");
        registry.apply(&snapshot(std::slice::from_ref(&waiting), &[]), 103.0);
        assert_eq!(registry.sessions["id"].motion.slot_seconds(), 43.0);
        assert_eq!(registry.sessions["id"].motion.thinking_seed(), choice);

        registry.disconnect(104.0);
        let mut later_wait = waiting;
        later_wait.state_age = Some(0.5);
        registry.apply(&snapshot(&[later_wait], &[]), 105.0);
        assert_eq!(registry.sessions["id"].motion.slot_seconds(), 0.5);
    }
}
