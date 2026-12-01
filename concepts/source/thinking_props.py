"""Two forward-played thinking pantomimes, in the yellow painting's own pixels."""

import math

import numpy as np
from PIL import Image, ImageDraw

from thinking_gestures import ThoughtRig


NEAR_REST = (149, 317)
FAR_REST = (280, 374)


def ease(value):
    t = max(0., min(1., value))
    return t*t*(3-2*t)


def between(t, start, finish):
    return ease((t-start) / (finish-start))


def track(t, keys):
    """Hermite interpolation with continuous speed and no overshoot at a hold."""
    if t <= keys[0][0]:
        return np.array(keys[0][1:], dtype=float)
    if t >= keys[-1][0]:
        return np.array(keys[-1][1:], dtype=float)
    index = next(i for i in range(len(keys)-1) if t < keys[i+1][0])

    def velocity(i):
        if i == 0 or i == len(keys)-1:
            return 0.
        a, b, c = (np.array(row) for row in keys[i-1:i+2])
        before = (b[1:]-a[1:])/(b[0]-a[0])
        after = (c[1:]-b[1:])/(c[0]-b[0])
        v = np.zeros_like(before)
        same = before * after > 0
        v[same] = 2*before[same]*after[same]/(before[same]+after[same])
        return v

    a, b = keys[index:index+2]
    dt = b[0]-a[0]
    k = (t-a[0])/dt
    return ((1-k)**2*((1+2*k)*np.array(a[1:]) + k*dt*velocity(index))
            + k*k*((3-2*k)*np.array(b[1:]) - (1-k)*dt*velocity(index+1)))


def fingers(near, angle):
    """Vector from glove center to the notch where the thumb meets the index."""
    c, s = math.cos(math.radians(angle)), math.sin(math.radians(angle))
    x = 15 if near else -15
    return np.array((c*x+8*s, s*x-8*c))


def cubic(a, b, c, d, steps):
    t = np.linspace(0, 1, steps)[:, None]
    return (1-t)**3*a+3*(1-t)**2*t*b+3*(1-t)*t**2*c+t**3*d


def cotton(draw, pts, offset):
    points = [tuple(p) for p in pts + offset]
    # A dark continuous selvedge and narrow warm highlight survive reduction to
    # a two-pixel strand. The dark notch at the crossover shows which side is up.
    for width, ink in ((14, "#442b3a"), (8, "#a75260"), (3, "#cf827a")):
        draw.line(points, fill=ink, width=width, joint="curve")
        r = width / 2
        for x, y in (points[0], points[-1]):
            draw.ellipse((x-r, y-r, x+r, y+r), fill=ink)


def cord_art(layer, offset, left, right, shape, reveal):
    if reveal <= 0:
        return
    radius, depth, center, sag, free_end = shape

    def strand(u):
        u = np.asarray(u)[:, None]
        return (1-u)*left + u*right + np.hstack((0*u, 4*u*(1-u)*sag))

    # The short end goes slack after passing the crossing. Its motion lags
    # behind the right thumb. The other tail hangs from the steady glove.
    tip_l = left + [-11, 31]
    tip_r = right + [10+free_end*.30, 21+free_end]
    start = cubic(tip_l, tip_l+[6,-10], left+[-7,2], left, 7)
    end = cubic(right, right+[10,-3], tip_r+[-2,-13], tip_r, 7)
    lead = strand(np.linspace(0, center, 20))
    exit_strand = strand(np.linspace(center, 1, 16))
    cross = lead[-1]
    size = np.array((radius, depth))
    controls = np.array(((0,0),(.76,.40),(1.22,1.34),(.28,1.57),
                         (-.63,1.81),(-1.29,1.10),(-.82,.58),
                         (-.62,.31),(-.25,.12),(0,0))) * size + cross
    loop = np.vstack([cubic(*controls[i:i+4], 11)[:-1] for i in (0,3,6)])
    path = np.vstack((start[:-1], lead[:-1], loop, exit_strand, end[1:]))
    # Slip the strand through the far hand on entrance/put-away. Path-length
    # clipping keeps the spool moving evenly around bends and avoids fading ink.
    if reveal < 1:
        lengths = np.r_[0., np.cumsum(np.linalg.norm(np.diff(path, axis=0), axis=1))]
        cut = (1-reveal)*lengths[-1]
        i = min(len(path)-2, np.searchsorted(lengths, cut, side="right")-1)
        f = (cut-lengths[i])/max(.001, lengths[i+1]-lengths[i])
        path = np.vstack((path[i]*(1-f)+path[i+1]*f, path[i+1:]))
    draw = ImageDraw.Draw(layer)
    cotton(draw, path, offset)
    if reveal >= .995 and radius > 6:
        cotton(draw, np.vstack((loop[-5:], exit_strand[:5])), offset)


