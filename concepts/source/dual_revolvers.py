"""Bake Walklight's hand-spun revolver performance from the yellow-lamp painting."""

import argparse
from dataclasses import dataclass
import json
import math
from pathlib import Path

import numpy as np
from PIL import Image, ImageChops, ImageDraw

from build_animation import SOURCE
from revolver_art import MUZZLE, paint_revolver, point_at
from thinking_gestures import GRASP_CUFF, ThoughtRig, ease
from thinking_props import between, track


CLIP = "think_dual_revolvers"
STAGE = (220, 198)
FOOT = (110, 186)
SCALE = .29
# The choreography is keyed in 24 Hz ticks. Sample the curves twice per tick.
KEY_FPS = 24
FPS = 48
DURATION_SECONDS = 4
TICKS = DURATION_SECONDS * FPS
COLUMNS = 12
SHOTS = (54, 63)
DIRECTIONS = (-1, 1)

# Neutral glove centres. Both arms reach the resting spin pose before the
# flourish; the grip can then roll on its cuff without pulling the elbow.
SPIN_POSE = (-20, 346, 329, 320)
HAND_KEYS = [
    (0, 149,317, 280,374), (3, 144,320, 271,369), (7, 106,354, 225,357),
    (10, 73,363, 251,364),
    (14, 16,356, 299,359), (18, *SPIN_POSE), (51, *SPIN_POSE),
    (53, -17,329, 319,311), (54, -17,329, 319,311), (59, -13,329, 303,305),
    (63, -6,326, 293,296), (69, -6,326, 293,296), (76, 4,326, 300,308),
    (82, 18,335, 298,330),
    (84, 22,346, 304,343), (87, 58,359, 270,360), (90, 104,354, 225,357),
    (94, 149,317, 280,374),
]

# Unwrapped angles retain the full turn across 360 degrees. The left barrel
# leads; the right catches up on a different beat before both settle.
BARREL_KEYS = [
    (0, 192,198), (7, 192,198), (14, 61,65), (18, 72,72), (23, 14,76),
    (31, -112,-47), (39, -239,-199), (46, -333,-321), (51, -366,-370),
    (54, -366,-370), (63, -362,-366), (69, -377,-374), (76, -385,-385),
    (81, -379,-386), (84, -303,-300), (87, -239,-228), (90, -170,-168),
]
BODY_KEYS = [
    # tick, gaze X/Y, brow lift, housing tilt, drop, smile
    (0, 0,0,0,0,0,0), (8, 4,10,2,2.0,6,.05),
    (18, 0,4,-3,0,0,.32), (51, 0,4,-3,0,0,.32),
    (55, -8,1,-4,1.6,4,.05), (61, 9,0,-3,1.1,1,.08),
    (65, 8,1,-4,-1.8,4,.10), (73, -4,-5,-2,-.9,0,.70), (81, 7,-7,-1,1,1,.82),
    (89, 2,6,2,1.4,4,.32), (95, 0,0,0,0,0,0),
]


@dataclass
class Hand:
    direction: int
    center: tuple
    wrist: float
    grip: float
    angle: float
    pivot: tuple


def hands_at(tick):
    centers = track(tick, HAND_KEYS).reshape(2, 2)
    angles = track(tick, BARREL_KEYS)
    grip = between(tick, 1, 10) * (1 - between(tick, 88, 95))
    spin = between(tick, 14, 18) * (1 - between(tick, 51, 54))
    hands = []
    for side, direction in enumerate(DIRECTIONS):
        kick = track(tick - SHOTS[side], [(0, 0), (1.7, 1), (4.3, .17), (6.8, 0)])[0]
        angle = math.radians(angles[side] - 17*kick)
        x, y = centers[side]
        wrist = direction * grip * ((13 + 22*spin) * math.sin(angle) - 8*kick)
        # The painter rotates about the centre of the glove. Translate that
        # centre along the arc about its wrist so the sleeve endpoint stays put.
        cuff = (-direction * GRASP_CUFF[0], GRASP_CUFF[1])
        rotated = point_at((0, 0), 1, math.radians(wrist), cuff)
        center = (x - direction*17*kick + spin*(cuff[0]-rotated[0]),
                  y - 9*kick + spin*(cuff[1]-rotated[1]))
        pivot = point_at(center, direction, math.radians(wrist*direction), (11, -9))
        hands.append(Hand(direction, center, wrist, grip, angle, pivot))
    return hands


