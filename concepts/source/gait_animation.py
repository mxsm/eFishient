"""Art direction and joint motion for the three additional green walk cycles."""

import math
from dataclasses import dataclass

import numpy as np
from PIL import Image, ImageDraw, ImageOps

from build_animation import place_rigid
from tool_animation import split_gaze


SCALE = .64


@dataclass(frozen=True)
class Timing:
    period: float
    stride: float
    stance: float
    clearance: tuple
    heel: float
    push: float
    toe_up: float
    flat_start: int
    flat_end: int
    load: int


# The exploratory gait alternates a high inspection step with a low recovery.
NATURAL = Timing(1., 232, .60, (39, 45), 14, 19, 0, 6, 20, 6)
STYLES = {
    "patrol": Timing(1.25, 210, .65, (31, 33), 11, 12, 0, 6, 24, 7),
    "brisk": Timing(.86, 258, .56, (43, 46), 14, 25, 0, 5, 19, 5),
    "scout": Timing(1.12, 202, .63, (46, 78), 16, 14, 17, 9, 23, 9),
}


def weight_transfer(phase, load_frame):
    """Case travel through contact, compression, passing and rise, twice per cycle."""
    frame = (phase % .5) * 60
    keys = ((0, .12), (load_frame, 1.), (15, -.10), (23, -1.), (30, .12))
    for (start, a), (end, b) in zip(keys, keys[1:]):
        if frame <= end:
            t = (frame-start) / (end-start)
            return a + (b-a) * t*t*(3-2*t)


def painted_hand(sheet, box, outline, wrist, magnification):
    """Extract a hand including its painted line from the approved model sheet.

    Flood the paper up to the dark external contour; a little of each cuff is
    retained at its wrist. The polygon separates the adjacent shell or boot.
    """
    part = sheet.crop(box).convert("RGB")
    rgb = np.array(part)
    h, w = rgb.shape[:2]
    boundary = (rgb.max(axis=2) < 154).astype(np.uint8)
    boundary[[0, -1], :] = 1
    boundary[:, [0, -1]] = 1
    region = Image.fromarray(boundary).copy()
    for x in (1, w-2):
        for y in (1, h-2):
            if region.getpixel((x, y)) == 0:
                ImageDraw.floodfill(region, (x, y), 2)
    mask = Image.new("L", part.size)
    ImageDraw.Draw(mask).polygon(outline, fill=255)
    alpha = (np.asarray(region) != 2) * np.asarray(mask)
    part.putalpha(Image.fromarray(alpha.astype(np.uint8)))
    size = tuple(round(s * magnification) for s in part.size)
    return part.resize(size, Image.Resampling.LANCZOS), tuple(a * magnification for a in wrist)


def mirrored(hand):
    image, (x, y) = hand
    return ImageOps.mirror(image), (image.width-x, y)


class Hands:
    def __init__(self, sheet):
        self.clasp = painted_hand(sheet, (332,181,391,261),
            [(12,59),(12,25),(19,9),(39,2),(46,2),(46,16),(49,29),(48,40),
             (51,54),(58,67),(57,73),(29,69)], (38,29), 1.78)
        self.fist = painted_hand(sheet, (490,488,559,554),
            [(6,19),(16,2),(39,2),(55,8),(64,24),(64,40),(53,51),
             (31,62),(22,63),(14,51),(10,45),(11,38),(5,33)], (25,47), 1.42)
        self.palm = painted_hand(sheet, (295,830,378,903),
            [(3,57),(5,47),(18,41),(32,34),(42,27),(45,21),(52,21),
             (62,22),(69,27),(74,34),(75,41),(73,48),(70,58),(65,69),
             (57,72),(49,68),(46,62),(26,71),(12,67)], (61,31), 1.55)
        self.fist_back = mirrored(self.fist)
        self.palm_far = mirrored(self.palm)


