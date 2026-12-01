"""Paint the solo hammer's impact, flying scale and cooling embers."""

from dataclasses import dataclass
import math
import random

from PIL import Image, ImageDraw, ImageFilter

from solo_forge_keys import SIZE


IMPACT = 27
ZOOM = 3


@dataclass(frozen=True)
class Spark:
    start: float
    life: int
    origin: complex
    reach: float
    loft: float
    drop: float
    width: float
    front: bool
    chip: bool
    fork: bool

    def position(self, age):
        u = max(0, age) / self.life
        # Horizontal drag, then a gravity-driven fall. A near fragment can
        # cross the front of the anvil while an upward jet clears the hammer.
        x = self.reach * (1 - math.exp(-1.7*u)) / (1 - math.exp(-1.7))
        y = self.drop*u - 4*self.loft*u*(1-u)
        return self.origin + complex(x, y)


def emit_sparks():
    rng = random.Random(427)
    sparks = []
    # Each fan has its own depth, launch angles and silhouette. Stratify the
    # reaches so the fastest streaks do not all land in the same few pixels.
    # count, reach range, loft range, landing height below iron, life, front, chip
    fans = (
        (10, (32, 58), (13, 53), (-6, 20), (9, 16), False, False),
        (9, (-86, -36), (12, 50), (4, 35), (10, 17), False, False),
        (7, (-26, 26), (44, 76), (-8, 21), (12, 18), False, False),
        (6, (29, 57), (3, 19), (28, 53), (10, 18), True, True),
        (6, (-70, -24), (3, 17), (24, 52), (10, 18), True, True),
        (5, (-48, 48), (24, 48), (24, 54), (15, 20), False, True),
    )
    for count, spread, heights, drops, lives, front, chip in fans:
        for i in range(count):
            reach = spread[0] + (spread[1]-spread[0])*(i+rng.random())/count
            edge = 213 if reach < 0 else 230
            origin = complex(edge + rng.uniform(-3, 3), 165 + rng.uniform(-.9, .9))
            # Some metal has already cleared the hammer in the first exposure.
            # Hotter fast splinters lead; heavier chips follow in small groups.
            start = rng.uniform(.3, 3.8) if chip else rng.uniform(-1.6, 2.2)
            width = rng.uniform(3.0, 5.1) if chip else rng.uniform(2.2, 4.1)
            sparks.append(Spark(start, rng.randint(*lives), origin, reach,
                                rng.uniform(*heights), rng.uniform(*drops), width,
                                front, chip, not chip and i == 2))
    # Larger foreground flakes carry the silhouette at desktop size. The
    # left-hand glancing streaks emerge in front of the billet and the short
    # upper ones read against the steel even while the head is still down.
    for reach, loft, drop, delay, life, width in (
        (-73,21,24,-1.5,15,4.8), (-62,8,48,-1.2,17,5.2),
        (-48,42,12,-.9,15,4.0), (-24,63,28,-.6,17,3.8),
        (42,64,23,-1.7,17,4.6), (58,23,48,-1.2,16,5.0),
        (49,8,40,-.3,14,4.4), (37,43,45,.7,18,4.2),
    ):
        origin = complex(213 if reach < 0 else 231, 166)
        sparks.append(Spark(delay, life, origin, reach, loft, drop,
                            width, True, False, False))
    return sparks


SPARKS = emit_sparks()
LAST_SPARK = IMPACT + math.ceil(max(s.start+s.life for s in SPARKS))


def pixels(vertices):
    return [(round(z.real*ZOOM), round(z.imag*ZOOM)) for z in vertices]


