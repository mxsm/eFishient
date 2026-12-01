"""Build the Windows x64 portable release with a pinned, private Python runtime."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
from urllib.request import urlopen
import zipfile


HERE = Path(__file__).resolve().parent
PYTHON_DIR = HERE.parent
PROJECT = PYTHON_DIR.parent
sys.path.insert(0, str(PYTHON_DIR))
from efishient import ASSET_CATALOG, WEB_FILES, WEB_ROOT, web_source


# SHA-256 published at https://www.python.org/downloads/release/python-31410/
RUNTIME_URL = "https://www.python.org/ftp/python/3.14.10/python-3.14.10-embed-amd64.zip"
RUNTIME_SHA256 = "90905e64a840557d8c1bc4f5b74db3d7ee85e3ffb217611cac1c7813acea4159"
SKILL = Path(".agents/skills/efishient-desktop")
SKILL_FILES = (
    "SKILL.md",
    "agents/openai.yaml",
    "references/classic.md",
    "references/lock-screen.md",
    "scripts/check_lock_widget.ps1",
    "scripts/preferences.py",
    "scripts/codex_hooks.py",
)


def copy_web_files(destination):
    """Stage the receiver web routes and return the paths to include in a portable ZIP."""
    files = sorted(set(WEB_FILES.values()))
    for relative in files:
        source = web_source(WEB_ROOT, relative)
        target = destination / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        if relative == ASSET_CATALOG:
            catalog = json.loads(source.read_text(encoding="utf-8-sig"))
            published = {"classicWeb": catalog["classicWeb"]}
            target.write_text(json.dumps(published, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        else:
            shutil.copyfile(source, target)
    return files


def package_lock_widget(work, folder):
    widget = HERE / "widget"
    sdk_bins = Path(os.environ["ProgramFiles(x86)"]) / "Windows Kits/10/bin"
    candidates = [p for p in sdk_bins.glob("10.*/x64/makeappx.exe")
                  if all(n.isdigit() for n in p.parents[1].name.split("."))]
    if not candidates:
        raise SystemExit("Install the Windows 11 SDK to package the lock screen widget.")
    makeappx = max(candidates, key=lambda p: tuple(map(int, p.parents[1].name.split("."))))
    layout = work / "widget-layout"
    layout.mkdir()
    subprocess.run(["powershell.exe", "-NoProfile", "-ExecutionPolicy", "RemoteSigned", "-File",
                    str(widget / "build.ps1"), "-Output", str(layout / "eFishientWidget.exe")], check=True)
    shutil.copyfile(widget / "AppxManifest.xml", layout / "AppxManifest.xml")
    target = folder / "lock-widget"
    target.mkdir()
    subprocess.run([str(makeappx), "pack", "/d", str(layout), "/p",
                    str(target / "eFishient.LockWidget.msix"), "/o"], check=True)
    shutil.copyfile(widget / "Install-LockWidget.ps1", target / "Install-LockWidget.ps1")


def install_runtime(archive, target):
    if hashlib.sha256(archive.read_bytes()).hexdigest() != RUNTIME_SHA256:
        raise SystemExit(f"Runtime SHA-256 mismatch. Expected the official archive from {RUNTIME_URL}")
    with zipfile.ZipFile(archive) as release:
        release.extractall(target)
    # The embedded interpreter uses only this file for imports. Include the
    # application beside runtime/ so efishient.py can import codex_activity.py.
    paths = target / "python314._pth"
    lines = paths.read_text(encoding="ascii").splitlines()
    lines.insert(lines.index(".") + 1, "..")
    paths.write_text("\n".join(lines) + "\n", encoding="ascii")


def package(output, runtime_zip):
    output = output.resolve()
    if output.suffix.lower() != ".zip":
        raise SystemExit("--output must point to a .zip file")
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output.parent, prefix=".efishient-package-") as temporary:
        work = Path(temporary)
        folder = work / "app"
        folder.mkdir()
        if runtime_zip is None:
            runtime_zip = work / "python-embed.zip"
            with urlopen(RUNTIME_URL, timeout=60) as response, runtime_zip.open("wb") as out:
                shutil.copyfileobj(response, out)
        install_runtime(runtime_zip, folder / "runtime")

        subprocess.run([sys.executable, "-B", str(HERE / "build.py"),
                        "--output", str(folder / "eFishient-Classic.exe")], check=True)
        package_lock_widget(work, folder)
        copy_web_files(folder)
        sources = (
            (PYTHON_DIR, ("efishient.py", "stacklamp.py", "codex_activity.py", "codex_deletions.py", "agent_hooks.py")),
            (PROJECT, [SKILL / name for name in SKILL_FILES]),
        )
        for source_dir, names in sources:
            for relative in names:
                dest = folder / relative
                dest.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(source_dir / relative, dest)
        shutil.copyfile(HERE / "便携版使用说明.txt", folder / "使用说明.txt")

        # Exercise the same interpreter, adjacent modules and SQLite extension
        # the native widget will need on a PC without Python on PATH.
        subprocess.run([str(folder / "runtime" / "python.exe"), "-B", str(folder / "efishient.py"),
                        "serve", "--help"], cwd=folder, stdout=subprocess.DEVNULL, check=True)
        staged = work / "release.zip"
        with zipfile.ZipFile(staged, "w", zipfile.ZIP_DEFLATED, compresslevel=6) as release:
            for path in sorted(folder.rglob("*")):
                if path.is_file():
                    release.write(path, path.relative_to(folder).as_posix())
        staged.replace(output)
    print(output)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runtime-zip", type=Path, help="Use an already downloaded, checksum-verified runtime")
    parser.add_argument("--output", type=Path, default=PROJECT / "dist" / "eFishient-Classic-Windows-x64.zip")
    args = parser.parse_args()
    package(args.output, args.runtime_zip)