def thread_gesture(rig, u):
    t = 3.4*u
    # Reach together, try the wrong pull, freeze, feed the short tip through
    # the loop, inspect the slack U, finally collect it towards the far hip.
    near_x, near_y, far_x, far_y, a, b = track(t, [
        (0,149,317,280,374,0,0),(.46,157,350,251,352,-8,-15),
        (.82,76,341,270,337,-13,8),(1.04,62,338,283,330,-17,14),
        (1.22,64,340,279,331,-14,10),(1.38,65,340,278,331,-14,9),
        (1.72,87,351,260,332,-4,-2),(2.02,87,350,223,352,2,-23),
        (2.30,87,347,244,313,0,11),(2.57,76,339,270,326,-8,5),
        (2.74,76,340,269,328,-7,4),(3.04,173,356,255,356,-2,-10),
        (3.22,181,358,268,365,0,-5),(3.4,149,317,280,374,0,0)])
    shape = track(t, [
        (0,8,12,.54,5,0),(.74,27,27,.48,11,3),
        (1.06,15,19,.48,4,-6),(1.39,15,19,.48,4,-6),
        (1.78,30,31,.53,12,4),(2.02,27,24,.63,14,-7),
        (2.24,14,15,.79,17,-10),(2.48,0,0,.94,24,7),
        (2.74,0,0,.94,32,13),(3.19,0,0,.94,18,0)])
    gaze_x, gaze_y, shut, tilt, drop, smile = track(t, [
        (0,0,0,0,0,0,0),(.39,10,8,.05,1.2,1,0),(.71,-4,9,.05,.4,2,0),
        (1.08,0,10,.18,-2.2,-1,0),(1.32,2,10,.30,-1.4,0,0),
        (1.75,6,10,.08,.5,3,0),(2.13,12,8,.20,2.6,2,0),
        (2.57,1,9,.03,.4,3,.8),(2.78,0,8,.05,.1,3,.78),
        (3.11,10,7,.08,1.4,1,.30),(3.4,0,0,0,0,0,0)])
    grip = between(t,.04,.39)*(1-between(t,3.1,3.39))
    reveal = between(t,.38,.75)*(1-between(t,2.89,3.16))
    left, right = np.array((near_x,near_y))+fingers(True,a), np.array((far_x,far_y))+fingers(False,b)
    return rig.render(u, hands=((near_x,near_y,"pinch",a,grip),(far_x,far_y,"pinch",b,grip)),
                      gaze=(gaze_x,gaze_y), closure=(shut,shut*.85), brow=(0,-2.2*smile),
                      tilt=tilt, drop=drop, mouth=smile,
                      between=lambda image, pad: cord_art(image, pad, left, right, shape, reveal))


