"""Animate the five painted keys of the solo forge. Requires Pillow and NumPy."""

import argparse
import json
import math
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw

from solo_forge_keys import KEYS, NAMES, SIZE
from solo_forge_layers import split_body
from solo_forge_sparks import IMPACT, LAST_SPARK, spark_layers
from tool_animation import curve


TICKS, FPS = 60, 36
ANCHOR = (150, 232)
ATLAS = "walklight-solo-forge.png"

# Anatomical correspondences, measured in each 300 x 240 storyboard panel.
# Several pins inside each lens keep the eyelids, rivets and enamel rigid.
LANDMARKS = {
    "ring":       [(96,8), (55,20), (112,17), (156,31), (90,17)],
    "rivet":      [(82,40), (50,53), (99,49), (136,63), (81,49)],
    "red_lip":    [(149,48), (112,46), (160,66), (193,83), (146,55)],
    "red_glass":  [(116,57), (88,54), (125,75), (157,90), (112,65)],
    "amber_lip":  [(150,90), (132,83), (151,105), (173,121), (147,92)],
    "amber":      [(120,98), (108,93), (118,116), (140,124), (116,105)],
    "green_lip":  [(154,131), (148,112), (141,142), (154,153), (147,137)],
    "left_eye":   [(123,139), (124,125), (111,151), (122,157), (117,141)],
    "right_eye":  [(138,138), (139,122), (125,152), (136,159), (133,141)],
    "mouth":      [(130,151), (137,134), (114,160), (123,169), (124,152)],
    "back":       [(61,76), (31,70), (67,70), (97,76), (54,76)],
    "hip":        [(96,165), (110,156), (81,165), (87,163), (92,163)],
    "near_hip":   [(134,166), (148,149), (126,168), (137,173), (130,169)],
    "shoulder":   [(73,131), (75,136), (65,123), (82,122), (68,131)],
    "elbow":      [(60,136), (61,143), (48,119), (66,122), (52,134)],
    "cuff":       [(54,157), (57,157), (34,131), (45,131), (42,153)],
    "free_fist":  [(54,171), (53,172), (28,147), (38,146), (40,167)],
    "rear_knee":  [(91,182), (100,181), (68,183), (65,181), (75,181)],
    "front_knee": [(131,184), (149,176), (135,183), (142,181), (127,184)],
    "rear_cuff":  [(85,199), (93,199), (56,199), (55,198), (67,199)],
    "front_cuff": [(131,200), (150,200), (132,200), (132,201), (128,200)],
    "rear_sole":  [(81,230), (82,230), (50,230), (44,230), (58,230)],
    "front_sole": [(139,230), (159,230), (140,230), (138,230), (134,230)],
}

# The shoulder socket is behind the enamel case. Animate it with the housing.
LANDMARKS["tool_shoulder"] = [(127,135), (119,105), (125,132), (135,142), (127,132)]
SHIFT = (0, -8, 4, 12, 1)
GRID = 4
GY, GX = np.mgrid[0:SIZE[1]+1:GRID, 0:SIZE[0]+1:GRID]
GRID_POINTS = (GX + 1j * GY).astype(np.complex64)


def body_pins(index):
    original = {name: complex(*values[index]) for name, values in LANDMARKS.items()}
    posed = {name: pos + SHIFT[index] * np.clip((220-pos.imag)/50, 0, 1)
             for name, pos in original.items()}
    for side, fixed_x in (("rear", 62), ("front", 145)):
        sole = side + "_sole"
        cuff = side + "_cuff"
        knee = side + "_knee"
        dx = fixed_x - original[sole].real
        posed[sole] = original[sole] + dx
        # The upper boot creases under load, while heel and toe stay planted.
        posed[cuff] = original[cuff] + dx + (2j if index == 3 else 0)
        posed[knee] += dx * .36
        for suffix, offset in (("_heel", -17-2j), ("_toe", 18-2j)):
            original[side+suffix] = original[sole] + offset
            posed[side+suffix] = posed[sole] + offset
    return np.array(list(original.values())), np.array(list(posed.values()))


def smooth(t):
    t = np.clip(t, 0, 1)
    return t*t*(3-2*t)


