import time
import unittest
from unittest.mock import Mock, patch

from efishient import Lamp


class MultiAgentReceiverTest(unittest.TestCase):
    def test_stopped_snapshot_keeps_the_original_fractional_age_after_another_end(self):
        lamp = Lamp(900, source_filter="codex")
        lamp.codex_titles = None
        event = dict(source="codex", session="child", turn="one", event="end")
        with patch("efishient.time.monotonic", return_value=100.25) as clock:
            lamp.ingest(event)
            clock.return_value = 142.75
            lamp.ingest(event)
            clock.return_value = 160.0
            row, = lamp.snapshot()["session_states"]
            self.assertEqual((row["age"], row["state_age"]), (59, 59.75))
            lamp.ingest(dict(event, event="begin", turn="two"))
            resumed, = lamp.snapshot()["session_states"]
            self.assertNotIn("state_age", resumed)

    def test_independent_local_call_continues_while_a_question_is_pending(self):
        for question_finishes_first in (True, False):
            with self.subTest(question_finishes_first=question_finishes_first):
                lamp = Lamp(900, source_filter="codex")
                lamp.codex_titles = None

                def send(event, tool, call):
                    lamp.ingest(dict(source="codex", session="test", turn="one", event=event, tool=tool, call=call))
                    row, = lamp.snapshot()["session_states"]
                    return row["state"], row.get("tool_kind"), row["observation"]

                local = "functions.exec_command", "forge"
                question = "functions.request_user_input_async", "question"
                working = ("working", "local", "running_tool")
                attention = ("attention", None, None)
                combined = ("attention", "local", "running_tool")
                if question_finishes_first:
                    self.assertEqual(send("tool_start", *local), working)
                    self.assertEqual(send("attention", *question), combined)
                    self.assertEqual(send("tool_end", *question), working)
                    self.assertEqual(send("tool_end", *local), ("working", "local", "recent_tool"))
                else:
                    self.assertEqual(send("attention", *question), attention)
                    self.assertEqual(send("tool_start", *local), combined)
                    self.assertEqual(send("tool_end", *local), attention)
                    self.assertEqual(send("tool_end", *question), ("waiting", None, None))

    def test_approval_and_completion_apply_only_to_the_child(self):
        now = time.monotonic()
        root = dict(source="codex", session="parent", turn="p1", state="waiting",
                    updated=now, observation="open_turn", detail="")
        child = dict(root, session="child", turn="c1", subagent=True)
        activity = Mock()
        activity.snapshots.return_value = [root, child]
        lamp = Lamp(900, source_filter="codex", codex_activity=activity)
        lamp.codex_titles = Mock()
        lamp.codex_titles.get_many.return_value = {"parent": "Main", "child": "Reviewer"}

        def snapshot():
            return {r["session"]: r for r in lamp.snapshot()["session_states"]}

        lamp.ingest(dict(source="codex", session="child", turn="c1", event="attention", call="edit"))
        rows = snapshot()
        self.assertEqual(set(rows), {"parent", "child"})
        self.assertEqual(rows["parent"]["state"], "waiting")
        self.assertNotIn("subagent", rows["parent"])
        self.assertEqual(rows["child"]["state"], "attention")
        self.assertEqual(rows["child"]["session_title"], "Reviewer")
        self.assertTrue(rows["child"]["subagent"])

        # Older Hook installations miss SubagentStop. The child's own terminal
        # history still closes its outstanding approval.
        child.update(state="stopped", observation="closed_turn", updated=time.monotonic())
        rows = snapshot()
        self.assertEqual(rows["child"]["state"], "stopped")
        self.assertTrue(rows["child"]["subagent"])
        self.assertEqual(rows["parent"]["state"], "waiting")
