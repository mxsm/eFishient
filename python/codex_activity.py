"""Read local Codex turn and item metadata to supplement lifecycle hooks."""

from contextlib import closing
from dataclasses import dataclass
from datetime import datetime
import json
import mmap
import os
from pathlib import Path
import re
import sqlite3
import threading
import time

from agent_hooks import codex_asks_user, codex_passive_tool, codex_tool_kind


_POLL = 0.35
_SWEEP = 5.0
_DISCOVERY = 15 * 60
RECENT_TOOL_SECONDS = 1.5
_TITLE_CACHE_SECONDS = 2.0
_TAIL_LIMIT = 1024 * 1024
# Match only the shallow, scalar event header written by Codex. Stop before
# the first opaque field (input, arguments, output, message, etc.). In
# particular a quoted lookalike inside an argument cannot open/close a call.
_HEADER = re.compile(
    rb'\s*\{\s*"timestamp"\s*:\s*"([0-9TtZz:+. -]{18,40})"\s*,'
    rb'\s*(?:"ordinal"\s*:\s*\d+\s*,\s*)?"type"\s*:\s*"(response_item|event_msg)"\s*,'
    rb'\s*"payload"\s*:\s*\{\s*"type"\s*:\s*"([a-z_]{1,40})"')
_FIELD = re.compile(rb'\s*,\s*"(id|status|call_id|name|namespace|role)"\s*:\s*(?:"([A-Za-z0-9_.:/-]{1,256})"|null)')
_REPLY_TAG = "send_user_message_question_reply"
_REPLY_CONTENT = re.compile(rb'\s*,\s*"content"\s*:\s*\[\s*\{\s*"type"\s*:\s*"input_text"\s*,'
                            rb'\s*"text"\s*:\s*"<send_user_message_question_reply>')
_USER_SOURCES = {"cli", "vscode", "exec", "appserver", "mcp", "desktop"}
_LATEST_TURN = """
    SELECT turn_id, status, started_at, completed_at, {offset} FROM thread_turns
    WHERE thread_id = ? ORDER BY rollout_ordinal DESC LIMIT 1
"""
_ITEM_TIMES = """
    SELECT MAX(created_at_ms), MAX(started_at_ms), MAX(completed_at_ms)
    FROM thread_items WHERE thread_id = ? AND turn_id = ?
"""
# An MCP item doesn't say what its tool does. A collaboration item can even
# represent a wait. Neither requires opening item_json or another payload.
_ITEM_KINDS = {
    "commandExecution": "local", "fileChange": "local", "imageView": "local",
    "webSearch": "network", "mcpToolCall": None, "dynamicToolCall": None, "imageGeneration": None,
}
_LOCAL_ITEMS = ",".join(f"'{item}'" for item, kind in _ITEM_KINDS.items() if kind == "local")
_LATEST_TOOL = f"""
    SELECT item_type, started_at_ms, completed_at_ms FROM thread_items
    WHERE thread_id = ? AND turn_id = ? AND item_type IN ({",".join("?" for _ in _ITEM_KINDS)})
      AND ((completed_at_ms IS NULL AND started_at_ms > ? AND started_at_ms <= ?)
           OR (completed_at_ms >= ? AND completed_at_ms <= ?))
    ORDER BY completed_at_ms IS NULL DESC, (? AND completed_at_ms IS NULL AND item_type IN ({_LOCAL_ITEMS})) DESC,
             COALESCE(completed_at_ms, started_at_ms) DESC, rowid DESC LIMIT 1
"""