# Cubic keys are (frame, value, tangent per frame). The housing shifts forward
# before the head finishes its backswing. F24 is a passing pose on one arc.
BODY_PHASE = (
    (0, 0, 0), (3, .035, .023), (9, .48, .11), (15, 1, .055),
    (19, 1.20, .10), (24, 2, .25), (27, 3, 0), (28, 3, 0),
    (29, 3.12, .23), (32, 4, .12), (38, 4.23, .019), (59, 5, 0),
)
HEAD_SWING = (
    (0, 190+126j, .3+.6j), (3, 193+129j, .8+0j),
    (9, 196+93j, -2.3-8.9j), (13, 173+55j, -8.1-8.9j),
    (17, 132+29j, -6-3j), (18.5, 127+27j, 0j),
    (22, 164+48j, 14+12j), (24, 192+80j, 13+19j),
    (27, 219+145j, 3+23j),
)
HEAD_RECOVERY = (
    (28, 219+145j, -2-10j), (32, 195+111j, -4-4j),
    (35, 189+106j, 0j), (41, 192+114j, .3+.9j),
    (52, 189+122j, -.1+.6j), (59, 190+126j, .3+.6j),
)
# Rotation of the complete painted hand and hammer, relative to the contact
# drawing. The wrist turns over one beat after the torso changes direction.
TURN_SWING = (
    (0,-32,-.3), (3,-29,.35), (8,-36,-3.4), (13,-69,-7.1),
    (17,-101,-5.9), (19,-110,0), (21,-102,7.8),
    (24,-59,17), (27,0,18),
)
TURN_RECOVERY = ((28,0,-9), (32,-27,-4), (35,-32,0), (41,-24,.15), (59,-32,-.3))
PAINTED_HEAD = 207+151j
PAINTED_WRIST = 155+171j


def swing_at(tick):
    if tick <= 27:
        head = curve(tick, HEAD_SWING)
        angle = curve(tick, TURN_SWING)
    else:
        head = curve(tick, HEAD_RECOVERY)
        angle = curve(tick, TURN_RECOVERY)
    rotation = np.exp(1j * math.radians(angle))
    return head, rotation


def hammer_cel(actor):
    # One piece of steel, wood and glove ink for the entire swing. The original
    # impact drawing has an orange reflection which is relit at contact below.
    mask = Image.new("L", SIZE)
    ImageDraw.Draw(mask).polygon([(149,171),(154,158),(159,154),(169,153),(176,150),
        (185,148),(185,124),(234,123),(234,177),(182,177),(177,181),(152,183)], fill=255)
    rgba = np.array(actor)
    rgba[:,:,3] = np.minimum(rgba[:,:,3], np.asarray(mask))
    y, x = np.mgrid[:SIZE[1], :SIZE[0]]
    bevel = (x >= 198) & (y >= 166) & (rgba[:,:,0].astype(int) > rgba[:,:,2].astype(int)*1.6)
    rgba[bevel,:3] = np.rint(rgba[bevel,:3]*.34 + np.array([141,126,118])*.66)
    return Image.fromarray(rgba)


def place_cel(cel, pivot, position, turn):
    # Inverse similarity transform. Steel and enamel retain their silhouettes.
    inverse = 1 / turn
    offset = pivot - position*inverse
    return cel.transform(SIZE, Image.Transform.AFFINE,
                         (inverse.real, -inverse.imag, offset.real,
                          inverse.imag, inverse.real, offset.imag), Image.Resampling.BICUBIC)


def sleeve(shoulder, wrist, sleeve_ink):
    # Project the elbow outwards as the forearm folds. The far end of this
    # curved sleeve tucks under the enamel, and its cuff under the painted glove.
    axis = wrist-shoulder
    unit = axis / max(abs(axis), 1)
    bend = math.sqrt(max(0, 36**2 - min(36, abs(axis)/2)**2))
    elbow = (shoulder+wrist)/2 + .65j*unit*bend
    t = np.linspace(0, 1, 33)
    center = (1-t)**2*shoulder + 2*t*(1-t)*elbow + t*t*wrist
    tangent = np.gradient(center)
    normal = 1j*tangent / np.maximum(1, abs(tangent))
    radius = 6.6 + 1.1*np.sin(t*math.pi)
    edges = np.stack((center-normal*radius, center+normal*radius), axis=1)
    # Project a strip of the original raised sleeve across the curved ribbon.
    # At this scale a supersampled strip preserves the thin dark ink at the cuff.
    zoom = 3
    image = Image.new("RGBA", tuple(n*zoom for n in SIZE))
    draw = ImageDraw.Draw(image)
    for j, color in enumerate(sleeve_ink):
        left = edges[:,0] + (edges[:,1]-edges[:,0])*j/len(sleeve_ink)
        right = edges[:,0] + (edges[:,1]-edges[:,0])*(j+1)/len(sleeve_ink)
        outline = np.concatenate((left,right[::-1]))
        draw.polygon([(round(p.real*zoom),round(p.imag*zoom)) for p in outline], fill=color)
    return image.resize(SIZE, Image.Resampling.LANCZOS)


