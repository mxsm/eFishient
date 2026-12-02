"""eFishient local state receiver, browser view and manual event sender."""

import argparse
import json
import sys
import threading
import time
from dataclasses import dataclass, field
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.error import URLError
from urllib.parse import unquote
from urllib.request import ProxyHandler, Request, build_opener

from agent_hooks import COMPANION_PORT, TOOL_KINDS_HEADER, codex_asks_user, codex_passive_tool, codex_tool_kind
from codex_activity import CodexActivity, CodexSessionTitles, RECENT_TOOL_SECONDS
from codex_deletions import CodexDeletions

HOST = "127.0.0.1"
PORT = 8765
APP_DIR = Path(__file__).resolve().parent
# Releases ship the web assets alongside the receiver; both source versions share them.
WEB_ROOT = APP_DIR.parent if (APP_DIR / "desktop/build.py").is_file() else APP_DIR
ASSET_CATALOG = "assets/catalog.json"


def web_source(root, relative):
    # Source checkouts keep the dashboard in docs/. Portable releases serve it
    # beside the receiver so its relative links to assets/ also work offline.
    if relative in ("eFishient.html", "eFishient.md") and (root / "docs" / relative).is_file():
        return root / "docs" / relative
    return root / relative


def web_files(root):
    files = {}
    catalog = root / ASSET_CATALOG
    if catalog.is_file():
        files["/" + ASSET_CATALOG] = ASSET_CATALOG
        for entry in json.loads(catalog.read_text(encoding="utf-8-sig"))["classicWeb"]:
            path = Path(entry)
            if path.is_absolute() or path.drive or ".." in path.parts:
                raise ValueError(f"Expected a relative web asset path: {entry}")
            relative = "assets/" + path.as_posix()
            files["/" + relative] = files["/concepts/" + path.name] = relative
    else:
        # Earlier portable releases kept the web player and its atlases in concepts/.
        legacy = root / "concepts"
        names = ["walklight-frames.js", "walklight-player.js", "walklight-picker.js", "走走灯-五态动画.html"]
        names.extend(path.name for path in legacy.glob("walklight-*.png"))
        for name in names:
            if (legacy / name).is_file():
                files["/assets/classic/" + name] = files["/concepts/" + name] = "concepts/" + name
    for suffix in (".html", ".md"):
        current = "eFishient" + suffix
        legacy = "StackLamp" + suffix
        name = legacy if not web_source(root, current).is_file() and (root / legacy).is_file() else current
        files["/" + current] = files["/" + legacy] = name
    files["/"] = files["/eFishient.html"]
    return files


WEB_FILES = web_files(WEB_ROOT)
WEB_TYPES = {
    ".html": "text/html; charset=utf-8", ".md": "text/markdown; charset=utf-8",
    ".js": "text/javascript; charset=utf-8", ".png": "image/png",
    ".json": "application/json; charset=utf-8",
}
EVENTS = (
    "begin", "tool_start", "tool_end", "attention", "resume",
    "waiting", "heartbeat", "end", "detach",
)
PRIORITY = {"attention": 4, "working": 3, "waiting": 2, "stopped": 1}


def validate(payload):
    allowed = {"source", "session", "event", "turn", "tool", "call"}
    if not isinstance(payload, dict) or payload.keys() - allowed:
        raise ValueError("Unexpected event fields")
    for key in ("source", "session", "event"):
        if key not in payload:
            raise ValueError("Missing " + key)
    for value in payload.values():
        if not isinstance(value, str) or not value.strip() or len(value) > 256:
            raise ValueError("Expected short nonempty strings")
        if any(ord(c) < 32 for c in value):
            raise ValueError("Unexpected control character")
    if payload["event"] not in EVENTS:
        raise ValueError("Unknown event")
    if payload["event"] in {"tool_start", "tool_end"} and not ({"tool", "call"} & payload.keys()):
        raise ValueError("Tool events require tool or call")


@dataclass
class Prompt:
    tool: str
    # A name-only approval stays pending until all its matching calls finish.
    candidates: set = field(default_factory=set)