def smear(layer, pivot, hand, angular_step):
    # Short tapered streaks pick up the moving muzzle, leaving the silhouette
    # and the hand contact legible. Ease them away as the rotation slows.
    speed = abs(angular_step)
    if speed < .13:
        return
    pen = ImageDraw.Draw(layer)
    for inset, width, tint in ((0, 4.8, (211, 151, 60)), (15, 2.6, (245, 213, 143))):
        outer, inner = [], []
        for i in range(15):
            u = i / 14
            theta = hand.angle - angular_step * (1.0 + 2.8*u)
            radius = MUZZLE[0] - inset + 5*u
            half = width * math.sin(math.pi * u)
            for points, r in ((outer, radius + half), (inner, radius - half)):
                points.append(point_at(pivot, hand.direction, theta, (r, MUZZLE[1])))
        pen.polygon(outer + inner[::-1], fill=(*tint, round(150 * min(1, (speed-.13)/.12))))


def flash(layer, center, direction, angle, age):
    size = 1 - .43*age
    pen = ImageDraw.Draw(layer)
    outlines = (
        ((-2,0),(12,-9),(9,-18),(31,-9),(46,-21),(39,-8),(67,-4),(51,2),
         (62,9),(36,8),(40,20),(21,10),(11,13),(13,6)),
        ((0,0),(15,-5),(14,-12),(31,-5),(41,-12),(33,-3),(53,-3),(37,2),
         (47,6),(28,5),(31,13),(19,6),(11,8)),
        ((0,0),(16,-3),(23,-7),(21,-2),(38,-2),(24,2),(31,6),(16,4)),
    )
    for outline, color in zip(outlines, ("#ed791e", "#ffca46", "#fffce1")):
        pen.polygon([point_at(center, direction, angle, (x*1.13*size, y*1.72*size))
                     for x, y in outline], fill=color)


def world_muzzle(tick, side):
    """Use the same upper-body transform as ThoughtRig, for smoke left in the air."""
    hand = hands_at(tick)[side]
    x, y = point_at(hand.pivot, hand.direction, hand.angle, MUZZLE)
    _, _, _, tilt, drop, _ = track(tick, BODY_KEYS)
    return point_at((143, 438 + drop), 1, math.radians(tilt), (x - 143, y - 438))


def smoke(layer, pad, tick, side, emissions):
    # Each point was emitted by a moving muzzle in an earlier frame. It then
    # rises in world space, so returning the hand never drags the cloud along.
    elapsed = tick - SHOTS[side]
    if not 2 <= elapsed < 30:
        return
    direction = DIRECTIONS[side]
    fade = 1 - between(elapsed, 19, 30)
    pen = ImageDraw.Draw(layer)
    root = np.array(emissions[side][min(elapsed, 14)])
    free = np.array(emissions[side][0])

    def plume(age):
        # The plume is attached at the newest emission and free at its head.
        # Sample a curve between them, rather than reproducing the hand's
        # recoil as a kink in the smoke.
        x, y = root + .88*ease(age/13)*(free-root) + pad
        spread = 1 - math.exp(-age/4)
        drift = 8*spread + .62*age + (14+age*.14)*math.sin(.36*age+.5*side)*spread
        return x + direction*drift, y - 3.0*age - .044*age**2

    first_age = max(0, elapsed-14)
    ages = np.linspace(first_age, elapsed-1, 36)
    centers = np.array([plume(a) for a in ages])
    tangent = np.gradient(centers, axis=0)
    normal = tangent[:, ::-1] * (-1, 1)
    normal /= np.maximum(.01, np.linalg.norm(normal, axis=1, keepdims=True))
    widths = (2.7+.48*ages) * (.22+.78*np.sin(np.linspace(0, math.pi, len(ages)))**.65)
    edges = normal * widths[:, None]
    for a, b, color, alpha in ((-1,1,(96,107,142),210),
                               (-.70,.80,(179,186,211),232),
                               (-.45,-.04,(235,235,241),211)):
        polygon = np.vstack((centers + a*edges, (centers + b*edges)[::-1]))
        pen.polygon(list(map(tuple, polygon)), fill=(*color, round(alpha*fade)))

    # Scalloped billows peel off the top of the ribbon at different ages.
    # A separate layer preserves the ribbon behind each translucent puff.
    for born, dx, dy, radius in ((2, 2,-2,18), (5,-5,0,13), (8,3,2,9)):
        age = elapsed - born
        opacity = between(age, 6, 12)*fade
        if opacity <= 0:
            continue
        x, y = plume(age)
        growth = between(age, 6, 20)
        radius *= .32+.87*growth
        x += direction*dx*growth
        y += dy*growth
        r = math.ceil(radius*1.4)
        puff = Image.new("RGBA", (2*r+1, 2*r+1))
        brush = ImageDraw.Draw(puff)
        for scale, lift, color, alpha in ((1,0,(105,116,146),163),
                                          (.86,-.10,(185,191,214),192),
                                          (.52,-.32,(230,231,240),150)):
            outline = []
            for a in np.linspace(0, math.tau, 64):
                lobe = radius*scale*(1 + .17*math.cos(3*a+born) + .09*math.sin(5*a+.2*age))
                outline.append((r+lobe*math.cos(a), r+radius*lift+.77*lobe*math.sin(a)))
            brush.polygon(outline, fill=(*color, round(alpha*opacity)))
        layer.alpha_composite(puff, (round(x)-r, round(y)-r))


