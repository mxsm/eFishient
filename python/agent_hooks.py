"""Print local hook settings or forward one native hook to eFishient."""

import argparse
import base64
import http.client
import json
import os
from pathlib import Path
import re
import shlex
import sys


COMMON = {
    "UserPromptSubmit": "begin",
    "PreToolUse": "tool_start",
    "PermissionRequest": "attention",
    "PostToolUse": "tool_end",
    "Stop": "end",
    "SessionEnd": "detach",
}
EVENTS = {
    "codex": {**COMMON, "PreModelRequest": "waiting", "Interrupt": "end",
              "SubagentStart": "begin", "SubagentStop": "end"},
    "claude": {
        **COMMON,
        "PostToolUseFailure": "tool_end",
        "StopFailure": "end",
        "Elicitation": "attention",
        "ElicitationResult": "resume",
    },
}
ASK_TOOLS = {
    "codex": {"request_user_input", "request_user_input_async"},
    "claude": {"AskUserQuestion", "ExitPlanMode"},
}
CODEX_WAIT_TOOLS = {"wait", "wait_agent", "wait_threads", "sleep", "collaboration.wait_agent", "clock.sleep"}
PRIMARY_PORT = 8765
COMPANION_PORT = 8766
TOOL_KINDS_HEADER = "X-StackLamp-Tool-Kinds"

# Classify a declared tool interface, never a command, argument or result.
_LOCAL = {
    "bash", "powershell", "shell", "shell_command", "exec_command", "write_stdin",
    "apply_patch", "read_file", "write_file", "edit_file", "list_directory",
    "view_image", "read", "write", "edit", "glob", "grep", "ls",
}
_WEB = {
    "websearch", "web_search", "web_search_preview", "webfetch", "web_fetch",
    "search_web", "fetch_url", "fetch_webpage", "http_get", "http_request", "web.run", "web__run",
    "web.search_query", "web__search_query", "web.open", "web__open",
}
_WEB_RUNNERS = {"web_run", "mcp__codex_apps__search_service_web_run", "mcp__codex_apps__search_service__web_run"}
_FS_SERVERS = {"fs", "filesystem"}
_FS_ACTIONS = {
    "read", "read_file", "read_text_file", "read_media_file", "read_multiple_files", "write_file",
    "edit_file", "list", "list_directory", "list_directory_with_sizes", "directory_tree",
    "create_directory", "move_file", "get_file_info", "search_files", "list_allowed_directories",
}
_SEARCH_SERVERS = {"web", "fetch", "brave-search", "brave_search", "tavily", "search_service",
                   "codex_apps__search_service"}
_SEARCH_ACTIONS = {"run", "search", "search_query", "fetch", "open", "brave_web_search",
                   "brave_news_search", "tavily_search", "tavily_extract"}
_REMOTE_CONNECTORS = {"gmail", "google_drive", "github", "slack"}
_FLAT_REMOTE = re.compile(r"^(?:gmail|google_drive|github|slack)_(?:search|read|fetch|get|list)(?:_|$)")


def codex_passive_tool(name):
    if not isinstance(name, str):
        return False
    name = name.removeprefix("functions.")
    return name in CODEX_WAIT_TOOLS or name in ASK_TOOLS["codex"]


def codex_asks_user(name):
    return name.removeprefix("functions.") in ASK_TOOLS["codex"]


def codex_tool_kind(name):
    if not isinstance(name, str):
        return None
    name = name.lower().removeprefix("functions.")
    if name in _LOCAL:
        return "local"
    if name in _WEB or name in _WEB_RUNNERS:
        return "network"
    if name.startswith("mcp__"):
        server, _, action = name[5:].rpartition("__")
        if server.removeprefix("codex_apps__") in _REMOTE_CONNECTORS and action:
            return "network"
        if server == "codex_apps" and _FLAT_REMOTE.match(action):
            return "network"
        if server in _FS_SERVERS and action in _FS_ACTIONS:
            return "local"
        if action in _WEB or (server in _SEARCH_SERVERS and action in _SEARCH_ACTIONS):
            return "network"
    return None