class PaperStrip:
    """Three leaves of fixed width. The creases are actual hinges in projection."""

    def __init__(self, t):
        x, y, w, left_deg, right_deg, tilt = track(t, [
            (0,235,378,42,161,158,-9),(.38,222,357,50,158,157,-7),
            (.68,184,338,53,72,105,-4),(.93,171,331,55,17,25,-2),
            (1.29,173,331,55,20,27,-1),(1.64,174,332,55,91,26,-2),
            (1.92,180,333,55,165,25,0),(2.02,180,333,55,165,25,0),
            (2.29,182,331,55,164,96,1),(2.56,186,330,55,164,164,1),
            (2.75,187,325,54,165,164,-4),(3.01,186,317,54,165,164,-7),
            (3.46,186,318,54,164,164,-6),(3.65,193,337,52,164,164,-5),
            (3.94,225,364,49,170,168,-8),(4.2,236,376,47,170,169,-9)])
        p, q, roll = map(math.radians, (left_deg,right_deg,tilt))
        local_x = w*np.array((-.5-math.cos(p),-.5,.5,.5+math.cos(q)))
        depth = w*np.array((math.sin(p),0,0,math.sin(q)))
        # Fold tips lift toward the reader as they pass vertical. The slight
        # perspective expansion of the tip makes edge-on leaves read as paper.
        half_height = 31 + depth*.079
        self.upper, self.lower = [
            np.column_stack((x+local_x*math.cos(roll)-v*math.sin(roll),
                             y+local_x*math.sin(roll)+v*math.cos(roll)))
            for v in (-half_height-.29*depth, half_height-.29*depth)]
        self.shades = (math.sin(p), math.sin(q))
        self.stacked = ease((min(left_deg, right_deg)-115.)/48.)

    def grips(self):
        # A folded note is read by holding its lower corners. The open palms
        # leave its upper half exposed even when the character is only 100px tall.
        level = .57+.24*self.stacked
        edges = self.upper*(1-level)+self.lower*level
        # After each folding thumb reaches the hinge it slides to the fixed
        # edge; the gloves therefore never cross through one another.
        near = edges[0] if edges[0,0] < edges[1,0]+5 else edges[1]+[5,0]
        far = edges[3] if edges[3,0] > edges[2,0]-5 else edges[2]-[5,0]
        return near, far

    def paint(self, layer, pad, reveal):
        if reveal <= 0:
            return
        upper, lower = self.upper+pad, self.lower+pad
        corners = np.vstack((upper,lower))
        left, top = np.floor(corners.min(axis=0)-5).astype(int)
        right, bottom = np.ceil(corners.max(axis=0)+5).astype(int)
        tile = Image.new("RGBA", (right-left,bottom-top))
        draw = ImageDraw.Draw(tile)
        upper, lower = upper-[left,top], lower-[left,top]
        for i in (1,0,2):
            shade = .03 if i==1 else self.shades[0 if i==0 else 1]
            amount = int(36*shade)+(8 if i==0 else 0)
            color = (245-amount,218-amount,166-amount//2,255)
            quad = [tuple(p) for p in (upper[i],upper[i+1],lower[i+1],lower[i])]
            draw.polygon(quad,fill=color)
            draw.line(quad+[quad[0]],fill="#65463e",width=5,joint="curve")
            crease = upper[i]+(upper[i+1]-upper[i])*.035
            foot = lower[i]+(lower[i+1]-lower[i])*.035
            draw.line((tuple(crease*.9+foot*.1),tuple(crease*.12+foot*.88)),fill="#f7e7c9",width=2)
        if self.stacked > .05:
            # The three bottom edges register one after another as the last
            # leaf closes. Keep this detail at the free edge, away from the eyes.
            for n in (1, 2):
                a, b = lower[1]+[1,n*1.6*self.stacked], lower[2]+[-1,n*1.6*self.stacked]
                draw.line((tuple(a),tuple(b)),fill="#9f7454" if n==1 else "#6d4d40",width=2)
        # The folded note slips out between the gloves; only its exposed
        # portion is visible. Its silhouette never fades in or shrinks to a dot.
        cut = round((bottom-top)*reveal)
        if cut:
            layer.alpha_composite(tile.crop((0,0,right-left,cut)), (left,top))


def fold_gesture(rig, u):
    t = 4.2*u
    paper = PaperStrip(t)
    a, b = track(t, [(0,0,0),(.45,-4,-10),(.94,-12,6),(1.69,12,1),
                     (1.95,6,0),(2.36,2,-19),(2.67,0,-7),(3.47,-5,-9),
                     (3.95,-7,-14),(4.2,0,0)])
    near, far = paper.grips()
    near -= fingers(True,a)
    far -= fingers(False,b)
    grip = between(t,0,.39)*(1-between(t,3.87,4.20))
    near = (1-grip)*np.array(NEAR_REST)+grip*near
    far = (1-grip)*np.array(FAR_REST)+grip*far
    gaze_x, gaze_y, shut, tilt, drop, smile = track(t, [
        (0,0,0,0,0,0,0),(.37,11,10,.03,1,3,0),(.82,-10,10,.06,-2,1,0),
        (1.17,10,9,.04,-1.2,0,0),(1.42,-8,10,.12,-1.8,0,0),
        (1.97,-5,9,.18,0,1,0),(2.33,10,9,.08,2,1,0),(2.62,4,10,.2,.7,1,0),
        (2.96,2,11,.48,4.5,10,.25),(3.30,2,11,.56,5.5,14,.38),
        (3.49,1,10,.38,3.8,10,.52),(3.70,6,8,.07,1.2,1,.58),
        (3.95,9,8,.04,1.1,0,.16),(4.2,0,0,0,0,0,0)])
    reveal = between(t,.28,.54)*(1-between(t,3.72,3.98))
    return rig.render(u, hands=((*near,"pinch",a,grip),(*far,"pinch",b,grip)),
                      gaze=(gaze_x,gaze_y), closure=(shut*.9,shut), brow=(0,1.7*shut),
                      tilt=tilt, drop=drop, mouth=smile,
                      between=lambda image, pad: paper.paint(image,pad,reveal))


def prop_frames(sheet, name, count):
    """Yield registered RGBA poses. Both ends match the common neutral painting."""
    render = {"thread": thread_gesture, "fold": fold_gesture}[name]
    rig = ThoughtRig(sheet)
    for i in range(count):
        yield render(rig, i/(count-1))
