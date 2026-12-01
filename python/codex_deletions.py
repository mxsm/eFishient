"""Watch successful, ID-bearing delete responses from the local Codex desktop."""

from contextlib import closing
from dataclasses import dataclass
from datetime import datetime, timedelta, timezone
import os
from pathlib import Path
import re
import sqlite3
import threading
import time

from codex_activity import _codex_home, _open_readonly


_UUID = rb"[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}"
_ID = re.compile(_UUID.decode())
_RESPONSE = re.compile(
    rb"^(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z) info "
    rb"\[AppServerConnection\] response_routed "
    rb"([A-Za-z]+=[A-Za-z0-9_:/.-]+(?: [A-Za-z]+=[A-Za-z0-9_:/.-]+)*)$"
)
_BLOCK = 512 * 1024
_MAX_LINE = 1024
_MAX_IDS = 2048


def _confirmed_id(line, started, wall):
    if len(line) > _MAX_LINE or b" method=thread/delete " not in line:
        return None
    match = _RESPONSE.fullmatch(line.rstrip(b"\r"))
    if not match:
        return None
    fields = dict(pair.split(b"=", 1) for pair in match[2].split())
    if (fields.get(b"method") != b"thread/delete" or fields.get(b"errorCode") != b"null"
            or fields.get(b"hadPending") != b"true"
            or fields.get(b"hostId", b"local") != b"local"
            or fields.get(b"hostKind", b"local") != b"local"
            or not re.fullmatch(rb"thread/delete:" + _UUID, fields.get(b"requestId", b""))
            or not re.fullmatch(_UUID, fields.get(b"conversationId", b""))):
        return None
    try:
        stamp = datetime.fromisoformat(match[1].decode().replace("Z", "+00:00")).timestamp()
    except (ValueError, OverflowError, OSError):
        return None
    if stamp < max(started, wall - 12) or stamp > wall + 2:
        return None
    return fields[b"conversationId"].decode()


def _desktop_logs():
    base = os.environ.get("LOCALAPPDATA")
    if not base:
        return ()
    local = Path(base)
    return (local / "Packages/OpenAI.Codex_2p2nqsd0c76g0/LocalCache/Local/Codex/Logs",
            local / "Codex/Logs")


@dataclass
class _Cursor:
    identity: tuple
    offset: int
    # None means the preceding block ended inside an oversized or pre-start line.
    tail: bytes | None = b""


