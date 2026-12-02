//! Codex snapshots from the loopback receiver. Network and SQLite helper I/O stay off the UI thread.
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::process::Child;
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

const PRIMARY: u16 = 8765;
const COMPANION: u16 = 8766;
const LIMIT: usize = 1024 * 1024;
const HEADER_LIMIT: usize = 16 * 1024;
const DEADLINE: Duration = Duration::from_millis(3200);
const POLL: Duration = Duration::from_millis(350);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Session {
    pub id: String,
    pub title: String,
    pub state: String,
    pub observation: String,
    pub turn: String,
    pub tool_kind: String,
    pub age: Option<f64>,
    pub state_age: Option<f64>,
    pub subagent: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub rows: Vec<Session>,
    pub deleted: Vec<String>,
    pub ports: Vec<u16>,
}

#[derive(Clone, Copy, Default)]
struct Features {
    tool_kinds: bool,
    live_calls: bool,
    deletes: bool,
    subagents: bool,
}

impl Features {
    fn needs_observer(self) -> bool {
        !self.live_calls || !self.deletes || !self.subagents
    }
}

struct Reply {
    snapshot: Snapshot,
    features: Features,
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

fn field<'a>(row: &'a Value, name: &str) -> &'a str {
    row.get(name).and_then(Value::as_str).unwrap_or("").trim()
}

fn age(row: &Value, name: &str) -> Option<f64> {
    row.get(name)?
        .as_f64()
        .filter(|n| n.is_finite() && *n >= 0.0)
}

pub(crate) fn priority(state: &str) -> u8 {
    match state {
        "attention" => 0,
        "working" => 1,
        "waiting" => 2,
        "stopped" => 3,
        _ => 4,
    }
}

impl Snapshot {
    fn normalize(&mut self) {
        self.deleted.sort_unstable();
        self.deleted.dedup();
        self.rows
            .retain(|row| self.deleted.binary_search(&row.id).is_err());
        self.rows.sort_unstable_by(|a, b| {
            priority(&a.state)
                .cmp(&priority(&b.state))
                .then_with(|| {
                    a.age
                        .unwrap_or(f64::INFINITY)
                        .total_cmp(&b.age.unwrap_or(f64::INFINITY))
                })
                .then_with(|| a.id.cmp(&b.id))
        });
    }
}

fn parse(value: &Value) -> io::Result<Snapshot> {
    let rows = value
        .get("session_states")
        .and_then(Value::as_array)
        .ok_or_else(|| invalid("快照缺少 session_states"))?;
    let mut result = Snapshot::default();
    let mut seen = BTreeSet::new();
    for row in rows {
        let id = field(row, "session");
        if field(row, "source") != "codex" || id.is_empty() || !seen.insert(id) {
            continue;
        }
        let state = field(row, "state");
        if !matches!(
            state,
            "working" | "waiting" | "attention" | "stopped" | "offline"
        ) {
            return Err(invalid("未知 Codex 会话状态"));
        }
        let title = field(row, "session_title");
        let kind = field(row, "tool_kind");
        let observation = field(row, "observation");
        let tool_visible = (state == "working" && matches!(kind, "local" | "network"))
            || (state == "attention" && observation == "running_tool" && kind == "local");
        result.rows.push(Session {
            id: id.into(),
            title: if title.is_empty() {
                "未命名会话"
            } else {
                title
            }
            .into(),
            state: state.into(),
            observation: observation.into(),
            turn: field(row, "turn").into(),
            tool_kind: if tool_visible { kind } else { "" }.into(),
            age: age(row, "age"),
            state_age: age(row, "state_age"),
            subagent: row.get("subagent").and_then(Value::as_bool) == Some(true),
        });
    }
    if let Some(ids) = value.get("deleted_sessions").and_then(Value::as_array) {
        result.deleted.extend(
            ids.iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .map(str::to_owned),
        );
    }
    result.normalize();
    Ok(result)
}

