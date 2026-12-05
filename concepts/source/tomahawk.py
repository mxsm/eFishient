"""Draw the Walklight motorcycle in a common turntable space.

Run with an output directory to write both transparent pack pages and print
their clip records. The front view is shared by both travel directions.
"""

import argparse
import json
import math
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageOps

from build_animation import ASSETS, cut, front_projection, key, painted_lenses


SIZE = (192, 152)
SCALE = 4
TAU = math.tau
INK = "#202039"
TIRE = "#393443"
CREAM = "#fff3c5"
MINT = "#89e8b4"
NAVY = "#374a86"
METAL = "#b1c7ec"
BODY_YELLOW = "#ffd326"


def hull(points):
    """Convex silhouette of all the projected profiles of one solid."""
    points = sorted(set(points))

    def half(vertices):
        result = []
        for x, y in vertices:
            while len(result) >= 2:
                a, b = result[-2:]
                if (b[0]-a[0])*(y-a[1]) > (b[1]-a[1])*(x-a[0]):
                    break
                result.pop()
            result.append((x, y))
        return result

    return half(points)[:-1] + half(reversed(points))[:-1]


def curve(points, steps=12):
    control = np.array(points, dtype=float)
    t = np.linspace(0, 1, steps)[:, None]
    a, b, c, d = control
    return (1-t)**3*a + 3*(1-t)**2*t*b + 3*(1-t)*t**2*c + t**3*d


class View:
    def __init__(self, turning):
        self.turn = turning
        angle = math.radians(14 + 76*turning)
        self.side = math.cos(angle)
        self.front = math.sin(angle)
        self.center = (SIZE[0]-1)/2 + 9*(1-turning)
        self.image = Image.new("RGBA", tuple(v*SCALE for v in SIZE))
        self.draw = ImageDraw.Draw(self.image)

    def project(self, point):
        x, h, z = point
        depth = x*self.front + z*self.side
        return self.center + x*self.side - z*self.front, 130 - h*.991 + depth*.131

    def points(self, coordinates):
        return [(round(x*SCALE), round(y*SCALE)) for x, y in coordinates]

    def polygon(self, coordinates, fill, stroke=None, width=1):
        xy = self.points(coordinates)
        self.draw.polygon(xy, fill)
        if stroke:
            self.draw.line(xy + xy[:1], stroke, round(width*SCALE), joint="curve")

    def shape(self, coordinates, fill, stroke=None, width=1):
        self.polygon([self.project(p) for p in coordinates], fill, stroke, width)

    def line(self, coordinates, color, width):
        xy = self.points(coordinates)
        radius = width*SCALE/2
        self.draw.line(xy, color, max(1, round(width*SCALE)), joint="curve")
        for x, y in [xy[0], xy[-1]]:
            self.draw.ellipse((x-radius,y-radius,x+radius,y+radius),color)

    def tube(self, path, layers):
        xy = [self.project(p) for p in path]
        for color, width in layers:
            self.line(xy, color, width)

    def oval(self, center, radii, fill, stroke=None, width=1):
        x, y = center
        rx, ry = radii
        box = [round(v*SCALE) for v in (x-rx, y-ry, x+rx, y+ry)]
        self.draw.ellipse(box, fill, stroke, max(1,round(width*SCALE)))