@dataclass
class Session:
    turn: str = ""
    updated: float = 0
    ended: bool = False
    calls: dict = field(default_factory=dict)
    closed: set = field(default_factory=set)
    prompts: dict = field(default_factory=dict)
    serial: int = 0
    tool_boundary: float = 0
    recent_kind: str | None = None
    recent_tool: bool = False

    def state(self):
        if self.ended:
            return "stopped"
        if self.prompts:
            return "attention"
        return "working" if self.calls else "waiting"

    def accept(self, event, tool, call):
        prompt = ("session", "")
        if call:
            prompt = ("call", call)
        elif tool:
            prompt = ("tool", tool)
        if event == "end":
            self.ended = True
            self.calls.clear()
            self.prompts.clear()
            self.closed.clear()
            self.recent_kind = None
            self.recent_tool = False
        elif event == "tool_start":
            if call:
                key = ("call", call)
                if call in self.closed or key in self.calls:
                    return
            else:
                self.serial += 1
                key = ("anonymous", self.serial)
            self.calls[key] = (tool, self.updated)
        elif event == "attention":
            if call and call in self.closed:
                return
            candidates = {k for k, (name, _) in self.calls.items() if name == tool and tool}
            pending = self.prompts.setdefault(prompt, Prompt(tool))
            pending.tool = pending.tool or tool
            pending.candidates.update(candidates)
        elif event == "resume":
            self.prompts.pop(prompt, None)
        elif event == "tool_end":
            key = ("call", call)
            if call:
                if call in self.closed:
                    return
                self.closed.add(call)
            else:
                # Supplying a call ID is preferred. For name-only sources,
                # each completion consumes one anonymous start of that name.
                key = next((k for k, (name, _) in self.calls.items()
                            if k[0] == "anonymous" and name == tool), None)
            name, _ = self.calls.pop(key, ("", 0))
            actual_tool = name or tool
            self.tool_boundary = self.updated
            self.recent_kind = codex_tool_kind(actual_tool)
            self.recent_tool = not codex_passive_tool(actual_tool)
            if call:
                self.prompts.pop(("call", call), None)
            tool_prompt = ("tool", actual_tool)
            pending = self.prompts.get(tool_prompt)
            if pending and key in pending.candidates:
                pending.candidates.discard(key)
                if not pending.candidates:
                    del self.prompts[tool_prompt]
        if event in {"tool_start", "attention", "resume"} or (event == "waiting" and tool):
            # Explicit wait tools, fresh work, and approvals end the previous short display.
            self.tool_boundary = self.updated
            self.recent_kind = None
            self.recent_tool = False

    def blocked(self, key, name):
        return (("session", "") in self.prompts or key in self.prompts
                or ("tool", name) in self.prompts)

    def display(self, now, codex, history):
        same_live_turn = history and self.turn and self.turn == history["turn"] and not self.ended
        if (codex and history and history["state"] == "attention" and not self.turn and not self.prompts
                and (not self.ended or history["updated"] > self.updated)):
            # An unscoped hook cannot attribute its hammer to the observed question's turn.
            return history
        if same_live_turn and self.prompts:
            for call in history.get("resolved_questions", ()):
                key = ("call", call)
                if key in self.prompts and codex_asks_user(self.prompts[key].tool):
                    del self.prompts[key]
                    self.closed.add(call)
        if same_live_turn and self.calls:
            # If the native post-hook was lost, an explicit output for exactly
            # that call is also final. Never match by generic name or timing alone.
            finished = history.get("finished_calls", {})
            for key, (name, _) in list(self.calls.items()):
                if key[0] == "call" and key[1] in finished and not self.blocked(key, name):
                    del self.calls[key]
                    self.closed.add(key[1])
                    stamp = finished[key[1]]
                    if stamp >= self.tool_boundary:
                        self.tool_boundary = stamp
                        self.recent_tool = not codex_passive_tool(name)
                        self.recent_kind = codex_tool_kind(name)
        # A desktop async call can return to the model long before the user answers.
        state = "attention" if same_live_turn and history["state"] == "attention" else self.state()
        kind = observation = None
        active_at = 0
        if state == "attention" and codex:
            if any(codex_tool_kind(name) == "local" and not self.blocked(key, name)
                   for key, (name, _) in self.calls.items()):
                kind, observation = "local", "running_tool"
            elif (same_live_turn and history["observation"] == "running_tool"
                  and history.get("tool_kind") == "local"
                  and all(codex_asks_user(prompt.tool) for prompt in self.prompts.values())):
                # Typed execution history excludes the input tool itself. An
                # approval for a command needs call identity, which this row lacks.
                kind, observation = "local", "running_tool"
        elif state == "working" and codex:
            name, active_at = next(reversed(self.calls.values()))
            kind = codex_tool_kind(name)
            observation = "running_tool"
        elif state == "waiting" and codex and self.recent_tool and now - self.tool_boundary < RECENT_TOOL_SECONDS:
            state, kind, observation = "working", self.recent_kind, "recent_tool"

        # Hosted web search has no tool hook. A newer, typed history item in
        # the same turn can fill that gap. A completed item never replaces an
        # active hook call, and an earlier history item cannot revive a cleared approval.
        # A child can finish without a Stop hook from an older installation.
        # SQLite records completion to the nearest second.
        if (same_live_turn and history["state"] == "stopped" and history["updated"] + 1 >= self.updated
                and (all(codex_asks_user(p.tool) for p in self.prompts.values()) or history.get("subagent"))):
            return history
        if same_live_turn and state != "attention":
            at = history.get("tool_at")
            if at is not None:
                running = history["observation"] == "running_tool"
                # A hosted search may still be running when a newer shell call ends.
                hosted = running and history.get("tool_kind") == "network"
                newer = hosted or at >= self.tool_boundary
                eligible = (running and at > active_at) if self.calls else True
                # A coarse mcpToolCall completion must not erase a specific,
                # contemporary classification supplied by that tool's own hook.
                informative = history.get("tool_kind") or not kind or (running and not self.calls)
                duplicate_return = history.get("recent_call") in self.closed and not history.get("tool_kind")
                if newer and eligible and informative and not duplicate_return:
                    return history

        detail = {
            "attention": "等待人工确认，或等待后续事件证实请求已处理。",
            "working": (f"已观察到 {len(self.calls)} 个尚未结束的工具调用。" if self.calls
                        else "刚收到工具完成事件，绿灯短显 1.5 秒。"),
            "waiting": "回合进行中，正在等待模型或下一个可观测事件。",
            "stopped": "已收到回合结束或中断事件。",
        }[state]
        return dict(state=state, updated=self.updated, detail=detail, tool_kind=kind, observation=observation, turn=self.turn)