def splinter(pen, tail, tip, width, heat, chip=False):
    delta = tip-tail
    normal = 1j*delta / max(abs(delta), .01)
    middle = tail + delta*(.50 if chip else .66)
    # Dark copper rims keep the silhouette visible on a light desktop; a
    # shorter gold face reads as hot metal when the desktop is dark.
    half = width/2
    outline = (tail, middle-normal*half, tip, middle+normal*half)
    opacity = min(255, round(48+300*heat))
    rim = (round(165+86*heat), round(46+65*heat), 21, opacity)
    pen.polygon(pixels(outline), fill=rim)
    spine = (tail+delta*.20, middle-normal*(half*.54), tip,
             middle+normal*(half*.32))
    pen.polygon(pixels(spine), fill=(round(208+47*heat), round(80+142*heat),
                                     round(30+105*heat), opacity))
    if heat > .65:
        pen.line(pixels((middle, tip)), fill=(255,231,153,opacity),
                 width=max(2, round(width*ZOOM*.27)))


# Asymmetric wedges erupt around the two exposed edges of the hammer face.
# The first exposure shows their roots; the second shows only the broken tips.
REAR_RAYS = (
    (-36-10j,3.4), (-29-25j,4.1), (-13-30j,3.2), (-23+6j,2.9),
    (7-38j,3.6), (19-30j,3.1), (35-21j,4.8), (53-10j,3.4),
    (26+6j,3.3),
)
FRONT_RAYS = ((-42-17j,4.0), (-49+3j,3.8), (-28+18j,3.6),
              (10-27j,3.5), (25-16j,3.0), (39+13j,4.0))


def spark_layers(tick):
    size = (SIZE[0]*ZOOM, SIZE[1]*ZOOM)
    back, front = Image.new("RGBA", size), Image.new("RGBA", size)
    rear_pen, near_pen = ImageDraw.Draw(back), ImageDraw.Draw(front)
    since_impact = tick-IMPACT
    if since_impact in (0, 1):
        for pen, rays in ((rear_pen, REAR_RAYS), (near_pen, FRONT_RAYS)):
            for direction, width in rays:
                edge = complex(212 if direction.real < 0 else 231, 165)
                tail = edge + direction*(.08 if since_impact == 0 else .54)
                tip = edge + direction*(.86 if since_impact == 0 else 1.09)
                splinter(pen, tail, tip, width*(1-.25*since_impact), .98-.20*since_impact)

    for spark in SPARKS:
        age = since_impact-spark.start
        if not 0 <= age < spark.life:
            continue
        u = age/spark.life
        heat = (1-u**1.7)**.80
        pen = near_pen if spark.front else rear_pen
        tip = spark.position(age)
        exposure = (.82 if spark.chip else 2.5) * (.65+.72*heat)
        tail = spark.position(age-exposure)
        tangent = tip - spark.position(age-.25)
        direction = tangent/max(.01, abs(tangent))
        # As sparks slow near the apex, their silhouette resolves into chips.
        if abs(tip-tail) < 2.4:
            tail = tip-direction*2.4
        width = spark.width * (.50+.60*heat)
        if spark.chip:
            width *= .75+.25*math.cos(age*1.19+spark.reach)
        splinter(pen, tail, tip, width, heat, spark.chip)
        if spark.fork and 3 < age < 8:
            # A hot flake splits in flight. Both tips start on the parent arc.
            drift = (age-3)*complex(-.65 if spark.reach > 0 else .65, -1.65)
            splinter(pen, tip + drift - direction*3.6, tip + drift,
                     2.4, (8-age)/6)

    if since_impact == 0:
        seam = pixels((209+165.5j, 219+164.6j, 233+164.5j))
        near_pen.line(seam, fill=(255,214,125,240), width=3*ZOOM)
        near_pen.line(seam, fill=(255,255,230,255), width=ZOOM+1)
    if since_impact < 5:
        # A short-lived bloom belongs only to the hot ejecta, behind the
        # hammer. The white contact seam stays sharp in the foreground.
        glow = back.filter(ImageFilter.GaussianBlur(2.2*ZOOM))
        glow.putalpha(glow.getchannel("A").point(lambda a: a*.58))
        glow.alpha_composite(back)
        back = glow
    return tuple(layer.resize(SIZE, Image.Resampling.LANCZOS) for layer in (back,front))