class _DesktopQuestions:
    """Track question cards by call and item ID, scoped to one Codex turn."""

    def __init__(self):
        self.pending = {}
        self.resolved = set()
        self.updated = 0.0

    def _resolve(self, call, stamp):
        del self.pending[call]
        self.resolved.add(call)
        self.updated = stamp

    def _reply(self, content, stamp):
        text = content[0]["text"].strip()
        closing = f"</{_REPLY_TAG}>"
        if not text.endswith(closing):
            return
        items = json.loads(text.removeprefix(f"<{_REPLY_TAG}>").removesuffix(closing))
        if not isinstance(items, list):
            return
        for item in items:
            try:
                tool, call, index = json.loads(item["questionItemId"])
            except (KeyError, TypeError, ValueError):
                continue
            if tool != "request_user_input_async" or not isinstance(call, str) or type(index) is not int:
                continue
            remaining = self.pending.get(call)
            if remaining is not None and index in remaining:
                remaining.remove(index)
                self.updated = stamp
                if not remaining:
                    self._resolve(call, stamp)

    def observe(self, data, start, end, pos, event, fields, stamp):
        name = (fields.get(b"name") or b"").decode("ascii").removeprefix("functions.")
        call = (fields.get(b"call_id") or b"").decode("ascii")
        try:
            if event == b"function_call" and codex_asks_user(name) and fields.get(b"namespace") in (None, b"functions"):
                # In desktop rollouts the call ID follows the encoded arguments.
                # Only the number of cards and their identity survive this read.
                payload = json.loads(data[start:end])["payload"]
                call = payload["call_id"]
                if not isinstance(call, str) or not call or len(call) > 256 or call in self.resolved:
                    return
                remaining = None
                if name == "request_user_input_async":
                    questions = json.loads(payload["arguments"])["questions"]
                    if not isinstance(questions, list) or not questions:
                        return
                    remaining = set(range(len(questions)))
                self.pending.setdefault(call, remaining)
                self.updated = stamp
            elif event == b"function_call_output" and call in self.pending:
                if self.pending[call] is not None:
                    receipt = json.loads(data[start:end])["payload"].get("output")
                    if isinstance(receipt, str):
                        try:
                            receipt = json.loads(receipt)
                        except ValueError:
                            pass
                    if isinstance(receipt, dict) and receipt.get("accepted") is True:
                        return  # The client displayed the card. The user may still be deciding.
                self._resolve(call, stamp)
            elif (event == b"message" and self.pending and fields.get(b"role") == b"user"
                  and _REPLY_CONTENT.match(data, pos, min(end, pos + 256))):
                self._reply(json.loads(data[start:end])["payload"]["content"], stamp)
        except (KeyError, IndexError, TypeError, ValueError, RecursionError):
            return