def public_age(row, now):
    elapsed = max(0.0, now - row["updated"])
    # Keep the integer event age for existing clients. A desktop attaching
    # mid-countdown also needs the fraction of the last second before bloom.
    if row["state"] == "stopped":
        return {"age": int(elapsed), "state_age": elapsed}
    return {"age": int(elapsed)}


class Lamp:
    def __init__(self, ttl, source_filter=None, codex_activity=None, excluded=(), deletions=None):
        self.ttl = ttl
        self.source_filter = source_filter
        self.codex_activity = codex_activity
        self.deletions = deletions
        self.codex_titles = CodexSessionTitles() if source_filter in (None, "codex") else None
        self.excluded = frozenset([excluded] if isinstance(excluded, str) else excluded)
        self.sessions = {}
        self.lock = threading.Lock()

    def expire(self, now):
        stale = [key for key, s in self.sessions.items() if now - s.updated >= self.ttl]
        for key in stale:
            del self.sessions[key]

    def ingest(self, payload):
        validate(payload)
        if self.source_filter and payload["source"] != self.source_filter:
            return
        if payload["source"] == "codex" and payload["session"] in self.excluded:
            return
        key = payload["source"], payload["session"]
        event = payload["event"]
        turn = payload.get("turn", "")
        with self.lock:
            now = time.monotonic()
            self.expire(now)
            s = self.sessions.get(key)
            if event == "detach":
                if s and (not turn or not s.turn or turn == s.turn):
                    del self.sessions[key]
                return
            if event == "begin":
                if s is None or s.ended or not turn or s.turn != turn:
                    s = self.sessions[key] = Session(turn=turn)
            elif s is None:
                if event in {"resume", "heartbeat", "tool_end"}:
                    return
                s = self.sessions[key] = Session(turn=turn)
            elif s.turn and turn and s.turn != turn:
                return
            elif s.ended:
                # A separate Stop hook may request more work in this turn.
                if event not in {"waiting", "tool_start", "attention"}:
                    return
                s = self.sessions[key] = Session(turn=turn or s.turn)
            if not s.turn:
                s.turn = turn
            s.updated = now
            s.accept(event, payload.get("tool", ""), payload.get("call", ""))

    def snapshot(self):
        observed = []
        if self.codex_activity and self.source_filter in (None, "codex"):
            observed = self.codex_activity.snapshots()
        with self.lock:
            now = time.monotonic()
            self.expire(now)
            candidates = {("codex", row["session"]): row for row in observed
                          if row["session"] not in self.excluded and now - row["updated"] < self.ttl}
            for key, s in self.sessions.items():
                history = candidates.get(key)
                # A newer observed turn can supersede a stale hook from a previous one.
                # Within the same turn prefer native hooks, especially pending approvals.
                if history and s.turn and history["turn"] != s.turn and history["updated"] > s.updated:
                    continue
                display = s.display(now, key[0] == "codex", history)
                if history and history.get("subagent"):
                    display["subagent"] = True
                candidates[key] = display
        deleted = []
        if self.deletions is not None:
            deleted = self.deletions.snapshot(session for source, session in candidates if source == "codex")
            if deleted:
                with self.lock:
                    for session in deleted:
                        key = ("codex", session)
                        candidates.pop(key, None)
                        self.sessions.pop(key, None)
        if not candidates:
            return dict(state="offline", source="", source_filter=self.source_filter, session="", session_title=None,
                        age=None, sessions=0, session_states=[], deleted_sessions=deleted,
                        detail="监听服务已连接，当前没有有效的会话状态。")

        ordered = sorted(candidates.items(), key=lambda item: (
            -PRIORITY[item[1]["state"]], -item[1]["updated"], item[0]))
        titles = {}
        if self.codex_titles:
            titles = self.codex_titles.get_many(session for source, session in candidates if source == "codex")
        session_states = []
        for (source, session), row in ordered:
            public = {
                "source": source, "session": session,
                "session_title": titles.get(session) if source == "codex" else None,
                "state": row["state"], **public_age(row, now),
                "detail": row["detail"], "observation": row.get("observation"),
            }
            if row["state"] in {"working", "attention"} and row.get("tool_kind"):
                public["tool_kind"] = row["tool_kind"]
            if source == "codex" and row.get("turn"):
                public["turn"] = row["turn"]
            if row.get("subagent"):
                public["subagent"] = True
            session_states.append(public)
        return dict(session_states[0], source_filter=self.source_filter, sessions=len(session_states),
                    session_states=session_states, deleted_sessions=deleted)


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def reply(self, status, content=b"", kind="text/plain; charset=utf-8", *, tool_kinds=False, keep_alive=False):
        self.send_response(status)
        self.send_header("Content-Type", kind)
        if self.command != "HEAD":
            self.send_header("Content-Length", str(len(content)))
        if tool_kinds:
            self.send_header(TOOL_KINDS_HEADER, "1")
            if self.server.lamp.codex_activity is not None:
                self.send_header("X-StackLamp-Live-Calls", "1")
                self.send_header("X-eFishient-Subagents", "1")
            if self.server.lamp.deletions is not None:
                self.send_header("X-StackLamp-Session-Deletes", "1")
        if keep_alive:
            self.connection.settimeout(1)
            self.send_header("Connection", "keep-alive")
        self.send_header("Cache-Control", "no-store")
        self.send_header("X-Content-Type-Options", "nosniff")
        self.end_headers()
        if content and self.command != "HEAD":
            self.wfile.write(content)

    def local_host(self):
        port = self.server.server_port
        return self.headers.get("Host") in {f"{HOST}:{port}", f"localhost:{port}"}

    def do_HEAD(self):
        if not self.local_host():
            return self.reply(403)
        if self.path.partition("?")[0] != "/api/state":
            return self.reply(404)
        self.reply(200, kind="application/json; charset=utf-8", tool_kinds=True,
                   keep_alive=self.headers.get("Connection", "").lower() == "keep-alive")

    def do_GET(self):
        if not self.local_host():
            return self.reply(403)
        path = self.path.partition("?")[0]
        if path == "/api/state":
            content = json.dumps(self.server.lamp.snapshot(), ensure_ascii=False)
            return self.reply(200, content.encode(), "application/json; charset=utf-8", tool_kinds=True)
        name = WEB_FILES.get(unquote(path))
        if name is None:
            return self.reply(404)
        file = web_source(WEB_ROOT, name)
        if not file.is_file():
            return self.reply(404)
        return self.reply(200, file.read_bytes(), WEB_TYPES[file.suffix])

    def do_POST(self):
        if not self.local_host() or self.headers.get("Origin") is not None:
            return self.reply(403)
        if self.path != "/api/event":
            return self.reply(404)
        if self.headers.get_content_type() != "application/json":
            return self.reply(415)
        try:
            length = int(self.headers.get("Content-Length", 0))
            if not 0 < length <= 8192:
                return self.reply(413)
            self.server.lamp.ingest(json.loads(self.rfile.read(length)))
        except (ValueError, RecursionError) as error:
            return self.reply(400, str(error).encode())
        return self.reply(204, tool_kinds=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    serve = commands.add_parser("serve")
    serve.add_argument("--port", type=int, choices=(PORT, COMPANION_PORT), default=PORT,
                       help="Loopback receiver port (default: 8765; Codex live-upgrade companion: 8766)")
    serve.add_argument("--source", help="Only listen to this event source, for example codex")
    serve.add_argument("--follow-codex", action="store_true", help="Include running local Codex sessions")
    serve.add_argument("--exclude-session", action="append", default=[], help="Ignore this Codex session ID")
    serve.add_argument("--ttl", type=int, default=900, help="Seconds before silent sessions expire")
    observe = commands.add_parser("observe-tools", help="Read Codex activity snapshots over stdin/stdout")
    observe.add_argument("--ttl", type=int, default=900, help="Seconds before silent sessions expire")
    observe.add_argument("--exclude-session", action="append", default=[], help="Ignore this Codex session ID")
    send = commands.add_parser("send")
    send.add_argument("event", choices=EVENTS)
    send.add_argument("--source", default="manual")
    send.add_argument("--session", default="bench")
    for name in ("tool", "turn", "call"):
        send.add_argument("--" + name)
    args = parser.parse_args()
    port = getattr(args, "port", PORT)
    url = f"http://{HOST}:{port}"
    if args.command == "observe-tools":
        if args.ttl < 1:
            parser.error("--ttl must be positive")
        activity = CodexActivity(args.ttl, excluded=args.exclude_session)
        deletions = CodexDeletions(args.ttl)
        titles = CodexSessionTitles()
        for line in sys.stdin:
            command, _, args_json = line.strip().partition(" ")
            if command == "snapshot":
                desktop_ids = []
                if args_json and len(args_json) <= 100000:
                    try:
                        raw = json.loads(args_json)
                        if isinstance(raw, list):
                            desktop_ids = [s for s in raw[:2048] if isinstance(s, str) and s not in activity.excluded]
                    except (ValueError, RecursionError):
                        pass
                rows = []
                observed = activity.snapshots()
                deleted = deletions.snapshot([*desktop_ids, *(row["session"] for row in observed)])
                removed = set(deleted)
                observed = [row for row in observed if row["session"] not in removed]
                names = titles.get_many(row["session"] for row in observed)
                for row in observed:
                    public = {k: row[k] for k in ("source", "session", "turn", "state", "observation", "tool_kind", "subagent") if k in row}
                    public.update(public_age(row, time.monotonic()))
                    public["session_title"] = names.get(row["session"])
                    rows.append(public)
                print(json.dumps({"session_states": rows, "deleted_sessions": deleted}, separators=(",", ":")), flush=True)
    elif args.command == "send":
        data = {k: v for k, v in vars(args).items() if k != "command" and v is not None}
        try:
            validate(data)
            req = Request(url + "/api/event", data=json.dumps(data).encode(),
                          headers={"Content-Type": "application/json"})
            with build_opener(ProxyHandler({})).open(req, timeout=2):
                print("OK")
        except (ValueError, URLError, OSError) as error:
            parser.exit(1, f"Send failed: {error}\n")
    else:
        if args.ttl < 1:
            parser.error("--ttl must be positive")
        if port == COMPANION_PORT:
            if args.source not in (None, "codex"):
                parser.error("the companion port accepts only --source codex")
            args.source = "codex"
        activity = None
        if args.follow_codex:
            if args.source and args.source != "codex":
                parser.error("--follow-codex requires a codex or unrestricted source")
            activity = CodexActivity(args.ttl, excluded=args.exclude_session)
        try:
            with ThreadingHTTPServer((HOST, port), Handler) as server:
                deletions = CodexDeletions(args.ttl) if activity is not None else None
                server.lamp = Lamp(args.ttl, args.source, activity, args.exclude_session, deletions)
                print("eFishient  " + url + "  (Ctrl+C to stop)", flush=True)
                server.serve_forever()
        except KeyboardInterrupt:
            pass
        except OSError as error:
            parser.exit(1, f"Cannot start receiver: {error}\n")


if __name__ == "__main__":
    main()
