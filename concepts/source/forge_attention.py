"""Bake Walklight's four painted forge-and-attention keys into the Rust pack."""

import argparse
import json
import math
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFilter


ASSETS = Path(__file__).resolve().parents[2] / "assets"
BOARD = ASSETS / "design/walklight-forge-and-attention-reference.png"
KEYS = ASSETS / "source/forge-attention"
NAMES = ("raise", "windup", "strike", "rebound")
SIZE = (320, 288)
STAGE = (200, 180)
CLIP = "local_tool_attention"
FPS = 36
TICKS = 60
# Hold slow drawings on twos, exposing every drawing on the way into the impact.
# Six rows of six full-colour cells fit the pack's decoded texture budget.
EXPOSURES = (0, 2, 4, 6, 8, 10, 12, 14, 16, 18, 20, 21, 22, 23, 24, 25, 26, 27,
             28, 29, 30, 32, 34, 36, 38, 40, 42, 44, 46, 48, 50, 52, 54, 56, 58, 59)


def polygon(points):
    mask = Image.new("1", SIZE)
    ImageDraw.Draw(mask).polygon(points, fill=1)
    return np.asarray(mask)


# Boundaries only separate overlapping pieces of the actual drawing. All visible
# colours, contours and gesture marks come from the registered storyboard panels.
CURL = [(35,86),(86,87),(92,105),(92,121),(95,120),(102,123),(106,129),
        (106,139),(99,146),(88,152),(67,155),(37,148)]
OPEN = [(32,38),(81,38),(82,53),(88,52),(93,55),(91,65),(85,75),(84,78),
        (91,77),(91,85),(83,94),(85,101),(92,113),(98,119),(103,119),
        (107,125),(107,137),(101,144),(90,145),(69,125),(31,86)]
SHOULDER = [(179,140),(177,151),(183,154),(188,159),(189,166),(187,173),
            (182,179),(179,182)]
TOOL_EDGES = (
    [(185,200),(229,202),(230,212),(235,216),(251,220),(258,218),(272,176),(265,140)],
    [(185,187),(259,182),(259,119),(239,94),(200,103)],
    [(181,200),(224,201),(224,213),(228,216),(242,220),(251,218),(263,175),(258,142)],
    [(183,189),(262,185),(262,111),(231,107),(214,127)],
)
WAVE = [(8,77),(43,77),(40,90),(30,119),(8,119)]
PALM_RAYS = [(25,17),(60,17),(60,44),(43,48),(24,45)]
SWING = [(241,85),(264,83),(279,104),(276,134),(259,131),(255,116),(250,106),(242,101)]
BOUNCE = [(251,108),(266,107),(281,126),(282,153),(261,153),(256,133),(250,122)]
BURST = [(194,193),(242,182),(284,159),(309,158),(309,224),(278,224),
         (275,214),(259,212),(240,217),(221,212),(219,221),(196,221)]

# Shoulder, elbow, cuff, palm, little/ring/middle/index fingertips and thumb.
# The two open-hand drawings differ: the windup has straighter fingers.
LEFT_JOINTS = [
    [(98,132),(82,144),(68,139),(65,124),(46,112),(53,104),(63,97),(73,96),(84,112)],
    [(99,132),(83,115),(73,91),(71,74),(46,66),(51,56),(61,51),(74,50),(88,62)],
    [(97,132),(80,111),(69,86),(66,70),(43,65),(48,55),(59,49),(72,49),(85,59)],
    [(97,132),(80,111),(69,86),(66,70),(42,65),(48,55),(59,49),(72,49),(85,59)],
]
# The hammer handle runs from the grip to the head. Local landmarks around it
# rotate as one rigid object while the cuff and elbow articulate independently.
RIGHT_JOINTS = [
    [(181,150),(196,155),(210,167),(212,181),(249,195)],
    [(181,150),(193,154),(201,153),(205,157),(231,123)],
    [(180,150),(191,155),(203,167),(204,181),(242,196)],
    [(180,150),(193,156),(201,157),(205,164),(237,143)],
]


def masks(index):
    left = polygon(CURL if index == 0 else OPEN)
    tool = polygon(SHOULDER + TOOL_EDGES[index])
    effects = [polygon(p) for p in ((WAVE,), (PALM_RAYS, SWING), (BURST,), (BOUNCE,))[index]]
    if index == 2:
        effects[0] = effects[0] & ~tool
    return left, tool, effects


