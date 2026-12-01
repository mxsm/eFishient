"""Visual timing and silhouette checks on the cells the desktop actually plays."""

import json
from pathlib import Path
import sys
import unittest
from unittest.mock import patch

import numpy as np
from PIL import Image, ImageDraw


ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "concepts/source"))
import dual_revolvers as painting


# The painter's keyframes are in 24 Hz ticks. The atlas samples each half tick.
SPIN_FRAMES = range(36, 103)
DESKTOP_SIZE = (203, 183)


def on_desktop(frame):
    matte = Image.new("RGBA", frame.size, "#777981")
    return np.asarray(Image.alpha_composite(matte, frame), dtype=np.int16)[:, :, :3]


def spin_masks(rig, side, part):
    # Render the real rig, including its upper-body transform and final camera.
    # Separating the paint keeps a passing barrel from looking like a moving cuff.
    sleeve, glove, gun = rig.sleeve, rig.shaped_glove, painting.paint_revolver
    blank_glove = Image.new("RGBA", rig.rest_hands[0].size)

    def draw_sleeve(canvas, center, style, grip, angle, which):
        if part == "sleeve" and which == side:
            sleeve(canvas, center, style, grip, angle, which)

    def draw_glove(which, style, step):
        return glove(which, style, step) if part == "glove" and which == side else blank_glove

    def draw_gun(canvas, pivot, direction, angle, *args, **kwargs):
        if part == "revolver" and direction == painting.DIRECTIONS[side]:
            gun(canvas, pivot, direction, angle, *args, **kwargs)

    with (patch.object(rig, "face", return_value=Image.new("RGBA", rig.head.size)),
          patch.object(rig, "sleeve", draw_sleeve), patch.object(rig, "shaped_glove", draw_glove),
          patch.object(painting, "smear", lambda *args: None),
          patch.object(painting, "paint_revolver", draw_gun)):
        masks = []
        for index in SPIN_FRAMES:
            frame = painting.draw_cell(rig, index / 2, None)
            alpha = frame.getchannel("A").resize(DESKTOP_SIZE, Image.Resampling.BILINEAR)
            masks.append(np.asarray(alpha) >= 128)
        return np.stack(masks)