fn fetch(port: u16) -> io::Result<Reply> {
    let expires = Instant::now() + DEADLINE;
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut stream = TcpStream::connect_timeout(&address, DEADLINE)?;
    stream.set_write_timeout(Some(DEADLINE))?;
    write!(
        stream,
        "GET /api/state HTTP/1.0\r\nHost: 127.0.0.1:{port}\r\nAccept: application/json\r\nConnection: close\r\n\r\n"
    )?;
    let mut bytes = Vec::with_capacity(4096);
    let mut block = [0; 8192];
    loop {
        let left = expires
            .checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())
            .ok_or(io::ErrorKind::TimedOut)?;
        stream.set_read_timeout(Some(left))?;
        let n = stream.read(&mut block)?;
        if n == 0 {
            break;
        }
        if bytes.len() + n > HEADER_LIMIT + LIMIT {
            return Err(invalid("接收器快照过大"));
        }
        bytes.extend_from_slice(&block[..n]);
    }
    let split = bytes
        .windows(4)
        .position(|s| s == b"\r\n\r\n")
        .filter(|&i| i <= HEADER_LIMIT)
        .ok_or_else(|| invalid("HTTP 响应头不完整"))?;
    let mut header = std::str::from_utf8(&bytes[..split])
        .map_err(|_| invalid("HTTP 响应头无效"))?
        .lines();
    let status: Vec<_> = header
        .next()
        .unwrap_or("")
        .split_whitespace()
        .take(2)
        .collect();
    if !matches!(status.as_slice(), ["HTTP/1.0" | "HTTP/1.1", "200"]) {
        return Err(invalid("接收器没有返回 HTTP 200"));
    }
    let body = &bytes[split + 4..];
    if body.len() > LIMIT {
        return Err(invalid("接收器快照过大"));
    }
    let mut features = Features::default();
    for line in header {
        let Some((key, value)) = line.split_once(':') else {
            return Err(invalid("HTTP 字段无效"));
        };
        let value = value.trim();
        match key.to_ascii_lowercase().as_str() {
            "x-stacklamp-tool-kinds" => features.tool_kinds = value == "1",
            "x-stacklamp-live-calls" => features.live_calls = value == "1",
            "x-stacklamp-session-deletes" => features.deletes = value == "1",
            "x-efishient-subagents" => features.subagents = value == "1",
            "content-length" if value.parse::<usize>().ok() != Some(body.len()) => {
                return Err(invalid("HTTP 响应长度不符"));
            }
            _ => (),
        }
    }
    let value: Value = serde_json::from_slice(body).map_err(invalid_json)?;
    if value.get("sessions").and_then(Value::as_u64).is_none()
        || value.get("session").is_none()
        || !matches!(
            field(&value, "state"),
            "offline" | "waiting" | "working" | "attention" | "stopped"
        )
    {
        return Err(invalid("端口没有返回 eFishient 状态"));
    }
    let mut snapshot = parse(&value)?;
    snapshot.ports.push(port);
    Ok(Reply { snapshot, features })
}

fn invalid_json(error: serde_json::Error) -> io::Error {
    invalid(error.to_string())
}

fn merge(old: Snapshot, mut enhanced: Reply) -> Reply {
    let result = &mut enhanced.snapshot;
    let mut rows: BTreeMap<_, _> = result
        .rows
        .drain(..)
        .map(|row| (row.id.clone(), row))
        .collect();
    for row in old.rows {
        match rows.entry(row.id.clone()) {
            std::collections::btree_map::Entry::Vacant(slot) => {
                slot.insert(row);
            }
            std::collections::btree_map::Entry::Occupied(mut slot) => {
                let current = slot.get();
                let known_turns = !row.turn.is_empty() && !current.turn.is_empty();
                if current.state == "attention" || (known_turns && row.turn != current.turn) {
                    continue;
                }
                if row.state == "attention"
                    || (row.state == "stopped"
                        && (known_turns
                            || row.age.unwrap_or(0.0) <= current.age.unwrap_or(f64::INFINITY)))
                {
                    slot.insert(row);
                }
            }
        }
    }
    result.rows = rows.into_values().collect();
    result.deleted.extend(old.deleted);
    result.ports.extend(old.ports);
    result.ports.sort_unstable();
    result.normalize();
    enhanced
}

/// 8766 is used alongside a legacy primary, or alone if the primary goes down.
/// A feature-aware primary may be the sole recipient of hook deliveries.
fn pull(
    primary: io::Result<Reply>,
    companion: impl FnOnce() -> io::Result<Reply>,
) -> Result<Reply, String> {
    match primary {
        Ok(reply) if reply.features.tool_kinds || reply.features.live_calls => Ok(reply),
        Ok(old) => match companion() {
            Ok(new) if new.features.tool_kinds => Ok(merge(old.snapshot, new)),
            _ => Ok(old),
        },
        Err(primary_error) => companion()
            .and_then(|r| {
                if r.features.tool_kinds {
                    Ok(r)
                } else {
                    Err(invalid("无法识别兼容接收器"))
                }
            })
            .map_err(|e| format!("8765 {primary_error}，8766 {e}")),
    }
}

