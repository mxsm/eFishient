"""Bake the approved seated key, keeping red glass empty for the live clock.

Run with an output directory to write the stopped atlas and its neutral bloom
seed. The JSON on stdout supplies the timing and digit registration for build.cjs.
"""
import json
import math
from pathlib import Path
import sys

import numpy as np
from PIL import Image


SOURCE = Path(__file__).resolve().parents[2] / "assets/source/walklight-stopped.png"
STAGE = (220, 198)
FPS = 24
INTRO = 21
BREATH = 96
BREATH_LEVELS = 14
# The master has two planted soles at y=785. This camera matches the other pack cells.
SCALE = .19
FOOT = (234, 785)
ORIGIN = (110 - FOOT[0] * SCALE, 187 - FOOT[1] * SCALE)
LENS = [100, 67, 27, 17]
RED_CENTER = np.array([246., 195.])


def ease(value):
    t = np.clip(value, 0, 1)
    return t * t * (3 - 2 * t)


def keyed(time, keys):
    for (a, start), (b, end) in zip(keys, keys[1:]):
        if time < b:
            return start + (end - start) * ease((time - a) / (b - a))
    return keys[-1][1]


class Glass:
    """Expose both limbs of the painted check along the actual direction of the tube."""
    def __init__(self, master):
        self.master = master
        self.region = (150, 450, 338, 619)
        self.lit = np.asarray(master.crop(self.region)).astype(float)
        y, x = np.indices(self.lit.shape[:2])
        x, y = x + self.region[0], y + self.region[1]
        radial = np.hypot((x - 249) / 86, (y - 536) / 80)
        interior = ease((1.02 - radial) / .24)
        # The stock glass retains its bevel and reflection even before the filament warms.
        reflection = np.exp(-((x - 201 + .87 * (y - 479)) / 9) ** 2 - ((y - 479) / 14) ** 2)
        value = np.exp(-((x - 246) / 79) ** 2 - ((y - 552) / 78) ** 2)
        dark = np.stack([19 + 10 * value + 49 * reflection,
                         58 + 32 * value + 43 * reflection,
                         33 + 12 * value + 27 * reflection], axis=2)
        self.unlit = self.lit.copy()
        self.unlit[:, :, :3] += (dark - self.lit[:, :, :3]) * interior[..., None]
        # Project every glass pixel onto the nearest of the two drawn segments.
        path = [(211, 539), (241, 570), (294, 507)]
        segments = []
        start = 0.
        for (ax, ay), (bx, by) in zip(path, path[1:]):
            vx, vy = bx - ax, by - ay
            length = math.hypot(vx, vy)
            t = np.clip(((x - ax) * vx + (y - ay) * vy) / length**2, 0, 1)
            distance = np.hypot(x - ax - t * vx, y - ay - t * vy)
            segments.append((distance, start + t * length))
            start += length
        self.along = np.where(segments[0][0] <= segments[1][0], segments[0][1], segments[1][1]) / start

    def illuminate(self, progress):
        if progress >= 1:
            return self.master
        reveal = ease((progress * 1.14 - self.along) / .14)[..., None]
        patch = self.unlit + (self.lit - self.unlit) * reveal
        image = self.master.copy()
        image.paste(Image.fromarray(np.uint8(patch + .5)), self.region[:2])
        return image


def pose(x, y, time, breath):
    # Lead with the housing. Let the wrists land a fraction later while both soles
    # keep their own contact, then take a small, slower breath through the shoulders.
    drop = keyed(time, [(0, -40), (.10, -37), (.35, 13), (.53, 1), (.66, -3), (.82, 0)]) - 4.4 * breath
    tilt = keyed(time, [(0, -2.1), (.12, -1.9), (.37, 1.5), (.59, -.35), (.82, 0)])
    lean = math.sin(math.radians(tilt + .20 * breath))
    shell = ease((757 - y) / 134)
    dx = (-(y - 656) * lean + 1.4 * breath) * shell
    dy = (drop + (x - 234) * lean) * shell
    hands = np.exp(-((y - 612) / 44)**2) * (np.exp(-((x - 112) / 51)**2) + np.exp(-((x - 366) / 51)**2))
    dy += hands * keyed(time, [(0, -20), (.24, -16), (.43, 9), (.66, 0)])
    # The extended near heel comes down a little after the far one.
    boots = ease((y - 610) / 107)
    dy -= boots * (10 * (1 - ease(time / .30)) * ease((237 - x) / 57) +
                   17 * (1 - ease(time / .40)) * ease((x - 239) / 56))
    return dx, dy


def render(glass, time, breath):
    ink = glass.illuminate(ease((time - .27) / .47))
    margin = 50
    size = (ink.width + 2 * margin, ink.height + 2 * margin)
    xs = np.r_[0:size[0]:12, size[0]]
    ys = np.r_[0:size[1]:12, size[1]]
    x, y = np.meshgrid(xs, ys)
    x, y = x - margin, y - margin
    dx, dy = pose(x, y, time, breath)
    # Inverse-map the artwork to a regular grid. Pin the shoe plane throughout.
    points = np.stack([x - dx, y - dy], axis=-1)
    mesh = []
    for j in range(len(ys) - 1):
        for i in range(len(xs) - 1):
            uv = points[[j, j+1, j+1, j], [i, i, i+1, i+1]].ravel()
            mesh.append(((xs[i], ys[j], xs[i+1], ys[j+1]), tuple(uv)))
    warped = ink.transform(size, Image.Transform.MESH, mesh, Image.Resampling.BICUBIC)
    # Sample the high-resolution ink in a single antialiased reduction to the atlas.
    width, height = (round(d * SCALE) for d in size)
    stage = Image.new("RGBA", STAGE)
    stage.alpha_composite(warped.resize((width, height), Image.Resampling.LANCZOS),
                          tuple(round(v - margin * SCALE) for v in ORIGIN))
    dx, dy = pose(*RED_CENTER, time, breath)
    return stage, [round(float(dx) * SCALE), round(float(dy) * SCALE)]


def bake(output):
    glass = Glass(Image.open(SOURCE).convert("RGBA"))
    poses = [render(glass, tick / FPS, 0) for tick in range(INTRO)]
    poses += [render(glass, 1, level / BREATH_LEVELS) for level in range(BREATH_LEVELS + 1)]
    frames = list(range(INTRO))
    for tick in range(BREATH):
        phase = tick / BREATH
        # Inhale for two fifths of the cycle; exhalation is longer and softens to rest.
        amount = phase / .4 if phase < .4 else (1 - phase) / .6
        frames.append(INTRO + round(float(ease(amount)) * BREATH_LEVELS))
    columns = 6
    atlas = Image.new("RGBA", (STAGE[0] * columns, STAGE[1] * math.ceil(len(poses) / columns)))
    for i, (image, _) in enumerate(poses):
        atlas.paste(image, (STAGE[0] * (i % columns), STAGE[1] * (i // columns)))
    atlas.save(output / "stopped.png", optimize=True)
    poses[INTRO][0].save(output / "seated-bloom-source.png")
    return dict(name="stopped", atlas="stopped.png", frameSize=STAGE, columns=columns,
                frames=frames, fps=FPS,
                countdown=dict(lens=LENS, loopFrom=INTRO, offsets=[poses[i][1] for i in frames]))


if __name__ == "__main__":
    print(json.dumps(bake(Path(sys.argv[1]))))
