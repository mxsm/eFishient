"""Exercise desktop deletion confirmations using only disposable data."""

from contextlib import closing
from datetime import datetime, timezone
from pathlib import Path
import sqlite3
import tempfile
import unittest
from unittest.mock import patch

from codex_deletions import CodexDeletions
from efishient import Lamp


FIRST = "00000001-abcd-7000-8000-123456789abc"
SECOND = "00000002-abcd-7000-8000-123456789abc"
REQUEST = "00000003-abcd-4000-8000-123456789abc"
GRANDCHILD = "00000004-abcd-7000-8000-123456789abc"
SURVIVOR = "00000005-abcd-7000-8000-123456789abc"
FORK = "00000006-abcd-7000-8000-123456789abc"


class DesktopDeletesTest(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.home = Path(self.temp.name)
        self.root = self.home / "logs"
        self.db = self.home / "state_5.sqlite"
        self.wall = 1800000000.0
        self.now = 10.0
        for attr, fn in (("time", lambda: self.wall), ("monotonic", lambda: self.now)):
            mocker = patch("codex_deletions.time." + attr, side_effect=fn)
            mocker.start()
            self.addCleanup(mocker.stop)
        self.folder = self.root / datetime.fromtimestamp(self.wall, timezone.utc).strftime("%Y/%m/%d")
        self.folder.mkdir(parents=True)
        self.log = self.folder / "codex-desktop-test.log"
        self.log.write_bytes(b"")
        with closing(sqlite3.connect(self.db)) as db, db:
            db.execute("CREATE TABLE threads (id TEXT PRIMARY KEY, archived INTEGER DEFAULT 0)")
            db.executemany("INSERT INTO threads (id) VALUES (?)", [(FIRST,), (SECOND,)])
        self.watcher = CodexDeletions(home=self.home, log_roots=[self.root])

    def line(self, session=FIRST, method="thread/delete", error="null"):
        stamp = datetime.fromtimestamp(self.wall, timezone.utc).isoformat(timespec="milliseconds").replace("+00:00", "Z")
        return (f"{stamp} info [AppServerConnection] response_routed broadcastFallback=false "
                f"conversationId={session} durationMs=325 errorCode={error} hadInternalHandler=false "
                f"hadPending=true method={method} originWebcontentsId=null queueWaitMs=0 "
                f"requestId={method}:{REQUEST} targetDestroyed=null\n").encode("ascii")

    def append(self, data):
        with self.log.open("ab") as stream:
            stream.write(data)

    def tick(self):
        self.now += 0.5
        self.wall += 0.5

    def get(self, ids=(FIRST, SECOND)):
        self.tick()
        return self.watcher.snapshot(ids)

    def remove(self, session=FIRST):
        with closing(sqlite3.connect(self.db)) as db, db:
            db.execute("DELETE FROM threads WHERE id = ?", [session])

    def test_only_success_and_removal_of_previously_local_id_confirm_deletion(self):
        self.assertEqual(self.get(), [])
        self.append(self.line(method="thread/archive") + self.line(method="thread/closed"))
        self.append(self.line(error="-32603") + self.line().replace(b"hadPending=true", b"hadPending=false"))
        self.append(b"conversation content: " + self.line())
        self.append(self.line().rstrip() + b" hostId=remote\n")
        self.remove()
        self.assertEqual(self.get(), [])
        self.append(self.line(session=SECOND))  # Same ID on a remote host: local row survives.
        self.assertEqual(self.get(), [])
        self.append(self.line() + self.line())
        self.assertEqual(self.get(), [FIRST])
        self.assertEqual(self.get(()), [FIRST])

    def test_new_logs_partial_writes_and_failed_sqlite_queries(self):
        self.get()
        self.log = self.folder / "codex-desktop-rotated.log"
        line = self.line()
        self.append(line[:40])
        self.assertEqual(self.get(), [])
        self.append(line[40:])
        self.assertEqual(self.get(), [])  # Response can precede committed row removal.
        self.remove()
        offline = self.db.with_suffix(".bak")
        self.db.rename(offline)
        self.assertEqual(self.get(), [])
        offline.rename(self.db)
        self.assertEqual(self.get(), [FIRST])
        restarted = CodexDeletions(home=self.home, log_roots=[self.root])
        self.assertEqual(restarted.snapshot([FIRST, SECOND]), [])

    def test_unseen_rows_and_startup_history_never_play(self):
        self.append(self.line())
        self.watcher = CodexDeletions(home=self.home, log_roots=[self.root])
        self.get((FIRST,))
        self.remove()
        self.remove(SECOND)
        self.append(self.line(session=SECOND))
        self.assertEqual(self.get(), [])

    def test_receiver_keeps_id_after_detach_and_filters_only_confirmed_role(self):
        lamp = Lamp(900, "codex", deletions=self.watcher)
        lamp.codex_titles = None
        for session in (FIRST, SECOND):
            lamp.ingest(dict(source="codex", session=session, event="begin"))
        self.assertEqual(lamp.snapshot()["sessions"], 2)
        lamp.ingest(dict(source="codex", session=FIRST, event="detach"))
        self.tick()
        self.assertEqual(lamp.snapshot()["deleted_sessions"], [])
        self.remove()
        self.append(self.line())
        self.tick()
        lamp.ingest(dict(source="codex", session=FIRST, event="waiting"))  # A late hook.
        status = lamp.snapshot()
        self.assertEqual(status["deleted_sessions"], [FIRST])
        self.assertEqual([s["session"] for s in status["session_states"]], [SECOND])
        lamp.ingest(dict(source="codex", session=SECOND, event="detach"))
        self.assertEqual(lamp.snapshot()["deleted_sessions"], [FIRST])

    def test_confirmed_parent_affects_only_known_spawn_descendants_removed_together(self):
        with closing(sqlite3.connect(self.db)) as db, db:
            db.execute("ALTER TABLE threads ADD COLUMN forked_from_id TEXT")
            db.executemany("INSERT INTO threads (id) VALUES (?)", [(GRANDCHILD,), (SURVIVOR,), (FORK,)])
            db.execute("UPDATE threads SET forked_from_id=? WHERE id=?", (FIRST, FORK))
            db.execute("CREATE TABLE thread_spawn_edges (child_thread_id TEXT PRIMARY KEY, parent_thread_id TEXT)")
            db.executemany("INSERT INTO thread_spawn_edges VALUES (?,?)",
                           [(SECOND, FIRST), (GRANDCHILD, SECOND), (SURVIVOR, FIRST)])
        # Root is hidden and omitted from receiver candidates. Its existence is
        # verified through the children actually on the desktop.
        self.assertEqual(self.get((SECOND, GRANDCHILD, SURVIVOR, FORK)), [])
        for session in (FIRST, SECOND, GRANDCHILD, FORK):
            self.remove(session)
        with closing(sqlite3.connect(self.db)) as db, db:
            db.execute("DELETE FROM thread_spawn_edges")
        self.append(self.line())
        self.assertEqual(set(self.get((SURVIVOR,))), {FIRST, SECOND, GRANDCHILD})
        self.remove(SURVIVOR)    # Independent later disappearance.
        self.append(self.line())  # Duplicate parent confirmation.
        self.assertEqual(set(self.get(())), {FIRST, SECOND, GRANDCHILD})

    def test_missing_lineage_schema_leaves_other_removed_chat_alone(self):
        self.get()
        self.remove(FIRST)
        self.remove(SECOND)
        self.append(self.line())
        self.assertEqual(self.get(()), [FIRST])
