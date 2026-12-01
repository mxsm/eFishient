import json
import sqlite3
import tempfile
import unittest
from contextlib import closing
from datetime import datetime, timezone
from pathlib import Path

from codex_activity import CodexActivity, CodexSessionTitles
from agent_hooks import codex_tool_kind
from efishient import Session


class CodexActivityTest(unittest.TestCase):
    def test_spawned_threads_follow_their_own_turns_and_use_agent_names(self):
        wall = 1_800_000_000
        with tempfile.TemporaryDirectory() as tmp:
            home = Path(tmp)
            with closing(sqlite3.connect(home / "state_5.sqlite")) as db, db:
                db.execute("""CREATE TABLE threads(id, archived, attached_thread_parent_id, agent_path, source,
                              thread_source, updated_at_ms, agent_nickname, agent_role, name)""")
                def thread(sid, parent=None, path=None, nickname=None, name=None, archived=0):
                    source = json.dumps({"subagent": {"thread_spawn": {"parent_thread_id": parent,
                                        "agent_path": path, "agent_nickname": nickname}}}) if parent else "desktop"
                    db.execute("INSERT INTO threads VALUES (?,?,NULL,?,?,?,?,?,NULL,?)",
                               (sid, archived, path, source, "subagent" if parent else "user",
                                wall * 1000, nickname, name))
                thread("parent", name="User title")
                thread("child", "parent", "/root/inspect", "Faraday")
                thread("nested", "child", "/root/inspect/inspect", "Kepler")
                thread("fast", "parent", nickname="Curie")
                thread("already_done", "parent", name="Custom title")
                thread("archived", "parent", archived=1)
                thread("excluded", "parent", name="Excluded")
                db.execute("""INSERT INTO threads VALUES ('review',0,NULL,NULL,'{"subagent":"review"}',
                              'subagent',?,NULL,NULL,NULL)""", (wall * 1000,))
            with closing(sqlite3.connect(home / "thread_history_1.sqlite")) as history:
                history.execute("""CREATE TABLE thread_turns(thread_id,turn_id,status,started_at,completed_at,
                                   rollout_ordinal)""")
                history.execute("""CREATE TABLE thread_items(thread_id,turn_id,item_type,created_at_ms,
                                   started_at_ms,completed_at_ms)""")
                def turn(sid, number, status="inProgress", start=wall, end=None):
                    history.execute("INSERT INTO thread_turns VALUES (?,?,?,?,?,?)",
                                    (sid, f"{sid}-{number}", status, start, end, number))
                    history.commit()
                for sid in ("parent", "child", "nested", "review", "archived", "excluded"):
                    turn(sid, 1)
                turn("already_done", 1, "completed", wall - 1, wall)
                history.execute("INSERT INTO thread_items VALUES ('child','child-1','commandExecution',?,?,NULL)",
                                (wall * 1000, wall * 1000))
                history.commit()
                observer = CodexActivity(900, excluded={"excluded"})
                observer.home = home
                def observe(seconds):
                    rows, _ = observer._read(100 + seconds, wall + seconds)
                    return {row["session"]: row for row in rows}
                first = observe(0.1)
                self.assertEqual(set(first), {"parent", "child", "nested"})
                self.assertNotIn("subagent", first["parent"])
                self.assertEqual((first["child"]["subagent"], first["child"]["state"],
                                  first["child"]["tool_kind"]), (True, "working", "local"))
                self.assertEqual((first["nested"]["subagent"], first["nested"]["state"]), (True, "waiting"))
                # A peer completes between polls within the same second, while
                # the old terminal turn present at startup must stay invisible.
                turn("fast", 1, "completed", wall, wall)
                history.execute("UPDATE thread_turns SET status='completed', completed_at=? WHERE thread_id='child'",
                                (wall + 1,))
                history.commit()
                next_rows = observe(1)
                self.assertEqual(set(next_rows), {"parent", "child", "nested", "fast"})
                self.assertEqual(next_rows["child"]["observation"], "closed_turn")
                self.assertEqual(next_rows["fast"]["state"], "stopped")
                self.assertEqual(next_rows["nested"]["state"], "waiting")
                turn("child", 2, start=wall + 2)
                resumed = observe(2)["child"]
                self.assertEqual((resumed["turn"], resumed["state"], resumed["subagent"]),
                                 ("child-2", "waiting", True))
            titles = CodexSessionTitles(home)
            self.assertEqual(titles.get_many(["parent", "child", "nested", "fast", "already_done"]),
                             {"parent":"User title", "child":"inspect", "nested":"inspect",
                              "fast":"Curie", "already_done":"Custom title"})

    def test_dispatch_precedes_sqlite_completion(self):
        wall = 1_800_000_000
        with tempfile.TemporaryDirectory() as tmp:
            home = Path(tmp)
            path = home / "sessions" / "rollout-fixture.jsonl"
            path.parent.mkdir()
            path.touch()
            with closing(sqlite3.connect(home / "state_5.sqlite")) as db:
                db.execute("""CREATE TABLE threads(id,archived,attached_thread_parent_id,agent_path,
                              source,thread_source,updated_at_ms,rollout_path)""")
                db.execute("INSERT INTO threads VALUES ('fixture',0,NULL,NULL,'desktop','user',?,?)",
                           (wall * 1000, str(path)))
                db.commit()
            with closing(sqlite3.connect(home / "thread_history_1.sqlite")) as history:
                history.execute("""CREATE TABLE thread_turns(thread_id,turn_id,status,started_at,completed_at,
                                   rollout_ordinal,rollout_byte_offset)""")
                history.execute("INSERT INTO thread_turns VALUES ('fixture','turn','inProgress',?,NULL,1,0)", (wall,))
                history.execute("""CREATE TABLE thread_items(thread_id,turn_id,item_type,created_at_ms,
                                   started_at_ms,completed_at_ms)""")
                history.commit()
                activity = CodexActivity(900)
                activity.home = home

                def append(seconds, category, event, **fields):
                    stamp = datetime.fromtimestamp(wall + seconds, timezone.utc).isoformat()
                    row = dict(timestamp=stamp, ordinal=1, type=category, payload=dict(type=event, **fields))
                    with path.open("a", encoding="utf-8") as output:
                        output.write(json.dumps(row) + "\n")

                def read(seconds):
                    rows, _ = activity._read(100 + seconds, wall + seconds)
                    self.assertEqual(len(rows), 1)
                    row = rows[0]
                    return row["observation"], row.get("tool_kind")

                append(0, "event_msg", "task_started", turn_id="turn")
                append(0, "response_item", "message", text='{"type":"custom_tool_call","call_id":"fake","name":"web_run"}')
                self.assertEqual(read(0), ("open_turn", None))
                append(1, "response_item", "custom_tool_call", call_id="a", name="exec", input="web_run")
                self.assertEqual(read(2), ("running_tool", None))
                self.assertEqual(read(20), ("running_tool", None))
                append(21, "response_item", "custom_tool_call_output", call_id="another", output="")
                self.assertEqual(read(21), ("running_tool", None))
                append(22.4, "response_item", "custom_tool_call_output", call_id="a", output="private")
                history.execute("INSERT INTO thread_items VALUES ('fixture','turn','webSearch',?,?,?)",
                                ((wall + 1) * 1000, (wall + 1) * 1000, (wall + 22) * 1000))
                history.commit()
                self.assertEqual(read(22.5), ("recent_tool", "network"))
                self.assertEqual(read(23.55), ("open_turn", None))
                self.assertEqual(read(24), ("open_turn", None))

                append(25, "response_item", "custom_tool_call", call_id="solo", name="exec", input="")
                append(25.1, "response_item", "custom_tool_call_output", call_id="solo", output="")
                self.assertEqual(read(25.2), ("recent_tool", None))
                self.assertEqual(read(27), ("open_turn", None))

                for call in ("outer", "independent"):
                    append(30, "response_item", "custom_tool_call", call_id=call, name="exec", input="")
                history.execute("INSERT INTO thread_items VALUES ('fixture','turn','webSearch',?,?,?)",
                                ((wall + 31) * 1000, (wall + 31) * 1000, (wall + 32) * 1000))
                history.commit()
                append(32.1, "response_item", "custom_tool_call_output", call_id="outer", output="")
                self.assertEqual(read(32.2), ("running_tool", None))
                append(32.4, "response_item", "custom_tool_call_output", call_id="independent", output="")
                self.assertEqual(read(32.5), ("recent_tool", "network"))
                self.assertEqual(read(33.6), ("recent_tool", None))
                self.assertEqual(read(34), ("open_turn", None))

    def test_approval_and_unknown_short_hook(self):
        session = Session(turn="turn", updated=10)
        session.accept("tool_start", "new_tool", "a")
        history = dict(turn="turn", state="working", observation="running_tool", tool_at=10.1)
        session.accept("attention", "new_tool", "a")
        self.assertEqual(session.display(10.2, True, history)["state"], "attention")
        session.updated = 11
        session.accept("tool_end", "new_tool", "a")
        result = session.display(12, True, None)
        self.assertEqual((result["observation"], result["tool_kind"]), ("recent_tool", None))
        self.assertEqual(session.display(12.6, True, None)["state"], "waiting")

    def test_blocked_call_is_not_a_concurrent_local_tool(self):
        session = Session(turn="turn", updated=10)
        session.accept("tool_start", "exec_command", "blocked")
        session.accept("attention", "exec_command", "blocked")
        self.assertIsNone(session.display(10, True, None)["tool_kind"])
        session.accept("tool_start", "exec_command", "independent")
        session.accept("tool_start", "web_search", "web")
        self.assertEqual(session.display(10, True, None)["tool_kind"], "local")
        session.accept("tool_end", "exec_command", "independent")
        self.assertIsNone(session.display(10, True, None)["tool_kind"])

    def test_input_can_overlap_same_turn_history_and_lose_a_local_post_hook(self):
        session = Session(turn="turn", updated=10)
        session.accept("attention", "functions.request_user_input", "question")
        history = dict(turn="other", state="working", observation="running_tool", tool_kind="local")
        self.assertIsNone(session.display(10, True, history)["tool_kind"])
        history["turn"] = "turn"
        self.assertEqual(session.display(10, True, history)["tool_kind"], "local")
        session.accept("tool_start", "exec_command", "forge")
        history.update(observation="recent_tool", finished_calls={"forge": 11})
        row = session.display(11, True, history)
        self.assertEqual((row["state"], row["tool_kind"]), ("attention", None))
        self.assertNotIn(("call", "forge"), session.calls)
        self.assertIn(("call", "question"), session.prompts)

    def test_only_recognised_remote_interfaces_are_network(self):
        for name in ("mcp__codex_apps__gmail_search_emails", "mcp__codex_apps__google_drive_get_document",
                     "mcp__github__search_issues", "mcp__codex_apps__slack__search_messages"):
            self.assertEqual(codex_tool_kind(name), "network", name)
        for name in ("exec", "mcp__custom__search", "mcp__github_cache__search_issues",
                     "mcp__codex_apps__gmailish_search", "mcp__codex_apps__gmail_local_mock"):
            self.assertIsNone(codex_tool_kind(name), name)


if __name__ == "__main__":
    unittest.main()
