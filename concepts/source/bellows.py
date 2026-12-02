"""Bake the 60 Hz Walklight bellows and render the same performance at film size.

python -B concepts/source/bellows.py OUTDIR
python -B concepts/source/bellows.py --frames OUTDIR --width 1920
"""
import argparse
import json
import math
from pathlib import Path

import numpy as np
from PIL import Image


MASTER = Path(__file__).resolve().parents[2] / "assets/source/bellows/master.png"
FPS = 60
COUNT = 132
CELL = (256, 164)
COLUMNS = 12
# Room for the upper lamp to rock about the hips without cropping the brass ring.
CAMERA = (-60, -74, 1900, 846)
SOURCE_SIZE = (1862, 845)
GRIP = 398 + 541j
HIP = 243 + 512j
SHAFT_CUT = 478
SHAFT_LIP = 703
ACTOR_BOX = (-60, -74, 703, 832)
FIRE_BOX = (1354, 65, 1838, 489)
TAU = math.tau


def smooth(t):
    t = np.clip(t, 0., 1.)
    return t * t * (3. - 2. * t)


def piston(tick):
    """Extension and signed speed of a double-acting piston, in stroke units.

    The slower draw takes 75 ticks and the forward drive 57. Each reversal
    passes through zero velocity; no repeated exposure is needed for a hold.
    """
    t = (tick - 116.) % COUNT
    if t < 75.:
        angle = math.pi * t / 75.
        return (1. - math.cos(angle)) / 2., math.sin(angle) * 57. / 75.
    angle = math.pi * (t - 75.) / 57.
    return (1. + math.cos(angle)) / 2., -math.sin(angle)


def air_at(tick):
    # Both sides of the piston feed the fire. Short, causal response kernels
    # give the charcoal, flame root and flame tip different thermal inertia.
    def after(delay, span):
        samples = [abs(piston(tick - delay - i * span)[1]) for i in range(4)]
        return sum(v * w for v, w in zip(samples, (.43, .30, .18, .09)))
    coals = after(0., .6)
    root = after(3., 1.1)
    tip = after(10., 2.8)
    return root, tip, coals


def cells(box, step):
    """Regular destination grid and Pillow's per-quad destination rectangles."""
    l, t, r, b = box
    xs = np.r_[np.arange(l, r, step), r]
    ys = np.r_[np.arange(t, b, step), b]
    x, y = np.meshgrid(xs, ys)
    rectangles = list(zip((x[:-1, :-1] - l).flat, (y[:-1, :-1] - t).flat,
                          (x[1:, 1:] - l).flat, (y[1:, 1:] - t).flat))
    return x + 1j * y, rectangles


def warp(image, box, rectangles, uv):
    l, t, r, b = box
    quads = np.stack((uv[:-1, :-1], uv[1:, :-1], uv[1:, 1:], uv[:-1, 1:]), axis=2)
    coordinates = np.stack((quads.real, quads.imag), axis=-1).reshape(-1, 8).tolist()
    return image.transform((r-l, b-t), Image.Transform.MESH, list(zip(rectangles, coordinates)),
                           Image.Resampling.BICUBIC)


def inverse_skin(grid, source, target):
    """Local similarity fits keep the enamel, gloves and boots in their own shapes."""
    weight = 1. / (45. + abs(grid[..., None] - target)**2)**1.55
    weight /= weight.sum(axis=-1, keepdims=True)
    p = (weight * target).sum(axis=-1)
    q = (weight * source).sum(axis=-1)
    z = target - p[..., None]
    fit = (weight * (source - q[..., None]) * z.conj()).sum(axis=-1)
    scale = np.clip(abs(fit) / np.maximum((weight * abs(z)**2).sum(axis=-1), 1.e-8), .78, 1.22)
    return q + (grid - p) * fit / np.maximum(abs(fit), 1.e-8) * scale


def elbow_at(shoulder, wrist, upper, lower, bend):
    """Two-bone arm with a fixed bend side for the entire pump cycle."""
    axis = wrist - shoulder
    distance = max(abs(axis), 1.)
    # Distribute a small extension between both painted sleeves at full reach.
    reach = np.clip(distance / (upper + lower - 3.), 1., 1.25)
    upper, lower = upper * reach, lower * reach
    along = np.clip((upper**2 - lower**2 + distance**2) / (2. * distance), 0., upper)
    across = math.sqrt(max(upper**2 - along**2, 0.))
    return shoulder + axis / distance * (along + bend * 1j * across)