def warp(layer, source, target):
    """Inverse moving least squares on a 4 px grid, sampled once in RGBA."""
    delta = GRID_POINTS[:, :, None] - target
    weight = 1 / (np.abs(delta)**2 + 1.0)**1.65
    weight /= weight.sum(axis=2, keepdims=True)
    p = (weight*target).sum(axis=2)
    q = (weight*source).sum(axis=2)
    centered = target-p[:, :, None]
    fit = (weight*(source-q[:, :, None])*centered.conj()).sum(axis=2)
    scale = np.clip(np.abs(fit)/np.maximum((weight*np.abs(centered)**2).sum(axis=2), 1e-8), .78, 1.26)
    uv = q + (GRID_POINTS-p) * scale * fit / np.maximum(np.abs(fit), 1e-8)
    # Pillow's QUAD order is top-left, bottom-left, bottom-right, top-right.
    quads = np.stack((uv[:-1,:-1], uv[1:,:-1], uv[1:,1:], uv[:-1,1:]), axis=2)
    coords = np.stack((quads.real, quads.imag), axis=-1).reshape(-1, 8).tolist()
    boxes = zip(GX[:-1,:-1].flat, GY[:-1,:-1].flat, GX[1:,1:].flat, GY[1:,1:].flat)
    return layer.transform(SIZE, Image.Transform.MESH, list(zip(boxes, coords)), Image.Resampling.BICUBIC)


def between(layers, sources, target, a, b, u):
    # Keep a single silhouette, including the tiniest crown and boot edges.
    # Only exchange paint where both registered drawings are opaque.
    mix = float(u >= .5) if (a,b) in ((1,2), (2,3), (3,4)) else smooth((u-.32)/.36)
    if mix == 0:
        return warp(layers[a], sources[a], target)
    if mix == 1:
        return warp(layers[b], sources[b], target)
    first = warp(layers[a], sources[a], target)
    last = warp(layers[b], sources[b], target)
    front, other = (first, last) if mix < .5 else (last, first)
    rgba = np.array(front)
    alternate = np.asarray(other)
    coverage = np.minimum(rgba[:,:,3], alternate[:,:,3]).astype(float)/255
    opacity = ((min(mix, 1-mix)*coverage**4)[:,:,None])
    rgba[:,:,:3] = np.rint(rgba[:,:,:3]*(1-opacity)+alternate[:,:,:3]*opacity)
    return Image.fromarray(rgba)


def iron_heat(anvil, tick):
    """Let the hot billet cool between blows; leave the block and anvil fixed."""
    heat = max(0, 1-(tick-27)/12)**2 if 27 <= tick < 39 else 0
    color = np.array(anvil)
    bar = color[163:174, 203:260]
    mask = (bar[:,:,0] > 182) & (bar[:,:,1] > 72)
    bar[mask, :3] = np.rint(bar[mask, :3]*np.array([.96+.04*heat, .81+.19*heat, .70+.30*heat]))
    return Image.fromarray(color)


def contact_shadow(load):
    shadow = Image.new("RGBA", SIZE)
    draw = ImageDraw.Draw(shadow)
    for x, pressure in ((62, 1-load), (145, load)):
        radius = 18+3*pressure
        draw.ellipse((x-radius, 228.5, x+radius, 233), fill=(36,26,38,int(27+25*pressure)))
        draw.ellipse((x-16, 229.5, x+17, 232.5), fill=(32,24,35,int(42+25*pressure)))
    return shadow


def hot_reflection(arm, tick):
    # Reflect heat in the existing steel bevel and glove, without lighting
    # the transparent air around the contact or turning the whole hammer orange.
    y, x = np.mgrid[:SIZE[1], :SIZE[0]]
    strength = np.exp(-((x-224)/25)**2-((y-164)/8)**2) * (.40*(1-(tick-27)/5))
    rgba = np.array(arm)
    strength = strength[:,:,None]
    rgba[:,:,:3] = np.rint(rgba[:,:,:3]*(1-strength)+np.array([255,170,68])*strength)
    return Image.fromarray(rgba)


