"""Export the README gallery from the shipped Walklight pack. Requires Pillow."""

import json
from pathlib import Path

from PIL import Image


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

    # One palette for every frame keeps the enamel and signal colors stable.
    samples = Image.new("RGB", (60, 54 * count))
    for i, frame in enumerate(frames):
        samples.paste(frame.resize((60, 54), Image.Resampling.BOX), (0, i * 54))
    palette = samples.quantize(colors=256)
    frames = [frame.quantize(palette=palette, dither=Image.Dither.NONE) for frame in frames]
    frames[0].save(path, save_all=True, append_images=frames[1:], duration=durations, loop=0)


def main():
    pack = json.loads((PACK / "pack.json").read_text(encoding="utf-8"))
    OUTPUT.mkdir(parents=True, exist_ok=True)
    for name, clip in pack["clips"].items():
        if name == "local_tool_attention":
            # The existing storyboard GIF already shows the full hammer cycle.
            continue
        page = pack["pages"][clip["page"]]
        with Image.open(PACK / page["atlas"]) as atlas:
            if name in STILLS:
                cell = clip["frames"][STILLS[name]]
                render_frame(atlas, page, cell).save(OUTPUT / f"{name}.png", optimize=True)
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
