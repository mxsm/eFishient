"""Inspect or update the saved preferences of the native Windows eFishient Classic desktop app."""

import argparse
import base64
import binascii
import codecs
from contextlib import contextmanager
import ctypes
from ctypes import wintypes
import json
import os
from pathlib import Path
import re
import sys
import tempfile


GUI_EVENT = r"Local\StackLamp.Walklight.Activate"
WRITE_MUTEX = r"Local\StackLamp.Walklight.Preferences"
MAX_SIZE = 2 * 1024 * 1024  # The native reader ignores larger files.


def coordinate(value):
    if not re.fullmatch(r"[+-]?[0-9]+", value.strip()):
        raise ValueError("Coordinates must be integers.")
    number = int(value)
    if not -(2**31) <= number < 2**31:
        raise ValueError("Coordinate is outside the Windows signed 32-bit range.")
    return number


def read_settings(path):
    try:
        with path.open("rb") as stream:
            raw = stream.read(MAX_SIZE + 1)
    except FileNotFoundError:
        raw = b""
    if len(raw) > MAX_SIZE:
        raise ValueError(f"{path} exceeds the app's 2 MiB settings file limit.")
    return raw.decode("utf-8-sig").splitlines(keepends=True), raw.startswith(codecs.BOM_UTF8)


def setting(line):
    key, separator, value = line.rstrip("\r\n").partition("=")
    if separator:
        if key in ("paused", "roam", "walkers", "lockwidget") and value in ("0", "1"):
            return key, value == "1"
        if key == "position":
            try:
                x, y = value.split(",")
                return key, [coordinate(x), coordinate(y)]
            except ValueError:
                pass
        if key == "hidden":
            try:
                data = base64.b64decode(value.replace(" ", "").replace("\t", ""), validate=True)
                return key, data.decode("utf-8", errors="replace")
            except (binascii.Error, ValueError):
                pass
    return None, None


def summary(path, lines):
    result = dict(path=str(path), paused=None, roam=None, walkers=None, lockwidget=False, position=None, hidden=[],
                  defaults="A null value means the app uses its default for that setting.")
    hidden = {}
    for line in lines:
        key, value = setting(line)
        if key == "hidden":
            hidden[value] = None
        elif key:
            result[key] = value
    result["hidden"] = list(hidden)
    return result


def edit(lines, args):
    updates = {}
    for key, value in (("roam", args.roam), ("paused", args.pause), ("walkers", args.walkers), ("lockwidget", args.lock_widget)):
        if value:
            updates[key] = "1" if value == "on" else "0"
    if args.position:
        updates["position"] = ",".join(map(str, args.position))
    output, written, hidden = [], set(), set()
    newline = next((line[len(line.rstrip("\r\n")):] for line in lines
                    if line.endswith(("\n", "\r"))), "\r\n")
    for line in lines:
        body = line.rstrip("\r\n")
        key = body.partition("=")[0] if "=" in body else None
        if key in updates:
            if key not in written:
                output.append(f"{key}={updates[key]}" + line[len(body):])
                written.add(key)
            continue
        key, value = setting(line)
        if key == "hidden":
            if value in hidden or value in args.show:
                continue
            hidden.add(value)
        output.append(line)
    additions = [f"{key}={value}" for key, value in updates.items() if key not in written]
    for session in args.hide:
        if session not in hidden:
            additions.append("hidden=" + base64.b64encode(session.encode("utf-8")).decode("ascii"))
            hidden.add(session)
    if additions and output and not output[-1].endswith(("\n", "\r")):
        output[-1] += newline
    output.extend(line + newline for line in additions)
    return output


