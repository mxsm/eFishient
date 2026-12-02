"""Preview or merge eFishient handlers into one Codex hooks.json file."""

import argparse
import base64
from contextlib import contextmanager
import json
import os
from pathlib import Path
import re
import shlex
import stat
import subprocess
import sys
import tempfile


ROOT = Path(__file__).resolve().parents[4]
if (ROOT / "python/agent_hooks.py").is_file():
    PYTHON_DIR = ROOT / "python"  # Source tree
elif (ROOT / "receiver/agent_hooks.py").is_file():
    PYTHON_DIR = ROOT / "receiver"  # Rust portable package
else:
    PYTHON_DIR = ROOT  # Classic package or the Rust package's original helper location
sys.path.insert(0, str(PYTHON_DIR))
from agent_hooks import EVENTS, codex_command


def unique_object(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"Duplicate JSON key {key!r}.")
        result[key] = value
    return result


def invalid_constant(value):
    raise ValueError(f"Invalid JSON number {value!r}.")


def parse(raw):
    data = json.loads(raw.decode("utf-8-sig"), object_pairs_hook=unique_object, parse_constant=invalid_constant)
    if not isinstance(data, dict) or not isinstance(data.get("hooks", {}), dict):
        raise ValueError("The configuration root and the hooks field must both be JSON objects.")
    for event, groups in data.get("hooks", {}).items():
        if not isinstance(groups, list):
            raise ValueError(f"{event} must contain an array of hook groups.")
        for group in groups:
            if not isinstance(group, dict) or not isinstance(group.get("hooks"), list):
                raise ValueError(f"Each {event} group must contain a hooks array.")
            if group.get("matcher") is not None and not isinstance(group["matcher"], str):
                raise ValueError(f"The matcher for {event} must be a string.")
            for handler in group["hooks"]:
                if not isinstance(handler, dict) or not isinstance(handler.get("type"), str):
                    raise ValueError(f"Each {event} handler must have a string type field.")
                if handler["type"] == "command" and not isinstance(handler.get("command"), str):
                    raise ValueError(f"Each {event} command handler must have a string command field.")
    return data


def read_existing(path):
    try:
        return path.read_bytes()
    except FileNotFoundError:
        return None


def installed(group, command):
    if group.keys() - {"hooks", "matcher"} or group.get("matcher") not in (None, "", "*", ".*"):
        return False
    for handler in group["hooks"]:
        if handler.get("type") != "command" or handler.get("command") != command:
            continue
        if {"if", "when", "matcher", "condition"} & handler.keys():
            continue
        override = handler.get("commandWindows", handler.get("command_windows"))
        if os.name != "nt" or override in (None, command):
            return True
    return False


def merge(data, generated):
    hooks = data.setdefault("hooks", {})
    added = []
    for event, defaults in generated["hooks"].items():
        groups = hooks.setdefault(event, [])
        for default in defaults:
            for handler in default["hooks"]:
                if not any(installed(group, handler["command"]) for group in groups):
                    groups.append({"hooks": [handler]})
                    added.append(event)
    return added


def rust_command(exe):
    name = exe.as_posix()
    if os.name != "nt":
        return shlex.quote(name)
    if re.fullmatch(r"[\w:/.-]+", name):
        return name
    # A quoted executable alone is a string expression in PowerShell. Use the
    # same host-independent encoding as the original handler for special paths.
    invocation = "& '" + name.replace("'", "''") + "'"
    encoded = base64.b64encode(invocation.encode("utf-16-le")).decode("ascii")
    return "powershell.exe -NoLogo -NoProfile -NonInteractive -EncodedCommand " + encoded


def legacy_commands(exe, extra_dirs):
    dist_dirs = {ROOT / "dist", exe.parent.parent}
    rust_dirs = {exe.parent, *extra_dirs}
    roots = {PYTHON_DIR, *extra_dirs}
    for dist in dist_dirs:
        rust_dirs.add(dist / "StackLamp-Rust-M0-x64")
        roots.update((dist / "StackLamp-Windows-x64", dist / "eFishient-Classic-Windows-x64"))
    roots.update(directory / "receiver" for directory in rust_dirs)
    if PYTHON_DIR == ROOT / "python":
        roots.add(ROOT)  # Source installations used this location before the split.
    commands = set()
    for directory in rust_dirs:
        for filename in ("StackLamp-Hook.exe", "eFishient-Hook.exe"):
            commands.add(rust_command((directory / filename).resolve()))
    # Previously generated commands can still reference an installation that
    # has already been removed. Match only paths in the known installation roots.
    for root in roots:
        script = (root / "agent_hooks.py").resolve()
        for python in (root / "runtime/python.exe", Path(sys.executable)):
            commands.add(codex_command(python.resolve().as_posix(), script.as_posix()))
    commands.discard(rust_command(exe))
    return commands


