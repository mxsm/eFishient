"""Paint the walklight's mirrored stage props from the dual-revolver detail sheet."""

from functools import lru_cache
import math

from PIL import Image, ImageColor, ImageDraw


MUZZLE = (118, -24)
BOUNDS = (-39, -43, 128, 54)
INK = "#252233"
SCALE = 3


def point_at(pivot, direction, angle, local):
    """Project a mark on the prop. Positive angles dip either barrel toward the floor."""
    x, y = local
    c, s = math.cos(angle), math.sin(angle)
    return pivot[0] + direction*(c*x-s*y), pivot[1] + s*x+c*y


@lru_cache(maxsize=1)
def _painting():
    left, top, right, bottom = BOUNDS
    tile = Image.new("RGBA", ((right-left)*SCALE, (bottom-top)*SCALE))
    draw = ImageDraw.Draw(tile)

    def path(first, *segments, fill=None, ink=None, width=1):
        # Keep one set of contours in the drawing's local coordinates for both hands.
        x, y = first
        pts = [first]
        for segment in segments:
            if len(segment) == 2:
                x, y = segment
                pts.append(segment)
            else:
                ax, ay, bx, by, ex, ey = segment
                for i in range(1, 13):
                    t = i/12
                    u = 1-t
                    pts.append((u**3*x + 3*u*u*t*ax + 3*u*t*t*bx + t**3*ex,
                                u**3*y + 3*u*u*t*ay + 3*u*t*t*by + t**3*ey))
                x, y = ex, ey
        pts = [(round((x-left)*SCALE), round((y-top)*SCALE)) for x, y in pts]
        if fill is not None:
            draw.polygon(pts, fill=fill)
        if ink is not None:
            if fill is not None:
                pts.append(pts[0])
            draw.line(pts, fill=ink, width=round(width*SCALE), joint="curve")

    # The guard has a genuinely open centre. It reads against either the glove or the desktop.
    path((0, 0), (13, 2), (23, 1, 34, -4, 42, -7),
         (42, 2, 39, 9, 29, 11), (17, 12),
         (16, 22, 11, 26, 1, 25), (-8, 24, -12, 15, -9, 9),
         (-7, 5, -2, 2, 0, 0), fill="#bd7b28", ink=INK, width=3.7)
    path((2, 8), (7, 6, 11, 6, 13, 8), (15, 15, 10, 21, 3, 21),
         (-4, 21, -6, 15, -4, 12), (-3, 10, 0, 9, 2, 8),
         fill=(0, 0, 0, 0), ink="#5a3b31", width=2.2)
    path((-7, 13), (-8, 22, 3, 28, 12, 20), ink="#ffe094", width=2.3)
    path((17, 8), (30, 6), (36, 4, 39, 1, 40, -4), ink="#ffd375", width=2.4)

    # Rounded walnut grip with a broad sunlit face, a dark heel and short varnish streaks.
    path((-4, -10), (1, -5, 8, 0, 7, 6), (4, 11, -4, 13, -7, 22),
         (-9, 31, -9, 42, -14, 47), (-18, 51, -32, 47, -35, 42),
         (-36, 35, -30, 20, -26, 9), (-23, 2, -24, -4, -19, -8),
         (-13, -10, -10, -12, -4, -10), fill="#69392f", ink=INK, width=4.3)
    path((-19, -2), (-14, -5, -5, -5, 0, 1), (-4, 6, -14, 12, -18, 23),
         (-22, 31, -22, 40, -27, 41), (-33, 40, -30, 33, -27, 24),
         (-25, 16, -22, 3, -19, -2), fill="#b7633d")
    path((-17, -2), (-13, -4, -6, -4, -3, 0), (-11, 0, -17, 6, -22, 14),
         fill="#e59a62")
    path((-27, 23), (-25, 9, -15, 4, -10, 1), ink="#efb17b", width=1.8)
    path((-26, 36), (-22, 28, -22, 20, -16, 15), ink="#89472e", width=1.6)
    path((-14, 30), (-15, 37, -14, 42, -18, 44), ink="#bd7950", width=1.7)
    path((-32, 39), (-29, 42, -22, 45, -17, 44), ink="#d58a4f", width=2.2)

    cx, cy = -20, 26
    star = []
    for tip in range(10):
        a = -math.pi*.52 + tip*math.pi/5
        radius = 9.1 if tip % 2 == 0 else 4.0
        star.append((cx+radius*math.cos(a), cy+radius*math.sin(a)))
    path(*star, fill="#efb646", ink="#674023", width=2.1)
    path((cx, cy), star[0], star[1], fill="#fff1a1")
    path((cx, cy), star[3], star[4], fill="#fddc73")

    # Indigo shell and the little upturned rear silhouette.
    path((-27, -13), (-29, -17, -24, -20, -18, -19), (-11, -19, -10, -24, -9, -30),
         (-7, -35, -2, -36, 1, -34), (5, -32, 1, -28, 2, -24),
         (10, -27), (44, -28), (53, -9), (44, 1), (12, 5),
         (2, 6, -2, 4, -7, 0), (-12, -3, -17, -1, -21, 2),
         (-21, -3, -16, -8, -20, -11), (-22, -13, -25, -13, -27, -13),
         fill="#565566", ink=INK, width=4.2)
    path((-24, -15), (-16, -16, -12, -17, -9, -22), (-6, -29, -7, -32, -2, -32),
         ink="#d2c9c6", width=3.4)
    path((-17, -9), (-11, -12), (-10, -4), fill="#878291")
    path((-5, -1), (5, 2, 15, 1, 21, 0), ink="#c9a47f", width=2.6)
    path((-17, -7), (-17, -13, -9, -14, -8, -8), (-7, -3, -15, 0, -17, -7),
         fill="#b7abad", ink="#35313e", width=1.7)
    path((-15, -5), (-10, -10), ink="#46404a", width=1.5)

    # Broad brushed drum with two flutes, a narrow rear hoop, and a canted front face.
    path((-3, -30), (0, -33, 5, -34, 8, -34), (40, -38),
         (47, -40, 54, -34, 56, -25), (59, -16, 57, -7, 51, -4),
         (47, -1, 40, -1, 35, -1), (8, 3),
         (1, 4, -5, -1, -7, -11), (-10, -20, -8, -27, -3, -30),
         fill="#77788a", ink=INK, width=4.0)
    path((-3, -25), (0, -31, 6, -32, 11, -32), (40, -36),
         (45, -36, 50, -32, 51, -28), (3, -20), (-2, -19),
         fill="#d9d4d1")
    path((-6, -13), (-5, -7, 0, -2, 6, 0), (46, -5), (52, -8), (43, -11),
         (7, -6), fill="#4b4758")
    path((0, -28), (-6, -22, -5, -6, 2, -2), ink="#aaa9ba", width=3.0)
    path((9, -25), (10, -29, 14, -31, 19, -32), (36, -34),
         (42, -35, 44, -33, 43, -30), (40, -27, 37, -26, 32, -26),
         (13, -23), (9, -22, 8, -23, 9, -25), fill="#4a485c")
    path((13, -23), (20, -23, 36, -25, 40, -27), ink="#eee5dd", width=1.8)
    path((5, -13), (5, -16, 8, -19, 13, -20), (34, -23),
         (39, -23, 41, -22, 41, -19), (41, -16, 39, -13, 35, -12),
         (13, -9), (8, -8, 5, -9, 5, -13), fill="#353747")
    path((7, -11), (7, -8, 11, -8, 14, -8), (36, -12), ink="#cfbcb0", width=2.1)
    path((8, -21), (17, -23, 29, -24, 38, -25), ink="#fff0d6", width=1.9)
    path((0, -27), (1, -30, 4, -31, 8, -32), ink="#fff1d8", width=2.9)
    path((44, -35), (49, -37, 55, -31, 56, -23),
         (58, -16, 54, -6, 51, -6), (46, -5, 42, -11, 41, -20),
         (39, -26, 40, -32, 44, -35), fill="#454353", ink="#332e3b", width=2.1)
    path((44, -33), (40, -27, 42, -13, 46, -9), ink="#e5d4bf", width=2.8)

    # A broad silver streak and a warm reflected lower edge survive reduction to icon size.
    path((47, -24), (115, -33), (120, -32), (121, -17), (49, -10),
         (45, -11, 43, -20, 47, -24), fill="#53556a", ink=INK, width=3.6)
    path((49, -22), (115, -31), (117, -28), (48, -17), fill="#d6d7e1")
    path((52, -21), (83, -26), (108, -28), ink="#fff1d8", width=2.2)
    path((49, -15), (115, -24), (117, -19), (51, -12), fill="#353749")
    path((53, -12), (84, -16), (115, -20), ink="#b39a87", width=1.9)
    path((103, -31), (106, -36), (112, -37), (115, -32),
         fill="#5b5665", ink=INK, width=2.1)
    path((46, -25), (47, -27, 49, -27, 51, -26),
         (47, -21, 48, -15, 52, -11), (50, -8),
         (45, -9, 42, -20, 46, -25), fill="#9b96a6", ink="#343342", width=2.2)
    path((46, -23), (46, -25, 48, -26, 49, -26), ink="#ffe6bd", width=1.8)
    path((115, -33), (119, -35, 123, -31, 124, -26),
         (126, -20, 123, -16, 120, -15), (116, -14, 113, -18, 112, -23),
         (111, -27, 112, -31, 115, -33), fill="#bbb1af", ink=INK, width=2.8)
    path((116, -30), (118, -32, 120, -29, 121, -25),
         (123, -21, 122, -18, 120, -18), (117, -17, 116, -21, 115, -24),
         (114, -27, 114, -29, 116, -30), fill="#33323f")
    path((113, -28), (113, -31, 115, -33, 117, -32), ink="#fff0d0", width=1.9)

    # Short, low-contrast strokes follow the long planes of the blue metal.
    # The walnut has a vertical grain and a warm reflection under the varnish.
    def colours(swatches):
        return {ImageColor.getrgb(value) for value in swatches.split()}

    steel = colours("#77788a #d9d4d1 #4b4758 #4a485c #353747 #454353 #53556a #d6d7e1 #353749 #bbb1af")
    walnut = colours("#69392f #b7633d #e59a62")
    pixels = tile.load()
    for j in range(tile.height):
        y = top + (j+.5)/SCALE
        for i in range(tile.width):
            red, green, blue, alpha = pixels[i, j]
            if not alpha:
                continue
            x = left + (i+.5)/SCALE
            if (red, green, blue) in steel:
                along = y + .11*x
                sheen = 18*math.cos(.19*along+3.1) + 11*math.sin(.25*x+.15*along)
                brush = math.sin(along*4.2 + 1.6*math.sin(x*.18))*2.6
                delta = sheen+brush
                offsets = delta+2, delta, delta+1
            elif (red, green, blue) in walnut:
                along = x + .42*y
                grain = 5*math.sin(along*1.8 + .6*math.sin(y*.45))
                gloss = 14*math.cos(along*.24-1.4) + 10*math.sin(y*.19)
                offsets = gloss+grain+5, .72*gloss+grain, .57*gloss+grain-1
            else:
                continue
            pixels[i, j] = tuple(round(min(255, max(0, base+d)))
                                 for base, d in zip((red, green, blue), offsets)) + (alpha,)
    return tile


def paint_revolver(canvas, pivot, direction, angle):
    """Project the entire painting as a rigid prop behind the gloved fingers."""
    tile = _painting()
    left, top, right, bottom = BOUNDS
    corners = [point_at(pivot, direction, angle, (x, y))
               for x in (left, right) for y in (top, bottom)]
    x0 = math.floor(min(x for x, _ in corners))-1
    y0 = math.floor(min(y for _, y in corners))-1
    x1 = math.ceil(max(x for x, _ in corners))+1
    y1 = math.ceil(max(y for _, y in corners))+1
    dx, dy = x0-pivot[0], y0-pivot[1]
    c, s = math.cos(angle), math.sin(angle)
    transform = (SCALE*c*direction, SCALE*s, SCALE*(c*direction*dx+s*dy-left),
                 -SCALE*s*direction, SCALE*c, SCALE*(-s*direction*dx+c*dy-top))
    patch = tile.transform((x1-x0, y1-y0), Image.Transform.AFFINE, transform,
                           Image.Resampling.BICUBIC)
    canvas.alpha_composite(patch, (x0, y0))
