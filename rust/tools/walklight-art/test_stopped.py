"""Check the authored ink and registration underneath the live countdown."""
import json
from pathlib import Path
import unittest

import numpy as np
from PIL import Image


PACK = Path(__file__).resolve().parents[3] / "assets/packs/walklight"


class SeatedArtwork(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        pack = json.loads((PACK / "pack.json").read_text(encoding="utf-8"))
        clip = pack["clips"][pack["slots"]["stopped"]]
        page = pack["pages"][clip["page"]]
        cls.clock = clip["countdown"]
        w, h = page["frameSize"]
        cls.poses = []
        with Image.open(PACK / page["atlas"]) as image:
            for cell in clip["frames"]:
                row, col = divmod(cell, page["columns"])
                cls.poses.append(np.asarray(image.crop((col*w, row*h, (col+1)*w, (row+1)*h))))

    def test_red_lens_has_clear_glass_behind_every_digit(self):
        left, top, width, height = self.clock["lens"]
        for i, (pose, (dx, dy)) in enumerate(zip(self.poses, self.clock["offsets"], strict=True)):
            x, y = left + dx, top + dy
            r, g, b, a = pose[y:y+height, x:x+width].astype(int).transpose(2, 0, 1)
            self.assertTrue(((r > 1.5*g) & (r > 1.6*b) & (a > 230)).all(), f"lens at {i}")

    def test_the_check_traces_from_left_to_right_and_stays_lit_while_breathing(self):
        bounds = []
        for pose in self.poses:
            r, g, b, a = pose[113:154].astype(int).transpose(2, 0, 1)
            _, xs = np.nonzero((g > 210) & (g > r+3) & (r > 165) & (b > 135) & (a > 190))
            bounds.append(xs.max() if len(xs) else None)
        idle = self.clock["loopFrom"]
        self.assertIsNone(bounds[0], "check should light after touchdown")
        stroke = [x for x in bounds[:idle] if x is not None]
        self.assertGreater(len(stroke), 4)
        self.assertGreater(stroke[-1] - stroke[0], 12)
        self.assertTrue(all(x is not None and x >= stroke[-1] - 2 for x in bounds[idle:]))
        # The shell rises on the inhale but the planted boot soles stay still.
        neutral = self.poses[idle]
        self.assertTrue(any(not np.array_equal(pose[:90], neutral[:90]) for pose in self.poses[idle:]))
        soles = neutral[180:, :, 3] > 100
        self.assertTrue(all(np.array_equal(pose[180:, :, 3] > 100, soles) for pose in self.poses[idle:]))
        np.testing.assert_array_equal(self.poses[-1], neutral)