def wheel(view, axle, z, radius, phase):
    """Rounded twin tires, a crescent in each turning hub and rolling tread."""
    # Positive height is up; clockwise travel to screen right decreases angle.
    phase = -phase
    angles = np.linspace(0, TAU, 58, endpoint=False)

    def ring(offset, rad, values=angles):
        return [(axle+rad*math.cos(a), radius+rad*math.sin(a), z+1.26*offset) for a in values]

    bands = [(-5, .82), (-4.6, .93), (-3.4, 1), (1.3, 1), (4.3, .96), (5.6, .85)]
    outline = hull([view.project(p) for dep,r in bands for p in ring(dep, radius*r)])
    view.polygon(outline, TIRE, INK, 1.35)
    shoulder = hull([view.project(p) for dep,r in bands[-3:] for p in ring(dep, radius*r)])
    view.polygon(shoulder, "#47404c")
    # Circumferential tread marks turn across the crown, visible even head-on.
    for i in range(7):
        a = phase + i*TAU/7
        if math.cos(a)*view.front - .13*math.sin(a) > .12:
            view.tube([ring(dep, radius*r, [a+shift])[0] for dep,r,shift in
                       [(-2.8,.998,-.035),(-.5,1,0),(2.5,.982,.06)]],
                      [("#5a5260", .7)])
    # A wheel disc disappears edge-on when its outer sidewall occludes it.
    if view.side > .14:
        def disc(r, color, stroke=None):
            view.shape(ring(5.8, radius*r), color, stroke, 1)

        disc(.72, "#889acb", INK)
        disc(.66, "#c3d8f3")
        sweep = np.linspace(phase+.35, phase+3.7, 26)
        crescent = ring(5.85, radius*.56, sweep)
        for t, a in reversed(list(enumerate(sweep))):
            thickness = math.sin(math.pi*t/(len(sweep)-1))*.24
            crescent += ring(5.85, radius*(.56-thickness), [a])
        view.shape(crescent, "#3977cb")
        disc(.155, "#647daa", INK)
        disc(.075, CREAM)
    for a in (phase+.4, phase+3.25):
        path = ring(3.3, radius*.967, np.linspace(a, a+.53, 9))
        if math.cos(a+.26)*view.front + .6*view.side > .08:
            view.tube(path, [(CREAM, 1.05)])


def tank(view, bounce):
    # Longitudinal stations of the yellow bodywork, lofted over the V10.
    stations = [(-39,24,3,5),(-29,27,8,6),(-13,31,12,9),
                (7,35,14,12),(24,38,13,13),(34,39,11,10),(40,39,8,8)]
    angles = np.linspace(0, TAU, 33)
    rings = [[(x, cy+bounce+ry*math.sin(a), rz*math.cos(a)) for a in angles]
             for x,cy,rz,ry in stations]
    view.polygon(hull([view.project(p) for r in rings for p in r]), INK, INK, 1.8)
    faces = []
    for near, far in zip(rings, rings[1:]):
        for i in range(len(angles)-1):
            a = (angles[i]+angles[i+1])/2
            light = math.sin(a)
            color = ("#fff5b4" if light>.98 else "#ffe75c" if light>.83 else
                     BODY_YELLOW if light>.12 else "#dca319" if light>-.65 else "#97641b")
            face = [near[i],far[i],far[i+1],near[i+1]]
            depth = sum(x*view.front+z*view.side for x,_,z in face)/4
            faces.append((depth, face, color))
    faces.append((43*view.front, rings[-1][:-1], "#f3bd22"))
    for _,face,color in sorted(faces,key=lambda f:f[0]):
        view.shape(face,color)
    for z in (-1,1):
        for x in (24,27.5,31):
            view.tube([(x-2,45+bounce,z*10.8),(x,48.2+bounce,z*8.7)],
                      [("#3c4d76",1.25)])


def motor(view, bounce):
    """Read as a single exposed engine bank; individual pipes catch the light."""
    for side in (-1,1):
        z = 11*side
        block = [(-21,13+bounce,z),(24,13+bounce,z),(27,30+bounce,z),(-16,31+bounce,z)]
        view.shape(block, "#647da6", INK, 1.2)
        for i in range(5):
            x = -16 + i*7.5
            path = curve([(x+4,30+bounce,z),(x-1,28+bounce,z+3*side),
                          (x+2,12+bounce,z+3*side),(x-6,12+bounce,z+3*side)])
            view.tube(path, [(INK,5.9),("#7893be",4.6),("#d7e8fa",2.65)])
            view.tube(path[2:7],[(CREAM,.9)])


def lamp(view, center):
    x,h,z = center
    # Round front lamps have thickness in the direction of travel.
    proj = view.project(center)
    rx = 2.3 + 1.6*view.front
    view.oval(proj,(rx+1.1,4.75),INK)
    view.oval(proj,(rx,3.8),"#ffce4e")
    view.oval((proj[0]-.3*view.side,proj[1]-.4),(rx*.66,2.6),CREAM)