def migrate_rust(data, command, legacy):
    changes = {"replace": [], "deduplicate": [], "add": []}
    hooks = data.setdefault("hooks", {})
    known = legacy | {command}
    for event in EVENTS["codex"]:
        groups = hooks.setdefault(event, [])
        retained = []
        seen = set()
        for group in groups:
            scope = {k: v for k, v in group.items() if k != "hooks"}
            handlers = []
            for handler in group["hooks"]:
                # Keep platform overrides, matchers, conditions and timeouts.
                # Only claim commands generated for an explicitly known path.
                effective = handler.get("commandWindows") or handler.get("command_windows") or handler.get("command")
                if (handler.get("type") != "command" or not isinstance(effective, str)
                        or effective not in known or handler.get("args")):
                    handlers.append(handler)
                    continue
                for field in ("command", "commandWindows", "command_windows"):
                    if isinstance(handler.get(field), str) and handler[field] in legacy:
                        handler[field] = command
                        if event not in changes["replace"]:
                            changes["replace"].append(event)
                identity = json.dumps([scope, handler], sort_keys=True)
                if identity in seen:
                    if event not in changes["deduplicate"]:
                        changes["deduplicate"].append(event)
                    continue
                seen.add(identity)
                handlers.append(handler)
            if handlers or not group["hooks"]:
                group["hooks"] = handlers
                retained.append(group)
        if not seen:
            retained.append({"hooks": [{"type": "command", "command": command, "timeout": 2}]})
            changes["add"].append(event)
        hooks[event] = retained
    return changes


@contextmanager
def write_lock(path):
    # Windows removes this exclusive sidecar even if the process terminates.
    # On POSIX the helper locks the containing directory without a sidecar.
    if os.name == "nt":
        # Coordinate writes with the original StackLamp installer as well.
        lock = path.with_name(".stacklamp-hooks.lock")
        fd = os.open(lock, os.O_CREAT | os.O_EXCL | os.O_RDWR | os.O_TEMPORARY, 0o600)
    else:
        import fcntl
        fd = os.open(path.parent, os.O_RDONLY)
    try:
        if os.name != "nt":
            fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        yield
    finally:
        os.close(fd)


def publish(path, previous, data, backup=False):
    path.parent.mkdir(parents=True, exist_ok=True)
    with write_lock(path):
        with tempfile.NamedTemporaryFile(dir=path.parent, prefix=".efishient-", delete=False) as out:
            stage = Path(out.name)
        try:
            encoded = json.dumps(data, ensure_ascii=False, indent=2, allow_nan=False) + "\n"
            if previous and b"\r\n" in previous:
                encoded = encoded.replace("\n", "\r\n")
            bom = previous is not None and previous.startswith(b"\xef\xbb\xbf")
            stage.write_bytes(encoded.encode("utf-8-sig" if bom else "utf-8"))
            if previous is not None:
                stage.chmod(stat.S_IMODE(path.stat().st_mode))
            if read_existing(path) != previous:
                raise ValueError("Another process changed the configuration. Run the preview again.")
            saved = None
            if backup and previous is not None:
                with tempfile.NamedTemporaryFile(dir=path.parent, prefix=path.name + ".efishient-",
                                                 suffix=".bak", delete=False) as out:
                    out.write(previous)
                    out.flush()
                    os.fsync(out.fileno())
                    saved = Path(out.name)
                if read_existing(path) != previous:
                    raise ValueError("Another process changed the configuration. Run the preview again.")
            if previous is None:
                # Use a no-overwrite publication even if another creator arrives
                # between the final read above and the rename.
                if os.name == "nt":
                    stage.rename(path)
                else:
                    os.link(stage, path)
            else:
                os.replace(stage, path)
            return saved
        finally:
            stage.unlink(missing_ok=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--scope", choices=("project", "user"), required=True)
    parser.add_argument("--apply", action="store_true", help="write the change (default: preview only)")
    parser.add_argument("--rust-hook", type=Path, metavar="EXE",
                        help="switch eFishient's Codex handlers to the packaged Rust Hook executable")
    parser.add_argument("--legacy-root", type=Path, action="append", default=[], metavar="DIR",
                        help="recognize handlers from a previous installation in this directory")
    args = parser.parse_args()
    if args.legacy_root and not args.rust_hook:
        parser.error("--legacy-root requires --rust-hook")
    home = Path(os.environ.get("CODEX_HOME") or Path.home() / ".codex")
    target = ((ROOT / ".codex" if args.scope == "project" else home) / "hooks.json").resolve()
    try:
        previous = read_existing(target)
        data = {} if previous is None else parse(previous)
        print(f"Target: {target}")
        print("This check covers only the selected scope. If both scopes register the same command, "
              "keep it in one scope to avoid duplicate events.")
        if args.rust_hook:
            exe = args.rust_hook.resolve(strict=True)
            if not exe.is_file() or exe.name.lower() != "efishient-hook.exe":
                raise ValueError("--rust-hook must point to eFishient-Hook.exe")
            command = rust_command(exe)
            changes = migrate_rust(data, command, legacy_commands(exe, args.legacy_root))
        else:
            output = subprocess.check_output([sys.executable, "-B", str(PYTHON_DIR / "agent_hooks.py"), "config", "codex"])
            generated = parse(output)
            command = next(iter(generated["hooks"].values()))[0]["hooks"][0]["command"]
            changes = {"add": merge(data, generated)}
        if not any(changes.values()):
            print("The configuration already includes all handlers.")
            return
        print("Handler command: " + command)
        for action, label in [("replace", "Replace handlers for"), ("deduplicate", "Deduplicate handlers for"),
                              ("add", "Add handlers for")]:
            if changes.get(action):
                print(label + ": " + ", ".join(changes[action]))
        if args.apply:
            saved = publish(target, previous, data, backup=bool(args.rust_hook))
            if saved:
                print(f"Original configuration backed up to {saved}")
            print("Changes saved. Review them in Codex Hooks settings or with /hooks.")
        else:
            print("Preview only. Run with --apply to save these changes.")
    except (OSError, ValueError, subprocess.CalledProcessError) as exc:
        parser.exit(1, f"Could not process {target}: {exc}\n")


if __name__ == "__main__":
    main()