def extract_keys():
    """Register by the boot soles and lift the ink and additive light off the board."""
    KEYS.mkdir(parents=True, exist_ok=True)
    with Image.open(BOARD) as board:
        for i, (name, x) in enumerate(zip(NAMES, (38, 412, 787, 1166))):
            rgb = np.asarray(board.convert("RGB").crop((x, 652, x+SIZE[0], 652+SIZE[1])),
                             dtype=np.float32)
            backdrop = np.median(rgb[:, :8], axis=1, keepdims=True)
            bright = rgb.max(axis=2)
            chroma = bright - rgb.min(axis=2)
            solid = Image.fromarray(np.uint8((chroma > 12) | (bright > 44)) * 255)
            # Keep the outer ink as well as the dark outlines and eyes inside it.
            solid = solid.filter(ImageFilter.MaxFilter(5)).filter(ImageFilter.MinFilter(5))
            outside = solid.copy()
            for seed in ((0, 0), (127, 27), (128, 239)):
                if outside.getpixel(seed) == 0:
                    ImageDraw.floodfill(outside, seed, 128)
            ink = Image.fromarray(np.uint8(np.asarray(outside) != 128) * 255)
            alpha = np.array(ink.filter(ImageFilter.MaxFilter(3)).filter(ImageFilter.GaussianBlur(.45))) / 255
            _, tool, marks = masks(i)
            accents = np.logical_or.reduce(marks)
            # The workpiece casts orange light on the dark background. Its top
            # edge is hard, but the air immediately above it must stay translucent
            # on a light desktop as well. The contacting metal remains opaque.
            yy, xx = np.indices((SIZE[1], SIZE[0]))
            bar_x = (221, 274) if i == 2 else (224, 276)
            l, r = bar_x
            top = np.interp(xx, [190, 201, l-2, l, l+11, r-10, r, r+1, 295, 306],
                            [229, 225, 222, 216, 214, 214, 216, 222, 224, 228])
            glow = (xx >= 193) & (xx <= 307) & (yy >= 194) & (yy < top) & ~tool
            accents = accents | glow
            # A bright line carries fractional coverage. Retain the soft halo on
            # sparks and remove the dark paper between the two whip marks.
            light = np.clip((rgb[:, :, 0] - backdrop[:, :, 0] - 3) / (244 - backdrop[:, :, 0]), 0, 1)
            alpha[accents] = light[accents]
            color = np.clip(backdrop + (rgb-backdrop) / np.maximum(alpha[:, :, None], .005), 0, 255)
            rgba = np.dstack((color, 255*alpha)).round().astype(np.uint8)
            rgba[rgba[:, :, 3] == 0] = 0
            Image.fromarray(rgba).save(KEYS / (name + ".png"), optimize=True)


def complex_points(xy):
    return np.array([complex(x, y) for x, y in xy], dtype=np.complex64)


def hammer_points(grip, head):
    axis = head - grip
    unit = axis / abs(axis)
    return [grip, grip+unit*8j, grip-unit*9, head, head+unit*16j, head-unit*16j, head+unit*7]


def tool_joints(start, end, u):
    a, b = complex_points(RIGHT_JOINTS[start]), complex_points(RIGHT_JOINTS[end])
    joints = (1-u)*a + u*b
    first, last = a[-1]-a[-2], b[-1]-b[-2]
    angle = np.angle(first) + u*np.angle(last/first)
    head = joints[-2] + ((1-u)*abs(first) + u*abs(last))*np.exp(1j*angle)
    return np.array([*joints[:3], *hammer_points(joints[-2], head)], dtype=np.complex64)


def warp(layer, box, src, dst):
    """Inverse local rigid fit of the painted limb around its anatomical landmarks."""
    x0, y0, x1, y1 = box
    y, x = np.mgrid[y0:y1, x0:x1].astype(np.float32)
    grid = x + 1j*y
    # Weighted 2D Procrustes in complex coordinates. One inverse sample prevents
    # detached fingers and doubled hammer edges even on the fastest downswing.
    w = 1 / (abs(grid[:, :, None]-dst)**2 + .2)**1.6
    w /= w.sum(axis=2, keepdims=True)
    p = (w * dst).sum(axis=2)
    q = (w * src).sum(axis=2)
    turn = (w * ((src-q[:, :, None]) * (dst-p[:, :, None]).conj())).sum(axis=2)
    uv = q + (grid-p)*turn / np.maximum(abs(turn), 1e-8)
    return sample(layer, uv.real, uv.imag)


