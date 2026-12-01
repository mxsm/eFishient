"""Check the actual shipped atlas against the storyboard and its timing."""

import json
import unittest
from pathlib import Path

import numpy as np
from PIL import Image


ASSETS = Path(__file__).resolve().parents[3] / "assets"
PACK = ASSETS / "packs/walklight"


class ForgeStoryboard(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        pack = json.loads((PACK / "pack.json").read_text(encoding="utf-8"))
        clip = pack["clips"][pack["slots"]["tool.local.attention"]]
        page = pack["pages"][clip["page"]]
        w, h = page["frameSize"]
        with Image.open(PACK / page["atlas"]) as image:
            cls.frames = []
            for index in clip["frames"]:
                x, y = (index % page["columns"])*w, (index // page["columns"])*h
                cls.frames.append(image.crop((x, y, x+w, y+h)).convert("RGBA"))
        cls.fps = clip["fps"]

    def test_four_painted_keys_are_in_the_pack(self):
        # These coordinates are staging registration relative to the ordinary forge.
        for tick, name in [(0, "raise"), (16, "windup"), (27, "strike"), (40, "rebound")]:
            with self.subTest(name=name), Image.open(ASSETS / f"source/forge-attention/{name}.png") as key:
                expected = Image.new("RGBA", (200, 180))
                expected.paste(key.resize((179, 161), Image.Resampling.LANCZOS), (4, 12))
                # Compare both mattes. Transparent RGB is immaterial on the desktop.
                for backdrop in ("#171719", "#efefec"):
                    bg = Image.new("RGBA", expected.size, backdrop)
                    a = np.asarray(Image.alpha_composite(bg, expected), dtype=int)
                    b = np.asarray(Image.alpha_composite(bg, self.frames[tick]), dtype=int)
                    self.assertLess(np.abs(a-b).mean(), .12)

    def test_every_exposure_has_both_gloves_and_only_contact_emits_sparks(self):
        self.assertEqual((len(self.frames), self.fps), (60, 36))
        lit = []
        for tick, frame in enumerate(self.frames):
            with self.subTest(tick=tick):
                r, g, b, alpha = np.asarray(frame, dtype=int).transpose(2, 0, 1)
                cream = (r > 155) & (g > 125) & (b > 78) & (r > 1.10*b) & (alpha > 190)
                self.assertGreater(cream[33:96, 22:57].sum(), 90)
                self.assertGreater(cream[83:126, 109:135].sum(), 30)
                hot = (r > 175) & (r > 1.14*g) & (g > 40) & (alpha > 55)
                if hot[101:131, 156:178].sum() >= 4:
                    lit.append(tick)
        self.assertEqual(lit[0], 27)
        self.assertGreaterEqual(lit[-1], 30)
        self.assertTrue(all(27 <= t < 35 for t in lit))


if __name__ == "__main__":
    unittest.main()