class Rider:
    def __init__(self):
        source = Image.open(ASSETS / "source/walklight-walk.png").convert("RGBA")
        top = key(source, (139,3,376,571))
        self.case = cut(top, [(0,0),(376,0),(376,256),(287,256),(290,281),
                              (298,294),(306,312),(307,332),(299,348),(294,353),
                              (292,407),(276,421),(245,427),(173,430),(110,427),
                              (91,413),(90,367),(88,329),(85,278),(0,278)])
        self.back, self.glass = painted_lenses(self.case)

    def draw_case(self, view, beat, bounce):
        turn = view.turn
        art = front_projection(self.case,self.back,self.glass,turn) if turn else self.case
        # Ride on the saddle and allow a small suspension-induced rock at the top.
        seat = view.project((-16,45+bounce,0))
        tilt = (-4 + 1.1*math.sin(beat) + 11*math.sin(math.pi*turn))*(1-turn)
        scale = .177*SCALE
        theta = math.radians(tilt)
        c, s = math.cos(theta)/scale, math.sin(theta)/scale
        tx, ty = seat[0]*SCALE,seat[1]*SCALE
        matrix = (c,s,190-tx*c-ty*s,-s,c,423+tx*s-ty*c)
        view.image.alpha_composite(art.transform(view.image.size,Image.Transform.AFFINE,
                                                 matrix,Image.Resampling.BICUBIC))


def limbs(view, bounce, side, arm):
    z = side
    if arm:
        wrist = (14,49+bounce,z*18)
        path = curve([(-17,54+bounce,z*16),(-17,45+bounce,z*19),
                      (0,48+bounce,z*18),wrist])
        view.tube(path, [(INK,6.5),(NAVY if side>0 else "#293455",4.7)])
        x,y = view.project(wrist)
        view.oval((x,y),(4.9,4.0),"#ffdfa0",INK,.95)
        view.oval((x-.5,y-.5),(3.55,2.4),CREAM)
        for k in (-.8,.85):
            view.line([(x+k,y+.65),(x+k+.35,y+1.7)],"#997e69",.52)
        return
    # Bent knee and near boot register against the same sprung footpeg.
    path = [(-19,42+bounce,z*6),(-6,33+bounce,z*14),(-12,25+bounce,z*18.8)]
    view.tube(path,[(INK,6.9),(NAVY,5.1)])
    foot = [(-17,27.3),(-11.7,28.7),(-8,28.1),(-9,23.5),(-4.5,23.1),
            (-1.2,21.8),(-.3,19.3),(-1.7,17.9),(-16.8,18.1),(-18.2,20.4)]
    view.tube([(-12,17.6+bounce,side*12),(-12,17.6+bounce,side*21)],
              [(INK,2.7),("#cadaef",1.65)])
    shoe = hull([view.project((x,h+bounce,z*w)) for x,h in foot for w in (16,21)])
    view.polygon(shoe,"#ffbd27",INK,1.1)
    view.tube([(-15.3,19+bounce,z*21),(-3.1,19+bounce,z*21)],
              [("#a46c25",.74)])
    view.tube([(-8.4,22.7+bounce,z*21),(-5.7,22.5+bounce,z*21)],
              [(CREAM,.8)])