def normalize(source, raw):
    if not isinstance(raw, dict) or (source == "claude" and raw.get("agent_id")):
        return None
    session = raw.get("session_id")
    name = raw.get("hook_event_name")
    if not isinstance(name, str):
        return None
    child = raw.get("agent_id")
    if source == "codex" and (child is not None or name in {"SubagentStart", "SubagentStop"}):
        # Subagent hooks identify the parent in session_id, even when the child stops.
        if (not isinstance(child, str) or not child or child == session or len(child) > 256
                or any(c.isspace() or ord(c) < 32 or 127 <= ord(c) <= 159 for c in child)):
            return None
        session = child
    if not isinstance(session, str) or not session:
        return None
    event = EVENTS[source].get(name)
    if not event or (name == "PreModelRequest" and raw.get("kind") == "background_compaction"):
        return None

    tool = raw.get("tool_name")
    if source == "codex" and (not isinstance(tool, str) or not re.fullmatch(r"[A-Za-z0-9_.-]{1,256}", tool)):
        tool = None
    action = tool.removeprefix("functions.") if source == "codex" and tool else tool
    call = raw.get("tool_use_id")
    if name in {"Elicitation", "ElicitationResult"}:
        server = raw.get("mcp_server_name")
        tool = "mcp:" + server if isinstance(server, str) and server else None
        elicitation_id = raw.get("elicitation_id")
        # Some forms omit IDs. Retain their alert until a turn boundary to
        # avoid releasing a different simultaneous form from the same server.
        call = None
        if isinstance(elicitation_id, str) and elicitation_id:
            call = "elicitation:" + elicitation_id
        elif name == "ElicitationResult":
            return None
    elif action in ASK_TOOLS[source]:
        if name == "PreToolUse":
            event = "attention"
        elif name == "PermissionRequest" and not call:
            # PreToolUse carries the call ID and already announced the question.
            return None
    elif source == "codex" and codex_passive_tool(tool) and name in {"PreToolUse", "PostToolUse"}:
        event = "waiting"

    result = {"source": source, "session": session, "event": event}
    for key, value in (("turn", raw.get("turn_id")), ("tool", tool), ("call", call)):
        if isinstance(value, str) and value:
            result[key] = value
    return result


def post_event(event):
    data = json.dumps(event).encode("utf-8")
    headers = {"Content-Type": "application/json"}
    connection = http.client.HTTPConnection("127.0.0.1", PRIMARY_PORT, timeout=0.3)
    try:
        connection.request("POST", "/api/event", data, headers)
        with connection.getresponse() as response:
            if 200 <= response.status < 300 and response.getheader(TOOL_KINDS_HEADER) == "1":
                return
            if 400 <= response.status < 500 and response.status not in {404, 408, 429}:
                return
    except (OSError, http.client.HTTPException):
        pass
    finally:
        connection.close()

    if event["source"] != "codex":
        return
    # During a live upgrade, the original port may still serve older clients.
    # Verify the companion before sending it any session data. Reuse the verified
    # connection so a different process cannot take the port between the requests.
    companion = http.client.HTTPConnection("127.0.0.1", COMPANION_PORT, timeout=0.15)
    try:
        companion.request("HEAD", "/api/state", headers={"Connection": "keep-alive"})
        with companion.getresponse() as response:
            if response.status != 200 or response.getheader(TOOL_KINDS_HEADER) != "1" or response.will_close:
                return
            response.read()
        companion.auto_open = False
        companion.request("POST", "/api/event", data, {**headers, "Connection": "close"})
        companion.getresponse().close()
    except (OSError, http.client.HTTPException):
        pass
    finally:
        companion.close()


def codex_command(executable, script):
    args = [executable, script, "hook", "codex"]
    if os.name != "nt":
        return shlex.join(args)
    # This common form is readable in Codex's trust prompt and works in
    # cmd.exe, PowerShell and Git Bash. The executable is a bare command word.
    if re.fullmatch(r"[\w:/.-]+", executable) and re.fullmatch(r"[\w:/ .-]+", script):
        return f'{executable} "{script}" hook codex'
    # Preserve spaces and metacharacters in both paths across Windows host
    # shells. Only local, fixed installation paths go into the encoded script.
    quoted = ["'" + arg.replace("'", "''") + "'" for arg in args]
    command = "& " + " ".join(quoted)
    encoded = base64.b64encode(command.encode("utf-16-le")).decode("ascii")
    return "powershell.exe -NoLogo -NoProfile -NonInteractive -EncodedCommand " + encoded


def configuration(source):
    executable = Path(sys.executable).absolute().as_posix()
    script = Path(__file__).resolve().as_posix()
    if source == "claude":
        handler = {"type": "command", "command": executable, "args": [script, "hook", source]}
    else:
        handler = {"type": "command", "command": codex_command(executable, script)}
    handler["timeout"] = 2
    return {"hooks": {name: [{"hooks": [handler]}] for name in EVENTS[source]}}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=["config", "hook"])
    parser.add_argument("source", choices=EVENTS)
    args = parser.parse_args()
    if args.action == "config":
        print(json.dumps(configuration(args.source), indent=2))
        return
    # This process is an observer. An offline lamp or malformed input must
    # neither block the agent nor contribute text to the conversation.
    try:
        raw = json.load(sys.stdin.buffer)
        # Codex Stop consumes JSON on successful exit. An empty object has
        # no decision fields, even if the lamp is offline.
        if args.source == "codex" and isinstance(raw, dict) and raw.get("hook_event_name") in ("Stop", "SubagentStop"):
            print("{}", flush=True)
        event = normalize(args.source, raw)
        if event:
            post_event(event)
    except (ValueError, OSError, TypeError, RecursionError, http.client.HTTPException):
        pass


if __name__ == "__main__":
    main()