class Figure:
    def __init__(self, image):
        # In this master, the tools separate cleanly just beyond the right glove.
        # Erase the telescoping half of the rod here; it is drawn behind the
        # clamp from a moving strip of original steel in render().
        self.ink = image.crop((0, 0, 592, 831))
        self.ink.paste((0, 0, 0, 0), (SHAFT_CUT, 523, self.ink.width, 570))
        self.ink.paste((0, 0, 0, 0), (566, 510, self.ink.width, 523))
        self.grid, self.quads = cells(ACTOR_BOX, 14)
        # The painted chamfer of the fixed guide begins just before x=703.
        # Extend from clean steel so pulling the rod never reveals a second lip.
        rod = image.crop((SHAFT_CUT-8, 517, 686, 570))
        self.steel = Image.new("RGBA", (rod.width * 2, rod.height))
        self.steel.paste(rod)
        self.steel.paste(rod.transpose(Image.Transpose.FLIP_LEFT_RIGHT), (rod.width, 0))
        # Mild warmer bounce on the furnace-facing glove and lower enamel rim.
        y, x = np.mgrid[:self.ink.height, :self.ink.width]
        glove = np.exp(-((x-530)/44)**2 - ((y-470)/44)**2)
        rim = np.exp(-((x-402)/24)**2 - ((y-433)/33)**2)
        self.reflection = Image.fromarray(np.uint8(56 * glove + 32 * rim))

    def render(self, tick, coals):
        extension, _ = piston(tick)
        body_extension, body_speed = piston(tick + 4.0)
        stroke = 103. - 184. * extension
        slide = stroke * (1. + .003j)
        weight = .49 - body_extension
        angle = math.radians(10.8 * weight)
        turn = complex(math.cos(angle), math.sin(angle))
        hip_shift = 70. * weight + 1j * (7. * abs(body_speed) + 7. * (1. - body_extension))

        def housing(p):
            return HIP + hip_shift + (p - HIP) * turn

        src, dst = [], []
        def pin(p, q):
            src.append(p)
            dst.append(q)

        # Rings of pins keep the casing, lenses and their facial features rigid.
        for p in (273+12j, 232+55j, 320+58j, 158+117j, 251+94j, 379+100j, 434+143j,
                  137+205j, 278+170j, 381+163j, 408+220j, 232+242j, 338+271j,
                  151+319j, 231+334j, 416+302j, 103+405j, 156+390j, 233+376j,
                  310+381j, 375+399j, 329+435j, 258+448j, 394+441j, 245+485j):
            pin(p, housing(p))
        # Planted soles, with progressively more freedom toward each knee.
        for x in (16, 95, 175, 337, 416, 525):
            for y in (728, 784, 805):
                pin(x + 1j*y, x + 1j*y)
        for p, fraction in ((112+625j, .13), (147+576j, .36), (187+534j, .72),
                            (394+657j, .11), (366+608j, .49), (325+550j, .76)):
            pin(p, p + fraction * hip_shift + (weight * (16. + 7j) if p.real > 300 else 0.))
        # Hands, ferrule, wooden handle and the cut under the sliding rod all
        # follow one rigid carriage. The sockets and elbows are independent.
        for p in (233+635j, 252+615j, 281+596j, 327+592j, 337+568j, 366+560j,
                  395+542j, 421+525j, 434+513j, 466+489j, 505+478j,
                  536+459j, 546+444j, 495+426j, 449+445j, 464+543j, 478+543j):
            pin(p, p + slide)
        for shoulder, elbow, wrist, bend in (
                (155+449j, 142+508j, 232+566j, +1),
                (407+368j, 455+375j, 483+417j, -1)):
            root, end = housing(shoulder), wrist + slide
            mid = elbow_at(root, end, abs(shoulder-elbow), abs(elbow-wrist), bend)
            pin(shoulder, root)
            pin(elbow, mid)
            pin((shoulder+elbow)/2., (root+mid)/2.)
            pin((elbow+wrist)/2., (mid+end)/2.)
            pin(wrist, end)
        uv = inverse_skin(self.grid, np.asarray(src), np.asarray(dst))
        # Pin the shaft cut and nearby glove pixels exactly. At the other end
        # of the arm the mesh can flex without skewing the grip or its steel.
        local = self.grid - slide
        grip_axis = (540+445j) - (235+635j)
        along = np.clip(((local - (235+635j)) * grip_axis.conjugate()).real / abs(grip_axis)**2, 0., 1.)
        distance = abs(local - ((235+635j) + along * grip_axis))
        hand = 1. - smooth((distance - 27.) / 38.)
        shaft = (1. - smooth((abs(local.imag - 544.) - 23.) / 18.)) * smooth((local.real-422.)/34.)
        mix = np.maximum(hand, shaft)
        uv = uv * (1.-mix) + local * mix
        # The planted rubber outline is identical even where the ankle flexes.
        sole = smooth((self.grid.imag - 690.) / 39.)
        uv = uv * (1.-sole) + self.grid * sole
        tint = Image.new("RGBA", self.ink.size, (255, 168, 60))
        tint.putalpha(self.ink.getchannel("A"))
        strength = self.reflection.point(lambda v: round(v * coals))
        ink = Image.composite(tint, self.ink, strength)
        return warp(ink, ACTOR_BOX, self.quads, uv), slide