/// An absent older/newer peer must not add a full TCP timeout to every healthy snapshot.
struct Endpoint {
    port: u16,
    retry: Option<(Instant, io::ErrorKind, String)>,
}

impl Endpoint {
    fn new(port: u16) -> Self {
        Self { port, retry: None }
    }

    fn read(&mut self) -> io::Result<Reply> {
        if let Some((after, kind, message)) = &self.retry
            && Instant::now() < *after
        {
            return Err(io::Error::new(*kind, message.clone()));
        }
        let reply = fetch(self.port);
        self.retry = reply.as_ref().err().map(|error| {
            (
                Instant::now() + Duration::from_secs(3),
                error.kind(),
                error.to_string(),
            )
        });
        reply
    }
}

fn merge_subagent(current: &mut Session, child: &Session) {
    current.subagent = true;
    if !child.title.is_empty() && child.title != "未命名会话" {
        current.title.clone_from(&child.title);
    }
    let ages = child.age.zip(current.age);
    let different_turn =
        !child.turn.is_empty() && !current.turn.is_empty() && child.turn != current.turn;
    let newer = ages.is_some_and(|(observed, received)| observed < received);
    let replace = if different_turn {
        newer
    } else if child.state == "stopped" && child.observation == "closed_turn" {
        // A confirmed end of this turn supersedes an old sender still reporting a tool.
        let same_turn = !child.turn.is_empty() && child.turn == current.turn;
        (current.state != "attention" || same_turn)
            && ages.is_none_or(|(observed, received)| observed <= received + 1.0)
    } else {
        match current.state.as_str() {
            "attention" | "stopped" => false,
            "working" => {
                newer || (current.tool_kind.is_empty() && child.observation == "running_tool")
            }
            _ => true,
        }
    };
    if replace {
        let title = std::mem::take(&mut current.title);
        *current = child.clone();
        current.title = title;
    }
}

fn add_observations(rows: &mut Snapshot, observed: &Snapshot, features: Features, fresh: bool) {
    if fresh && (!features.deletes || !features.subagents) {
        rows.deleted.extend(observed.deleted.iter().cloned());
    }
    if !features.live_calls || !features.subagents {
        let mut index: BTreeMap<String, usize> = rows
            .rows
            .iter()
            .enumerate()
            .map(|(i, row)| (row.id.clone(), i))
            .collect();
        for tool in &observed.rows {
            if tool.subagent && !features.subagents {
                if let Some(&i) = index.get(&tool.id) {
                    merge_subagent(&mut rows.rows[i], tool);
                } else {
                    index.insert(tool.id.clone(), rows.rows.len());
                    rows.rows.push(tool.clone());
                }
                continue;
            }
            if features.live_calls {
                continue;
            }
            let recent = tool.observation == "recent_tool";
            if tool.state != "working" || !(tool.observation == "running_tool" || recent && fresh) {
                continue;
            }
            let Some(i) = index.get(&tool.id).copied() else {
                index.insert(tool.id.clone(), rows.rows.len());
                rows.rows.push(tool.clone());
                continue;
            };
            let old = &mut rows.rows[i];
            if !matches!(old.state.as_str(), "waiting" | "working")
                || (!old.turn.is_empty() && !tool.turn.is_empty() && old.turn != tool.turn)
                || (!fresh && old.observation == "recent_tool")
            {
                continue;
            }
            if recent {
                if old.state == "working" {
                    if old.observation == "recent_tool" && old.tool_kind.is_empty() {
                        old.tool_kind.clone_from(&tool.tool_kind);
                    }
                    continue;
                }
                if tool.turn.is_empty() || (old.turn.is_empty() && old.observation != "open_turn") {
                    continue;
                }
            }
            if old.tool_kind.is_empty() || old.observation == "recent_tool" {
                old.tool_kind.clone_from(&tool.tool_kind);
            }
            old.state.clone_from(&tool.state);
            old.observation.clone_from(&tool.observation);
            old.age = tool.age;
            old.state_age = None;
            if !tool.turn.is_empty() {
                old.turn.clone_from(&tool.turn);
            }
        }
    }
    rows.normalize();
}

struct Observer {
    child: Child,
    requests: mpsc::Sender<Vec<String>>,
    answers: mpsc::Receiver<io::Result<Snapshot>>,
    deadline: Option<Instant>,
    previous: Option<(Instant, Snapshot)>,
    ready: bool,
}

