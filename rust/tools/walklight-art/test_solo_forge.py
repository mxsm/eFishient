"""Check the solo hammer strike at the size used by the native Windows avatar."""

import json
import unittest
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFilter


PACK = Path(__file__).resolve().parents[3] / "assets" / "packs" / "walklight"
# Placement::new in native/surface.rs fits a 10:9 cell to a 183 px high stage.
DESKTOP_SIZE = (203, 183)


class SoloForgeStoryboard(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.pack = json.loads((PACK / "pack.json").read_text(encoding="utf-8"))
        cls.clip = cls.pack["clips"][cls.pack["slots"]["tool.local"]]
        cls.frames = cls.read_clip(cls.clip)

    @classmethod
    def read_clip(cls, clip):
        page = cls.pack["pages"][clip["page"]]
        width, height = page["frameSize"]
        columns = page["columns"]
        with Image.open(PACK / page["atlas"]) as atlas:
            if atlas.width != columns * width or atlas.height % height:
                raise ValueError(f"Incomplete cells in {page['atlas']}")
            frames = []
            for cell in clip["frames"]:
                row, col = divmod(cell, columns)
                if row < 0 or (row + 1) * height > atlas.height:
                    raise ValueError(f"Cell {cell} is outside {page['atlas']}")
                x, y = col * width, row * height
                frame = atlas.crop((x, y, x + width, y + height)).convert("RGBA")
                frames.append(frame.resize(DESKTOP_SIZE, Image.Resampling.LANCZOS))
        return frames

    def test_loop_and_prompt_share_the_sixty_frame_hammer_clock(self):
        combined = self.pack["clips"][self.pack["slots"]["tool.local.attention"]]
        for clip in (self.clip, combined):
            self.assertTrue(clip["loop"])
            self.assertEqual((len(clip["frames"]), clip["fps"]), (60, 36))

    def test_thin_brass_crown_survives_the_matte_and_desktop_resampling(self):
        # The top of the ring is narrower than the ink on the housing. A matte
        # grown from the housing can lose the arc but leave its two posts. These
        # are the five registered crown positions at the native desktop size.
        crowns = [(0, 69, 35), (17, 39, 42), (24, 81, 40), (27, 112, 49), (32, 66, 40)]
        for tick, x, y in crowns:
            with self.subTest(tick=tick):
                crown = self.frames[tick].crop((x - 7, y - 3, x + 8, y + 3))
                r, g, b, alpha = np.asarray(crown, dtype=int).transpose(2, 0, 1)
                brass = (r > 150) & (g > 82) & (r > 1.35 * b) & (alpha > 150)
                self.assertGreater(brass.sum(), 20, "The top arc of the hanging ring was erased")

    def test_housing_tips_toward_the_anvil_and_sinks_on_impact(self):
        poses = []
        for tick in (17, 27):
            r, g, b, alpha = np.asarray(self.frames[tick], dtype=int).transpose(2, 0, 1)
            green = (g > 100) & (g > 1.18 * r) & (g > 1.5 * b) & (alpha > 180)
            y, x = np.nonzero(green)
            self.assertGreater(len(x), 50, f"The green working lamp disappeared on F{tick}")
            green_x, green_y = x.mean(), y.mean()
            # Measure shell rotation between two lamps independently of translation.
            rows, cols = np.ogrid[:alpha.shape[0], :alpha.shape[1]]
            upper = (rows < green_y - 30) & (abs(cols - green_x) < 50)
            red = upper & (r > 1.7 * g) & (r > 1.35 * b) & (g < 100) & (alpha > 190)
            _, x = np.nonzero(red)
            self.assertGreater(len(x), 30, f"The unlit red lens disappeared on F{tick}")
            poses.append((x.mean() - green_x, green_y))
        lean, drop = np.subtract(poses[1], poses[0])
        self.assertGreater(lean, 10, "The housing must tip toward the workpiece")
        self.assertGreater(drop, 5, "The knees must lower the body on impact")

    def test_both_boot_soles_stay_planted_through_the_strike(self):
        # Measure the yellow enamel immediately above each sole. Shoe cuffs
        # can crease independently while their contact points stay put.
        samples = []
        for tick in (0, 17, 24, 27, 32, 59):
            r, g, b, alpha = np.asarray(self.frames[tick], dtype=int).transpose(2, 0, 1)
            gold = (r > 150) & (g > 70) & (g < .9 * r) & (g > 1.5 * b) & (alpha > 180)
            gold[:142] = False
            soles = []
            for column_range in (slice(23, 68), slice(69, 124)):
                y, x = np.nonzero(gold[:, column_range])
                self.assertGreater(len(y), 30, f"Missing yellow boot on F{tick}")
                soles.append((np.median(x[y >= y.max() - 3]), y.max()))
            samples.append(soles)
        excursion = np.ptp(samples, axis=0)
        self.assertTrue((excursion[:, 0] <= 4).all(), "A planted boot slides sideways")
        self.assertTrue((excursion[:, 1] <= 2).all(), "A sole lifts off the ground")

    def billet_top(self):
        # Locate the resting billet by its broad hot edge on the right of the stage.
        r, g, b, alpha = np.asarray(self.frames[0], dtype=int).transpose(2, 0, 1)
        height, width = alpha.shape
        hot = (r > 200) & (r - g > 25) & (g > 75) & (b < .6 * r) & (alpha > 190)
        hot[:, :int(.63 * width)] = False
        hot[:int(.52 * height), :] = False
        hot[int(.87 * height):, :] = False
        y = hot.sum(axis=1).argmax()
        xs = np.flatnonzero(hot[y])
        self.assertGreater(len(xs), 5, "The hot bar should be visible at desktop size")
        x = int(np.median(xs))
        # The broadest hot scanline may be several pixels below the top. Climb
        # past the antialiased rim before inspecting the space over the work.
        work = slice(x - 6, x + 6)
        free_rows = np.flatnonzero((alpha[:y, work] > 180).mean(axis=1) < .25)
        self.assertGreater(len(free_rows), 0)
        return x, free_rows[-1] + 1

    def test_hammer_closes_the_gap_at_f27_and_clears_it_on_rebound(self):
        x, top = self.billet_top()
        fill = []
        for tick in (24, 27, 32):
            alpha = np.asarray(self.frames[tick].getchannel("A"))
            fill.append((alpha[top-5:top-1, x-6:x+6] > 180).mean())
        self.assertGreater(fill[1], .35, "Hammer must occupy the space above the billet on F27")
        self.assertLess(fill[0], fill[1] / 2, "Hammer reached the billet before impact")
        self.assertLess(fill[2], fill[1] / 2, "Hammer must lift clear during the rebound")

    def steel_center(self, tick, billet_top):
        # Track the broad steel face above the billet. Eroding the mask removes
        # isolated rivets and shell highlights with similar paint.
        region = np.asarray(self.frames[tick], dtype=int)[:billet_top]
        r, g, b, alpha = region.transpose(2, 0, 1)
        steel = ((r > 75) & (r < 155) & (r - g > 12) & (r - g < 43)
                 & (g - b >= -4) & (g - b <= 15) & (alpha > 230))
        core = Image.fromarray(steel.astype("uint8") * 255).filter(ImageFilter.MinFilter(3))
        rows, cols = np.nonzero(core)
        self.assertGreater(len(rows), 30, f"Could not locate the steel head on F{tick}")
        return np.array([cols.mean(), rows.mean()])

    def test_load_changes_direction_without_freezing_the_whole_pose(self):
        # The wrist can hang briefly at the top. The shell should already be
        # moving if the hammer lingers there for three consecutive exposures.
        _, top = self.billet_top()
        steel, housing = [], []
        reversal = range(14, 22)
        for tick in reversal:
            steel.append(self.steel_center(tick, top))
            r, g, b, alpha = np.asarray(self.frames[tick], dtype=int)[:top-20].transpose(2, 0, 1)
            red = (r > 1.7*g) & (r > 1.35*b) & (g < 100) & (alpha > 190)
            y, x = np.nonzero(red)
            self.assertGreater(len(y), 30)
            housing.append([x.mean(), y.mean()])
        for end in range(2, len(steel)):
            window = slice(end-2, end+1)
            tool_travel = np.linalg.norm(np.ptp(steel[window], axis=0))
            body_travel = np.linalg.norm(np.ptp(housing[window], axis=0))
            self.assertTrue(tool_travel >= 2 or body_travel >= 1,
                            f"Both the housing and hammer freeze at F{reversal[end-2]}-F{reversal[end]}")

    def test_hammer_carries_speed_through_the_last_part_of_the_downswing(self):
        _, top = self.billet_top()
        heights = [self.steel_center(tick, top)[1] for tick in range(19, 28)]
        # The old cut at F24 abruptly lost over 80% of the hammer's speed
        # in midair. Allow variation in brushwork and in the exact swing arc.
        fall = np.diff(heights)
        peak = np.maximum.accumulate(fall)
        self.assertTrue(np.all(fall + 1.0 >= .30 * peak),
                        f"The hammer brakes before reaching the iron: {fall.round(1)}")

    def test_white_contact_line_lasts_one_exposure(self):
        x, top = self.billet_top()
        light = []
        for frame in self.frames:
            edge = frame.crop((x - 15, top - 3, x + 12, top + 6))
            r, g, b, alpha = np.asarray(edge, dtype=int).transpose(2, 0, 1)
            light.append(((r > 240) & (g > 225) & (b > 150) & (alpha > 180)).sum())
        other = light[:27] + light[28:]
        self.assertGreaterEqual(light[27] - max(other), 4, "Only F27 should flash white")

    def airborne_sparks(self, tick, origin):
        x, top = origin
        r, g, b, alpha = np.asarray(self.frames[tick], dtype=int).transpose(2, 0, 1)
        # Remove everything connected to the avatar or anvil: boots, glowing
        # iron and the wooden grip can all have the same colors as sparks.
        ink = Image.fromarray(np.uint8(alpha > 30) * 255).copy()
        green_y, green_x = np.nonzero((g > 100) & (g > 1.18*r) & (g > 1.5*b) & (alpha > 180))
        ImageDraw.floodfill(ink, (int(np.median(green_x)), int(np.median(green_y))), 0)
        ImageDraw.floodfill(ink, (x, top + 6), 0)
        bright = (r > 157) & (r-g > 7) & (g > 1.2*b) & (r-b > 65)
        rows, cols = np.ogrid[:alpha.shape[0], :alpha.shape[1]]
        around_anvil = (abs(cols-x) < 65) & (rows > top-64) & (rows < top+40)
        return (np.asarray(ink) > 0) & bright & around_anvil

    def test_hot_fragments_fan_left_up_and_right_after_impact(self):
        origin = self.billet_top()
        x, top = origin
        rows, cols = np.ogrid[:DESKTOP_SIZE[1], :DESKTOP_SIZE[0]]
        # Three distinct sectors exclude the contact flash itself.
        dx, rise = cols-x, top-rows
        left = (dx < -10) & (rise < -dx)
        up = (rise > 13) & (abs(dx) <= rise)
        right = (dx > 10) & (rise < dx)
        burst = [self.airborne_sparks(t, origin) for t in range(27, 37)]
        spread = [all(np.count_nonzero(ink & sector) >= 3 for sector in (left, up, right))
                  for ink in burst]
        self.assertGreaterEqual(sum(spread), 2, "Detached sparks should fan out in all three directions")
        self.assertGreater(max(ink.sum() for ink in burst), 55, "The spray disappeared at desktop size")

    def test_embers_follow_the_strike_and_fade_before_the_next_swing(self):
        origin = self.billet_top()
        for tick in (*range(27), *range(54, 60)):
            with self.subTest(tick=tick):
                self.assertLessEqual(self.airborne_sparks(tick, origin).sum(), 1,
                                     "Loose sparks should only follow a strike")
        after_rebound = [self.airborne_sparks(t, origin) for t in range(35, 46)]
        self.assertGreaterEqual(sum(ink.sum() >= 3 for ink in after_rebound), 3,
                                "Several rebound frames should show cooling embers")
        _, top = origin
        self.assertTrue(any(ink[top+7:].sum() >= 3 for ink in after_rebound),
                        "Heavy fragments should fall past the surface of the anvil")

    def test_last_exposure_can_continue_into_either_loop_or_settle(self):
        name = self.pack["playback"]["settles"]["tool.local"]
        settle_clip = self.pack["clips"][name]
        self.assertFalse(settle_clip["loop"])
        first_settle = self.read_clip(settle_clip)[0]
        for first in (self.frames[0], first_settle):
            # Compare how both alpha and paint look on light and dark desktops.
            for color in ("#171719", "#efefec"):
                bg = Image.new("RGBA", DESKTOP_SIZE, color)
                last = np.asarray(Image.alpha_composite(bg, self.frames[-1]), dtype=int)
                next_frame = np.asarray(Image.alpha_composite(bg, first), dtype=int)
                self.assertLess(np.abs(last[:, :, :3] - next_frame[:, :, :3]).mean(), 2.5)


if __name__ == "__main__":
    unittest.main()
