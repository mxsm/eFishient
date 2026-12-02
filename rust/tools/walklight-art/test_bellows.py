"""Pixel regressions for the installed 60 Hz bellows, including the loop seam."""
import hashlib
import json
from pathlib import Path
import unittest

import numpy as np
from PIL import Image


PACK = Path(__file__).resolve().parents[3] / "assets/packs/walklight"
HEARTH_LEFT = 177
COAL_TOP = 103
NEIGHBORS = [(dx, dy) for dx in (-1, 0, 1) for dy in (-1, 0, 1) if dx or dy]


def connected_pixels(mask):
    y, x = np.nonzero(mask)
    unvisited = set(zip(x.tolist(), y.tolist()))
    while unvisited:
        island = [unvisited.pop()]
        for x, y in island:
            for dx, dy in NEIGHBORS:
                point = (x + dx, y + dy)
                if point in unvisited:
                    unvisited.remove(point)
                    island.append(point)
        yield np.array(island).T


def fire_components(frame):
    # Coordinates are in shipped desktop pixels. A lit island touching the
    # charcoal can be a separate flame root. Include all such roots together.
    rgba = frame[:109, HEARTH_LEFT:255].astype(np.int32)
    r, g, b, a = rgba.transpose(2, 0, 1)
    mask = (r > 150) & (g > 40) & (r - b > 45) & (a > 85)
    root = np.zeros_like(mask)
    for x, y in connected_pixels(mask):
        if y.max() >= COAL_TOP - 2:
            root[y, x] = True
    return rgba, root


def visible_sparks(rgba, root):
    # Use actual composited color so a translucent hot edge can count on its
    # own merit even when it is too faint to belong to the main flame mask.
    visible = np.ones_like(root)
    for background in ((28, 32, 38), (235, 237, 240)):
        delta = (rgba[:, :, :3] - background) * rgba[:, :, 3:] / 255.
        rgb = delta + background
        visible &= (np.abs(delta).max(axis=2) >= 50) & (rgb[:, :, 0] - rgb[:, :, 2] >= 30)
    sparks = []
    for x, y in connected_pixels(visible):
        # A two-pixel clear-air gap avoids counting the tip of an antialiased
        # tongue. The hot chip itself must span multiple visible desktop pixels.
        if len(x) < 2 or y.max() >= COAL_TOP - 2 or max(np.ptp(x), np.ptp(y)) > 14:
            continue
        if any(root[max(0, py - 2):py + 3, max(0, px - 2):px + 3].any()
               for px, py in zip(x, y)):
            continue
        sparks.append((complex(x.mean(), y.mean()), len(x)))
    return sparks


def rising_tracks(frames):
    # Link nearby islands one-to-one. A stationary fleck or a particle that
    # flashes for one frame cannot demonstrate motion away from the forge.
    active, finished = [], []
    for tick, sparks in enumerate(frames):
        pairs = sorted((abs(track[-1][1] - center), i, j)
                       for i, track in enumerate(active) for j, (center, _) in enumerate(sparks))
        matched, used = set(), set()
        continued = []
        for distance, i, j in pairs:
            if distance > 4. or i in matched or j in used:
                continue
            active[i].append((tick, *sparks[j]))
            matched.add(i)
            used.add(j)
            continued.append(active[i])
        finished.extend(track for i, track in enumerate(active) if i not in matched)
        active = continued + [[(tick, *spark)] for j, spark in enumerate(sparks) if j not in used]
    return [track for track in finished + active
            if len(track) >= 6 and track[0][1].imag - min(pos.imag for _, pos, _ in track) >= 3.]


def split_height(root):
    # Measure the highest scanline containing two readable tongues with a
    # clear gap. Normalizing by the tip height removes uniform pulse scaling.
    base = COAL_TOP
    top = int(np.flatnonzero(root[:base].any(axis=1))[0])
    for y in range(top, base):
        edges = np.flatnonzero(np.diff(np.r_[False, root[y], False]))
        runs = [(l, r) for l, r in zip(edges[::2], edges[1::2]) if r - l >= 2]
        if any(right[0] - left[1] >= 2 for left, right in zip(runs, runs[1:])):
            return (base - y) / (base - top)
    return 0.