def draw_cell(rig, tick, emissions):
    hands = hands_at(tick)
    previous = hands_at(max(0, tick-1))
    gaze_x, gaze_y, brow, tilt, drop, smile = track(tick, BODY_KEYS)

    def props(pose, pad):
        if tick < 7 or tick > 90:
            return
        outside_case = Image.new("L", pose.size, 255)
        outside_case.paste(ImageChops.invert(rig.head.getchannel("A")), pad)
        for side in (1, 0):
            hand = hands[side]
            pivot = np.add(pad, hand.pivot)
            guns = Image.new("RGBA", pose.size)
            if 18 <= tick <= 50:
                smear(guns, pivot, hand, hand.angle - previous[side].angle)
            paint_revolver(guns, pivot, hand.direction, hand.angle)
            age = tick - SHOTS[side]
            if 0 <= age < 2:
                muzzle = point_at(pivot, hand.direction, hand.angle, MUZZLE)
                flash(guns, muzzle, hand.direction, hand.angle, age)
            # The far barrel passes behind the case; the near hand can spin
            # its prop in front of the casing. Both tuck behind it at the hip.
            if side == 1 or tick < 16 or tick > 83:
                guns.putalpha(ImageChops.multiply(guns.getchannel("A"), outside_case))
            pose.alpha_composite(guns)

    squint = max(ease(1 - abs(tick - shot - 1)/3) for shot in SHOTS)
    pose, anchor = rig.render(
        tick/(DURATION_SECONDS*KEY_FPS-1), hands=[(*h.center, "grasp", h.wrist, h.grip) for h in hands],
        gaze=(gaze_x, gaze_y), closure=(.64*squint, .70*squint), brow=(0, brow),
        tilt=tilt, drop=drop, mouth=smile, between=props, rest_blend=.024)
    vapor = Image.new("RGBA", pose.size)
    for side in range(2):
        smoke(vapor, rig.pad, tick, side, emissions)
    pose.alpha_composite(vapor)
    # Use the common yellow-lamp camera and boot baseline for every exposure.
    size = tuple(round(k*SCALE) for k in pose.size)
    offset = tuple(round(foot - a*s/n) for foot, a, s, n in zip(FOOT, anchor, size, pose.size))
    cell = Image.new("RGBA", STAGE)
    cell.paste(pose.resize(size, Image.Resampling.LANCZOS), offset)
    return cell


def smoke_emissions():
    ages = [frame * KEY_FPS / FPS for frame in range(14 * FPS // KEY_FPS + 1)]
    return [{age: world_muzzle(shot + age, side) for age in ages}
            for side, shot in enumerate(SHOTS)]


def bake(directory):
    with Image.open(SOURCE / "walklight-alert.png") as sheet:
        rig = ThoughtRig(sheet, pad=(235, 44))
    emissions = smoke_emissions()
    atlas = Image.new("RGBA", (COLUMNS*STAGE[0], math.ceil(TICKS/COLUMNS)*STAGE[1]))
    for i in range(TICKS):
        cell = draw_cell(rig, i * KEY_FPS / FPS, emissions)
        atlas.paste(cell, (i%COLUMNS*STAGE[0], i//COLUMNS*STAGE[1]))
    name = CLIP + ".png"
    atlas.save(directory / name, optimize=True)
    return dict(name=CLIP, atlas=name, frameSize=STAGE, columns=COLUMNS, frames=list(range(TICKS)))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    print(json.dumps(bake(parser.parse_args().directory)))
