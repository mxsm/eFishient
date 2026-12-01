import base64
import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[2]
HELPER = ROOT / ".agents/skills/efishient-desktop/scripts/codex_hooks.py"
SPEC = importlib.util.spec_from_file_location("efishient_codex_hooks", HELPER)
setup = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(setup)


class RustHookMigration(unittest.TestCase):
    def test_preview_apply_retry_preserve_other_handlers_and_original_bytes(self):
        with tempfile.TemporaryDirectory() as tmp:
            home = Path(tmp)
            exe = home / "eFishient-Windows-x64" / "eFishient-Hook.exe"
            exe.parent.mkdir()
            exe.touch()
            legacy = home / "legacy"
            legacy.mkdir()
            script = legacy / "agent_hooks.py"
            script.touch()
            old = setup.codex_command((legacy / "runtime/python.exe").as_posix(), script.as_posix())
            new = setup.rust_command(exe)
            other = {"type": "command", "command": "another-install/agent_hooks.py hook codex"}
            managed = {"type": "command", "command": old, "timeout": 2}
            hooks = {event: [{"hooks": [managed.copy(), other]}] for event in setup.EVENTS["codex"]}
            # The old Rust bundle has already been removed; a retry sees both paths.
            old_rust = home / "StackLamp-Rust-M0-x64" / "StackLamp-Hook.exe"
            hooks["Stop"][0]["hooks"][0]["command"] = setup.rust_command(old_rust)
            hooks["Stop"].append({"hooks": [{**managed, "command": new}]})
            # Preserve conditions, handler settings and the default command for other platforms.
            hooks["PreToolUse"] = [{"matcher": "Bash", "hooks": [{
                **managed, "command": "linux-hook", "commandWindows": old, "timeout": 7,
            }]}]
            missing = {"Interrupt", "SubagentStart", "SubagentStop"}
            for name in missing:
                del hooks[name]
            unrelated = [{"hooks": [other]}]
            hooks["OtherEvent"] = unrelated
            original = {"description": "自定义", "hooks": hooks}
            path = home / "hooks.json"
            raw = json.dumps(original, ensure_ascii=False, indent=2).replace("\n", "\r\n").encode("utf-8-sig")
            path.write_bytes(raw)
            command = [sys.executable, "-X", "utf8", "-B", str(HELPER), "--scope", "user",
                       "--legacy-root", str(legacy), "--rust-hook", str(exe)]
            def run(*extra):
                return subprocess.run(command + list(extra), env={**os.environ, "CODEX_HOME": str(home)},
                                      capture_output=True, check=True)
            run()
            self.assertEqual(path.read_bytes(), raw)
            run("--apply")
            installed = path.read_bytes()
            self.assertTrue(installed.startswith(b"\xef\xbb\xbf"))
            self.assertIn(b"\r\n", installed)
            backups = list(home.glob("hooks.json.efishient-*.bak"))
            self.assertEqual([p.read_bytes() for p in backups], [raw])
            result = setup.parse(installed)
            self.assertEqual(result["description"], "自定义")
            events = result["hooks"]
            self.assertEqual(events["OtherEvent"], unrelated)
            for event in setup.EVENTS["codex"]:
                groups = events[event]
                if event == "PreToolUse":
                    self.assertEqual(groups, [{"matcher": "Bash", "hooks": [{
                        **managed, "command": "linux-hook", "commandWindows": new, "timeout": 7,
                    }]}])
                else:
                    expected = [{**managed, "command": new}]
                    if event not in missing:
                        expected.append(other)
                    self.assertEqual(groups, [{"hooks": expected}])
            run("--apply")
            self.assertEqual(path.read_bytes(), installed)
            self.assertEqual(list(home.glob("hooks.json.efishient-*.bak")), backups)

    @unittest.skipUnless(os.name == "nt", "Windows shell quoting")
    def test_special_paths_do_not_interpolate_powershell_metacharacters(self):
        exe = Path("C:/含 空格/it's $x & (a)/eFishient-Hook.exe")
        command = setup.rust_command(exe)
        self.assertEqual(command.split()[:-1], [
            "powershell.exe", "-NoLogo", "-NoProfile", "-NonInteractive", "-EncodedCommand"])
        invocation = base64.b64decode(command.split()[-1]).decode("utf-16-le")
        self.assertEqual(invocation, "& 'C:/含 空格/it''s $x & (a)/eFishient-Hook.exe'")
        self.assertEqual(setup.rust_command(Path("C:/Apps/eFishient-Hook.exe")), "C:/Apps/eFishient-Hook.exe")


if __name__ == "__main__":
    unittest.main()