def forge_frames():
    limbs, body_src, body_dst = [], [], []
    with Image.open(KEYS / "anvil.png") as image:
        anvil = image.convert("RGBA")
    for i, name in enumerate(NAMES):
        # These registered PNGs are editable. solo_forge_keys.py can lift
        # fresh versions from the design board when the painting changes.
        with Image.open(KEYS / (name + ".png")) as image:
            if image.size != SIZE or image.mode != "RGBA":
                raise ValueError(f"Invalid transparent forge key: {name}")
            free_limbs, case = split_body(image, name)
            limbs.append(free_limbs)
            if name == "ready":
                housing = case
            if name == "impact":
                hammer = hammer_cel(image)
            if name == "windup":
                # Cross section from the visible raised forearm, edge to edge.
                sleeve_ink = [image.getpixel((x,82))[:3] for x in range(144,156)]
        src, dst = body_pins(i)
        body_src.append(src)
        body_dst.append(dst)
    body_dst.append(body_dst[0])
    # Shared spatial tangents through the passing poses. The body turns at
    # maximum windup and compresses at impact, but never stops mid-downstroke.
    tangents = [0, 0, (body_dst[3]-body_dst[1])*.5, 0, (body_dst[0]-body_dst[3])*.21, 0]
    body_track = list(zip(range(6), body_dst, tangents))
    pins = {name: i for i, name in enumerate(LANDMARKS)}
    crown, hip = pins["ring"], pins["hip"]
    original_crown = body_src[0][crown]
    original_axis = body_src[0][hip] - original_crown
    pressures = (.45, .10, .72, 1.0, .56)
    frames = []
    for tick in range(TICKS):
        phase = curve(tick, BODY_PHASE)
        a = min(4, int(phase))
        b, u = (a+1) % 5, phase-a
        target = curve(phase, body_track)
        if tick < 8:
            gather = curve(tick, ((0,0,0), (3,1,0), (8,0,0)))
            target += (-2+4j)*gather*np.clip((228-target.imag)/70, 0, 1)
        free_limbs = between(limbs, body_src, target, a,b,u)
        # The rigid case pivots over the legs. Blending five independently
        # inked faces here gave the winding character two sets of eyes.
        turn = (target[hip]-target[crown]) / original_axis
        turn = turn/abs(turn) * np.clip(abs(turn), .96, 1.04)
        case = place_cel(housing, original_crown, target[crown], turn)
        frame = contact_shadow(pressures[a]*(1-u)+pressures[b]*u)
        head, rotation = swing_at(tick)
        wrist = head + (PAINTED_WRIST-PAINTED_HEAD)*rotation
        tool = place_cel(hammer, PAINTED_HEAD, head, rotation)
        if 27 <= tick < 32:
            tool = hot_reflection(tool, tick)
        if IMPACT <= tick < LAST_SPARK:
            behind, in_front = spark_layers(tick)
            frame.alpha_composite(behind)
        frame.alpha_composite(iron_heat(anvil, tick))
        frame.alpha_composite(free_limbs)
        frame.alpha_composite(sleeve(target[pins["tool_shoulder"]], wrist, sleeve_ink))
        frame.alpha_composite(case)
        frame.alpha_composite(tool)
        if IMPACT <= tick < LAST_SPARK:
            frame.alpha_composite(in_front)
        frames.append(frame)
    return frames


def bake_classic(directory):
    columns = 8
    frames = forge_frames()
    atlas = Image.new("RGBA", (columns*SIZE[0], math.ceil(TICKS/columns)*SIZE[1]))
    rects = []
    for tick, frame in enumerate(frames):
        x, y = tick%columns*SIZE[0], tick//columns*SIZE[1]
        atlas.paste(frame, (x,y))
        rects.append([x,y,*SIZE])
    atlas.save(Path(directory)/ATLAS, compress_level=9)
    return dict(image=ATLAS, referenceHeight=232, fps=FPS, poster=27, pingPong=False,
                bodyMarks=[[-54,-224],[-46,-2]], frames=rects, anchors=[list(ANCHOR)]*TICKS)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path, help="classic artwork output directory")
    print(json.dumps(bake_classic(parser.parse_args().directory)))