class RimLight:
    """Bounce each side of the fire onto the facing iron lip and upper bricks."""

    BOX = (1334, 423, 1830, 636)

    def __init__(self, image):
        x0, y0, x1, y1 = self.BOX
        material = np.asarray(image.crop(self.BOX))
        y, x = np.ogrid[y0:y1, x0:x1]
        across = (x - 1581.) / 220.
        # The nearer edge of the oval opening is lower than its ends.
        lip_top = 442. + 38. * np.sqrt(np.maximum(0., 1. - across**2))
        below_lip = y - lip_top
        face = smooth((1.07 - abs(across)) / .16) * smooth((below_lip + 3.) / 8.)
        iron = np.exp(-((below_lip - 3.) / 15.)**2)
        bricks = .32 * np.exp(-((below_lip - 66.) / 39.)**2)
        # Raised edges and chips on the painted material catch more light.
        relief = .26 + .74 * material[:, :, 0] / 255.
        surface = face * (iron + bricks) * relief * (material[:, :, 3] / 255.)
        self.near = (surface * (1. - smooth((x - 1490.) / 180.))).astype(np.float32)
        self.far = surface.astype(np.float32) - self.near
        self.warm = np.array([33., 22., 8.], dtype=np.float32)

    def apply(self, scene, fire):
        # Sample actual luminous gas above the coal, excluding the painted rim.
        swatch = np.asarray(fire.resize((48, 42), Image.Resampling.BOX), dtype=np.float32)
        gas = swatch[:32, 5:37]
        radiance = np.maximum(gas[:, :, 0] - gas[:, :, 2], 0.) * gas[:, :, 3] / 255.**2
        left, right = (np.clip(area.sum() / 104., 0., 1.4)
                       for area in (radiance[:, :16], radiance[:, 16:]))
        light = self.near * (left - .65) + self.far * (right - .65)
        x0, y0, x1, y1 = self.BOX
        box = (x0-CAMERA[0], y0-CAMERA[1], x1-CAMERA[0], y1-CAMERA[1])
        surface = np.array(scene.crop(box))
        surface[:, :, :3] = np.clip(surface[:, :, :3] + light[:, :, None] * self.warm, 0, 255)
        scene.paste(Image.fromarray(surface), box[:2])


# Top outline of the charcoal charge under the painted flame, in the master.
# Below this cut the charcoal stays registered to the masonry when the flame bends.
FUEL = [(1354,455), (1398,421), (1422,404), (1444,407), (1451,406), (1469,419),
        (1490,423), (1506,429), (1517,411), (1537,397), (1553,402), (1567,414),
        (1594,399), (1611,395), (1628,401), (1643,418), (1658,399), (1678,390),
        (1695,394), (1709,406), (1731,406), (1746,421), (1770,415), (1810,454),
        (1838,473)]


def fuel_edge(x):
    return np.interp(x, *zip(*FUEL))