def windows_api():
    if os.name != "nt":
        raise OSError("Changing settings requires Windows to check whether eFishient Classic is running.")
    api = ctypes.WinDLL("kernel32", use_last_error=True)
    signatures = {
        "OpenEventW": (wintypes.HANDLE, [wintypes.DWORD, wintypes.BOOL, wintypes.LPCWSTR]),
        "CreateMutexW": (wintypes.HANDLE, [ctypes.c_void_p, wintypes.BOOL, wintypes.LPCWSTR]),
        "WaitForSingleObject": (wintypes.DWORD, [wintypes.HANDLE, wintypes.DWORD]),
        "ReleaseMutex": (wintypes.BOOL, [wintypes.HANDLE]),
        "CloseHandle": (wintypes.BOOL, [wintypes.HANDLE]),
    }
    for name, (result, arguments) in signatures.items():
        function = getattr(api, name)
        function.restype, function.argtypes = result, arguments
    return api


def require_closed(api):
    event = api.OpenEventW(0x00100000, False, GUI_EVENT)  # SYNCHRONIZE; never signal it.
    if event:
        api.CloseHandle(event)
        raise ValueError("eFishient Classic is running. Use the window menu to change settings, "
                         "or choose More (更多) > Exit eFishient (退出 eFishient) before running set.")
    error = ctypes.get_last_error()
    if error != 2:  # ERROR_FILE_NOT_FOUND
        raise ctypes.WinError(error)


@contextmanager
def writer(api):
    mutex = api.CreateMutexW(None, False, WRITE_MUTEX)
    if not mutex:
        raise ctypes.WinError(ctypes.get_last_error())
    try:
        status = api.WaitForSingleObject(mutex, 5000)
        if status == 258:
            raise TimeoutError("Another process is saving settings. Try again shortly.")
        if status not in (0, 128):  # acquired or abandoned
            raise ctypes.WinError(ctypes.get_last_error())
        try:
            yield
        finally:
            api.ReleaseMutex(mutex)
    finally:
        api.CloseHandle(mutex)


def save(path, lines, bom, api):
    data = (codecs.BOM_UTF8 if bom else b"") + "".join(lines).encode("utf-8")
    if len(data) > MAX_SIZE:
        raise ValueError("The updated settings exceed the app's 2 MiB file limit.")
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = None
    try:
        with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as stream:
            temporary = Path(stream.name)
            stream.write(data)
            stream.flush()
            os.fsync(stream.fileno())
        require_closed(api)
        os.replace(temporary, path)
    finally:
        if temporary:
            temporary.unlink(missing_ok=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command")
    commands.add_parser("show", help="show saved settings")
    change = commands.add_parser("set", help="change selected settings after closing eFishient Classic")
    change.add_argument("--roam", choices=("on", "off"))
    change.add_argument("--walkers", choices=("on", "off"),
                        help="show walking characters (on) or the session list (off)")
    change.add_argument("--lock-widget", choices=("on", "off"),
                        help="turn session-count updates for the lock screen card on or off")
    change.add_argument("--pause", choices=("on", "off"))
    change.add_argument("--position", type=coordinate, nargs=2, metavar=("X", "Y"))
    change.add_argument("--hide", metavar="ID", action="append", default=[])
    change.add_argument("--show", metavar="ID", action="append", default=[])
    args = parser.parse_args()
    appdata = os.environ.get("LOCALAPPDATA", "")
    if not Path(appdata).is_absolute():
        parser.error("LOCALAPPDATA must be an absolute path for the current Windows user.")
    path = Path(appdata) / "StackLamp" / "desktop.settings"
    if args.command == "set":
        if not any((args.roam, args.walkers, args.pause, args.lock_widget, args.position, args.hide, args.show)):
            change.error("Specify at least one setting to change.")
        if "" in args.hide + args.show or set(args.hide).intersection(args.show):
            change.error("Use a nonempty, full session ID. Each ID can appear in only one of --show or --hide.")
        api = windows_api()
        with writer(api):
            require_closed(api)
            lines, bom = read_settings(path)
            changed = edit(lines, args)
            if changed != lines:
                save(path, changed, bom, api)
            lines = changed
    else:
        lines, _ = read_settings(path)
    print(json.dumps(summary(path, lines), ensure_ascii=False, indent=2))


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    sys.stderr.reconfigure(encoding="utf-8")
    try:
        main()
    except (OSError, ValueError) as error:
        sys.exit(f"Error: {error}")
