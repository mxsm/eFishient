import time
import unittest
from unittest.mock import Mock

from efishient import Lamp


class MultiAgentReceiverTest(unittest.TestCase):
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