# Each row is a depth slice through the bed. Nozzles coincide with actual
# cracks in the painted charcoal. Positions, jet lengths and inclinations
# differ between the back row, the central draft and the nearer embers.
GAS_JETS = (
    ((1465, 423, 24, 119, 20), (1523, 418, 34, 186, 24),
     (1607, 413, 38, 239, 27), (1712, 417, 22, 104, -15)),
    ((1497, 441, 37, 149, 17), (1550, 443, 32, 285, 38),
     (1626, 438, 29, 191, -23), (1686, 435, 26, 143, -18)),
    ((1450, 448, 17, 82, 9), (1515, 456, 22, 104, 13),
     (1578, 456, 33, 153, 14), (1640, 449, 24, 114, -18)),
)

# Silhouettes of successively nearer rows of charcoal. The gas can pass in
# front of the first row while a closer black stone interrupts the same jet.
FUEL_ROWS = (FUEL,
    ((1354,454),(1420,430),(1445,426),(1462,426),(1476,433),(1491,436),
     (1506,444),(1516,451),(1530,431),(1542,431),(1555,424),(1571,431),
     (1588,418),(1602,427),(1622,410),(1640,426),(1659,437),(1674,429),
     (1692,424),(1708,427),(1728,421),(1743,445),(1770,438),(1838,473)),
    ((1354,455),(1416,447),(1430,453),(1440,448),(1450,449),(1468,457),
     (1488,462),(1505,467),(1520,458),(1539,451),(1554,451),(1568,459),
     (1577,467),(1589,464),(1600,455),(1616,463),(1629,451),(1649,445),
     (1670,439),(1681,449),(1694,454),(1719,451),(1744,445),(1838,473)))


def mixing_texture():
    """Periodic multi-scale turbulence. Its wrapped advection closes the loop."""
    rng = np.random.default_rng(7241)
    size = 512
    field = np.zeros((size, size), dtype=np.float32)
    for nx, ny, power in ((8, 10, .57), (19, 23, .26), (38, 47, .12), (87, 91, .05)):
        lattice = rng.uniform(-1., 1., (ny, nx)).astype(np.float32)
        tiled = Image.fromarray(np.tile(lattice, (3, 3)))
        interp = tiled.resize((3*size, 3*size), Image.Resampling.BICUBIC)
        field += power * np.asarray(interp)[size:2*size, size:2*size]
    return field


def burn_out_detached_gas(alpha, first_coal):
    """Trace a cone of possible supply paths down through the luminous gas."""
    support = np.ones(alpha.shape, dtype=np.float32)
    transport = .66 + .34*smooth(alpha/.19)
    for row in range(first_coal-1, -1, -1):
        below = support[row+1]
        arrived = below.copy()
        for side in (1, 2):
            np.maximum(arrived[side:], below[:-side], out=arrived[side:])
            np.maximum(arrived[:-side], below[side:], out=arrived[:-side])
        # A torn sheet can coast a short way on stored heat. Its detached
        # tip becomes progressively transparent as the gas supply narrows.
        support[row] = np.minimum(1., arrived+.008*alpha[row])*transport[row]
    return .09+.91*smooth((support - .035)/.80)