class _RolloutCalls:
    """Incrementally observe explicitly dispatched Code Mode calls that SQLite saves only on completion."""

    def __init__(self, path, offset):
        self.path = path
        self.start = self.position = offset
        self.active = {}
        self.finished = {}
        self.returns = {}
        self.typed_finishes = {}
        self.questions = _DesktopQuestions()
        self.closed = False

    @classmethod
    def open(cls, home, raw, session, offset):
        if not isinstance(raw, str) or not isinstance(offset, int) or offset < 0:
            return None
        try:
            # Codex on Windows stores extended-length paths, including for ordinary DOS drives.
            path = Path(os.path.normpath(raw.removeprefix("\\\\?\\"))).resolve()
            if not path.is_relative_to((home / "sessions").resolve()) or not path.name.endswith(session + ".jsonl"):
                return None
        except (OSError, ValueError, RuntimeError):
            return None
        return cls(path, offset)

    def _record(self, data, start, end, absolute, *, questions_only=False):
        limit = min(end, start + 1024)
        header = _HEADER.match(data, start, limit)
        if not header:
            return
        category, event = header.group(2, 3)
        if category == b"event_msg":
            if event in (b"task_complete", b"turn_aborted") or (event == b"task_started" and absolute != self.start):
                self.active.clear()
                self.questions.resolved.update(self.questions.pending)
                self.questions.pending.clear()
                self.closed = True
            return
        normal_call = event in (b"custom_tool_call", b"custom_tool_call_output")
        if normal_call and questions_only:
            return
        if not normal_call and (event not in (b"function_call", b"function_call_output", b"message")
                                or (event == b"message" and not self.questions.pending)):
            return
        fields = {}
        pos = header.end()
        while (field := _FIELD.match(data, pos, limit)) is not None:
            fields[field[1]] = field[2]
            pos = field.end()
        try:
            stamp = datetime.fromisoformat(header[1].decode("ascii").replace("Z", "+00:00")).timestamp()
        except (ValueError, OSError, OverflowError):
            return
        if not normal_call:
            self.questions.observe(data, start, end, pos, event, fields, stamp)
            return
        call = fields.get(b"call_id")
        if not call:
            return
        call = call.decode("ascii")
        if event == b"custom_tool_call_output":
            self.finished[call] = stamp
            previous = self.active.pop(call, None)
            if previous is not None:
                self.returns[call] = previous[0], stamp, previous[1]
        elif name := fields.get(b"name"):
            tool = name.decode("ascii").removeprefix("functions.")
            self.returns.clear()
            if codex_passive_tool(tool):
                return
            if call not in self.finished:
                self.active.setdefault(call, (stamp, codex_tool_kind(tool)))

    def latest(self, wall, ttl):
        if self.closed:
            return None
        try:
            with self.path.open("rb") as stream:
                size = os.fstat(stream.fileno()).st_size
                if size < self.position:
                    self.active.clear()
                    self.questions.pending.clear()
                    self.closed = True
                    return None
                if size > self.position:
                    begin = max(self.position, size - _TAIL_LIMIT)
                    aligned = self.position - self.position % mmap.ALLOCATIONGRANULARITY
                    with mmap.mmap(stream.fileno(), size - aligned, access=mmap.ACCESS_READ, offset=aligned) as data:
                        pos = self.position - aligned
                        if begin != self.position:
                            # Normal tool observations are bounded to the recent tail.
                            # Question lifecycles can span a much larger tool result.
                            self.active.clear()
                            self.returns.clear()
                            self.typed_finishes.clear()
                        while not self.closed and (newline := data.find(b"\n", pos)) >= 0:
                            self._record(data, pos, newline, aligned + pos, questions_only=aligned + pos < begin)
                            pos = newline + 1
                        self.position = aligned + pos
        except (OSError, ValueError, OverflowError):
            return None
        self.active = {call: entry for call, entry in self.active.items() if -2 <= wall - entry[0] < ttl}
        self.finished = {call: stamp for call, stamp in self.finished.items() if -2 <= wall - stamp < ttl}
        self.returns = {call: entry for call, entry in self.returns.items() if wall - entry[1] < RECENT_TOOL_SECONDS}
        self.typed_finishes = {key: claimed for key, claimed in self.typed_finishes.items()
                               if wall - key[1] < 2 * RECENT_TOOL_SECONDS}
        return max(self.active.values(), key=lambda entry: entry[0], default=None)

    def recent_return(self, joined, wall):
        # A typed inner result and its just-returned opaque wrapper can have
        # slightly different completion timestamps. Offer the concrete result
        # once without starting a new generic animation when it expires. Each
        # concrete interval can suppress at most one overlapping wrapper.
        for call, (start, finish, kind) in list(self.returns.items()):
            if kind is None:
                matching = [key for key, claimed in self.typed_finishes.items()
                            if not claimed and start <= key[0] <= key[1] <= finish
                            and finish - key[1] < RECENT_TOOL_SECONDS]
                if matching:
                    for key in matching:
                        self.typed_finishes[key] = True
                    del self.returns[call]
        return max(((finish, kind, call) for call, (_, finish, kind) in self.returns.items()
                    if joined <= finish <= wall and wall - finish < RECENT_TOOL_SECONDS),
                   key=lambda entry: entry[0], default=None)


@dataclass
class _Watch:
    turn: str
    joined: float
    last_stamp: float
    stopped: float = 0.0
    rollout: _RolloutCalls | None = None


def _codex_home():
    return Path(os.environ.get("CODEX_HOME") or (Path.home() / ".codex")).absolute()


def _open_readonly(path):
    db = sqlite3.connect(path.as_uri() + "?mode=ro", uri=True, timeout=0.08)
    db.execute("PRAGMA query_only=ON")
    return db


def _thread_columns(db, names):
    available = {row[1] for row in db.execute("PRAGMA table_info(threads)")}
    return ", ".join(name if name in available else "NULL" for name in names)