def sample(layer, x, y):
    x = np.clip(x, 0, SIZE[0]-1.001)
    y = np.clip(y, 0, SIZE[1]-1.001)
    ix, iy = x.astype(int), y.astype(int)
    dx, dy = (x-ix)[:, :, None], (y-iy)[:, :, None]
    return ((1-dy)*((1-dx)*layer[iy, ix] + dx*layer[iy, ix+1]) +
            dy*((1-dx)*layer[iy+1, ix] + dx*layer[iy+1, ix+1]))


def over(dst, src):
    dst[:] = src + dst*(1-src[:, :, 3:4])


def attached(pixels, region, seed):
    """Drop any isolated fleck of ink on the far side of an occluding lens."""
    ink = Image.fromarray(np.uint8(region & (pixels[:, :, 3] > .12))*255).copy()
    if ink.getpixel(seed) != 255:
        raise ValueError(f"Limb registration misses the painted hand at {seed}")
    ImageDraw.floodfill(ink, seed, 128)
    component = Image.fromarray(np.uint8(np.asarray(ink) == 128)*255)
    return region & (np.asarray(component.filter(ImageFilter.MaxFilter(3))) != 0)


class Drawing:
    def __init__(self, index):
        with Image.open(KEYS / (NAMES[index] + ".png")) as image:
            if image.size != SIZE or image.mode != "RGBA":
                raise ValueError(f"Invalid registered key: {NAMES[index]}")
            pixels = np.asarray(image, dtype=np.float32)/255
        pixels[:, :, :3] *= pixels[:, :, 3:4]
        palm, tool, accents = masks(index)
        yy, xx = np.indices(palm.shape)
        # The thumb touches the navy hood in the original. Follow the actual
        # cream ink there, so the waving glove never carries a chip of the hood.
        r, g, b = pixels[:, :, 0], pixels[:, :, 1], pixels[:, :, 2]
        glove = Image.fromarray(np.uint8((r > .4) & (g > .27) & (r > 1.18*b))*255)
        glove_ink = np.asarray(glove.filter(ImageFilter.MaxFilter(5))) != 0
        cuff = (141, 94, 89, 89)[index] - .38*(xx-(69 if index < 2 else 66))
        palm = palm & ((yy >= cuff) | glove_ink)
        occupied = np.logical_or.reduce(accents)
        palm = attached(pixels, palm & ~occupied, LEFT_JOINTS[index][3])
        tool = attached(pixels, tool & ~occupied, RIGHT_JOINTS[index][3])
        self.accents = [pixels*m[:, :, None] for m in accents]
        self.left = pixels*palm[:, :, None]
        self.right = pixels*tool[:, :, None]
        self.base = pixels*(~(palm | tool | occupied))[:, :, None]
        # Reconstruct only the narrow strip of shell covered by the arm sockets.
        # The adjacent blue plate is visible in every key. This keeps the case
        # solid when a moving sleeve exposes the formerly occluded pixels.
        left_edge = np.interp(yy, [52, 61, 69, 83, 98, 113, 126, 139, 153, 163],
                              [87, 82, 82, 85, 89, 91, 92, 91, 88, 87])
        socket = (yy >= 52) & (yy <= 157) & (xx >= left_edge) & (xx < 109) & palm
        self.base[socket] = pixels[yy[socket], xx[socket]+12]
        self.base[(yy >= 91) & (yy < 154) & (xx < left_edge-1)] = 0
        right_edge = np.interp(yy, [139, 148, 152, 156, 162, 167, 174, 182],
                               [180, 180, 182, 187, 190, 190, 186, 180])
        socket = (yy >= 139) & (yy <= 182) & (xx > 173) & (xx <= right_edge) & tool
        self.base[socket] = pixels[yy[socket], xx[socket]-9]
        self.base[(yy >= 92) & (yy <= 193) & (xx > 191)] = 0
        self.original = pixels


def smooth(x):
    x = max(0, min(1, x))
    return x*x*(3-2*x)


def pose_at(t):
    if t < 16:
        return 0, 1, smooth(t/16)
    if t < 19:
        return 1, 1, 0
    if t < 27:
        return 1, 2, ((t-19)/8)**1.85
    if t < 40:
        return 2, 3, 1-(1-(t-27)/13)**2
    return 3, 0, smooth((t-40)/20)


