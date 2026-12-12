"""Export the README gallery from the shipped Walklight pack. Requires Pillow."""

import argparse
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

from PIL import Image, ImageDraw


ASSETS = Path(__file__).resolve().parents[3] / "assets"
PACK = ASSETS / "packs" / "walklight"
OUTPUT = ASSETS / "design" / "walklight-actions"
SIZE = (180, 162)
BACKGROUND = (23, 23, 25)

# Playback ticks, including repeated exposures in the manifest.
STILLS = {
    "attention": 0,
    "stopped": 23,
    "offline": 47,
    "waiting": 20,
    "blink": 5,
    "glance": 42,
    "temple": 51,
    "think_balance": 67,
    "think_angle": 72,
    "think_thread": 57,
    "think_fold": 47,
    "legacy_ponder": 29,
}
# Start a looping preview on a readable pose even when animation is paused.
LOOP_START = {"local_tool": 27, "network_tool": 32, "working": 11}


def render_frame(atlas, page, cell, size=SIZE):
    width, height = page["frameSize"]
    row, column = divmod(cell, page["columns"])
    x, y = column * width, row * height
    sprite = atlas.crop((x, y, x + width, y + height)).convert("RGBA")
    tile = Image.new("RGB", sprite.size, BACKGROUND)
    tile.paste(sprite, mask=sprite.getchannel("A"))
    return tile.resize(size, Image.Resampling.LANCZOS)


def save_gif(path, atlas, page, clip, start, preview_fps, *, size=SIZE, hold_ends=True):
    ticks = clip["frames"]
    seconds = len(ticks) / clip["fps"]
    count = min(len(ticks), max(6, round(seconds * preview_fps)))
    # Sample the original timeline. One-shot gestures include their last pose.
    if clip["loop"]:
        indices = [(start + i * len(ticks) // count) % len(ticks) for i in range(count)]
    else:
        indices = [round(i * (len(ticks) - 1) / max(1, count - 1)) for i in range(count)]
    frames = [render_frame(atlas, page, ticks[i], size) for i in indices]
    times = [round(i * seconds * 100 / count) * 10 for i in range(count + 1)]
    durations = [end - begin for begin, end in zip(times, times[1:])]
    if hold_ends and not clip["loop"]:
        durations[0] += 350
        durations[-1] += 500
    write_gif(path, frames, durations)


def write_gif(path, frames, durations):
    # One palette for every frame keeps the enamel and signal colors stable.
    samples = Image.new("RGB", (60, 54 * len(frames)))
    for i, frame in enumerate(frames):
        samples.paste(frame.resize((60, 54), Image.Resampling.BOX), (0, i * 54))
    palette = samples.quantize(colors=256)
    frames = [frame.quantize(palette=palette, dither=Image.Dither.NONE) for frame in frames]
    frames[0].save(path, save_all=True, append_images=frames[1:], duration=durations, loop=0)


def save_stopped_gallery(directory):
    # The live digits, idle loop and transition into the bloom are drawn by Rust.
    # Capturing the native compositor also preserves its real desktop dimensions.
    subprocess.run([
        "cargo", "test", "--locked", "--release", "--manifest-path", str(ASSETS.parent / "rust/Cargo.toml"),
        "--bin", "efishient", "stopped_view_shows_the_session_clock_then_blooms_once", "--", "--ignored",
    ], env={**os.environ, "EFISHIENT_STOPPED_FRAMES": str(directory)}, check=True)
    data = json.loads((directory / "frames.json").read_text(encoding="utf-8"))
    fps, ticks = data["fps"], data["ticks"]
    frames = []
    for tick in ticks:
        pixels = (directory / f"{tick}.bgra").read_bytes()
        premultiplied = Image.frombytes("RGBa", (data["width"], data["height"]), pixels, "raw", "BGRa")
        body = premultiplied.crop(data["crop"]).convert("RGBA")
        frame = Image.new("RGB", body.size, BACKGROUND)
        frame.paste(body, mask=body.getchannel("A"))
        frames.append(frame)

    poster = frames[ticks.index(round(0.9 * fps))]
    poster.resize(SIZE, Image.Resampling.LANCZOS).save(OUTPUT / "stopped.png", optimize=True)
    durations = [(round((t + 1) * 100 / fps) - round(t * 100 / fps)) * 10 for t in ticks]
    start = ticks.index(data["deadline"]) - 2
    bloom = [frame.resize(SIZE, Image.Resampling.LANCZOS) for frame in frames[start:]]
    write_gif(OUTPUT / "delete_stopped.gif", bloom, durations[start:])

    # Playback is real time on both sides of a labeled cut through the minute.
    cut = next((i for i in range(1, len(ticks)) if ticks[i] - ticks[i-1] > 1), None)
    if cut is not None:
        skip = Image.new("RGB", frames[0].size, BACKGROUND)
        seconds = (ticks[cut] - ticks[cut-1]) / fps
        ImageDraw.Draw(skip).text((skip.width / 2, skip.height / 2), f"+{seconds:g} s",
                                  fill=(202, 195, 175), anchor="mm")
        frames.insert(cut, skip)
        durations.insert(cut, 550)
    write_gif(OUTPUT / "stopped.gif", frames, durations)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    selection = parser.add_mutually_exclusive_group()
    selection.add_argument("--stopped-only", action="store_true", help="refresh only the native seated countdown views")
    selection.add_argument("--bellows-only", action="store_true", help="refresh only the bellows thumbnail")
    args = parser.parse_args()
    pack = json.loads((PACK / "pack.json").read_text(encoding="utf-8"))
    OUTPUT.mkdir(parents=True, exist_ok=True)
    native_countdown = "countdown" in pack["clips"]["stopped"]
    if native_countdown and not args.bellows_only:
        if sys.platform == "win32":
            with tempfile.TemporaryDirectory() as directory:
                save_stopped_gallery(Path(directory))
        elif args.stopped_only:
            parser.error("the seated countdown gallery requires the Windows renderer")
        else:
            print("Keeping native stopped previews. Run --stopped-only on Windows to refresh them.")
    if args.stopped_only:
        return
    for name, clip in pack["clips"].items():
        if args.bellows_only and name != "bellows_tool":
            continue
        if native_countdown and name in ("stopped", "delete_stopped"):
            continue
        if name == "local_tool_attention":
            # The existing storyboard GIF already shows the full hammer cycle.
            continue
        page = pack["pages"][clip["page"]]
        with Image.open(PACK / page["atlas"]) as atlas:
            if name in STILLS:
                cell = clip["frames"][STILLS[name]]
                render_frame(atlas, page, cell).save(OUTPUT / f"{name}.png", optimize=True)
            elif name in ("bellows_tool", "ore_shovel_tool"):
                # GIF delays are centiseconds. Use a 30 fps thumbnail for browsers;
                # the pack and the HD video retain every 60 fps exposure.
                save_gif(OUTPUT / f"{name}.gif", atlas, page, clip, 0, 30, size=tuple(page["frameSize"]))
            elif name == "think_dual_revolvers":
                # Keep both short flashes and the four-second live waiting loop intact.
                save_gif(OUTPUT / f"{name}.gif", atlas, page, clip, 0, clip["fps"],
                         size=(330, 297), hold_ends=False)
            else:
                # Keep the brief impact and muzzle flashes at their native cadence.
                preview_fps = clip["fps"] if name in ("local_tool", "think_dual_revolvers") else 18
                save_gif(OUTPUT / f"{name}.gif", atlas, page, clip,
                         LOOP_START.get(name, 0), preview_fps)


if __name__ == "__main__":
    main()