def _spawn_info(source, thread_source, agent_path):
    """Identify collaborating agents without treating reviews or other internal jobs as pets."""
    if isinstance(source, str) and source.lstrip().startswith("{"):
        try:
            origin = json.loads(source).get("subagent")
        except (ValueError, RecursionError):
            return None
        if isinstance(origin, dict) and isinstance(origin.get("thread_spawn"), dict):
            return origin["thread_spawn"]
        return None
    if thread_source == "subagent" and agent_path:
        return {}
    return None


def _agent_label(spawn, path, nickname, role):
    for value in (path, spawn.get("agent_path")):
        if isinstance(value, str) and (leaf := value.strip().rstrip("/").rsplit("/", 1)[-1]):
            return leaf
    for value in (nickname, spawn.get("agent_nickname"), role, spawn.get("agent_role")):
        if isinstance(value, str) and value.strip():
            return value.strip()
    return None


class CodexSessionTitles:
    """Look up Codex's user-facing name without consulting conversation content."""

    def __init__(self, home=None):
        self.home = Path(home).absolute() if home is not None else _codex_home()
        self._lock = threading.Lock()
        self._cache = {}
        self._expires = 0.0

    def _index_names(self, ids):
        latest = {}
        names = {}
        try:
            with (self.home / "session_index.jsonl").open("rb") as stream:
                for line in stream:
                    try:
                        entry = json.loads(line)
                    except (ValueError, RecursionError):
                        continue
                    if not isinstance(entry, dict):
                        continue
                    session = entry.get("id")
                    if not isinstance(session, str) or session not in ids:
                        continue
                    candidate = entry.get("thread_name")
                    if not isinstance(candidate, str):
                        continue
                    try:
                        stamp = datetime.fromisoformat(entry.get("updated_at", "").replace("Z", "+00:00")).timestamp()
                    except (ValueError, OverflowError, AttributeError, OSError):
                        # Older undated entries retain their order in the index.
                        stamp = float("-inf")
                    if stamp >= latest.get(session, float("-inf")):
                        latest[session] = stamp
                        names[session] = candidate if candidate.strip() else None
        except OSError:
            pass
        return names

    def get(self, session_id: str) -> str | None:
        if not isinstance(session_id, str) or not session_id:
            return None
        return self.get_many([session_id])[session_id]

    def get_many(self, session_ids):
        wanted = {session for session in session_ids if isinstance(session, str) and session}
        if not wanted:
            return {}
        with self._lock:
            now = time.monotonic()
            if now >= self._expires:
                self._cache.clear()
                self._expires = now + _TITLE_CACHE_SECONDS
            pending = list(wanted - self._cache.keys())
            if pending:
                names = {}
                agent_labels = {}
                try:
                    with closing(_open_readonly(self.home / "state_5.sqlite")) as db:
                        columns = _thread_columns(db, ("name", "source", "thread_source", "agent_path",
                                                       "agent_nickname", "agent_role"))
                        # Keep the IN clause below SQLite's variable limit on older builds.
                        for start in range(0, len(pending), 500):
                            batch = pending[start:start + 500]
                            marks = ",".join("?" for _ in batch)
                            rows = db.execute(f"SELECT id, {columns} FROM threads WHERE id IN ({marks})", batch)
                            for session, name, source, kind, path, nickname, role in rows:
                                if isinstance(name, str) and name.strip():
                                    names[session] = name
                                elif (spawn := _spawn_info(source, kind, path)) is not None:
                                    agent_labels[session] = _agent_label(spawn, path, nickname, role)
                except (sqlite3.Error, OSError, ValueError):
                    pass
                missing = set(pending) - names.keys()
                if missing:
                    names.update(self._index_names(missing))
                self._cache.update((session, names.get(session) or agent_labels.get(session)) for session in pending)
            return {session: self._cache[session] for session in wanted}