class DualRevolvers(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        directory = ROOT / "assets/packs/walklight"
        manifest = json.loads((directory / "pack.json").read_text(encoding="utf-8"))
        clip = manifest["clips"]["think_dual_revolvers"]
        page = manifest["pages"][clip["page"]]
        w, h = page["frameSize"]
        cls.frames = []
        with Image.open(directory / page["atlas"]) as atlas:
            for cell in clip["frames"]:
                row, col = divmod(cell, page["columns"])
                cls.frames.append(atlas.crop((col*w, row*h, (col+1)*w, (row+1)*h)).convert("RGBA"))
        cls.fps = clip["fps"]
        with Image.open(painting.SOURCE / "walklight-alert.png") as sheet:
            cls.rig = painting.ThoughtRig(sheet, pad=(235, 44))
        cls.emissions = painting.smoke_emissions()

    def muzzle_in_cell(self, tick, side):
        # The camera registers every cell at the same boot. The world mark
        # already includes the tilt and drop of the recoiling housing.
        scale = np.rint(np.asarray(self.rig.size)*painting.SCALE) / self.rig.size
        offset = np.rint(painting.FOOT - np.asarray(self.rig.anchor)*scale)
        return offset + np.add(self.rig.pad, painting.world_muzzle(tick, side))*scale

    def test_full_loop_returns_to_its_first_drawing_and_stays_inside_the_stage(self):
        self.assertEqual((len(self.frames), self.fps), (192, 48))
        self.assertEqual(self.frames[0].tobytes(), self.frames[-1].tobytes())
        for i, frame in enumerate(self.frames):
            with self.subTest(tick=i):
                l, t, r, b = frame.getchannel("A").point(lambda a: 255 if a > 8 else 0).getbbox()
                self.assertTrue(0 < l < r < frame.width and 0 < t < b < frame.height)

    def test_revolvers_stay_attached_to_the_character_during_the_spin(self):
        for i in SPIN_FRAMES:
            with self.subTest(tick=i):
                solid = self.frames[i].getchannel("A").point(lambda a: 255 if a > 180 else 0)
                self.assertEqual(solid.getpixel((116, 108)), 255)  # centre of housing
                ImageDraw.floodfill(solid, (116, 108), 128)
                # A few isolated antialias pixels can remain on the tiny sights.
                # A detached gun would leave hundreds of opaque pixels.
                self.assertLess(solid.histogram()[255], 20)

    def test_housing_keeps_its_usual_facing_and_both_boots_stay_planted(self):
        def stance(tick):
            frame = self.frames[tick].resize(DESKTOP_SIZE, Image.Resampling.BILINEAR)
            r, g, b, a = np.asarray(frame, dtype=int).transpose(2, 0, 1)
            red = (r > 75) & (r > 2.2*g) & (r > 1.9*b) & (a > 220)
            # Sample the solid red pane and the gold boot leather clear of the moving props.
            glass_columns = red[34:68].sum(axis=0) > 8
            gold = (r > 145) & (g > 75) & (r > 1.2*g) & (g > 1.5*b) & (a > 200)
            return glass_columns, gold[148:, 64:138]

        glass, boots = stance(0)
        self.assertGreater(glass.sum(), 20)
        self.assertGreater(boots[:, :37].sum(), 30)
        self.assertGreater(boots[:, 37:].sum(), 30)
        for index in SPIN_FRAMES:
            with self.subTest(frame=index):
                current_glass, current_boots = stance(index)
                self.assertLessEqual(np.count_nonzero(current_glass != glass), 2)
                self.assertLessEqual(np.count_nonzero(current_boots != boots), 3)

    def test_front_and_rear_barrels_make_full_turns_in_opposite_screen_directions(self):
        directions = [[], []]
        for index in SPIN_FRAMES:
            for headings, hand in zip(directions, painting.hands_at(index / 2)):
                tip = painting.point_at(hand.pivot, hand.direction, hand.angle, painting.MUZZLE)
                dx, dy = np.subtract(tip, hand.pivot)
                headings.append(np.arctan2(dy, dx))
        # The two props are mirrored, so measure the turn in screen coordinates.
        angles = np.unwrap(directions, axis=1)
        rear, front = np.degrees(angles[:, -1] - angles[:, 0])
        self.assertGreaterEqual(min(abs(rear), abs(front)), 360)
        self.assertLess(rear*front, 0)

    def test_each_sleeve_holds_from_shoulder_to_wrist_while_its_glove_and_barrel_turn(self):
        rig = self.rig
        for side, name in enumerate(("left", "right")):
            with self.subTest(side=name):
                arm, glove, gun = (spin_masks(rig, side, part) for part in ("sleeve", "glove", "revolver"))
                self.assertGreater(arm[0].sum(), 60, "The sleeve must remain visible")
                for index, mask in zip(SPIN_FRAMES, arm):
                    self.assertTrue(np.array_equal(mask, arm[0]),
                                    f"Shoulder, sleeve or wrist moved at frame {index}")
                # The same cuff pixels must touch the rotating glove through the whole turn.
                self.assertGreater((arm[0] & glove.all(axis=0)).sum(), 4)
                for label, layer, min_area in (("glove", glove, 4), ("barrel", gun, 65)):
                    distinct = {mask.tobytes() for mask in layer}
                    self.assertGreater(len(distinct), 7, f"The {label} froze during the spin")
                    changed = np.count_nonzero(layer != layer[0], axis=(1, 2))
                    self.assertGreater(changed.max(), min_area, f"The {label} hardly turns")

    def test_half_tick_exposures_follow_the_painted_motion_at_48_fps(self):
        # During the fast turns every odd exposure must have its own pose,
        # visibly different from both adjacent 24 Hz keys at desktop size.
        for index in range(47, 91, 2):
            with self.subTest(frame=index):
                current = on_desktop(self.frames[index].resize(DESKTOP_SIZE, Image.Resampling.BILINEAR))
                for neighbour in (index-1, index+1):
                    other = on_desktop(self.frames[neighbour].resize(DESKTOP_SIZE, Image.Resampling.BILINEAR))
                    self.assertGreater((np.abs(current-other).max(axis=2) > 20).sum(), 12)
        # A blended pair or an off-by-one export can also look different.
        # Match the fractional-time drawings across the spin, recoil and smoke.
        for index in (36, 49, 69, 87, 102, 109, 127, 153):
            with self.subTest(shipped_frame=index):
                expected = painting.draw_cell(self.rig, index / 2, self.emissions)
                delta = np.abs(on_desktop(self.frames[index]) - on_desktop(expected))
                self.assertLess((delta.max(axis=2) > 35).sum(), 45)

    def test_mirrored_side_barrels_reach_their_visible_muzzles_before_each_flash(self):
        draw_gun = painting.paint_revolver
        for side, shot in enumerate(painting.SHOTS):
            # Inspect the half tick before the flash, when the rim is still visible.
            tick = shot - .5
            screen = on_desktop(self.frames[2*shot-1])
            r, g, b = screen.transpose(2, 0, 1)
            rows, cols = np.indices(r.shape)

            def other_gun(canvas, pivot, direction, angle, *args, **kwargs):
                if direction != painting.DIRECTIONS[side]:
                    draw_gun(canvas, pivot, direction, angle, *args, **kwargs)

            with self.subTest(side=side), patch.object(painting, "paint_revolver", other_gun):
                absent = painting.draw_cell(self.rig, tick, self.emissions)
                visible = np.abs(screen - on_desktop(absent)).max(axis=2) > 18
                x, y = self.muzzle_in_cell(tick, side)
                hand = painting.hands_at(tick)[side]
                tip = painting.point_at(hand.pivot, hand.direction, hand.angle, painting.MUZZLE)
                self.assertGreater((tip[0]-hand.pivot[0])*hand.direction*painting.SCALE, 24)
                behind = (x-cols)*hand.direction
                barrel = visible & (behind > 5) & (behind < 17) & (np.abs(rows-y) < 8)
                self.assertGreater(barrel.sum(), 22, "The long side of the barrel disappeared")
                mouth = visible & (np.hypot(cols-x, rows-y) < 3.5)
                dark = mouth & (np.maximum.reduce((r, g, b)) < 108)
                silver = mouth & (np.minimum.reduce((r, g, b)) > 136)
                self.assertGreaterEqual(dark.sum(), 2, "The dark muzzle opening vanished")
                self.assertGreaterEqual(silver.sum(), 2, "The silver lip around the muzzle vanished")

    def test_flashes_point_left_then_right_and_smoke_rises_from_each_muzzle(self):
        self.assertEqual(painting.SHOTS, (54, 63))
        flashes = {}
        with patch.object(painting, "flash", lambda *args, **kwargs: None):
            for index, frame in enumerate(self.frames):
                actual = on_desktop(frame)
                no_flash = painting.draw_cell(self.rig, index / 2, self.emissions)
                changed = np.abs(actual-on_desktop(no_flash)).max(axis=2) > 30
                r, g, b = actual.transpose(2, 0, 1)
                hot = changed & (r > 224) & (g > 112) & (r > b+35)
                if hot.sum() >= 4:
                    flashes[index] = np.nonzero(hot)
        self.assertEqual(list(flashes), [108, 109, 110, 111, 126, 127, 128, 129])
        smoke = painting.smoke
        for side, shot in enumerate(painting.SHOTS):
            with self.subTest(side=side):
                for index in range(shot*2, shot*2+4):
                    y, x = flashes[index]
                    mx, my = self.muzzle_in_cell(index / 2, side)
                    ox, oy = self.muzzle_in_cell(index / 2, 1-side)
                    distance = np.hypot(x-mx, y-my)
                    self.assertTrue((distance < np.hypot(x-ox, y-oy)).all())
                    self.assertLess(distance.min(), 4, "The flash is detached")
                    self.assertGreater((x.mean()-mx)*painting.DIRECTIONS[side], 1)
                    self.assertLess(np.hypot(x.mean()-mx, y.mean()-my), 17)

                # Leave the other plume in the comparison frame, even when the two cross.
                def other_plume(layer, pad, tick, which, emissions):
                    if which != side:
                        smoke(layer, pad, tick, which, emissions)

                plumes = {}
                with patch.object(painting, "smoke", other_plume):
                    for index in (2*shot+7, 2*shot+15, 2*shot+43, len(self.frames)-1):
                        without = painting.draw_cell(self.rig, index / 2, self.emissions)
                        difference = np.abs(on_desktop(self.frames[index]) - on_desktop(without))
                        plumes[index] = np.nonzero(difference.max(axis=2) > 13)
                y, x = plumes[2*shot+7]
                mx, my = self.muzzle_in_cell(shot+3.5, side)
                self.assertGreater(len(y), 0, "No smoke emerged after the flash")
                self.assertLess(np.hypot(x-mx, y-my).min(), 6)
                young, expanded = plumes[2*shot+15][0], plumes[2*shot+43][0]
                self.assertGreater(young.size, 4)
                self.assertGreater(expanded.size, young.size)
                self.assertLess(expanded.mean(), young.mean()-6)
                self.assertEqual(plumes[len(self.frames)-1][0].size, 0)


if __name__ == "__main__":
    unittest.main()