def stream(view, beat):
    strength = max(0, 1-view.turn)
    if strength < .04:
        return
    rear_x, rear_y = view.project((-55,9,0))
    reach = (28 + 2.4*math.sin(beat))*strength
    tail_angle = math.sin(math.pi*view.turn)
    def ribbon(u, v):
        return rear_x-u, rear_y + v - 13*tail_angle*(u/max(1,reach))**2
    for lift, length, color, pulse in [(-.1,1.28,MINT,0),(-2.8,1.15,CREAM,1.4)]:
        points = [(0,lift-2.1*strength)]
        for j in range(1,13):
            t = j/12
            points.append((reach*length*t,lift - 2.1*strength*(1-t)
                           - 1.8*math.sin(t*3.4+beat+pulse)*t*strength))
        for j in range(12,-1,-1):
            t = j/12
            points.append((reach*length*t,lift + 1.85*strength*(1-t)
                           - 1.8*math.sin(t*3.4+beat+pulse)*t*strength))
        view.polygon([ribbon(u,v) for u,v in points],color)
    for offset in (0,.5):
        age = (beat/TAU+offset)%1
        radius = 2.3*math.sin(math.pi*age)*strength
        if radius<.12:
            continue
        x,y = ribbon(reach*(.48+age*.76),4+1.3*age)
        view.oval((x,y),(1.3*radius,radius),CREAM,"#7e8799",.55)


def frame(rider, phase, turn):
    view = View(turn)
    beat = TAU*phase
    bounce = .62*math.sin(beat*2)*(1-turn)
    stream(view,beat)
    # The two axle shadows merge as the front axle occludes the rear.
    for axle,r in [(-43,21),(44,24)]:
        x,y = view.project((axle,0,0))
        view.oval((x,y+.3),(12+12*view.side,2.2), (31,28,53,58))
    wheel(view,-43,-7.8,21,beat)
    limbs(view,bounce,-1,False)
    wheel(view,-43,7.8,21,beat)
    for z in (-10.5,10.5):
        view.tube([(-43,21,z),(-15,22+bounce,z)],[(INK,4.4),(METAL,2.8)])
    motor(view,bounce)
    tank(view,bounce)
    view.tube([(-30,34+bounce,0),(-23,39+bounce,0),(-13,40+bounce,0)],
              [(INK,9),("#484454",6)])
    limbs(view,bounce,1,False)
    for side in (-1,1):
        view.tube([(21,40+bounce,side*4),(17,48+bounce,side*9),(14,49+bounce,side*20)],
                  [(INK,2.9),("#c5d7ef",1.7)])
    limbs(view,bounce,-1,True)
    rider.draw_case(view,beat,bounce)
    limbs(view,bounce,1,True)
    # A frontal chassis hides the rear axle. The paired tires are separated
    # by a narrow but visible gap at the apex.
    wheel(view,44,-7.8,24,beat)
    wheel(view,44,7.8,24,beat)
    for side in (-1,1):
        for h, finish in ((21,METAL),(27,BODY_YELLOW)):
            path = [(22,h+bounce,side*14),(43,h-1,side*12)]
            view.tube(path,[(INK,3.2),(finish,2.15)])
        lamp(view,(39,48+bounce,side*4.4))
    result = view.image.resize(SIZE,Image.Resampling.LANCZOS)
    # Settle into the same centred frontal cel to avoid a twitch when the
    # player mirrors the image at the exact direction reversal.
    if turn>.90:
        left = result.crop((0,0,SIZE[0]//2,SIZE[1]))
        neutral = result.copy()
        neutral.paste(ImageOps.mirror(left),(SIZE[0]//2,0))
        t = (turn-.9)/.1
        result = Image.blend(result, neutral, min(1,t*t*(3-2*t)))
    return result


def write_atlas(output, name, frames, columns):
    page = Image.new("RGBA", (columns*SIZE[0], math.ceil(len(frames)/columns)*SIZE[1]))
    for i,image in enumerate(frames):
        page.paste(image,(i%columns*SIZE[0],i//columns*SIZE[1]))
    filename = name + ".png"
    page.save(output / filename, optimize=True)
    return dict(name=name,atlas=filename,frameSize=list(SIZE),columns=columns,
                frames=list(range(len(frames))),fps=60)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    rider = Rider()
    cruise = [frame(rider,i/60,0) for i in range(60)]
    turns = [cruise[0]]
    for i in range(1,31):
        t = i/30
        turns.append(frame(rider,.48*t*(2-t),t))
    clips = [write_atlas(args.output,"ride_tomahawk",cruise,10),
             write_atlas(args.output,"turn_ride_tomahawk",turns,8)]
    print(json.dumps(clips))


if __name__ == "__main__":
    main()