def arm(canvas, shoulder, elbow, wrist, hand, angle):
    """Taper an inked sleeve over a rounded elbow, then seat the painted cuff."""
    a, b, c = (np.array(p, dtype=float) for p in (shoulder, elbow, wrist))
    t = np.linspace(0, 1, 15)[:, None]
    incoming = (a + 3*b) / 4
    outgoing = (c + 3*b) / 4
    mid = (1-t)**2 * incoming + 2*(1-t)*t*b + t*t*outgoing
    spine = np.vstack((a, mid, c))
    velocity = np.gradient(spine, axis=0)
    normal = np.c_[-velocity[:,1], velocity[:,0]] / np.maximum(1, np.linalg.norm(velocity, axis=1)[:,None])
    radius = np.linspace(15, 12, len(spine))[:,None]
    draw = ImageDraw.Draw(canvas)
    for left, right, ink in ((-radius, radius, "#191b2a"),
                             (-radius+4, radius-4, "#475277"),
                             (-radius+4, -radius+8, "#5a688b")):
        points = np.vstack((spine + normal*left, (spine + normal*right)[::-1]))
        draw.polygon([tuple(p) for p in points], fill=ink)
    place_rigid(canvas, *hand, wrist, math.radians(angle))


def blend_pair(a, b, mix):
    return tuple(p + (q-p)*mix for p, q in zip(a, b))


class Gait:
    def __init__(self, name, hands):
        self.name = name
        self.timing = STYLES[name]
        self.hands = hands
        self.gaze = None

    def carry(self, beat, turn):
        load = weight_transfer(beat/math.tau, self.timing.load)
        if self.name == "patrol":
            down, tilt, sway = 5.1*load, -2.1 + 1.25*math.sin(beat-.26), 2.8
        elif self.name == "brisk":
            # The standing drawing leans back about eight degrees. Carry its
            # actual case forward over the ankle for this gait.
            down, tilt, sway = 7.1*load, 15.8 + 1.5*load, 3.2
        else:
            down = 5.9*load - 1.3*math.sin(beat-.4)
            tilt, sway = 2.3 + 1.6*math.sin(beat-.44), 3.7
        return down*(1-turn), math.radians(tilt)*(1-turn), sway*math.sin(beat+.16)*(1-turn)

    def look(self, torso, beat, turn):
        if self.name != "scout":
            return torso
        if self.gaze is None:
            self.gaze = split_gaze(torso)
        clean, pupils = self.gaze
        # Eyes anticipate the higher boot. The case follows a little later.
        glance = .5 + .5*math.cos(beat-.7)
        dx, dy = (1-turn)*(1.5+2.8*glance), (1-turn)*(1+6.2*glance)
        head = clean.copy()
        for pupil, x, y in pupils:
            place_rigid(head, pupil, (0,0), (x+dx,y+dy), 0)
        return head

    def arms(self, canvas, joint, beat, turn, front):
        swing = math.cos(beat-.19)
        if self.name == "patrol":
            if not front:
                # Both hands rest against each other behind the hip. The torso
                # occludes the clasp completely when it rotates to the front.
                shoulder = joint(99+35*turn,306)
                elbow = joint(62+51*turn,322+2*swing)
                wrist = joint(80+72*turn,362+2.7*math.cos(beat-.32))
                arm(canvas, shoulder, elbow, wrist, self.hands.clasp, -3+3*swing)
            return
        for far in (True, False):
            # The near fist passes across the side wall. Outstretched scout
            # arms stay behind the shell so their shoulders remain concealed.
            if front != (not far and self.name == "brisk"):
                continue
            side = 1 if far else -1
            if self.name == "brisk":
                # Opposite the same-side foot: a bent elbow leads the reversal
                # and the fist follows a beat later, dropping around mid-swing.
                drive = -side*swing
                elbow_drive = -side*math.cos(beat-.03)
                sx = 286 if far else 98
                shoulder = (sx, 313)
                elbow = (sx - 12 + 46*elbow_drive, 356 + 8*(1-drive*drive))
                wrist = (sx + 19 + 72*drive, 332 + 29*(1-drive*drive) - 13*drive)
                hand = self.hands.fist if far else self.hands.fist_back
                angle = -13*drive + 6*math.sin(beat-.3)*side
                end_elbow, end_wrist = (190+side*104,343), (190+side*115,357)
            else:
                bank = math.sin(beat-.34)*side
                sx = 282 if far else 103
                shoulder = (sx,317)
                elbow = (sx+side*(29+3*bank),325+4*bank)
                wrist = (sx+side*(58+6*bank),336+11*bank)
                hand = self.hands.palm_far if far else self.hands.palm
                angle = side*7*bank
                end_elbow, end_wrist = (190+side*118,326), (190+side*149,341)
            shoulder = joint(*blend_pair(shoulder, (190+side*80,313), turn))
            elbow = joint(*blend_pair(elbow, end_elbow, turn))
            wrist = joint(*blend_pair(wrist, end_wrist, turn))
            arm(canvas, shoulder, elbow, wrist, hand, angle*(1-turn))