class CodexActivity:
    def __init__(self, ttl, excluded=()):
        self.ttl = ttl
        self.excluded = {excluded} if isinstance(excluded, str) else set(excluded)
        self.home = _codex_home()
        self._lock = threading.Lock()
        self._watch = {}
        self._cache = []
        self._refresh = 0.0
        self._next_sweep = 0.0
        self._observing_since = None
        self._closed_at_start = set()

    def _open(self, name):
        return _open_readonly(self.home / name)

    def _threads(self, wall, additional):
        # State metadata is an indexed discovery hint. Only persisted turn or
        # item timestamps extend the lease once a thread has been identified.
        with closing(self._open("state_5.sqlite")) as db:
            columns = _thread_columns(db, ("rollout_path", "source", "thread_source", "agent_path",
                                           "attached_thread_parent_id"))
            query = f"SELECT id, {columns} FROM threads WHERE archived = 0 AND "
            candidates = {row[0]: row[1:] for row in db.execute(query + "updated_at_ms >= ?",
                          (int((wall - min(self.ttl, _DISCOVERY)) * 1000),))}
            for session in (self._watch.keys() | additional) - candidates.keys() - self.excluded:
                row = db.execute(query + "id = ?", (session,)).fetchone()
                if row is not None:
                    candidates[session] = row[1:]
        threads = {}
        for session, (rollout, source, kind, path, attached) in candidates.items():
            if session in self.excluded:
                continue
            subagent = _spawn_info(source, kind, path) is not None
            root = (not attached and not path and kind in (None, "user", "chatgpt_handoff")
                    and isinstance(source, str) and source.lower() in _USER_SOURCES)
            if subagent or root:
                threads[session] = rollout, subagent
        return threads

    def _read(self, mono, wall):
        watching = {}
        output = []
        closed_at_start = set()
        refresh = mono + _POLL
        with closing(self._open("thread_history_1.sqlite")) as db:
            additional = set()
            sweep = mono >= self._next_sweep
            if sweep:
                # A long-running turn may still append items while its thread
                # list timestamp is old. Scan only the small turns table; each
                # candidate must still pass thread, latest-turn and age checks.
                additional = {row[0] for row in db.execute(
                    "SELECT DISTINCT thread_id FROM thread_turns WHERE status = 'inProgress'")}
            threads = self._threads(wall, additional)
            db.execute("BEGIN")
            has_offset = any(row[1] == "rollout_byte_offset" for row in db.execute("PRAGMA table_info(thread_turns)"))
            query = _LATEST_TURN.format(offset="rollout_byte_offset" if has_offset else "NULL")
            for session, (path, subagent) in threads.items():
                row = db.execute(query, (session,)).fetchone()
                if not row:
                    continue
                turn, status, started, completed, offset = row
                previous = self._watch.get(session)
                same_turn = (previous is not None and previous.turn == turn
                             and wall - previous.last_stamp < self.ttl)
                tool_kind = tool_at = recent_call = None
                finished_calls = None
                questions = None
                if status == "inProgress":
                    created, began, ended = db.execute(_ITEM_TIMES, (session, turn)).fetchone()
                    last_item = max(created or 0, began or 0, ended or 0) / 1000
                    stamp = max(started or 0, last_item)
                    rollout = previous.rollout if same_turn else _RolloutCalls.open(self.home, path, session, offset)
                    dispatched = rollout.latest(wall, self.ttl) if rollout else None
                    if rollout:
                        questions = rollout.questions
                        stamp = max(stamp, questions.updated)
                    asking = bool(questions and questions.pending and not rollout.closed)
                    if rollout and not rollout.closed:
                        finished_calls = {call: mono - (wall - stamp) for call, stamp in rollout.finished.items()}
                    if dispatched:
                        stamp = max(stamp, dispatched[0])
                    if wall - stamp >= (self.ttl if same_turn else min(self.ttl, _DISCOVERY)):
                        continue
                    watch = _Watch(turn, previous.joined if same_turn else wall, stamp, rollout=rollout)
                    observation, state = "open_turn", "waiting"
                    detail = "Codex 的回合仍在进行，等待模型或下一个可观测的工具事件。"
                    # Prefer actual execution to the short completion display, then
                    # the newest call in that group. The type and time come from the same row.
                    latest = db.execute(_LATEST_TOOL, (
                        session, turn, *_ITEM_KINDS, (wall - self.ttl) * 1000, wall * 1000,
                        max(watch.joined, wall - RECENT_TOOL_SECONDS) * 1000, wall * 1000,
                        asking,
                    )).fetchone()
                    if latest:
                        item_type, began, finished = latest
                        tool_kind = _ITEM_KINDS[item_type]
                        if finished is None:
                            observation, state = "running_tool", "working"
                            detail = "Codex 已记录工具开始，尚未记录该调用结束。"
                            tool_at = mono - (wall - began / 1000)
                        else:
                            observation, state = "recent_tool", "working"
                            detail = "Codex 刚记录了工具完成，绿灯短显 1.5 秒。"
                            tool_at = mono - (wall - finished / 1000)
                            refresh = min(refresh, tool_at + RECENT_TOOL_SECONDS)
                            if rollout and tool_kind and began is not None:
                                rollout.typed_finishes.setdefault((began / 1000, finished / 1000), False)
                    recent = rollout.recent_return(watch.joined, wall) if rollout and not rollout.closed else None
                    if dispatched and observation != "running_tool":
                        state, observation = "working", "running_tool"
                        tool_at, tool_kind = mono - (wall - dispatched[0]), dispatched[1]
                        detail = "Codex 已派发工具，尚未记录该调用的返回。"
                    elif observation == "open_turn" and recent:
                        finish, tool_kind, recent_call = recent
                        state, observation = "working", "recent_tool"
                        tool_at = mono - (wall - finish)
                        detail = "Codex 已记录工具返回，绿灯短显 1.5 秒。"
                        refresh = min(refresh, tool_at + RECENT_TOOL_SECONDS)
                    if asking:
                        local = ((observation == "running_tool" and tool_kind == "local")
                                 or any(kind == "local" for _, kind in rollout.active.values()))
                        state = "attention"
                        observation, tool_kind = ("running_tool", "local") if local else ("pending_input", None)
                        tool_at = recent_call = None
                        detail = "Codex 的问题正在等待回答。"
                elif status in {"completed", "interrupted", "failed"}:
                    if not same_turn:
                        if not subagent or completed is None:
                            continue
                        if self._observing_since is None:
                            # Codex stores whole seconds. Remember completions already
                            # present in this second when the observer first connects.
                            if completed >= int(wall):
                                closed_at_start.add((session, turn))
                            continue
                        if completed < self._observing_since or (session, turn) in self._closed_at_start:
                            continue
                    # A short child turn can finish entirely between two polls.
                    stamp = completed or (previous.stopped if same_turn else 0) or wall
                    watch = _Watch(turn, previous.joined if same_turn else wall, stamp, stamp)
                    state, observation = "stopped", "closed_turn"
                    detail = {"completed": "已跟踪的 Codex 回合已完成。",
                              "interrupted": "已跟踪的 Codex 回合已中断。",
                              "failed": "已跟踪的 Codex 回合因错误停止。"}[status]
                else:
                    continue
                if not stamp or stamp > wall + 2:
                    continue
                age = max(0, wall - stamp)
                if age >= self.ttl:
                    continue
                refresh = min(refresh, mono + self.ttl - age)
                watching[session] = watch
                row = dict(source="codex", session=session, turn=turn, state=state,
                           updated=mono - age, observation=observation, detail=detail)
                if subagent:
                    row["subagent"] = True
                if tool_at is not None:
                    row["tool_at"] = tool_at
                if tool_kind:
                    row["tool_kind"] = tool_kind
                if finished_calls:
                    row["finished_calls"] = finished_calls
                if questions and questions.resolved:
                    row["resolved_questions"] = tuple(questions.resolved)
                if recent_call:
                    row["recent_call"] = recent_call
                output.append(row)
        self._watch = watching
        if self._observing_since is None:
            self._observing_since = int(wall)
            self._closed_at_start = closed_at_start
        if sweep:
            self._next_sweep = mono + _SWEEP
        return output, refresh

    def snapshots(self):
        with self._lock:
            now = time.monotonic()
            if now >= self._refresh:
                try:
                    self._cache, self._refresh = self._read(now, time.time())
                except (OSError, sqlite3.Error, ValueError):
                    self._cache, self._refresh = [], now + _POLL
            return [dict(row) for row in self._cache]
