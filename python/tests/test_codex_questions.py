import json
from pathlib import Path
import sqlite3
import tempfile
import unittest
from datetime import datetime, timezone
from unittest.mock import patch

from codex_activity import CodexActivity
from efishient import Lamp


class DesktopQuestionsTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        home = Path(temp.name)
        self.wall = 1_800_000_000
        self.now = self.wall
        for clock, value in (("time.time", lambda: self.now),
                             ("time.monotonic", lambda: 100 + self.now - self.wall)):
            patched = patch(clock, value)
            patched.start()
            self.addCleanup(patched.stop)
        self.path = home / "sessions" / "rollout-viewer.jsonl"
        self.path.parent.mkdir()
        state = sqlite3.connect(home / "state_5.sqlite")
        self.addCleanup(state.close)
        with state:
            state.execute("CREATE TABLE threads(id, archived, source, thread_source, updated_at_ms, rollout_path)")
            state.execute("INSERT INTO threads VALUES ('viewer',0,'desktop','user',?,?)",
                          (self.wall * 1000, str(self.path)))
        self.history = sqlite3.connect(home / "thread_history_1.sqlite")
        self.addCleanup(self.history.close)
        with self.history:
            self.history.execute("CREATE TABLE thread_turns(thread_id,turn_id,status,started_at,completed_at,"
                                 "rollout_ordinal,rollout_byte_offset)")
            self.history.execute("INSERT INTO thread_turns VALUES ('viewer','turn','inProgress',?,NULL,1,0)",
                                 (self.wall,))
            self.history.execute("CREATE TABLE thread_items(thread_id,turn_id,item_type,created_at_ms,"
                                 "started_at_ms,completed_at_ms)")
        activity = CodexActivity(900)
        activity.home = home
        self.lamp = Lamp(900, source_filter="codex", codex_activity=activity)
        self.lamp.codex_titles = None
        self.append("event_msg", type="task_started", turn_id="turn")

    def append(self, category, **payload):
        self.now += 1
        stamp = datetime.fromtimestamp(self.now, timezone.utc).isoformat()
        with self.path.open("a", encoding="utf-8") as file:
            file.write(json.dumps(dict(timestamp=stamp, type=category, payload=payload)) + "\n")

    def hook(self, event, tool, call):
        self.lamp.ingest(dict(source="codex", session="viewer", turn="turn", event=event, tool=tool, call=call))

    def ask(self, call, name="request_user_input_async", count=1):
        self.append("response_item", type="function_call", status="completed", id="fc_" + call,
                    name=name, arguments=json.dumps({"questions": [{"title": "Example?"}] * count}), call_id=call)

    def output(self, call, value):
        self.append("response_item", type="function_call_output", id="out_" + call, call_id=call,
                    output=json.dumps(value, separators=(",", ":")))

    def reply(self, call, index=0, role="user"):
        item = dict(questionItemId=json.dumps(["request_user_input_async", call, index]), answer="Example")
        text = "<send_user_message_question_reply>\n" + json.dumps([item]) + "\n</send_user_message_question_reply>"
        self.append("response_item", type="message", id="msg", role=role, content=[dict(type="input_text", text=text)])

    def pose(self):
        row, = self.lamp.snapshot()["session_states"]
        return row["state"], row.get("tool_kind")

    def test_async_delivery_keeps_hand_up_until_the_matching_answer(self):
        self.ask("call_first")
        self.hook("attention", "functions.request_user_input_async", "call_first")
        self.output("call_first", {"accepted": True})
        self.hook("tool_end", "functions.request_user_input_async", "call_first")
        self.assertEqual(self.pose(), ("attention", None))
        self.hook("tool_start", "exec_command", "forge")
        self.assertEqual(self.pose(), ("attention", "local"))
        self.reply("call_other")
        self.assertEqual(self.pose(), ("attention", "local"))
        self.reply("call_first")
        self.assertEqual(self.pose(), ("working", "local"))

    def test_history_without_hooks_raises_hand_and_puts_hammer_away_first(self):
        with self.history:
            self.history.execute("INSERT INTO thread_items VALUES ('viewer','turn','commandExecution',?,?,NULL)",
                                 (self.now * 1000, self.now * 1000))
        self.assertEqual(self.pose(), ("working", "local"))
        self.ask("call_one")
        self.output("call_one", {"accepted": True})
        with self.history:
            self.history.execute("INSERT INTO thread_items VALUES ('viewer','turn','webSearch',?,?,NULL)",
                                 (self.now * 1000, self.now * 1000))
        self.assertEqual(self.pose(), ("attention", "local"))
        self.now += 1
        with self.history:
            self.history.execute("UPDATE thread_items SET completed_at_ms=? WHERE item_type='commandExecution'",
                                 (self.now * 1000,))
        self.assertEqual(self.pose(), ("attention", None))
        self.now += 40
        self.assertEqual(self.pose(), ("attention", None))
        self.reply("call_one")
        self.assertEqual(self.pose(), ("working", "network"))

    def test_each_card_and_each_call_waits_for_its_own_user_reply(self):
        self.ask("call_pair", count=2)
        self.ask("call_other")
        self.output("call_pair", {"accepted": True})
        # A large unrelated output can arrive before the first observer poll.
        self.output("forge", "x" * (1024 * 1024 + 100))
        self.reply("call_pair", 0)
        self.reply("call_other")
        self.reply("call_pair", 0)
        self.reply("call_pair", 1, role="assistant")
        self.assertEqual(self.pose(), ("attention", None))
        self.reply("call_pair", 1)
        self.assertEqual(self.pose(), ("waiting", None))

    def test_hook_without_turn_id_cannot_replace_or_lend_its_hammer_to_a_question(self):
        self.lamp.ingest(dict(source="codex", session="viewer", event="tool_start", tool="exec_command", call="old"))
        self.ask("current")
        self.output("current", {"accepted": True})
        self.assertEqual(self.pose(), ("attention", None))

    def test_rejected_dispatch_sync_output_and_interrupt_clear_their_prompts(self):
        for name, result in (("request_user_input_async", {"accepted": False}),
                             ("request_user_input", {"answers": {"example": []}})):
            self.ask(name, name)
            self.hook("attention", name, name)
            self.assertEqual(self.pose(), ("attention", None))
            self.output(name, result)
            self.assertEqual(self.pose(), ("waiting", None))
        self.ask("last")
        self.hook("attention", "request_user_input_async", "last")
        self.assertEqual(self.pose(), ("attention", None))
        self.append("event_msg", type="turn_aborted")
        with self.history:
            self.history.execute("UPDATE thread_turns SET status='interrupted',completed_at=?", (self.now,))
        self.assertEqual(self.pose(), ("stopped", None))
