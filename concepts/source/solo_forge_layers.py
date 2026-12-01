"""Separate the painted casing, counterweight arm, and boots in solo-forge keys."""

import numpy as np
from PIL import Image, ImageDraw

from solo_forge_keys import SIZE, smooth_contour


# Most of each boundary lies in transparent space. The short runs across an
# overlap follow the sleeve socket, bottom of the casing, or edge of the glove.
FREE_ARM = {
    "ready": ((35,126),(63,126),(69,125),(74,122),(78,123),(80,126),
              (80,134),(79,138),(75,141),(69,142),(69,160),(73,176),(65,187),(32,187)),
    "windup": ((32,131),(65,131),(71,129),(77,127),(81,129),(83,134),
               (81,139),(77,143),(72,144),(71,151),(76,177),(65,189),(30,189)),
    "downswing": ((8,108),(58,108),(60,113),(65,115),(69,117),(71,121),
                  (70,129),(67,132),(63,131),(59,127),(53,127),(51,159),(8,164)),
    "impact": ((16,107),(75,108),(79,115),(85,118),(88,122),(88,127),
               (85,132),(81,134),(76,132),(71,126),(66,127),(59,134),
               (59,141),(56,149),(54,161),(15,164)),
    "rebound": ((19,127),(59,127),(66,125),(71,123),(74,125),(75,131),
                (74,137),(71,140),(64,141),(57,143),(58,180),(44,186),(18,185)),
}

# Both legs are drawn behind the casing. Keep a two-pixel underlap at the
# hips; a broad rectangle here would also carry the end of the striking hand.
THIGHS = {
    "ready": (((85,170),(104,171)), ((120,171),(138,168))),
    "windup": (((99,169),(120,165)), ((132,159),(148,151))),
    "downswing": (((67,170),(82,175)), ((114,178),(130,171))),
    "impact": (((73,165),(84,173)), ((119,180),(138,177))),
    "rebound": (((74,170),(94,171)), ((116,171),(132,169))),
}

# The first and last edges follow the casting beneath the attached arms.
# The larger bounds at the crown leave the existing alpha and brass intact.
READY_CASING = (
    (48,0),(160,0),(159,122),(157,135),(153,140),(151,144),(151,154),
    (149,161),(146,166),(140,170),(128,172),(111,173),(97,173),(85,171),
    (78,169),(73,164),(71,157),(69,142),(67,126),(65,110),(49,96),
)


def stencil(contour):
    mask = Image.new("L", (SIZE[0]*6, SIZE[1]*6))
    ImageDraw.Draw(mask).polygon(smooth_contour(contour), fill=255)
    return np.asarray(mask.resize(SIZE, Image.Resampling.LANCZOS))


def clipped(pixels, mask):
    result = pixels.copy()
    result[:,:,3] = np.minimum(result[:,:,3], mask)
    result[result[:,:,3] == 0] = 0
    return Image.fromarray(result)


def split_body(actor, name):
    """Return the painted limbs and, for the ready key only, the rigid casing."""
    if actor.mode != "RGBA" or actor.size != SIZE:
        raise ValueError(f"Expected a registered RGBA solo forge key: {name}")
    pixels = np.asarray(actor)
    sleeve = stencil(FREE_ARM[name])
    (back_l, back_r), (front_l, front_r) = THIGHS[name]
    back = stencil((back_l,back_r,(back_r[0],192),(108,202),(108,239),
                    (12,239),(12,199),(back_l[0]-13,184)))
    front = stencil((front_l,front_r,(front_r[0]+17,190),(191,205),
                     (191,239),(108,239),(107,211),(front_l[0]-3,189)))
    legs = np.maximum(back, front)
    limbs = clipped(pixels, np.maximum(sleeve, legs))
    if name != "ready":
        return limbs, None
    casting_mask = stencil(READY_CASING)
    casting = np.array(clipped(pixels, casting_mask))

    # The reference sleeve crosses a small strip of the left enamel panel.
    # Sample that same rolled edge immediately above and below the socket.
    y, x = np.mgrid[:SIZE[1], :SIZE[0]]
    left_edge = np.interp(y, [119,128,142,148], [66.5,67.2,69.4,70.2])
    sx = np.rint(66.5 + x-left_edge).astype(int).clip(0, SIZE[0]-1)
    bx = np.rint(70.2 + x-left_edge).astype(int).clip(0, SIZE[0]-1)
    fade = np.clip((y-119)/29, 0, 1)[:,:,None]
    enamel = pixels[119,sx,:3]*(1-fade) + pixels[148,bx,:3]*fade
    socket = (sleeve > 0) & (casting_mask > 0) & (y >= 119) & (y <= 145)
    casting[socket,:3] = np.rint(enamel[socket])
    return limbs, Image.fromarray(casting)
