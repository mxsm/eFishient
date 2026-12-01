"""Paint the thinking lamp with two independently articulated hands and a fixed sole."""

import math

import numpy as np
from PIL import Image, ImageDraw, ImageFilter

import build_animation as art


NEAR = (149, 317)
FAR = (280, 374)
GRASP_CUFF = (20, 11)  # Wrist joint relative to the centre of the left glove.
PAD = (110, 44)  # Open palms can extend beyond both sides of the source illustration.
HAND_SIZE = 136
ORIGIN = HAND_SIZE // 2
INK = (26, 25, 39, 255)
CREAM = (250, 229, 187, 255)


def ease(x):
    x = min(1, max(0, x))
    return x*x*(3-2*x)


def keys(t, *points):
    for (t0, a), (t1, b) in zip(points, points[1:]):
        if t <= t1:
            return a + (b-a)*ease((t-t0)/(t1-t0))
    return points[-1][1]


def bezier(start, segments):
    points = []
    a = np.array(start, dtype=float)
    t = np.linspace(0, 1, 13)[:, None]
    for segment in segments:
        b, c, d = np.asarray(segment).reshape(3, 2)
        curve = (1-t)**3*a + 3*(1-t)**2*t*b + 3*(1-t)*t*t*c + t**3*d
        points.extend(map(tuple, curve))
        a = d
    return points


def glove(style):
    """Full-size hand-drawn glove silhouettes. A ring has real transparent glass-through space."""
    curves = {
        "palm": ((31, 10), [
            (36, 1, 34, -7, 28, -10), (24, -12, 21, -7, 18, -6),
            (10, -7, 9, -24, 1, -26), (-8, -28, -9, -19, -4, -13),
            (-15, -16, -31, -29, -37, -24), (-42, -21, -36, -15, -34, -13),
            (-45, -20, -49, -13, -45, -8), (-48, -5, -44, 1, -38, 5),
            (-21, 18, -8, 25, 7, 22), (15, 22, 22, 17, 24, 16),
            (28, 17, 31, 15, 31, 10)]),
        "pinch": ((-23, 26), [
            (-31, 25, -32, 14, -26, 8), (-35, -2, -29, -19, -19, -25),
            (-8, -30, 2, -28, 9, -26), (18, -25, 29, -17, 25, -12),
            (23, -8, 18, -8, 13, -9), (22, -11, 24, -5, 21, 0),
            (18, 8, 12, 13, 6, 15), (4, 22, -4, 26, -11, 25),
            (-15, 30, -20, 30, -23, 26)]),
        "grasp": ((27, 13), [
            (33, 6, 30, -7, 22, -10), (16, -12, 14, -22, 4, -24),
            (-6, -27, -19, -27, -22, -20), (-25, -15, -18, -11, -12, -10),
            (-23, -13, -33, -9, -32, -2), (-32, 3, -27, 6, -22, 6),
            (-28, 7, -29, 14, -22, 17), (-17, 20, -12, 19, -9, 18),
            (-13, 23, -7, 27, 0, 26), (12, 26, 15, 17, 22, 17),
            (26, 18, 29, 17, 27, 13)]),
        "ring": ((-22, 25), [
            (-32, 24, -31, 15, -28, 8), (-36, 0, -37, -11, -35, -22),
            (-37, -32, -35, -39, -30, -39), (-25, -39, -24, -29, -22, -25),
            (-26, -44, -18, -47, -14, -40), (-10, -34, -10, -27, -9, -24),
            (-5, -32, 8, -34, 18, -28), (26, -24, 32, -15, 30, -5),
            (29, 6, 21, 12, 11, 13), (7, 21, 0, 26, -8, 25),
            (-12, 31, -19, 31, -22, 25)]),
    }
    start, outline = curves[style]
    scale = 2
    canvas = Image.new("RGBA", (HAND_SIZE*scale, HAND_SIZE*scale))
    draw = ImageDraw.Draw(canvas)

    def path(start, curves, fill, stroke=None, width=1):
        pts = [((x+ORIGIN)*scale, (y+ORIGIN)*scale) for x, y in bezier(start, curves)]
        if fill is not None:
            draw.polygon(pts, fill=fill)
        if stroke is not None:
            draw.line(pts, fill=stroke, width=round(width*scale), joint="curve")

    path(start, outline, CREAM, INK, 5.5)
    if style == "palm":
        path((-34, -13), [(-27, -7, -22, -4, -18, -3)], None, (111, 86, 64), 2.6)
        path((-5, -13), [(1, -10, 8, -7, 10, -2)], None, INK, 3)
        path((-28, 5), [(-13, 16, -5, 18, 5, 16)], None, (224, 195, 151), 3)
    elif style == "pinch":
        path((-8, -8), [(1, -15, 8, -16, 14, -10)], None, INK, 3.2)
        path((-14, 1), [(-6, -2, -2, 0, 2, 3)], None, (109, 80, 61), 2.6)
    elif style == "grasp":
        path((-20, -15), [(-12, -13, -4, -16, 1, -10)], None, INK, 3.5)
        path((-24, 5), [(-17, 6, -13, 2, -9, 0)], None, (100, 72, 58), 3)
        path((-16, 17), [(-11, 17, -6, 13, -3, 10)], None, (128, 93, 70), 2.5)
    else:
        path((5, -19), [(15, -24, 24, -16, 22, -8), (21, 0, 13, 3, 7, 0),
                         (-1, -3, -2, -13, 5, -19)], (0, 0, 0, 0), INK, 4)
        path((-22, -20), [(-19, -12, -21, -8, -21, -6)], None, (110, 83, 63), 2.7)
    path((-15, 21), [(-11, 22, -7, 21, -5, 20)], None, (217, 185, 147), 2)
    return canvas.resize((HAND_SIZE, HAND_SIZE), Image.Resampling.LANCZOS)