class CodexDeletions:
    """A read-only, process-local watcher. Never infer deletion from missing rows alone."""

    def __init__(self, ttl=900, *, home=None, log_roots=None):
        self.home = Path(home).absolute() if home is not None else _codex_home()
        self.roots = _desktop_logs() if log_roots is None else tuple(map(Path, log_roots))
        self.ttl = max(60, ttl)
        self.started = int(time.time() * 1000) / 1000
        self.lock = threading.Lock()
        self.cursors = {}
        self.local = {}
        self.ancestors = {}
        self.pending = {}
        self.deleted = {}
        self.next_poll = 0
        self.next_lineage = 0
        for path in self._paths(self.started):
            try:
                stat = path.stat()
                self.cursors[path] = _Cursor((stat.st_dev, stat.st_ino), stat.st_size,
                                             None if stat.st_size else b"")
                # At an ordinary newline boundary the next line starts a new record.
                if stat.st_size:
                    with path.open("rb") as stream:
                        stream.seek(stat.st_size - 1)
                        if stream.read(1) == b"\n":
                            self.cursors[path].tail = b""
            except OSError:
                continue

    def _paths(self, wall):
        # Desktop rolls logs daily. The folder day can use the local or UTC clock.
        dates = {datetime.fromtimestamp(wall).date(), datetime.fromtimestamp(wall, timezone.utc).date()}
        dates |= {d - timedelta(days=1) for d in dates}
        paths = set()
        for root in self.roots:
            for day in dates:
                try:
                    paths.update((root / day.strftime("%Y/%m/%d")).glob("codex-desktop-*.log"))
                except OSError:
                    continue
        return paths

    def _responses(self, wall):
        paths = self._paths(wall)
        self.cursors = {p: c for p, c in self.cursors.items() if p in paths}
        for path in paths:
            try:
                stat = path.stat()
                identity = stat.st_dev, stat.st_ino
                cursor = self.cursors.get(path)
                if cursor is None or identity != cursor.identity or stat.st_size < cursor.offset:
                    cursor = self.cursors[path] = _Cursor(identity, 0)
                if stat.st_size == cursor.offset:
                    continue
                with path.open("rb") as stream:
                    stream.seek(cursor.offset)
                    block = stream.read(_BLOCK)
                cursor.offset += len(block)
                if cursor.tail is None:
                    _, sep, block = block.partition(b"\n")
                    if not sep:
                        continue
                elif cursor.tail:
                    block = cursor.tail + block
                lines = block.split(b"\n")
                partial = lines.pop()
                cursor.tail = partial if len(partial) <= _MAX_LINE else None
                for line in lines:
                    session = _confirmed_id(line, self.started, wall)
                    if session:
                        yield session
            except OSError:
                continue

    def _local_rows(self, ids, track):
        existing, parents = set(), {}
        if not ids:
            return existing, parents
        values = list(ids)
        with closing(_open_readonly(self.home / "state_5.sqlite")) as db:
            db.execute("BEGIN")
            for i in range(0, len(values), 300):
                batch = values[i:i + 300]
                marks = ",".join("?" for _ in batch)
                existing.update(row[0] for row in db.execute(
                    f"SELECT id FROM threads WHERE id IN ({marks})", batch))
            track = list(existing & track)
            if track:
                columns = {r[1] for r in db.execute("PRAGMA table_info(thread_spawn_edges)")}
                parents = {s: set() for s in track}
                if {"child_thread_id", "parent_thread_id"} <= columns:
                    for i in range(0, len(track), 300):
                        batch = track[i:i + 300]
                        marks = ",".join("?" for _ in batch)
                        # Walk backwards only from tracked local actors. Each hop
                        # uses the child primary key; a chat fork is not a spawn edge.
                        sql = f"""
                            WITH RECURSIVE chain(actor, id, depth) AS (
                                SELECT id, id, 0 FROM threads WHERE id IN ({marks})
                                UNION ALL
                                SELECT chain.actor, t.id, chain.depth+1 FROM chain
                                JOIN thread_spawn_edges e ON e.child_thread_id=chain.id
                                JOIN threads t ON t.id=e.parent_thread_id
                                WHERE chain.depth < 32
                            ) SELECT actor, id FROM chain WHERE depth > 0 AND actor <> id
                        """
                        for actor, parent in db.execute(sql, batch):
                            parents[actor].add(parent)
        return existing, parents

    def snapshot(self, session_ids):
        # This log format does not include a host ID. Require the same ID to have
        # actually existed in our local Codex database, then verify its removal.
        # A remote response alone or a DB error must never retire a local walker.
        with self.lock:
            now, wall = time.monotonic(), time.time()
            current = {s for s in session_ids if isinstance(s, str) and _ID.fullmatch(s)}
            if now >= self.next_poll:
                self.next_poll = now + 0.22
                for session in self._responses(wall):
                    if session in self.deleted or session in self.pending:
                        continue
                    children = {s for s, lineage in self.ancestors.items() if session in lineage
                                and now - self.local[s] < 12 and s not in self.deleted}
                    if children or session in self.local:
                        self.pending[session] = now, children
            self.pending = {s: row for s, row in self.pending.items() if now - row[0] < 12}
            unseen = current - self.local.keys() - self.deleted.keys()
            track = unseen
            if now >= self.next_lineage:
                self.next_lineage = now + 3
                track = current - self.deleted.keys()
            verify = set(self.pending)
            for _, children in self.pending.values():
                verify.update(children)
            try:
                present, parents = self._local_rows(track | verify, track)
            except (OSError, sqlite3.Error, ValueError):
                present = None       # Retry pending successes when SQLite is readable.
            if present is not None:
                self.local.update((s, now) for s in present & track)
                self.ancestors.update(parents)
                for session in self.pending.keys() - present:
                    _, children = self.pending.pop(session)
                    # Commit once against the very same database snapshot. A
                    # surviving child can never join this deletion at a later poll.
                    for removed in {session} | (children - present):
                        self.deleted[removed] = now
                        self.local.pop(removed, None)
                        self.ancestors.pop(removed, None)
            for cache in (self.local, self.deleted):
                for session, stamp in list(cache.items()):
                    if now - stamp >= self.ttl:
                        del cache[session]
                if len(cache) > _MAX_IDS:
                    for session in sorted(cache, key=cache.get)[:-_MAX_IDS]:
                        del cache[session]
            self.ancestors = {s: lineage for s, lineage in self.ancestors.items() if s in self.local}
            return list(self.deleted)
