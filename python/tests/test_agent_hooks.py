import io
import json
import unittest
from contextlib import redirect_stdout
from unittest.mock import patch

import agent_hooks


class SubagentHooksTest(unittest.TestCase):
    def test_codex_assigns_each_event_to_its_actor(self):
        lifecycle = {"SubagentStart": "begin", "SubagentStop": "end"}
        for name, event in {**lifecycle, "PreModelRequest": "waiting", "PermissionRequest": "attention",
                            "PreToolUse": "tool_start", "PostToolUse": "tool_end", "Stop": "end"}.items():
            raw = {"session_id": "parent", "agent_id": "child", "hook_event_name": name, "turn_id": "t",
                   "agent_type": "worker", "last_assistant_message": "private"}
            child = agent_hooks.normalize("codex", raw)
            self.assertEqual(child, {"source": "codex", "session": "child", "turn": "t", "event": event})
            self.assertIsNone(agent_hooks.normalize("claude", raw))
            del raw["agent_id"]
            if name in lifecycle:
                self.assertIsNone(agent_hooks.normalize("codex", raw))
            else:
                self.assertEqual(agent_hooks.normalize("codex", raw)["session"], "parent")
        self.assertTrue(lifecycle.keys() <= agent_hooks.configuration("codex")["hooks"].keys())
        self.assertTrue(lifecycle.keys().isdisjoint(agent_hooks.configuration("claude")["hooks"]))

    def test_invalid_subagent_id_never_falls_back_to_parent(self):
        for name in ("SubagentStart", "SubagentStop"):
            for child in (None, False, 42, {}, "", " ", "child\n", "parent", "x" * 257):
                with self.subTest(name=name, child=child):
                    self.assertIsNone(agent_hooks.normalize("codex", {
                        "session_id": "parent", "hook_event_name": name, "agent_id": child,
                    }))

    def test_stop_handlers_acknowledge_even_when_the_event_is_dropped(self):
        for name in ("Stop", "SubagentStop"):
            for child in ("child", 42):
                raw = {"hook_event_name": name, "session_id": "parent", "agent_id": child}
                stdin = io.TextIOWrapper(io.BytesIO(json.dumps(raw).encode()))
                output = io.StringIO()
                with stdin, patch("sys.stdin", stdin), redirect_stdout(output), \
                        patch("sys.argv", ["agent_hooks.py", "hook", "codex"]), patch.object(agent_hooks, "post_event") as post:
                    agent_hooks.main()
                self.assertEqual(output.getvalue(), "{}\n")
                if child == "child":
                    post.assert_called_once_with({"source": "codex", "session": "child", "event": "end"})
                else:
                    post.assert_not_called()