def radii(image):
    # Parameterize the outline about the palm. Morph along each radius to turn
    # the original chin glove into a palm without crossfading two displaced hands.
    a = np.asarray(image.getchannel("A"))
    angle = np.arange(720)[:, None]*math.tau/720
    r = np.arange(ORIGIN)
    x = np.rint(ORIGIN + np.cos(angle)*r).astype(int)
    y = np.rint(ORIGIN + np.sin(angle)*r).astype(int)
    return np.maximum(1, np.max(np.where(a[y, x] > 92, r, 0), axis=1))


def mix(a, b, f):
    return a + (b-a)*f


class ThoughtRig:
    def __init__(self, sheet, pad=PAD):
        self.pad = pad
        self.base = art.key(sheet, (190, 9, 318, 582))
        donor = art.key(sheet, (152, 636, 346, 595))
        body, _, _, original_hand = art.thought_arm(self.base, donor)
        # Preserve the painted right edge of the case behind the hip glove.
        rgba = np.array(body)
        y, x = np.indices(rgba.shape[:2])
        edge = np.interp(y, [275,291,310,319,330,342,351,359,368,385,399,409,418,427],
                         [254,256,258,265,270,271,269,261,263,264,261,257,248,235])
        region = (y >= 278) & (y <= 417)
        rgba[region & (x > edge)] = 0
        rim = region & (x <= edge) & (x > edge-3)
        rgba[rim, :3] = (28, 26, 40)
        far_patch = np.array(self.base)
        cream = (far_patch[:, :, 0] > 150) & (far_patch[:, :, 1] > 120) & (x > 250) & (y > 333) & (y < 414)
        mask = np.asarray(Image.fromarray(np.uint8(cream)*255).filter(ImageFilter.MaxFilter(13))) > 0
        far_patch[~(mask & (x > edge-2))] = 0
        self.far_at_hip = art.part(self.base, region & (x > edge-4))
        self.head, self.eyes = art.thought_face(Image.fromarray(rgba))
        self.face_no_mouth = self.head.copy()
        pixels = np.array(self.face_no_mouth)
        for row in range(251, 271):
            for channel in range(3):
                pixels[row, 171:202, channel] = np.linspace(pixels[row, 170, channel], pixels[row, 202, channel], 33)[1:-1]
        self.face_no_mouth = Image.fromarray(pixels)
        self.rest_hands = []
        for hand, (cx, cy) in ((original_hand, NEAR), (Image.fromarray(far_patch), FAR)):
            self.rest_hands.append(hand.crop((cx-ORIGIN, cy-ORIGIN, cx+ORIGIN, cy+ORIGIN)))
        self.templates = {}
        for index in range(2):
            for style in ("palm", "pinch", "ring", "grasp"):
                g = glove(style)
                if index:
                    g = g.transpose(Image.Transpose.FLIP_LEFT_RIGHT)
                self.templates[index, style] = g
        self.radius = {(i, s): radii(g) for (i, s), g in self.templates.items()}
        self.glove_cache = {}
        self.rest_radius = [radii(g) for g in self.rest_hands]
        yy, xx = np.indices((HAND_SIZE, HAND_SIZE), dtype=float)
        self.dx, self.dy = xx-ORIGIN, yy-ORIGIN
        self.ray = np.rint(np.arctan2(self.dy, self.dx)*720/math.tau).astype(int) % 720
        self.size = self.base.width+2*pad[0], self.base.height+2*pad[1]
        self.neutral = Image.new("RGBA", self.size)
        self.neutral.alpha_composite(self.base, pad)
        self.anchor = pad[0]+133, pad[1]+578
        # Lower legs blend from moving housing to motionless boots.
        band = np.clip((486-(np.arange(self.size[1])-pad[1]))/53, 0, 1)
        band = band*band*(3-2*band)
        self.hip_mask = Image.fromarray(np.uint8(np.broadcast_to(band[:, None]*255, self.size[::-1])))

    def shaped_glove(self, index, style, step):
        if step == 0 or style == "rest":
            return self.rest_hands[index]
        target = self.templates[index, style]
        if step == 64:
            return target
        key = (index, style, step)
        if key in self.glove_cache:
            return self.glove_cache[key]
        f = step/64
        a = self.rest_radius[index][self.ray]
        b = self.radius[index, style][self.ray]
        r = mix(a, b, f)
        def warp(im, factor):
            return art.resample_rgba(im, ORIGIN+self.dx*factor, ORIGIN+self.dy*factor).convert("RGBa")
        hand = Image.blend(warp(self.rest_hands[index], a/r), warp(target, b/r), f).convert("RGBA")
        self.glove_cache[key] = hand
        return hand

    def face(self, gaze, closure, brow, mouth):
        face = self.head.copy()
        if mouth > 0:
            # The left corner of the original frown rises as the middle drops.
            face.paste(self.face_no_mouth.crop((171, 251, 202, 271)), (171, 251))
            start = (176, mix(266, 258, mouth))
            curve = [(178, mix(256, 269, mouth), 187, mix(249, 270, mouth), 196, mix(257, 259, mouth))]
            ImageDraw.Draw(face).line(bezier(start, curve), fill=INK, width=5, joint="curve")
        for side, ((pupil, (px, py)), (eyebrow, (bx, by))) in enumerate(self.eyes):
            shut = min(1, max(0, closure[side]))
            height = max(3, round(pupil.height*(1-.87*shut)))
            eye = pupil.resize((pupil.width, height), art.RESAMPLE)
            if shut > .6:
                # The closed lid describes a soft curve instead of a flat slit.
                yy, xx = np.indices((height+3, eye.width), dtype=float)
                pad = Image.new("RGBA", (eye.width, height+6))
                pad.alpha_composite(eye, (0,2))
                eye = art.resample_rgba(pad, xx, yy+2-2.6*(shut-.6)/.4*(2*xx/max(1,eye.width-1)-1)**2)
            art.place_rigid(face, eye, (0,0), (px+gaze[0], py+gaze[1]+.54*(pupil.height-height)), 0)
            art.place_rigid(face, eyebrow, (0,0), (bx+brow[0], by+brow[1]*(1 if side==0 else .69)), 0)
        return face

    def sleeve(self, canvas, center, style, grip, angle, side):
        origin = np.array((253, 293) if side else (69, 311))
        offset = np.array((7, -24) if side else (-29, 15), dtype=float)
        goal = np.array({"pinch":(-21, 13), "ring":(-17, 19), "grasp":GRASP_CUFF,
                         "palm":(25, 8), "rest":(-29, 15)}[style], float)
        goal[0] *= -1 if side else 1
        local = mix(offset, goal, grip)
        s, c = math.sin(angle), math.cos(angle)
        wrist = np.array(center) + [c*local[0]-s*local[1], s*local[0]+c*local[1]]
        if style == "grasp":
            # Inverting the glove rotation can leave an integer cuff a few ulps
            # below its pixel edge. Stabilize that edge before stroking the sleeve.
            wrist = wrist.round(8)
        diff = wrist-origin
        length = max(1, np.linalg.norm(diff))
        normal = np.array([-diff[1], diff[0]])/length * (-1 if side else 1)
        # Flex the elbow as the wrist comes in. Both sides curve away from the case.
        bend = max(15, 48-.26*max(0, length-54))
        elbow = origin+.52*diff + normal*bend
        if style == "grasp":
            lowered = origin + .54*diff + (12 if side else -12, max(18, 43-length*.16))
            elbow = mix(elbow, lowered, grip)
        if side:
            # A far arm reaching around the case keeps its elbow outside the
            # housing. Smooth max avoids a velocity crease at that contact.
            elbow[0] = .5*(elbow[0]+281+math.hypot(elbow[0]-281, 5))
        # Round the direction change around the elbow; a pointed two-segment
        # sleeve would look like a mechanical lever at the scale of the widget.
        bend_in = .34*origin+.66*elbow
        bend_out = .34*wrist+.66*elbow
        spine = np.array(bezier(origin, [(*origin, *bend_in, *bend_in),
                                         (*elbow, *elbow, *bend_out),
                                         (*bend_out, *wrist, *wrist)]))
        spine += self.pad
        d = ImageDraw.Draw(canvas)
        points = list(map(tuple, spine))
        # Wide hose outline, cool sleeve and understated edge highlight.
        for color, width in ((INK, 32 if side else 34), ((46,53,85) if side else (52,62,98), 22 if side else 24)):
            d.line(points, fill=color, width=width, joint="curve")
            for p in (points[0], points[-1]):
                r=width/2
                d.ellipse((p[0]-r,p[1]-r,p[0]+r,p[1]+r), fill=color)
        highlight = [(x-3, y-4) for x,y in points[3:17]]
        d.line(highlight, fill=(65,74,105), width=3, joint="curve")

    def render(self, progress, *, hands, gaze=(0,0), closure=(0,0), brow=(0,0),
               tilt=0, drop=0, between=None, front=None, mouth=0, rest_blend=.065):
        if progress <= 0 or progress >= 1:
            return self.neutral.copy(), self.anchor
        pad = self.pad
        head = self.face(gaze, closure, brow, mouth)
        pose = Image.new("RGBA", self.size)
        parts = []
        for side, spec in enumerate(hands):
            x, y, style, degrees = spec[:4]
            grip = max(0, min(1, spec[4] if len(spec)>4 else 1))
            if style == "rest":
                grip = 0
            angle = math.radians(degrees)
            parts.append(((x,y), style, grip, angle))
        # The rear shoulder begins behind the lamp. The elbow can reach around
        # the front to hold paper without moving the hinge onto the face.
        hip_pose = parts[1][1] == "rest" and parts[1][0] == FAR and parts[1][3] == 0
        if not hip_pose:
            self.sleeve(pose, *parts[1], 1)
        pose.alpha_composite(head, pad)
        if hip_pose:
            pose.alpha_composite(self.far_at_hip, pad)
        far_xy = parts[1][0]
        emerge = ease((274-far_xy[0])/36)*parts[1][2]
        if emerge:
            over = Image.new("RGBA", self.size)
            self.sleeve(over, *parts[1], 1)
            # Only the outer forearm emerging around the casing crosses in front.
            xx, yy = far_xy[0]+pad[0], far_xy[1]+pad[1]
            mask = Image.new("L", self.size)
            ImageDraw.Draw(mask).ellipse((xx-52, yy-37, xx+66, yy+45), fill=round(255*emerge))
            mask = mask.filter(ImageFilter.GaussianBlur(2))
            over.putalpha(Image.fromarray(np.minimum(np.asarray(over.getchannel("A")), np.asarray(mask))))
            pose.alpha_composite(over)
        self.sleeve(pose, *parts[0], 0)
        if between: between(pose, pad)
        for side in (1, 0):
            if side == 1 and hip_pose:
                continue
            (cx, cy), style, grip, angle = parts[side]
            hand = self.shaped_glove(side, style, round(64*grip))
            art.place_rigid(pose, hand, (ORIGIN, ORIGIN), (pad[0]+cx, pad[1]+cy), angle)
        if front: front(pose, pad)
        if tilt or drop:
            ang = math.radians(tilt)
            s,c = math.sin(ang),math.cos(ang)
            px,py=pad[0]+143, pad[1]+438
            upper = pose.transform(self.size, Image.Transform.AFFINE,
                                   (c, s, px-c*px-s*(py+drop), -s, c, py+s*px-c*(py+drop)), art.RESAMPLE)
            pose = Image.composite(upper, pose, self.hip_mask)
        # Replace minute reconstruction differences at the join while the
        # original and articulated pose still coincide. All large moves follow.
        join = ease(min(progress, 1-progress)/rest_blend)
        if join < 1:
            upper_area = (0, 0, self.size[0], pad[1]+486)
            neutral = self.neutral.crop(upper_area).convert("RGBa")
            painted = pose.crop(upper_area).convert("RGBa")
            pose.paste(Image.blend(neutral, painted, join).convert("RGBA"), (0, 0))
        return pose, self.anchor