def render(keys, t):
    a, b, u = pose_at(t)
    first, last = keys[a], keys[b]
    if t in (0, 16, 18, 27, 40):
        return first.original if u == 0 else last.original
    result = first.base*(1-u) + last.base*u
    # The hot bar lights up at contact, then cools while the hammer rises.
    iron = np.s_[213:, 193:]
    heat = max(0, 1-(t-27)/8)**2 if 27 <= t < 35 else 0
    result[iron] = keys[1].base[iron]*(1-heat) + keys[2].base[iron]*heat
    for is_tool, box in ((False, (25, 34, 111, 159)), (True, (174, 92, 273, 224))):
        x0, y0, x1, y1 = box
        if is_tool:
            # The first drawing has a cool striking face at the same angle as
            # the impact key. The orange reflection appears on contact.
            paint_b = 0 if b == 2 and t < 27 else b
            src_a, src_b = tool_joints(a, a, 0), tool_joints(paint_b, paint_b, 0)
            target = tool_joints(a, b, u)
            part_a, part_b = first.right, keys[paint_b].right
        else:
            src_a, src_b = complex_points(LEFT_JOINTS[a]), complex_points(LEFT_JOINTS[b])
            target = src_a*(1-u) + src_b*u
            part_a, part_b = first.left, last.left
        # Keep a single inked hand as the fingers open or roll around the grip.
        # Blend the two pencil drawings briefly once their joints have converged.
        mix = smooth((u-.40)/.13)
        if mix == 0:
            patch = warp(part_a, box, src_a, target)
        elif mix == 1:
            patch = warp(part_b, box, src_b, target)
        else:
            patch = (1-mix)*warp(part_a, box, src_a, target) + mix*warp(part_b, box, src_b, target)
        over(result[y0:y1, x0:x1], patch)

    # The rays, sweep marks and spark fan each use their own time window.
    # The burst never anticipates contact. Its painted streaks fly outwards.
    wave = 1-smooth(t/9) if t < 9 else smooth((t-52)/8)
    windup = smooth((t-8)/8)*(1-smooth((t-19)/5))
    rebound = smooth((t-31)/9)*(1-smooth((t-42)/9))
    for opacity, accent in ((wave, keys[0].accents[0]), (windup, keys[1].accents[0]),
                            (windup, keys[1].accents[1]), (rebound, keys[3].accents[0])):
        if opacity > 0:
            over(result, accent*opacity)
    if 27 <= t < 35:
        age = (t-27)/8
        y, x = np.mgrid[145:224, 193:319]
        scale = 1 + .18*age
        burst = sample(keys[2].accents[0], 241+(x-241)/scale, 216+(y-216)/scale)
        over(result[145:224, 193:319], burst*(1-age)**1.55)
    return result


def desktop_cell(pixels):
    alpha = pixels[:, :, 3:4]
    rgb = pixels[:, :, :3] / np.maximum(alpha, 1e-7)
    image = Image.fromarray(np.uint8(np.clip(np.dstack((rgb, alpha))*255+.5, 0, 255)))
    # Match the ordinary forge's boot baseline and anvil position in the 10:9 viewport.
    cell = Image.new("RGBA", STAGE)
    cell.paste(image.resize((179, 161), Image.Resampling.LANCZOS), (4, 12))
    return cell


def bake(directory, preview=None):
    keys = [Drawing(i) for i in range(len(NAMES))]
    columns = 6
    atlas = Image.new("RGBA", (columns*STAGE[0], math.ceil(len(EXPOSURES)/columns)*STAGE[1]))
    cells = [desktop_cell(render(keys, t)) for t in EXPOSURES]
    for i, cell in enumerate(cells):
        atlas.paste(cell, (i%columns*STAGE[0], i//columns*STAGE[1]))
    atlas.save(directory / (CLIP + ".png"), optimize=True)
    frames = (np.searchsorted(EXPOSURES, range(TICKS), side="right")-1).tolist()
    if preview:
        previews = []
        for cell in cells:
            bg = Image.new("RGB", STAGE, (23, 23, 25))
            bg.paste(cell, mask=cell.getchannel("A"))
            previews.append(bg.resize((320, 288), Image.Resampling.LANCZOS))
        ticks = (*EXPOSURES, TICKS)
        durations = [10*(round(b*100/FPS)-round(a*100/FPS)) for a, b in zip(ticks, ticks[1:])]
        previews[0].save(preview, save_all=True, append_images=previews[1:],
                         duration=durations, loop=0, disposal=1)
    return dict(name=CLIP, atlas=CLIP+".png", frameSize=STAGE, columns=columns, frames=frames)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path, help="output directory for the runtime atlas")
    parser.add_argument("--extract-keys", action="store_true", help="rebuild the four source PNGs from the board")
    parser.add_argument("--preview", type=Path, help="write an animated GIF from the runtime cells")
    args = parser.parse_args()
    if args.extract_keys:
        extract_keys()
    print(json.dumps(bake(args.directory, args.preview)))