class BellowsArtwork(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        manifest = json.loads((PACK / "pack.json").read_text(encoding="utf-8"))
        cls.clip = manifest["clips"]["bellows_tool"]
        page = manifest["pages"][cls.clip["page"]]
        width, height = page["frameSize"]
        with Image.open(PACK / page["atlas"]) as atlas:
            cls.frames = []
            for cell in cls.clip["frames"]:
                row, col = divmod(cell, page["columns"])
                x, y = col * width, row * height
                cls.frames.append(np.array(atlas.crop((x, y, x + width, y + height))))
        cls.fire = [fire_components(frame) for frame in cls.frames]

    def test_each_sixtieth_is_drawn_and_the_last_exposure_continues_into_the_first(self):
        self.assertTrue(self.clip["loop"])
        self.assertEqual((self.clip["fps"], len(self.frames)), (60, 132))
        self.assertEqual(len({hashlib.sha256(f.tobytes()).digest() for f in self.frames}), 132)
        # Compare visible ink, independent of hidden RGB in transparent pixels.
        layers = [(f[:, :, :3].astype(np.int32) * f[:, :, 3:] // 255) for f in self.frames]
        changes = np.array([np.abs(frame - layers[i-1]).mean() for i, frame in enumerate(layers)])
        self.assertGreater(changes[0], 0.)
        self.assertLess(changes[0], np.quantile(changes[1:], .96) * 1.2)

    def test_grip_travels_through_a_fixed_axis_while_both_soles_and_box_stay_planted(self):
        grips = []
        neutral = self.frames[0]
        for frame in self.frames:
            # Dark rubber under both ochre boots and the front of the wood box.
            np.testing.assert_array_equal(frame[149:159, 5:83], neutral[149:159, 5:83])
            np.testing.assert_array_equal(frame[106:145, 109:163], neutral[106:145, 109:163])
            # The exposed steel runs into the same sleeve at every travel position.
            self.assertTrue((frame[120, 85:99, 3] > 175).all())
            colors = frame[103:138, 13:94].astype(int)
            r, g, b, a = colors.transpose(2, 0, 1)
            cream = (r > 175) & (g > 147) & (b > 98) & (r > g + 8) & (g > b + 12) & (a > 180)
            _, x = np.nonzero(cream)
            self.assertGreater(len(x), 25)
            grips.append(x.mean())
        self.assertGreater(max(grips) - min(grips), 18.)
        self.assertLess(grips[59], grips[22] - 6.)  # Elbows drawn back.
        self.assertGreater(grips[116], grips[90] + 6.)  # Grip nearest the box.

    def test_fire_responds_to_both_strokes_after_peak_speed_and_coals_stay_hot(self):
        heights = []
        for frame, (_, root) in zip(self.frames, self.fire):
            r, g, b, a = frame[:, 180:248].astype(int).transpose(2, 0, 1)
            flame = (r > 165) & (g > 50) & (r > b + 65) & (a > 100)
            y = np.flatnonzero(root[:104].sum(axis=1) >= 3)
            self.assertGreater(len(y), 0)
            heights.append(103 - y.min())
            self.assertGreater(flame[103:110].sum(), 65)
        draw_peak = int(np.argmax(heights[10:49])) + 10
        drive_peak = int(np.argmax(heights[75:108])) + 75
        self.assertGreater(draw_peak, 21)  # Maximum outward speed is at frame 21.5.
        self.assertGreater(drive_peak, 87)  # Maximum inward speed is at frame 87.5.
        self.assertGreater(heights[drive_peak], heights[draw_peak] + 3)
        for reversal in (64, 122):
            self.assertLess(heights[reversal], heights[drive_peak] * .62)

    def test_separate_tongues_change_shape_through_the_air_pulses(self):
        heights = [split_height(root) for _, root in self.fire]
        # Compare well-lit frames, away from reversals where even a one-pixel
        # tip can account for a large fraction of the small resting flame.
        active = heights[11:47] + heights[80:110]
        self.assertGreater(np.median(active), .25, "the active flame lacks a visible cleft")
        change = np.percentile(active, 90) - np.percentile(active, 10)
        self.assertGreater(change, .16, "the two flame tongues scale together")

    def test_detached_sparks_are_visible_in_flight_and_stronger_on_the_push(self):
        tracks = rising_tracks([visible_sparks(*fire) for fire in self.fire])
        self.assertTrue(tracks, "no detached spark visibly rises against both desktop backgrounds")
        ink = np.zeros(len(self.frames))
        for track in tracks:
            for tick, _, area in track:
                ink[tick] += area
        # Average over each direction, including the brief lag after reversal.
        self.assertGreater(ink[67:126].mean(), ink[1:60].mean(),
                           "the stronger forward stroke should lift more visible ember material")

    def test_the_coals_flare_before_the_flame_root_and_tip_on_both_strokes(self):
        def trace(x0, x1, y0, y1, channel, rooted_only=False):
            values = []
            for frame, (_, rooted) in zip(self.frames, self.fire):
                area = frame[y0:y1, x0:x1].astype(np.int32)
                light = area[:, :, channel] * area[:, :, 3]
                if rooted_only:
                    light = light[rooted[y0:y1, x0-HEARTH_LEFT:x1-HEARTH_LEFT]]
                values.append(light.sum())
            return np.asarray(values)

        # Measure the painted orange charge, the broad foot of the flame just
        # above it and the luminous area of the independently curling upper tips.
        coal = trace(197, 231, 106, 110, 1)
        root = trace(193, 231, 98, 103, 1)
        tip = trace(183, 244, 60, 87, 0, rooted_only=True)
        for start, stop in ((10, 47), (78, 108)):
            peaks = [int(np.argmax(light[start:stop])) for light in (coal, root, tip)]
            self.assertLess(peaks[0], peaks[1])
            self.assertLess(peaks[1], peaks[2])