def balance(rig, t):
    show = keys(t, (.035, 0), (.245, 1), (.81, 1), (.965, 0))
    weight = keys(t, (.13, 0), (.32, 1), (.43, .96), (.59, -1), (.69, -.96),
                  (.785, .12), (.84, 0))
    gaze = keys(t, (.08, 0), (.19, -1), (.36, -1), (.46, 1), (.65, 1), (.78, 0))
    settle = keys(t, (.66, 0), (.80, 1), (.91, 1), (.97, 0))
    near = (mix(NEAR[0], 0, show), mix(NEAR[1], 352+43*weight, show), "palm", show*(9-12*weight), show)
    far = (mix(FAR[0], 318, show), mix(FAR[1], 351-43*weight, show), "palm", show*(-9-12*weight), show)
    return rig.render(t, hands=(near, far), gaze=(11*gaze, 5*abs(gaze)), closure=(.58*settle, .58*settle),
                      brow=(1.6*gaze, -3.8*show+3*settle), tilt=-3.1*weight*show,
                      drop=4.2*settle, mouth=.9*settle)


def angle(rig, t):
    reach = keys(t, (.025, 0), (.30, 1), (.80, 1), (.97, 0))
    lean = keys(t, (.26, 0), (.55, 1), (.64, .87), (.735, 1), (.89, 0))
    gaze = keys(t, (.07, 0), (.23, .55), (.51, 1), (.72, .75), (.87, 0))
    wink = keys(t, (.18, 0), (.31, .98), (.77, .98), (.86, 0))
    blink = keys(t, (.81, 0), (.855, .92), (.905, 0))
    # Small semicircular approach to the near eye, fingertips turning toward it.
    cx = mix(NEAR[0], 148, reach) - 29*math.sin(math.pi*reach)
    cy = mix(NEAR[1], 245, reach)
    near = (cx, cy, "ring", -11*reach, reach)
    far = (FAR[0], FAR[1], "rest", 0, 0)
    return rig.render(t, hands=(near, far), gaze=(6.0*gaze, -3.5*gaze), closure=(blink, max(wink, blink)),
                      brow=(1.6*gaze, -3.7*reach), tilt=11.6*lean-1.6*reach,
                      drop=3*lean)


def gesture_frames(sheet, name, count):
    rig = ThoughtRig(sheet)
    paint = {"balance": balance, "angle": angle}[name]
    for i in range(count):
        yield paint(rig, i/(count-1))