impl Observer {
    fn start() -> io::Result<Self> {
        let mut child = crate::receiver::start_observer()?;
        let (Some(mut input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(invalid("观察器没有提供输入/输出管道"));
        };
        let mut output = BufReader::new(output);
        let (requests, commands) = mpsc::channel::<Vec<String>>();
        let (respond, answers) = mpsc::channel();
        let pipe = thread::Builder::new()
            .name("efishient-observer-pipe".into())
            .spawn(move || {
                let mut accepts_ids = false;
                while let Ok(ids) = commands.recv() {
                    let reply = (|| {
                        let json = serde_json::to_vec(&ids).map_err(invalid_json)?;
                        input.write_all(b"snapshot")?;
                        if accepts_ids && !ids.is_empty() && json.len() <= 100_000 {
                            input.write_all(b" ")?;
                            input.write_all(&json)?;
                        }
                        input.write_all(b"\n")?;
                        input.flush()?;
                        let mut line = vec![];
                        output
                            .by_ref()
                            .take((LIMIT + 1) as u64)
                            .read_until(b'\n', &mut line)?;
                        if line.len() > LIMIT || line.last() != Some(&b'\n') {
                            return Err(invalid("观察器响应不完整"));
                        }
                        let value: Value = serde_json::from_slice(&line).map_err(invalid_json)?;
                        accepts_ids = value.get("deleted_sessions").is_some_and(Value::is_array);
                        parse(&value)
                    })();
                    let failed = reply.is_err();
                    if respond.send(reply).is_err() || failed {
                        break;
                    }
                }
            });
        if let Err(e) = pipe {
            let _ = child.kill();
            let _ = child.wait();
            return Err(e);
        }
        Ok(Self {
            child,
            requests,
            answers,
            deadline: None,
            previous: None,
            ready: false,
        })
    }

    fn update(&mut self, reply: &mut Reply) -> io::Result<()> {
        let now = Instant::now();
        let mut fresh = false;
        if let Some(deadline) = self.deadline {
            match self.answers.try_recv() {
                Ok(Ok(snapshot)) => {
                    self.previous = Some((now, snapshot));
                    self.ready = true;
                    self.deadline = None;
                    fresh = true;
                }
                Ok(Err(e)) => return Err(e),
                Err(mpsc::TryRecvError::Empty) if now < deadline => (),
                Err(_) => return Err(invalid("观察器退出或超时")),
            }
        }
        if self.deadline.is_none() {
            let ids = reply
                .snapshot
                .rows
                .iter()
                .take(2048)
                .map(|row| row.id.clone())
                .collect();
            self.requests
                .send(ids)
                .map_err(|_| invalid("观察器已退出"))?;
            self.deadline = Some(
                now + if self.ready {
                    DEADLINE
                } else {
                    Duration::from_secs(8)
                },
            );
        }
        if let Some((observed_at, last)) = &self.previous
            && now.duration_since(*observed_at) < Duration::from_millis(1300)
        {
            add_observations(&mut reply.snapshot, last, reply.features, fresh);
        }
        Ok(())
    }
}

impl Drop for Observer {
    fn drop(&mut self) {
        // This private observer serves only this feed. Network receiver processes outlive it.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub type Update = Result<Snapshot, String>;

pub struct Feed {
    pending: Arc<Mutex<VecDeque<Update>>>,
    stop: mpsc::Sender<()>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Feed {
    pub fn start() -> Result<Self, String> {
        let pending = Arc::new(Mutex::new(VecDeque::new()));
        let mailbox = Arc::clone(&pending);
        let (stop, lifetime) = mpsc::channel::<()>();
        let worker = thread::Builder::new()
            .name("efishient-codex-feed".into())
            .spawn(move || {
                let mut next_start = Instant::now();
                let mut next_observer = Instant::now();
                let mut observer: Option<Observer> = None;
                let mut primary_port = Endpoint::new(PRIMARY);
                let mut companion_port = Endpoint::new(COMPANION);
                loop {
                    let primary = primary_port.read();
                    if primary
                        .as_ref()
                        .is_err_and(|e| e.kind() == io::ErrorKind::ConnectionRefused)
                        && Instant::now() >= next_start
                    {
                        next_start = Instant::now() + Duration::from_secs(30);
                        let _ = crate::receiver::start_receiver(PRIMARY);
                    }
                    let update = pull(primary, || companion_port.read()).map(|mut reply| {
                        if !reply.features.needs_observer() {
                            observer = None;
                        } else {
                            if observer.is_none() && Instant::now() >= next_observer {
                                observer = Observer::start().ok();
                                next_observer = Instant::now() + Duration::from_secs(30);
                            }
                            if let Some(active) = &mut observer
                                && active.update(&mut reply).is_err()
                            {
                                observer = None;
                                next_observer = Instant::now() + Duration::from_secs(30);
                            }
                        }
                        reply.snapshot
                    });
                    if update.is_err() {
                        observer = None;
                    }
                    {
                        let mut queue = mailbox.lock().unwrap();
                        if queue.len() >= 16 {
                            queue.pop_front();
                        }
                        queue.push_back(update);
                    }
                    if lifetime.recv_timeout(POLL) != Err(mpsc::RecvTimeoutError::Timeout) {
                        break;
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            pending,
            stop,
            worker: Some(worker),
        })
    }

    pub fn try_recv(&self) -> Option<Update> {
        self.pending.lock().unwrap().pop_front()
    }
}

impl Drop for Feed {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::net::TcpListener;

    fn session(id: &str, state: &str, turn: &str) -> Session {
        Session {
            id: id.into(),
            title: "同样的标题".into(),
            state: state.into(),
            turn: turn.into(),
            ..Session::default()
        }
    }

    fn snapshot(rows: Vec<Session>) -> Snapshot {
        Snapshot {
            rows,
            ..Snapshot::default()
        }
    }

    #[test]
    fn accepts_real_loopback_wire_format_and_headers() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = BufReader::new(&stream);
            let mut text = String::new();
            loop {
                let mut line = String::new();
                request.read_line(&mut line).unwrap();
                if line == "\r\n" {
                    break;
                }
                text.push_str(&line);
            }
            assert!(text.starts_with("GET /api/state HTTP/1.0\r\n"));
            assert!(text.contains(&format!("Host: 127.0.0.1:{port}\r\n")));
            let body = json!({"sessions":3,"state":"working","session":"a","session_states":[
                {"source":"codex","session":"a","state":"working","session_title":" 同名 ","tool_kind":"network","age":2,"subagent":true},
                {"source":"codex","session":"b","state":"attention","session_title":"同名","tool_kind":"local","age":3},
                {"source":"claude","session":"ignored","state":"working"}],"deleted_sessions":["confirmed","confirmed"]}).to_string();
            write!(stream,"HTTP/1.0 200 OK\r\nContent-Length: {}\r\nx-StackLamp-Tool-Kinds: 1\r\nX-StackLamp-Live-Calls: 1\r\nX-StackLamp-Session-Deletes: 1\r\nX-eFishient-Subagents: 1\r\n\r\n{body}",body.len()).unwrap();
        });
        let reply = fetch(port).unwrap();
        server.join().unwrap();
        assert!(reply.features.tool_kinds && reply.features.live_calls && reply.features.deletes);
        assert!(!reply.features.needs_observer());
        assert_eq!(reply.snapshot.ports, [port]);
        assert_eq!(reply.snapshot.deleted, ["confirmed"]);
        let rows = reply.snapshot.rows;
        assert_eq!(rows.len(), 2);
        assert_eq!(
            (&rows[0].id, &rows[1].id),
            (&"b".to_owned(), &"a".to_owned())
        );
        assert_eq!(rows[0].title, rows[1].title);
        assert!(rows[0].tool_kind.is_empty());
        assert_eq!(rows[1].tool_kind, "network");
        assert!(rows[1].subagent && !rows[0].subagent);
    }

    #[test]
    fn merging_keeps_unresolved_approval_terminal_and_explicit_tombstones() {
        let mut old = snapshot(vec![
            session("one", "attention", "t"),
            session("two", "stopped", "t"),
            session("three", "attention", "old"),
            session("old_only", "waiting", "t"),
        ]);
        old.ports.push(PRIMARY);
        old.deleted.push("gone".into());
        let mut new = snapshot(vec![
            session("one", "working", "t"),
            session("two", "waiting", "t"),
            session("three", "working", "new"),
            session("gone", "working", "t"),
        ]);
        new.ports.push(COMPANION);
        let merged = merge(
            old,
            Reply {
                snapshot: new,
                features: Features::default(),
            },
        )
        .snapshot;
        assert_eq!(merged.ports, [PRIMARY, COMPANION]);
        assert_eq!(
            merged
                .rows
                .iter()
                .map(|s| s.state.as_str())
                .collect::<Vec<_>>(),
            ["attention", "working", "waiting", "stopped"]
        );
        assert_eq!(merged.deleted, ["gone"]);
        assert_eq!(
            merged.rows.iter().find(|s| s.id == "three").unwrap().turn,
            "new"
        );
    }

    #[test]
    fn observer_refines_only_matching_active_turns_and_respects_terminal_states() {
        let mut rows = snapshot(vec![
            session("pending", "attention", "t"),
            session("complete", "stopped", "t"),
            session("changed", "waiting", "old"),
            session("valid", "waiting", "t"),
            session("gone", "working", "t"),
        ]);
        let tools = ["pending", "complete", "changed", "valid"].map(|id| Session {
            observation: "running_tool".into(),
            tool_kind: "local".into(),
            ..session(id, "working", "t")
        });
        let mut observed = snapshot(tools.to_vec());
        observed.deleted.push("gone".into());
        add_observations(&mut rows, &observed, Features::default(), true);
        assert_eq!(
            rows.rows
                .iter()
                .find(|s| s.id == "valid")
                .unwrap()
                .tool_kind,
            "local"
        );
        assert_eq!(rows.rows.iter().filter(|s| s.state == "working").count(), 1);
        assert_eq!(rows.rows[0].id, "pending");
        assert_eq!(rows.rows.len(), 4);
    }

    #[test]
    fn old_receivers_keep_an_observed_child_through_wait_tools_and_completion() {
        let features = Features {
            live_calls: true,
            deletes: true,
            ..Features::default()
        };
        assert!(features.needs_observer());
        let parent = session("parent", "waiting", "parent-turn");
        let mut child = Session {
            subagent: true,
            title: "reviewer".into(),
            age: Some(0.0),
            ..session("child", "waiting", "child-turn")
        };
        for (state, reading) in [
            ("waiting", "open_turn"),
            ("working", "running_tool"),
            ("waiting", "open_turn"),
            ("stopped", "closed_turn"),
        ] {
            child.state = state.into();
            child.observation = reading.into();
            let mut reply = snapshot(vec![parent.clone()]);
            add_observations(&mut reply, &snapshot(vec![child.clone()]), features, true);
            assert_eq!(reply.rows.len(), 2);
            assert!(reply.rows.contains(&parent) && reply.rows.contains(&child));
        }

        let mut hooked = session("child", "attention", "child-turn");
        hooked.age = Some(1.0);
        child.state = "working".into();
        child.observation = "running_tool".into();
        merge_subagent(&mut hooked, &child);
        assert_eq!((&*hooked.state, &*hooked.title), ("attention", "reviewer"));
        child.state = "stopped".into();
        merge_subagent(&mut hooked, &child);
        assert_eq!(hooked.state, "attention");
        child.observation = "closed_turn".into();
        child.age = Some(8.0);
        merge_subagent(&mut hooked, &child);
        assert_eq!(hooked.state, "attention");
        child.age = Some(0.0);
        merge_subagent(&mut hooked, &child);
        assert_eq!(hooked.state, "stopped");

        child.turn = "earlier-turn".into();
        child.age = Some(64.0);
        child.state = "working".into();
        child.observation = "running_tool".into();
        merge_subagent(&mut hooked, &child);
        assert_eq!(hooked.state, "stopped");
    }

    #[test]
    fn combined_attention_requires_an_explicit_running_local_tool() {
        let mut rows = serde_json::json!({"session_states": [{
            "source": "codex", "session": "demo", "state": "attention",
            "tool_kind": "local", "observation": "running_tool"
        }]});
        let kind = |value: &Value| parse(value).unwrap().rows.remove(0).tool_kind;
        assert_eq!(kind(&rows), "local");
        rows["session_states"][0]["observation"] = "recent_tool".into();
        assert!(kind(&rows).is_empty());
        rows["session_states"][0]["observation"] = "running_tool".into();
        rows["session_states"][0]["tool_kind"] = "network".into();
        assert!(kind(&rows).is_empty());
    }

    #[test]
    fn malformed_snapshot_never_looks_like_idle_and_absence_is_not_a_delete() {
        assert!(parse(&json!({"status":"offline"})).is_err());
        assert!(
            parse(&json!({"session_states":[{"source":"codex","session":"ok","state":"???"}]}))
                .is_err()
        );
        let snapshot = parse(&json!({"session_states":[]})).unwrap();
        assert!(snapshot.rows.is_empty() && snapshot.deleted.is_empty());
    }
}
