"""Build the Windows GUI executable, embedding the same artwork used by the web player."""

import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

from PIL import Image


SOURCE = Path(__file__).resolve().parent
ROOT = SOURCE.parent
ART = ROOT.parent / "assets" / "classic"


def build(output=None):
    output = (Path(output) if output is not None else ROOT / "eFishient-Classic.exe").resolve()
    if output.is_dir():
        raise SystemExit(f"--output must name an executable file: {output}")
    framework = Path(os.environ["WINDIR"]) / "Microsoft.NET"
    csc = next((compiler for arch in ("Framework64", "Framework")
                if (compiler := framework / arch / "v4.0.30319" / "csc.exe").is_file()), None)
    node = shutil.which("node")
    if not csc or not node:
        raise SystemExit("Build requires the Windows .NET Framework C# compiler and Node.js.")

    read_atlas = ("global.window = {}; require(process.argv[1]); "
                  "process.stdout.write(JSON.stringify(window.WalklightFrames));")
    atlas = json.loads(subprocess.check_output([node, "-e", read_atlas, ART / "walklight-frames.js"]))
    # Stage beside the destination so the final replacement is atomic across drive layouts.
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output.parent, prefix=".walklight-build-") as staging:
        work = Path(staging)
        manifest = work / "walklight-frames.json"
        manifest.write_text(json.dumps(atlas, separators=(",", ":")), encoding="utf-8")
        # Use the running character for the app, the desktop shortcut and the tray.
        x, y, width, height = atlas["working"]["frames"][0]
        icon = work / "walklight.ico"
        with Image.open(ART / atlas["working"]["image"]) as sheet:
            pose = sheet.crop((x, y, x + width, y + height)).convert("RGBA")
            pose.thumbnail((250, 250), Image.Resampling.LANCZOS)
            square = Image.new("RGBA", (256, 256))
            square.alpha_composite(pose, ((256 - pose.width) // 2, (256 - pose.height) // 2))
            square.save(icon, sizes=[(n, n) for n in (16, 24, 32, 48, 64, 128, 256)])
        exe = work / "eFishient-Classic.exe"
        refs = ("System", "System.Core", "System.Drawing", "System.Windows.Forms", "System.Web.Extensions", "System.Xaml")
        args = [csc, "/nologo", "/target:winexe", "/optimize+", "/codepage:65001", "/utf8output",
                "/platform:anycpu", f"/out:{exe}", f"/win32icon:{icon}",
                f"/win32manifest:{SOURCE / 'app.manifest'}", f"/resource:{manifest},walklight-frames.json"]
        args.extend(f"/reference:{name}.dll" for name in refs)
        args.extend(f"/reference:{csc.parent / 'WPF' / (name + '.dll')}" for name in ("WindowsBase", "PresentationCore"))
        for name in sorted({spec["image"] for spec in atlas.values()}):
            args.append(f"/resource:{ART / name},{name}")
        args.extend(sorted(SOURCE.glob("*.cs")))
        subprocess.run(args, check=True)
        exe.replace(output)
    print(output)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, help="Destination .exe path (default: python/eFishient-Classic.exe)")
    build(parser.parse_args().output)