class Hearth:
    def __init__(self, image):
        x0, y0, x1, y1 = FIRE_BOX
        self.base = np.array(image.crop(FIRE_BOX))
        y, x = np.mgrid[y0:y1, x0:x1]
        edge = fuel_edge(x)
        self.base[y < edge] = 0
        glow = smooth((y - 382.) / 20.) * smooth((483. - y) / 18.)
        red, green, blue = self.base[:, :, :3].astype(np.float32).transpose(2, 0, 1)
        chroma = np.clip((red-blue-33.)/94., 0., 1.)
        self.hot = glow * chroma * smooth((red-85.)/100.)

        # Sample the gas every two master pixels; all charcoal and masonry
        # detail still composites at the original resolution. The depth masks
        # use the photographed facets to keep the foreground coals solid.
        self.x = x[::2, ::2].astype(np.float32) + .5
        self.y = y[::2, ::2].astype(np.float32) + .5
        crack = smooth((green[::2, ::2]-45.)/112.) * smooth((red[::2, ::2]-112.)/95.)
        self.visibility = []
        on_coal = smooth((self.y - fuel_edge(self.x) + 1.) / 9.)
        for row in FUEL_ROWS:
            depth = self.y - np.interp(self.x, *zip(*row))
            behind = 1.-smooth((depth + 2.) / 4.)
            through = crack * smooth((7.-depth) / 13.)
            hide_facets = 1. - on_coal*(.70-.70*crack)
            self.visibility.append((np.maximum(behind, through)*hide_facets).astype(np.float32))
        self.noise = mixing_texture()
        self.fields = []
        self.free_gas = smooth((397.-self.y)/88.)
        for layer, jets in enumerate(GAS_JETS):
            # Fold and stretch the advected mixing field. Each depth slice
            # sees a different cross-section of the rising rolls.
            px = self.x - 1500.
            py = self.y - 420.
            u = .94*px + 12.*np.sin(.024*py+.012*px+1.4*layer) + 117.*layer
            v = .78*py + 10.*np.sin(.032*px+.007*py-1.9*layer) + 87.*layer
            fields = []
            for sx, sy, radius, length, lean in jets:
                z = np.maximum(0., sy-self.y)
                phase = sx*.143 + layer*2.3
                fields.append((self.x-sx, z, radius, length, lean, phase,
                               smooth((sy-self.y+4.)/13.)))
            self.fields.append((u, v, fields, self._turbulence(u, v, 0.)))

    def _eddy(self, u, v, clock):
        size = self.noise.shape[0]
        # A single toroidal turn per action cycle; bilinear samples move at
        # fractional-pixel speed, including across the last-first boundary.
        v = v + size * clock / TAU
        ix, iy = np.floor(u).astype(np.int32), np.floor(v).astype(np.int32)
        fx, fy = u-ix, v-iy
        ix, iy = ix % size, iy % size
        jx, jy = (ix+1) % size, (iy+1) % size
        a = self.noise[iy, ix] + fx * (self.noise[iy, jx]-self.noise[iy, ix])
        b = self.noise[jy, ix] + fx * (self.noise[jy, jx]-self.noise[jy, ix])
        return (a + fy*(b-a)).astype(np.float32)

    def _turbulence(self, u, v, clock):
        coarse = self._eddy(.56*u+51., .61*v+45., clock)
        roll = self._eddy(.86*u+21., .88*v-39., clock)
        eddy = self._eddy(1.28*u+48.*roll, .99*v+30.*coarse, clock)
        ripple = self._eddy(2.74*u+41.*eddy+30.*roll, 1.51*v-32.*eddy, clock)
        # Axially stretched eddies tear the sheet into fine bright veins.
        vein = self._eddy(4.95*u+63.*eddy+38.*roll, .63*v+19.*coarse, clock)
        return coarse, roll, eddy, ripple, vein

    def render(self, tick, root, tip, coals):
        # Gas arriving higher in the column still carries the disturbances
        # formed as it left the source several exposures earlier.
        clock = (tick - 4.) * TAU / COUNT
        color = self.base.copy()
        coal_heat = self.hot * (coals - .62)
        for channel, amount in enumerate((53., 111., 73.)):
            color[:, :, channel] = np.uint8(np.clip(color[:, :, channel] + amount*coal_heat, 0., 255.))
        bed = Image.fromarray(color)

        # Integrate coloured emission and transmittance from the back to the
        # front. The ragged flame fronts form where rising fuel mixes with air.
        # A thin transparent front layer can reveal the hotter gas behind it.
        rgb = np.zeros((*self.x.shape, 3), dtype=np.float32)
        alpha = np.zeros(self.x.shape, dtype=np.float32)
        # Gas that still touches incandescent coal follows the charge, then
        # the rooted sheet and finally the delayed hot plume.
        mouth = coals + (root-coals)*smooth((442.-self.y)/32.)
        for layer, (u, v, jets, attached) in enumerate(self.fields):
            # The throat of each jet takes its shape from the charcoal on
            # either side. Only released gas develops freely moving eddies.
            moving = self._turbulence(u, v, clock)
            coarse, roll, eddy, ripple, vein = (
                fixed + self.free_gas*(field-fixed) for fixed, field in zip(attached, moving))
            mix = np.zeros_like(alpha)
            shine = np.zeros_like(alpha)
            for dx, z, radius, length, lean, phase, attachment in jets:
                local_air = mouth + (tip-mouth)*smooth((z-22.) / 91.)
                scale = .23 + .80*local_air**1.22
                rise = z/(length*scale)
                free = smooth(z/111.)
                wave = (14.*np.sin(.037*z-3.*clock+phase)
                        + 7.*np.sin(.064*z-5.*clock+phase*.87))
                bend = lean*rise + free*(wave + coarse*48.) + eddy*(3.+8.*free)
                width = radius*(.76+.27*mouth)*(1.+.18*np.sin(z*.042-3.*clock+phase)*free)
                lateral = (dx-bend)/width
                # A warped transverse section thins and folds before breaking
                # up. Advection acts progressively above the attached foot.
                front = 1. - lateral*lateral - rise**1.36
                front += (.09+.74*free)*eddy + (.03+.27*free)*coarse + (.04+.31*free)*ripple
                front += (.02+.19*free)*vein
                fuel = np.maximum(0., front)*attachment*(1.-.60*smooth((rise-.79)/.45))
                np.maximum(mix, fuel, out=mix)
                # Thin translucent reaction sheets turn broadside to the eye,
                # fold into sharp luminous strands and split around cool gas.
                sheet = (.60*lateral + .92*eddy + .78*coarse + .36*ripple
                         + .23*np.sin(.046*z-3.*clock+phase)*self.free_gas)
                fold = np.exp(-((sheet-.12+.13*vein)/.13)**2)
                wing = np.exp(-((sheet+.46+.18*roll)/.068)**2)
                strand = np.exp(-((sheet+.25*vein-.11*ripple-.16)/.036)**2)
                # Bright ridges on the oxygen side survive almost to the
                # flame tip. Individual leaves can fold edge-on and vanish.
                hot_edge = np.exp(-((front-.13-.12*ripple)/.070)**2)
                front_light = smooth((fuel-.008)/.18)*(.66*fold+.32*wing+.20*strand+.20*hot_edge)
                np.maximum(shine, front_light, out=shine)
            density = smooth((mix-.018)/.15)*(.28+.65*np.minimum(mix,1.) + 1.08*shine)
            opacity = -np.expm1(-density*(2.0, 3.0, 2.7)[layer]) * self.visibility[layer]
            foot = smooth((self.y-325.)/80.)
            temperature = np.clip(.15 + (.47,.65,.55)[layer]*mix + .63*shine
                                  + .17*mouth*foot + .09*eddy + .07*vein, 0., 1.)
            temp = np.stack((234.+21.*smooth(temperature/.39),
                             38.+212.*temperature**1.03,
                             3.+190.*temperature**4.), axis=-1)
            rgb = rgb*(1.-opacity[:, :, None]) + temp*opacity[:, :, None]
            alpha = alpha*(1.-opacity)+opacity
        rgba = np.empty((*alpha.shape, 4), dtype=np.uint8)
        rgba[:, :, :3] = np.uint8(np.clip(rgb / np.maximum(alpha[:, :, None], 1.e-6), 0., 255.))
        supply = burn_out_detached_gas(alpha, (400-FIRE_BOX[1])//2)
        rgba[:, :, 3] = np.uint8(255.*np.minimum(alpha, 1.)*supply)
        gas = Image.fromarray(rgba).resize(bed.size, Image.Resampling.BICUBIC)
        bed.alpha_composite(gas)
        return bed


# Birth tick, hot lifetime, gap between two painted coals, launch velocities
# in master pixels/tick, half-width of the flake and its side of the flame.
# The stronger forward stroke dislodges more fragments. The largest chips stay
# legible at 256px and continue radiating as the blast dies away.
EMBERS = [(16, 36, 1468, -3.4, 8.1, 9.0, True), (30, 32, 1709, 2.2, 6.4, 6.3, False),
          (73, 40, 1473, -4.5, 10.4, 9.5, False), (84, 52, 1708, 3.8, 13.6, 10.1, True),
          (86, 19, 1713, 7.6, 5.6, 5.4, False), (89, 24, 1727, .4, 8.2, 5.8, False),
          (94, 34, 1643, 3.8, 8.1, 6.7, True), (105, 39, 1735, -.7, 7.2, 6.1, False)]


def ember_stamp(head, direction, radius, width, age, heat, opacity, seed, position):
    """Expose an incandescent grain and the light left by its recent motion."""
    samples = 3
    path = [position(max(0., age - dt)) for dt in np.linspace(.35, 3.3, 8)]
    points = [head, *path]
    margin = radius * 1.65 + 2.
    left = math.floor(min(p.real for p in points) - margin)
    top = math.floor(min(p.imag for p in points) - margin)
    right = math.ceil(max(p.real for p in points) + margin)
    bottom = math.ceil(max(p.imag for p in points) + margin)
    y, x = np.ogrid[:(bottom-top)*samples, :(right-left)*samples]
    sample = left + (x+.5)/samples + 1j*(top+(y+.5)/samples)

    # The hot face rolls about its flight direction. A cooler patch on one
    # side and an uneven silhouette show the shape of the larger fragments.
    roll = .36 * math.sin(seed + age*.10)
    axis = direction * complex(math.cos(roll), math.sin(roll))
    local = (sample - head) * axis.conjugate()
    u, v = local.real / (1.10*radius), local.imag / (.84*width)
    angle = np.arctan2(v, u)
    edge = 1. + .10*np.sin(3.*angle+seed) + .055*np.cos(5.*angle-seed)
    distance = np.hypot(u, v) / edge
    body = smooth((1.09-distance)/.27)
    core = np.exp(-1.3*((u-.16)**2/.53 + (v+.16)**2/.36))
    crust = np.exp(-((u+.29)**2/.30+(v-.64)**2/.10))
    energy = np.clip(.16 + heat*(.33+.75*core) - .22*crust, 0., 1.)
    body_rgb = np.stack((196.+59.*smooth(energy/.61), 38.+210.*energy**.94,
                         12.+160.*energy**3.2), axis=-1)

    # Integrate the short exposure along the flake's own curved trajectory.
    trail = np.zeros_like(u)
    for i, p in enumerate(path):
        elapsed = (i+1) / len(path)
        blur = radius*(.48-.18*elapsed)
        trail += (1.-.84*elapsed) * np.exp(-abs(sample-p)**2 / (2.*blur**2))
    warm = .72*(-np.expm1(-.64*trail)) + .18*heat*np.exp(-1.8*distance**2)
    alpha = body + (1.-body)*warm
    premul = body[:, :, None]*body_rgb
    premul += ((1.-body)*warm)[:, :, None]*np.array([255., 76.+63.*heat, 17.])
    pixels = np.empty((*alpha.shape, 4), dtype=np.uint8)
    pixels[:, :, :3] = np.clip(premul/np.maximum(alpha[:, :, None], 1.e-8), 0., 255.)
    pixels[:, :, 3] = np.clip(opacity*alpha, 0., 255.)
    stamp = Image.fromarray(pixels).convert("RGBa")
    stamp = stamp.resize((right-left, bottom-top), Image.Resampling.LANCZOS).convert("RGBA")
    return stamp, left, top


def draw_embers(image, tick, *, foreground=False):
    for birth, life, crack, vx, vy, radius, in_front in EMBERS:
        age = (tick - birth) % COUNT
        if age >= life or foreground != in_front:
            continue
        impulse = .54 + .46 * abs(piston(birth - 2.)[1])
        origin = complex(crack - CAMERA[0], fuel_edge(crack) + 7. - CAMERA[1])
        # The initial jet loses momentum to drag. The lighter, cooling flake
        # drifts in the rising air and curls slightly toward its leeward side.
        curl = math.sin(crack * .21)
        def position(t):
            jet = -14. * math.expm1(-t / 14.)
            drift = t - jet
            x = vx * impulse * jet + drift * (.6 + .85 * curl)
            x += 5.5 * curl * (1. - math.cos(t / 9.))
            y = -(vy * impulse * jet + 2.25 * drift)
            return origin + complex(x, y)

        head = position(age)
        trail = position(max(0., age - 2.8))
        motion = head - trail
        if abs(motion) < .1:
            continue
        direction = motion / abs(motion)
        fraction = age / life
        heat = 1. - fraction**1.3
        opacity = round(250 * min(1., (1. - fraction) / .22))
        width = radius * (.92 + .08 * math.cos(age * .16 + crack))
        stamp, left, top = ember_stamp(head, direction, radius, width, age, heat, opacity, crack, position)
        if foreground:
            # A chip on the near side crosses the luminous tongues, but the
            # painted charcoal must occlude it until it clears the jagged bed.
            xs = np.arange(stamp.width) + left + CAMERA[0] + .5
            ys = np.arange(stamp.height)[:, None] + top + CAMERA[1] + .5
            above_coals = np.clip(fuel_edge(xs) - ys + .5, 0., 1.)
            alpha = np.asarray(stamp.getchannel("A")) * above_coals
            stamp.putalpha(Image.fromarray(np.rint(alpha).astype(np.uint8)))
        image.alpha_composite(stamp, (left, top))


class Bellows:
    def __init__(self):
        with Image.open(MASTER) as im:
            if im.size != SOURCE_SIZE or im.mode != "RGBA":
                raise ValueError("Bellows master must use the registered 1862 × 845 RGBA drawing")
            image = im.copy()
        self.figure = Figure(image)
        self.hearth = Hearth(image)
        self.rim = RimLight(image)
        self.stage = Image.new("RGBA", (CAMERA[2]-CAMERA[0], CAMERA[3]-CAMERA[1]))
        # Keep the complete fixed sleeve, air pipe, wooden box and furnace feet.
        self.stage.paste(image.crop((SHAFT_LIP, 0, image.width, image.height)),
                         (SHAFT_LIP-CAMERA[0], -CAMERA[1]))
        self.stage.paste((0,0,0,0), (FIRE_BOX[0]-CAMERA[0], FIRE_BOX[1]-CAMERA[1],
                                     FIRE_BOX[2]-CAMERA[0], FIRE_BOX[3]-CAMERA[1]))

    def frame(self, tick):
        root, tip, coals = air_at(tick)
        actor, slide = self.figure.render(tick, coals)
        out = self.stage.copy()
        steel = self.figure.steel
        sx, sy = SHAFT_CUT - 8 + slide.real, 517 + slide.imag
        # Translate the polished metal texture through the fixed cut at the lip.
        x = math.floor(sx)
        strip = steel.transform((SHAFT_LIP-x, steel.height+2), Image.Transform.AFFINE,
                                (1, 0, x-sx, 0, 1, 516-sy), Image.Resampling.BICUBIC)
        out.alpha_composite(strip, (x-CAMERA[0], 516-CAMERA[1]))
        out.alpha_composite(actor, (ACTOR_BOX[0]-CAMERA[0], ACTOR_BOX[1]-CAMERA[1]))
        # Let the foreground coals and opaque flame hide the initial launch.
        draw_embers(out, tick)
        fire = self.hearth.render(tick, root, tip, coals)
        out.alpha_composite(fire,
                            (FIRE_BOX[0]-CAMERA[0], FIRE_BOX[1]-CAMERA[1]))
        self.rim.apply(out, fire)
        draw_embers(out, tick, foreground=True)
        return out

    def desktop_frame(self, tick):
        return desktop_cell(self.frame(tick))


def desktop_cell(frame):
    width, height = CELL
    sprite_height = round(width * frame.height / frame.width)
    tile = Image.new("RGBA", CELL)
    tile.alpha_composite(frame.resize((width, sprite_height), Image.Resampling.LANCZOS),
                         (0, height - sprite_height - 4))
    return tile


def bake(out=None, frames=None, width=1920):
    """Render each exposure once when exporting both the desktop and film sizes."""
    reel = Bellows()
    atlas = None
    if out:
        out.mkdir(parents=True, exist_ok=True)
        atlas = Image.new("RGBA", (CELL[0] * COLUMNS, CELL[1] * math.ceil(COUNT / COLUMNS)))
    if frames:
        frames.mkdir(parents=True, exist_ok=True)
    for tick in range(COUNT):
        frame = reel.frame(tick)
        if atlas is not None:
            row, column = divmod(tick, COLUMNS)
            atlas.paste(desktop_cell(frame), (column * CELL[0], row * CELL[1]))
        if frames:
            film_size = (width, round(width * frame.height / frame.width))
            frame.resize(film_size, Image.Resampling.LANCZOS).save(frames / f"{tick:03}.png", compress_level=3)
    if atlas is not None:
        atlas.save(out / "bellows_tool.png", compress_level=9)
        return dict(name="bellows_tool", atlas="bellows_tool.png", frameSize=CELL, columns=COLUMNS,
                    frames=list(range(COUNT)), fps=FPS)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", nargs="?", type=Path, help="bake the desktop pack atlas here")
    parser.add_argument("--frames", type=Path, help="render the high-definition transparent sequence here")
    parser.add_argument("--width", type=int, default=1920, help="width of each high-definition frame")
    args = parser.parse_args()
    if not (args.output or args.frames) or args.width < 1:
        parser.error("supply an atlas directory, a --frames directory, or both, and a positive width")
    metadata = bake(args.output, args.frames, args.width)
    if metadata:
        print(json.dumps(metadata))
