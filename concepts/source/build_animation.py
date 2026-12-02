"""Rebuild the published Walklight atlases from the original painted PNGs.

Run `python concepts/source/build_animation.py` with Pillow and NumPy.
The generator works in the original artist's pixel coordinates. It samples
distinct poses, keeping the opaque outlines and alpha edges of a single drawing.
"""

import json
import math
from pathlib import Path
import runpy
import tempfile

import numpy as np
from PIL import Image, ImageDraw, ImageFilter, ImageOps


SCRIPTS = Path(__file__).resolve().parent
ASSETS = SCRIPTS.parents[1] / "assets"
SOURCE = ASSETS / json.loads((ASSETS / "catalog.json").read_text(encoding="utf-8-sig"))["source"]
OUT = ASSETS / "classic"
SCALE = .80
PAD = 38
TAU = math.tau
RESAMPLE = Image.Resampling.BICUBIC
WALK_FRAMES = 60
TURN_ENTRY = .25


def key(sheet, box):
    x, y, w, h = box
    return sheet.crop((x, y, x + w, y + h)).convert("RGBA")


def cut(image, polygon):
    mask = Image.new("L", image.size)
    ImageDraw.Draw(mask).polygon(polygon, fill=255)
    result = image.copy()
    result.putalpha(Image.fromarray(np.minimum(np.asarray(image.getchannel("A")), np.asarray(mask))))
    return result


def deform(image, offsets):
    """Inverse, continuous mesh: every output pixel samples just one painted pose."""
    w, h = image.size
    grid = 12
    xs, ys = np.meshgrid(np.r_[0:w:grid, w], np.r_[0:h:grid, h])
    dx, dy = offsets(xs - PAD, ys - PAD)
    u, v = xs + dx, ys + dy
    mesh = []
    for j in range(xs.shape[0] - 1):
        for i in range(xs.shape[1] - 1):
            corners = ((j, i), (j + 1, i), (j + 1, i + 1), (j, i + 1))
            rect = (int(xs[j,i]), int(ys[j,i]), int(xs[j+1,i+1]), int(ys[j+1,i+1]))
            mesh.append((rect, tuple(value for a, b in corners for value in (u[a,b], v[a,b]))))
    return image.transform(image.size, Image.Transform.MESH, mesh, RESAMPLE)


def padded(image):
    result = Image.new("RGBA", (image.width + PAD*2, image.height + PAD*2))
    result.alpha_composite(image, (PAD, PAD))
    return result


def bell(x, y, cx, cy, wx, wy):
    return np.exp(-((x - cx) / wx) ** 2 - ((y - cy) / wy) ** 2)


def make_boot(keyframe, outline, hinge):
    image = cut(keyframe, outline)
    rgba = np.asarray(image)
    # The source cuffs overlap a blue shin. Keep the painted yellow leather and
    # its surrounding original ink. Isolating its connected outline also removes
    # any neighboring leg caught in the extraction polygon.
    r,g,b = [rgba[:,:,i].astype(int) for i in range(3)]
    gold = (rgba[:,:,3]>40) & (r>108) & (g>68) & (r-b>45)
    leather = Image.fromarray((gold*255).astype(np.uint8)).filter(ImageFilter.MaxFilter(15))
    alpha = np.minimum(np.asarray(leather),rgba[:,:,3])
    connected = Image.fromarray((alpha>0).astype(np.uint8)).copy()
    ImageDraw.floodfill(connected, (hinge[0],hinge[1]+38), 2)
    image.putalpha(Image.fromarray(np.where(np.asarray(connected)==2,alpha,0).astype(np.uint8)))
    box = image.getbbox()
    return image.crop(box), (hinge[0] - box[0], hinge[1] - box[1])


def place_rigid(canvas, image, pivot, position, angle):
    """Map a painted part directly to its fractional joint position in one resampling pass."""
    c, s = math.cos(angle), math.sin(angle)
    px, py = pivot
    tx, ty = position
    corners = [(tx + c*(x-px) - s*(y-py), ty + s*(x-px) + c*(y-py))
               for x in (0, image.width) for y in (0, image.height)]
    left = math.floor(min(x for x, y in corners)) - 2
    top = math.floor(min(y for x, y in corners)) - 2
    right = math.ceil(max(x for x, y in corners)) + 2
    bottom = math.ceil(max(y for x, y in corners)) + 2
    u, v = left - tx, top - ty
    patch = image.transform((right-left, bottom-top), Image.Transform.AFFINE,
                            (c, s, px+c*u+s*v, -s, c, py-s*u+c*v), RESAMPLE)
    canvas.alpha_composite(patch, (left, top))


def sole(boot, pivot):
    # Follow the original inked sole, not a rotated image's changing antialias bounding box.
    a = np.asarray(boot.getchannel("A")) >= 100
    x = np.nonzero(a.any(axis=0))[0]
    y = boot.height - 1 - np.argmax(a[::-1, x], axis=0)
    return x + .5 - pivot[0], y + .5 - pivot[1]


def smooth(t):
    t = min(1, max(0, t))
    return t*t*(3-2*t)


def swing_progress(t):
    # Integrate a smooth ramp in velocity. The swinging foot leaves and regains
    # ground with zero world velocity and acceleration, without racing at mid-swing.
    ramp = .27
    if t > 1 - ramp:
        return 1 - swing_progress(1-t)
    if t >= ramp:
        return (t - ramp/2) / (1-ramp)
    u = t/ramp
    return ramp*(u**3 - .5*u**4) / (1-ramp)


def painted_lenses(plate):
    """Separate the three complete panes, including any eyes or mouth inside the glass."""
    pixels = np.asarray(plate).astype(np.int32)
    r,g,b = [pixels[:,:,i] for i in range(3)]
    specs = [
        ((146,78,263,177), (r>45)&(r>1.6*g)&(r>1.42*b), 124, 50, 48),
        ((158,192,273,287), (r>60)&(g>42)&(r>1.23*g)&(g>1.25*b), 237, 52, 46),
        ((163,304,286,408), (g>67)&(g>1.12*r)&(g>1.32*b), 355, 57, 51),
    ]
    glass = []
    backing = plate.copy()
    draw = ImageDraw.Draw(backing)
    for index,((x0,y0,x1,y1), colored, cy, rx, ry) in enumerate(specs):
        rows=[]
        for y in range(y0,y1):
            span = np.nonzero(colored[y,x0:x1])[0]+x0
            if len(span)<4: continue
            left, right = span[0],span[-1]
            middle = .5*(left+right)
            if index==2 and 326<=y<=355:
                # The pair of painted eyes lean slightly in the original view.
                middle = 241
            if index==2 and 356<=y<=386:
                mouth = np.nonzero((g[y,225:261]<90) | ((r[y,225:261]>145)&(g[y,225:261]<150)))[0]+225
                if len(mouth)>1: middle = .5*(mouth[0]+mouth[-1])
            rows.append((y,left,right,max(left+1,min(right-1,middle))))
            draw.line((int(left)-1,y,int(right)+1,y),fill=(27,27,37,255),width=1)
        glass.append((np.asarray(rows),cy,rx,ry))
    return backing,glass


def front_projection(plate, backing, glass, amount):
    """Rotate the case independently of its three optical faces.

    The single, complete pane of glass in each socket is remapped between its own
    inked edges. The hand-drawn eyes, mouth and handle keep their correspondence
    instead of overlaying two drawings of the head at different angles.
    """
    w,h = plate.size
    yy,xx=np.indices((h,w),dtype=np.float32)
    # Single-source shear while the near side plane turns out of view.
    center=np.interp(yy[:, :1],[0,32,63,136,177,238,277,338,391,427],
                     [168,168,209,212,220,222,231,234,230,205])
    axis = center + amount*(190-center)
    tx=xx+.5-axis
    shear=np.interp(yy[:, :1],[0,45,130,240,320,380,430],[0,.055,.095,.09,.055,.035,.012])
    level=resample_rgba(backing,xx,yy-tx*shear*amount)
    ink=np.asarray(level.getchannel("A"))>32
    a=np.argmax(ink,axis=1)[:,None]
    b=(w-1-np.argmax(ink[:,::-1],axis=1))[:,None]
    origin=np.clip(center,a+.2,b-.2)
    l,r=np.maximum(1,origin-a),np.maximum(1,b-origin)
    # Map each source outline to the exact same moving edge BEFORE occluding
    # the side wall: an asymmetric far edge can never erase part of the shell.
    neutral=.35*np.minimum(l,r)+.325*(l+r)
    wl=(1-amount)*l+amount*neutral
    wr=(1-amount)*r+amount*neutral
    width=np.where(tx<0,wl,wr)
    fraction=np.abs(tx)/np.maximum(1,width)
    orig=origin+np.where(tx<0,-fraction*l,fraction*r)
    shell=resample_rgba(level,orig,yy)
    opposite=resample_rgba(level,origin+fraction*r,yy)
    # The far wall and rivets pass behind the front plate from the outer edge in.
    reveal=np.clip((amount*1.32-(1-np.minimum(1,fraction))-.10)/.17,0,1)
    reveal *= (tx<0)*smooth(amount/.55)
    shell=Image.composite(opposite,shell,Image.fromarray(np.uint8(255*reveal)))
    for rows,cy,rx,ry in glass:
        y0,y1=rows[0,0],rows[-1,0]
        lo=(1-amount)*(y0-.5)+amount*(cy-ry)
        hi=(1-amount)*(y1+.5)+amount*(cy+ry)
        y=np.arange(max(0,math.floor(lo)-1),min(h,math.ceil(hi)+2))[:,None]+.5
        v=np.clip((y-lo)/(hi-lo),0,1);sy=y0+(y1-y0)*v
        left,right,mid=(np.interp(sy,rows[:,0],rows[:,k]) for k in (1,2,3))
        radius=rx*np.sqrt(np.maximum(0,1-(2*v-1)**2))
        a=(1-amount)*(left-.5)+amount*(190-radius)
        b=(1-amount)*(right+.5)+amount*(190+radius)
        c=(1-amount)*mid+amount*190
        xx_local=np.arange(w)[None,:]+.5
        dx=xx_local-c
        src=np.where(dx<0, mid+dx*(mid-left)/np.maximum(1,c-a), mid+dx*(right-mid)/np.maximum(1,b-c))
        # At front the positive half supplies the glass lighting. Each feature is
        # registered *inside this pane*; a smile remains a single shape at its centre.
        mirror=mid+abs(dx)*(right-mid)/np.maximum(1,b-c)
        direct=np.asarray(resample_rgba(plate,src,sy+src*0)).copy()
        other=np.asarray(resample_rgba(plate,mirror,sy+src*0))
        light = (dx<0)*smooth(max(0,(amount-.48)/.52))
        direct[:,:,:3]=np.uint8(direct[:,:,:3]*(1-light[:,:,None])+other[:,:,:3]*light[:,:,None])
        opacity=np.minimum.reduce([np.broadcast_to(y-lo,dx.shape),np.broadcast_to(hi-y,dx.shape),
                                   xx_local-a,b-xx_local])
        direct[:,:,3]=np.uint8(255*np.clip(opacity+.5,0,1))
        shell.alpha_composite(Image.fromarray(direct),(0,int(y[0,0]-.5)))
    return shell


def resample_rgba(image, u, v):
    raw = np.asarray(image.convert("RGBa"), dtype=np.float32)
    h,w = raw.shape[:2]
    u,v = np.clip(u,0,w-1.001),np.clip(v,0,h-1.001)
    i,j = u.astype(np.int32),v.astype(np.int32)
    a,b = (u-i)[:,:,None],(v-j)[:,:,None]
    pixels = (1-b)*((1-a)*raw[j,i]+a*raw[j,i+1])+b*((1-a)*raw[j+1,i]+a*raw[j+1,i+1])
    return Image.fromarray(np.uint8(np.clip(pixels+.5,0,255)), "RGBa").convert("RGBA")


def turn_boot(boot, target, amount):
    """Roll the far boot around to the opposite toe, registered by cuff and sole."""
    image,pivot=boot
    other,other_pivot=target
    # The two ankle pivots are not centred in their boots. Leave room on both
    # sides for the toe's swept outline as the two cuffs come into registration.
    image = ImageOps.expand(image, border=(24,0,24,0))
    other = ImageOps.expand(other, border=(24,0,24,0))
    pivot = pivot[0]+24,pivot[1]
    other_pivot = other_pivot[0]+24,other_pivot[1]
    w,h=image.size
    Y,X=np.indices((h,w),dtype=np.float32)
    oy=Y*(other.height-1)/(h-1)
    ink=np.asarray(image.getchannel("A"))>40
    next_ink=np.asarray(other.getchannel("A"))>40
    def edges(m):
        ok=m.any(axis=1)
        rows=np.arange(len(m))
        return [np.interp(rows,rows[ok],v[ok]) for v in
                (np.argmax(m,axis=1),m.shape[1]-1-np.argmax(m[:,::-1],axis=1))]
    a,b=[v[:,None] for v in edges(ink)]
    c,d=[np.interp(oy[:,:1],np.arange(other.height),v) for v in edges(next_ink)]
    shift=pivot[0]-other_pivot[0]
    left=(1-amount)*a+amount*(c+shift)
    right=(1-amount)*b+amount*(d+shift)
    u=(X-left)/np.maximum(1,right-left)
    original=resample_rgba(image,a+u*(b-a),Y)
    rotated=resample_rgba(other,c+u*(d-c),oy)
    result=Image.blend(original.convert("RGBa"),rotated.convert("RGBa"),amount).convert("RGBA")
    # Preserve fractional edge transparency without extruding clamped pixels.
    alpha=np.asarray(result.getchannel("A")).copy()
    alpha[(X<left-1)|(X>right+1)]=0
    result.putalpha(Image.fromarray(alpha))
    height=round((1-amount)*h+amount*other.height)
    if height!=h: result=result.resize((w,height),RESAMPLE)
    return result,(pivot[0],(1-amount)*pivot[1]+amount*other_pivot[1])


def foot_pose(phase, timing, rear):
    x = timing.stride*(timing.stance/2 - phase)
    if phase < timing.stance:
        flat_end = timing.flat_end / WALK_FRAMES
        toe = -timing.heel*(1-smooth(phase*WALK_FRAMES/timing.flat_start))
        toe += timing.push*smooth((phase-flat_end)/(timing.stance-flat_end))
        return x, 0, math.radians(toe)
    t = (phase-timing.stance)/(1-timing.stance)
    arc = math.sin(math.pi*t)**2
    lift = timing.clearance[0 if rear else 1] * arc * (1+.18*math.sin(TAU*t))
    toe = timing.push + 6*smooth(t/.20) - (timing.push+6+timing.heel)*smooth((t-.20)/.67)
    toe -= timing.toe_up*arc
    return x + timing.stride*swing_progress(t), lift, math.radians(toe)


def roll_on_sole(outline, angle):
    """Ankle displacement for a rolling painted sole, with no slip at the tangent."""
    x, y = outline
    # For a small rotation the stationary ground point contributes height*d(angle)
    # to ankle X. Integrate the actual heel/toe contour, including its rounded ends.
    angles = np.linspace(0, angle, max(2, math.ceil(abs(math.degrees(angle))) + 1))
    heights = (x[:, None]*np.sin(angles) + y[:, None]*np.cos(angles)).max(axis=0)
    advance = float(np.sum((heights[1:] + heights[:-1])*.5*np.diff(angles)))
    return advance, heights[-1]


def shin(image, hip, ankle, lift, roll, far, turn=0, compression=0):
    """Tapered rubber leg. The instep and the hip both overlap the painted art."""
    a, b = np.array(hip), np.array(ankle)
    rad = math.radians(roll)
    shaft = np.array([-math.sin(rad),math.cos(rad)])
    b = b + shaft*8  # The shin enters the aperture; the original cuff covers its tip.
    thigh = a + [(b[0]-a[0])*.54 + 5*(1-2*turn if far else 1) + lift*.46 + compression,
                 (b[1]-a[1])*.29]
    calf = b - shaft*24
    t = np.linspace(0, 1, 27)[:,None]
    spine = (1-t)**3*a + 3*(1-t)**2*t*thigh + 3*(1-t)*t**2*calf + t**3*b
    tangent = 3*((1-t)**2*(thigh-a) + 2*(1-t)*t*(calf-thigh) + t**2*(b-calf))
    normal = np.column_stack((-tangent[:,1],tangent[:,0])) / np.linalg.norm(tangent,axis=1)[:,None]
    radius = (17 - t) * (.96+.04*turn if far else 1)
    draw = ImageDraw.Draw(image)
    def band(left, right, color):
        points = np.vstack((spine + left*normal, (spine + right*normal)[::-1]))
        draw.polygon([tuple(p) for p in points], fill=color)
    band(-radius, radius, (21,23,39,255))
    ink=tuple(round(a+(b-a)*turn) for a,b in zip((48,55,83),(57,65,98))) if far else (57,65,98)
    band(-radius+5, radius-5, ink+(255,))
    band(-radius+5, -radius+9, (66,72,101,255))


def walking(sheet, gait=None):
    from gait_animation import NATURAL, weight_transfer
    timing = gait.timing if gait else NATURAL
    # The first key supplies the swinging arms and housing; the passing keys
    # supply separate left/right boots with different cuffs, toes and highlights.
    upper = key(sheet,(139,3,376,571))
    upper = cut(upper, [(0,0),(376,0),(376,417),(278,421),(259,425),
                        (233,429),(184,431),(143,430),(124,426),(105,419),(0,417)])
    left_arm = upper.crop((0,278,119,407))
    left_arm = cut(left_arm, [(0,0),(80,0),(118,10),(118,43),(80,57),(78,129),(0,129)])
    near_glove = cut(left_arm, [(0,0),(53,0),(53,34),(59,45),(70,52),(80,53),
                               (86,63),(86,129),(0,129)])
    right_arm = upper.crop((285,252,376,384))
    right_arm = cut(right_arm, [(26,0),(91,0),(91,132),(4,132),(4,101),(19,78),(26,56),(16,44)])
    torso = cut(upper, [(0,0),(376,0),(376,256),(287,256),(290,281),(298,294),
                         (306,312),(307,332),(299,348),(294,353),(292,407),(312,433),
                         (81,433),(91,404),(90,367),(88,329),(85,278),(0,278)])
    backing, glass = painted_lenses(torso)
    far = make_boot(key(sheet,(791,3,325,576)),
                    [(23,460),(69,460),(72,473),(103,475),(108,465),(125,465),
                     (125,505),(117,513),(146,530),(151,577),(23,577)], (87,476))
    near = make_boot(key(sheet,(739,631,383,576)),
                     [(187,461),(214,461),(220,474),(249,474),(256,465),(312,465),
                      (312,577),(187,577)], (238,480))
    # At the turning key the near foot is already planted at its frontal boot
    # position. Only the lifted far foot needs a gathering step to face forward.
    near_x = 236 - timing.stride*(timing.stance/2 - TURN_ENTRY)
    legs = [(0, 166, near_x-8, far, sole(*far), True),
            (.5, 218, near_x, near, sole(*near), False)]
    front_far=(near[0].transpose(Image.Transpose.FLIP_LEFT_RIGHT),(near[0].width-near[1][0],near[1][1]))
    other_glove = left_arm.transpose(Image.Transpose.FLIP_LEFT_RIGHT)
    margin_x = PAD + (54 if gait else 0)
    def render(i, turn=0):
        phase = (.5 + i/WALK_FRAMES) % 1
        beat = TAU*phase
        load = weight_transfer(phase, timing.load)
        down = (1-turn)*6.7*load
        rock = (1-turn)*math.radians(1.05*math.sin(beat-.18) + .55*load)
        body_x = margin_x + 190 + (1-turn)*1.8*math.sin(beat+.30)
        if gait:
            down, rock, shift = gait.carry(beat, turn)
            body_x = margin_x + 190 + shift
        # Take weight on the planted near boot while the far foot comes down;
        # the front pose bears weight on both soles before the facing changes.
        body_x += 8*math.sin(math.pi*turn)
        body_y = PAD + 411 + down + 6*math.sin(math.pi*turn)
        def joint(x, y):
            dx, dy = x-190, y-411
            return (body_x + dx*math.cos(rock)-dy*math.sin(rock),
                    body_y + dx*math.sin(rock)+dy*math.cos(rock))
        canvas = Image.new("RGBA", (upper.width+2*margin_x, upper.height+2*PAD))
        for shift, hip_x, step_x, boot, support, rear in legs:
            foot_phase = (phase + shift) % 1
            travel, lift, roll = foot_pose(foot_phase, timing, rear)
            gather = smooth(min(1., turn/.8))
            lift *= 1-gather
            roll *= 1-gather
            if rear and turn:
                boot=front_far if turn==1 else turn_boot(far,front_far,turn)
                support=sole(*boot)
            roll_x, sole_height = roll_on_sole(support, roll)
            ground_x = step_x + travel
            if rear:
                ground_x += (144-ground_x)*gather
            ground_y = 568 - (4*(1-gather) if rear else 0)
            foot_x = margin_x + ground_x + roll_x
            foot_y = PAD + ground_y - lift - sole_height
            ankle = foot_x, foot_y
            knee = 13*max(0, load)*(1-turn) if foot_phase < timing.stance else 0
            shin(canvas, joint(hip_x+(158-hip_x if rear else 222-hip_x)*turn,411),
                 ankle, lift, math.degrees(roll), rear, turn, knee)
            place_rigid(canvas, boot[0], boot[1], ankle, roll)
            if (i >= WALK_FRAMES/2) == rear:
                contact = (ground_x-190, ground_y-568)
        # Each glove follows an arc around its own shoulder; the elbows no longer
        # stretch the housing. The swing follows the opposite foot with a slight lag.
        if gait:
            gait.arms(canvas, joint, beat, turn, front=False)
        else:
            swing = -math.cos(beat-.16)
            left_angle = rock + math.radians((-31+33*swing)*(1-turn)-12*turn)
            place_rigid(canvas, left_arm, (100,25), joint(100+7*turn,303+7*turn), left_angle)
            # As the rear shoulder rotates away the bent arm passes behind the shell.
            tuck = smooth(turn/.70)
            if tuck < 1:
                place_rigid(canvas, right_arm, (14,102), joint(299-99*tuck,354-39*tuck),
                            rock + math.radians(24*swing*(1-tuck)+76*tuck))
            if turn:
                reveal = smooth((turn-.25)/.70)
                place_rigid(canvas, other_glove, (left_arm.width-100,25),
                            joint(189+84*reveal,310), math.radians(12))
        body = gait.look(torso, beat, turn) if gait else torso
        if turn:
            body = front_projection(body,backing,glass,turn)
        place_rigid(canvas, body, (190,411), (body_x,body_y), rock)
        if gait:
            gait.arms(canvas, joint, beat, turn, front=True)
        else:
            # The near glove travels in front of the side panel. Its original
            # shoulder remains behind the case, concealing the extraction edge.
            place_rigid(canvas, near_glove, (100,25), joint(100+7*turn,303+7*turn), left_angle)
        return (canvas, (margin_x+190,PAD+568)), contact
    frames, contacts = zip(*(render(i) for i in range(WALK_FRAMES)))
    # The first turn key is the actual passing pose. Only store the eight new keys.
    entry = round(WALK_FRAMES*TURN_ENTRY)
    turns, turn_contacts = zip(*(render(entry, smooth(i/8)) for i in range(1,9)))
    return frames, turns, contacts, [contacts[entry], *turn_contacts]


def palm_mask(pose):
    rgba = np.asarray(pose)
    r,g,b = [rgba[:,:,i].astype(int) for i in range(3)]
    y,x = np.indices(r.shape)
    inside = (x<116)&(y<186)&(r>140)&(g>123)&(b>69)&(r>b*1.12)&(rgba[:,:,3]>75)
    return Image.fromarray((inside*255).astype(np.uint8)).filter(ImageFilter.MaxFilter(13))


def waving(sheet):
    front = key(sheet,(152,636,346,595))
    other = key(sheet,(699,636,377,595))
    # The second painted key exposes the side of the housing behind the
    # upright thumb. Align the two keys by their original foot anchors.
    alt = np.asarray(other.crop((27,0,27+front.width,front.height)))
    alt_hand = np.asarray(palm_mask(other).filter(ImageFilter.MaxFilter(9)).crop((27,0,27+front.width,front.height)))>0
    region = np.asarray(palm_mask(front))>0
    y,x = np.indices(region.shape)
    # Trace the thumb where its dark ink meets the dark casing. A cream specular
    # highlight on the adjacent rivet otherwise joins the glove's color mask.
    right = np.interp(y,[0,45,50,60,68,77,80,82,85,89,98,105,111,117,123,126,
                         131,136,141,147,152,156,159,175],
                        [57,57,70,82,84,84,84,94,99,101,102,100,96,91,84,79,
                         84,86,86,82,76,66,50,50])
    region &= x<=right
    removal = np.asarray(Image.fromarray((region*255).astype(np.uint8)).filter(ImageFilter.MaxFilter(9)))>0
    base = np.array(front)
    base[removal] = alt[removal]
    # A small sliver is under the thumb in BOTH keys. Continue the side of
    # the case from the adjacent painted column; the rest is clear air.
    left = np.interp(y,[0,48,64,84,104,125,149,166],[155,125,99,83,73,72,76,78])
    overlap = removal & alt_hand
    base[removal & (x<left)] = 0
    case = overlap & (x>=left)
    source_x = np.minimum(130,np.maximum(x+18,110))
    base[case] = alt[y[case],source_x[case]]
    edge = removal & (x>=left) & (x<left+3)
    base[edge] = [24,25,42,255]
    sleeve = removal & (y>=143) & (x>=38+(y-150)*.17) & (x<79)
    base[sleeve] = np.asarray(front)[178,np.minimum(x[sleeve]+4,82)]
    hand = np.array(front)
    hand[~region] = 0
    # Clean the navy pixels just beyond the thumb's ink outline where the
    # original hand occluded the case. The palm retains the painted shading.
    rim = region & (hand[:,:,0]<100) & (hand[:,:,2]>hand[:,:,0])
    hand[rim,:3] = [27,26,38]
    body = padded(Image.fromarray(base))
    palm = padded(Image.fromarray(hand))
    frames = []
    for i in range(13):
        fraction = .5-.5*math.cos(math.pi*i/12)
        pose = body.copy()
        glove = palm.rotate(31*fraction, RESAMPLE, center=(PAD+53,PAD+148))
        pose.alpha_composite(glove)
        frames.append((pose,(PAD+177,PAD+591)))
    return frames


def quiet_poses(sheet, state):
    # The sleeping head settles into the shoulders while the feet stay put.
    if state == "attention":
        return waving(sheet)
    configs = {
        "waiting": ((190,9,318,582), (133,578), 13),
        "stopped": ((798,20,338,597), (163,593), 17),
        "offline": ((179,671,295,562), (176,558), 15),
    }
    box, anchor, count = configs[state]
    image = padded(key(sheet,box))
    frames = []
    for i in range(count):
        # Eased endpoints allow the browser and the native player to ping-pong
        # the same half-cycle without a sharp reversal.
        f = .5 - .5*math.cos(math.pi*i/(count-1))
        def offsets(x, y):
            if state == "waiting":
                eye = bell(x,y,164,220,43,31) + .7*bell(x,y,205,213,23,31)
                hand = bell(x,y,142,305,48,40)
                return f*(7.5*eye-3.8*hand), f*(3.8*eye-4.4*hand)
            if state == "stopped":
                # A rigid center holds the lettering level. The sleeves and
                # surrounding housing take up progressively less of the lift.
                core = np.clip((x-25)/46,0,1)*np.clip((315-x)/40,0,1)
                top = np.clip((y-223)/61,0,1)
                bottom = np.clip((505-y)/94,0,1)
                amount = 32*(1-f)*core*top*bottom
                return 0*x, -amount
            head = np.clip((493-y)/162,0,1)
            return -f*(5.8*head + 1.8*bell(x,y,131,385,100,44)), -f*(12*head + 2.8*bell(x,y,141,386,87,41))
        pose = deform(image,offsets)
        frames.append((pose,(anchor[0]+PAD,anchor[1]+PAD)))
    return frames


def part(image, mask):
    rgba = np.array(image)
    rgba[~mask] = 0
    return Image.fromarray(rgba)


def thought_arm(pose, donor):
    """Separate the cuff, forearm and hinged glove from the original chin pose."""
    rgba = np.asarray(pose)
    y,x = np.indices(rgba.shape[:2])
    r,g,b = [rgba[:,:,i].astype(int) for i in range(3)]
    cream = (r>155)&(g>124)&(b>95)&(r>b*1.12)&(x>98)&(x<198)&(y>273)&(y<366)
    rim = np.asarray(Image.fromarray(np.uint8(cream)*255).filter(ImageFilter.MaxFilter(13)))>0
    glove_mask = cream | (rim & (r<88) & (g<81) & (b<97))
    enclosed = Image.fromarray(np.uint8(glove_mask)).copy()
    ImageDraw.floodfill(enclosed,(0,0),2)
    glove_mask = np.asarray(enclosed)!=2
    # Trace where the bent sleeve occludes the left edge and the green lens.
    outline = [(39,345),(42,337),(48,325),(61,311),(68,306),(74,309),
               (77,315),(76,336),(72,343),(91,334),(107,321),(118,313),
               (126,335),(128,351),(119,359),(100,369),(81,376),(68,380),
               (56,380),(46,374),(40,367),(38,358)]
    sleeve_mask = Image.new("L",pose.size)
    ImageDraw.Draw(sleeve_mask).polygon(outline,fill=255)
    sleeve = np.asarray(sleeve_mask)>0
    ink = glove_mask | sleeve
    # In the raised-hand approval key the whole lower case is exposed. Register
    # that paint by the actual rim, panel seam and rivets hidden by the chin hand.
    dx = np.interp(y, [270,310,350,380,415], [34,27,26,23,20])
    dy = np.interp(x, [45,110,175,230], [1,2,3,7])
    replacement = np.array(resample_rgba(donor,x+dx,y+dy))
    dr,dg,db = [replacement[:,:,i].astype(int) for i in range(3)]
    amber = (y<299)&(dr>48)&(dg>33)&(dr>dg*1.25)&(dg>db*1.25)
    replacement[amber,0] = np.clip(229+.19*dr[amber],0,255)
    replacement[amber,1] = np.clip(129+.62*dg[amber],0,255)
    replacement[amber,2] = np.clip(15+.15*db[amber],0,255)
    # The removed sleeve also cast a shadow across the case, and the black
    # glove line is wider at its intersections with the lens rim. Clear the
    # shadow and the entire original outline. Feather only the adjoining
    # paint, away from the boundary of the hand being moved.
    proof = Image.fromarray(np.uint8(ink)*255).filter(ImageFilter.MaxFilter(29))
    refill = proof.filter(ImageFilter.GaussianBlur(4))
    body = np.array(Image.composite(Image.fromarray(replacement),pose,refill))
    # These two painted pieces overlap at the elbow. Their shared dark joint
    # stays covered throughout flexion and extension.
    boundary = np.interp(x,[38,47,56,65,74,100,125],[351,355,358,354,344,332,316])
    upper = sleeve & ~glove_mask & (y<boundary+5) & (x<77)
    fore = sleeve & ~glove_mask & (y>boundary-6)
    # At the folded elbow the back half of the near sleeve is hidden. Paint
    # the rounded joint under both pieces, using fabric from the same sleeve.
    # Once the wrist swings down, this joint replaces the original folded crease.
    joint = np.zeros_like(rgba)
    distance = np.hypot((x-55.5)/15.0,(y-357.5)/14.0)
    joint[:,:,:3] = rgba[361+(y%5),56+(x%10),:3]
    joint[distance>.76,:3] = [27,26,40]
    joint[:,:,3] = np.uint8(np.clip((1-distance)*14,0,1)*255)
    upper_arm=Image.fromarray(joint)
    upper_arm.alpha_composite(part(pose,upper))
    forearm=Image.fromarray(joint)
    forearm.alpha_composite(part(pose,fore))
    return Image.fromarray(body),upper_arm,forearm,part(pose,glove_mask)


def thought_face(pose):
    """Lift the original painted ink off the glass, preserving its antialiased edges."""
    src = np.asarray(pose)
    y,x = np.indices(src.shape[:2])
    clean = np.array(pose)
    features = []
    boxes = [(132,213,168,252),(182,200,214,240)]
    for eye,(x0,y0,x1,y1) in enumerate(boxes):
        alpha = np.zeros(src.shape[:2],dtype=np.uint8)
        for row in range(y0,y1):
            red = src[row,:,0].astype(float)
            dark = np.nonzero(red[x0:x1]<201)[0]+x0
            if len(dark)==0: continue
            left,right = max(x0,dark[0]-1),min(x1-1,dark[-1]+1)
            # Continue the local painted yellow across the eyes and brows.
            u=np.linspace(0,1,right-left+3)[1:-1,None]
            # Brighter specular paint immediately behind the left eyebrow.
            bg=(1-u)*src[row,left-1,:3]+u*src[row,right+1,:3]
            col=src[row,left:right+1,:3].astype(float)
            a=np.clip((bg[:,0]-col[:,0])/np.maximum(1,bg[:,0]-24),0,1)
            a[a<.03]=0
            alpha[row,left:right+1]=np.uint8(a*255+.5)
            clean[row,left:right+1,:3]=np.uint8(bg+.5)
        if eye==0:
            is_brow=(x<146)|(y<221-(x-149)*.14)
        else:
            is_brow=(y<210-(x-195)*.20)
        pieces=[]
        for selected in (~is_brow,is_brow):
            ink=np.array(pose)
            a=alpha.astype(float) / 255
            # Remove the backing colour from the translucent edge samples.
            colors=(src[:,:,:3]-(1-a[:,:,None])*clean[:,:,:3])/np.maximum(.01,a[:,:,None])
            ink[:,:,:3]=np.uint8(np.clip(colors,0,255))
            ink[:,:,3]=np.where(selected,alpha,0)
            tile=Image.fromarray(ink);box=tile.getbbox()
            pieces.append((tile.crop(box),box[:2]))
        features.append(pieces)
    return Image.fromarray(clean),features


def around(point, pivot, angle):
    dx,dy=point[0]-pivot[0],point[1]-pivot[1]
    c,s=math.cos(angle),math.sin(angle)
    return pivot[0]+c*dx-s*dy,pivot[1]+s*dx+c*dy


def thinking(sheet):
    base=key(sheet,(190,9,318,582))
    donor=key(sheet,(152,636,346,595))
    body,upper,fore,hand=thought_arm(base,donor)
    clean,eyes=thought_face(body)
    anchor=(PAD+133,PAD+578)
    # Degrees at full extension: shoulder, elbow and wrist have independent arcs.
    # Each action starts at the same base. The player controls ease, hold and return.
    moves={
        "blink": (6,0,0,0),
        "glance": (12,-4,-5,-8),
        "tap": (14,5,-15,-3),
        "temple": (20,11,-48,-6),
        "stretch": (26,18,93,26),
    }
    result={}
    for name,(steps,shoulder,elbow,wrist) in moves.items():
        frames=[]
        for index in range(1,steps+1):
            f=index/steps
            tilt=math.radians({"blink":0,"glance":-1.8,"tap":1,"temple":-3.3,"stretch":3.1}[name])*f
            breath={"blink":0,"glance":-1,"tap":1.5,"temple":-2,"stretch":-4.5}[name]*f
            head=clean.copy()
            if name=="blink": gaze=(0,1.4*f); shut=f; brow=(0,1.7*f)
            elif name=="glance": gaze=(13*f,-6*f); shut=.05*f; brow=(2*f,-6*f)
            elif name=="tap": gaze=(-6*f,5*f); shut=.16*f; brow=(-1*f,2*f)
            elif name=="temple": gaze=(-10*f,-3*f); shut=.28*f; brow=(-2*f,6*f)
            else: gaze=(5*f,4*f); shut=.71*f; brow=(1*f,-3*f)
            for side,((pupil,(px,py)),(eyebrow,(bx,by))) in enumerate(eyes):
                h=max(3,round(pupil.height*(1-.88*shut)))
                shrunk=pupil.resize((pupil.width,h),RESAMPLE)
                # As the upper lid comes down, the eye closes into an inked arc.
                if shut>.60:
                    lift=(shut-.6)/.4
                    yy,xx=np.indices((h+3,pupil.width),dtype=float)
                    curve=2.3*lift*(2*xx/max(1,pupil.width-1)-1)**2
                    pad=Image.new("RGBA",(pupil.width,h+6))
                    pad.alpha_composite(shrunk,(0,2))
                    shrunk=resample_rgba(pad,xx,yy+2-curve)
                dx,dy=gaze
                place_rigid(head,shrunk,(0,0),(px+dx,py+.57*(pupil.height-h)+dy),0)
                amount=(1 if side==0 else .58)
                place_rigid(head,eyebrow,(eyebrow.width/2,eyebrow.height/2),
                            (bx+eyebrow.width/2+brow[0],by+eyebrow.height/2+brow[1]*amount),
                            math.radians((9 if name=="temple" else -5 if name=="glance" else 0)*f*(1 if not side else -1)))
            arm=padded(head)
            sh=math.radians(shoulder*f)
            fore_angle=sh+math.radians(elbow*f)
            hand_angle=fore_angle+math.radians(wrist*f)
            shoulder_pos=(69,311); elbow_pos=(56,354); wrist_pos=(117,332)
            elbow_now=around(elbow_pos,shoulder_pos,sh)
            wrist_rel=around(wrist_pos,elbow_pos,fore_angle)
            wrist_now=(elbow_now[0]+wrist_rel[0]-elbow_pos[0],
                       elbow_now[1]+wrist_rel[1]-elbow_pos[1])
            for piece,joint,position,angle in ((upper,shoulder_pos,shoulder_pos,sh),
                              (fore,elbow_pos,elbow_now,fore_angle),(hand,wrist_pos,wrist_now,hand_angle)):
                place_rigid(arm,piece,joint,(position[0]+PAD,position[1]+PAD),angle)
            # Tilt the torso gently from the hips. The boots stay planted.
            def shifts(x,y):
                weight=np.clip((495-y)/95,0,1)
                return ((y-415)*tilt*weight, (-(x-145)*tilt-breath)*weight)
            pose=deform(arm,shifts) if tilt or breath else arm
            frames.append((pose,anchor))
        result[name]=frames
    return result


def pack(specs, target, scale=SCALE, save_colour_edges=None):
    crops = []
    for state, (poses, meta) in specs.items():
        meta["frames"], meta["anchors"] = [], []
        if state == "attention": meta["lens"] = []
        for i, (pose, anchor) in enumerate(poses):
            # Resize the transparent image as a whole (premultiplied by Pillow)
            # before taking a tight crop, to retain the same scale in every pose.
            size = tuple(round(k*scale) for k in pose.size)
            resized = pose.resize(size,Image.Resampling.LANCZOS)
            sx,sy = size[0]/pose.width,size[1]/pose.height
            ax,ay = round(anchor[0]*sx),round(anchor[1]*sy)
            if state == "turn" and i == len(poses)-1:
                # Registration to the rounded, packed anchor ensures the texture is
                # exactly the same at the instant the outgoing facing is reversed.
                right=resized.crop((ax,0,resized.width,resized.height))
                resized.paste(right.transpose(Image.Transpose.FLIP_LEFT_RIGHT),(ax-right.width,0))
            left,top,right,bottom = resized.getbbox()
            left, top = min(left,ax)-2, min(top,ay)-2
            right, bottom = max(right,ax+1)+2, max(bottom,ay+1)+2
            crop = resized.crop((left,top,right,bottom))
            meta["anchors"].append([ax-left,ay-top])
            if state == "attention":
                meta["lens"].append([round((190+PAD)*sx-left),round((133+PAD)*sy-top),
                                     round(58*sx),round(51*sy)])
            crops.append((meta,crop))
    cw,ch = max(im.width for _,im in crops)+4,max(im.height for _,im in crops)+4
    cols = max(1,round(math.sqrt(len(crops)*ch/cw)))
    atlas = Image.new("RGBA",(cw*cols,ch*math.ceil(len(crops)/cols)))
    for k,(meta,im) in enumerate(crops):
        x, y = (k%cols)*cw+2,(k//cols)*ch+2
        atlas.paste(im,(x,y))
        meta["frames"].append([x,y,im.width,im.height])
    if save_colour_edges:
        save_colour_edges(atlas,target)
        return
    # Keep the painted texture as RGB colors. Alpha samples at external contours
    # are almost entirely the dark ink; separate alpha entries preserve soft edges.
    rgba = np.asarray(atlas)
    alpha = rgba[:,:,3]
    sample = rgba[::4,::4]
    sample = sample[sample[:,:,3]>=247,:3][::3]
    swatch = Image.fromarray(sample.reshape(-1,1,3)).quantize(colors=224,method=Image.Quantize.MEDIANCUT)
    colors = np.array(swatch.getpalette()[:224*3],dtype=np.uint8).reshape(-1,3)
    palette = np.zeros((256,3),dtype=np.uint8)
    palette[:224] = colors
    opacity = [255]*224+[0]+[0]*31
    mask = (alpha>0)&(alpha<247)
    groups = np.minimum(30,alpha[mask].astype(int)*31//247)
    translucent = rgba[mask]
    for group in range(31):
        pixels = translucent[groups==group]
        if len(pixels):
            palette[225+group] = np.median(pixels[:,:3],axis=0)
            opacity[225+group] = int(np.median(pixels[:,3]))
    # Fill unused palette entries with an existing ink for the opaque lookup,
    # then assign edge indices using alpha, independently of the interior colors.
    lookup = Image.new("P",(1,1))
    lookup.putpalette(np.vstack((colors,np.tile(colors[0],(32,1)))).ravel().tolist())
    pixels = np.array(atlas.convert("RGB").quantize(palette=lookup,dither=Image.Dither.NONE))
    pixels[pixels>=224] = 0
    pixels[alpha==0] = 224
    pixels[mask] = 225+groups
    indexed = Image.frombytes("P",atlas.size,pixels.tobytes())
    indexed.putpalette(palette.ravel().tolist())
    indexed.save(target,transparency=bytes(opacity),compress_level=9)


def append_thinking(target, meta, actions):
    """Retain the original packed pixels and palette, adding new crops in free space."""
    with Image.open(target) as original:
        legacy = original.copy()
        opacity = original.info["transparency"]
        palette = original.getpalette()
    lookup = Image.new("P",(1,1))
    lookup.putpalette(palette[:224*3]+palette[:3]*32)
    tiles = []
    meta["actions"] = {}
    for name, poses in actions.items():
        first = len(meta["frames"])
        meta["frames"].append(meta["frames"][0])
        meta["anchors"].append(meta["anchors"][0])
        for pose, anchor in poses:
            size = tuple(round(k*SCALE) for k in pose.size)
            scaled = pose.resize(size,Image.Resampling.LANCZOS)
            ax,ay = (round(a*k/n) for a,k,n in zip(anchor,size,pose.size))
            l,t,r,b = scaled.getbbox()
            l,t = min(l,ax)-2,min(t,ay)-2
            crop = scaled.crop((l,t,max(r,ax+1)+2,max(b,ay+1)+2))
            alpha = np.asarray(crop)[:,:,3]
            pixels = np.array(crop.convert("RGB").quantize(palette=lookup,dither=Image.Dither.NONE))
            pixels[pixels>=224] = 0
            pixels[alpha==0] = 224
            edge = (alpha>0)&(alpha<247)
            pixels[edge] = 225+np.minimum(30,alpha[edge].astype(int)*31//247)
            tile = Image.frombytes("P",crop.size,pixels.tobytes())
            tile.putpalette(palette)
            bounds = [0,0,tile.width,tile.height]
            tiles.append((tile,bounds))
            meta["frames"].append(bounds)
            meta["anchors"].append([ax-l,ay-t])
        meta["actions"][name] = [first,len(meta["frames"])-1]
    # The original rectangle remains at (0,0). Fill its right side, then the
    # remaining rows below it, within common GPU texture-size limits.
    edge_limit = 4096
    left,x,y,row_height = legacy.width,legacy.width,0,0
    width,height = legacy.size
    for tile, box in tiles:
        if x+tile.width+4>edge_limit:
            x,y,row_height = left,y+row_height,0
        if left and y+tile.height+4>legacy.height:
            left,x,y,row_height = 0,0,legacy.height,0
        box[0],box[1] = x+2,y+2
        x += tile.width+4
        row_height = max(row_height,tile.height+4)
        width,height = max(width,x),max(height,y+row_height)
    if width>edge_limit or height>edge_limit:
        raise ValueError("Thinking poses exceed the 4096-pixel atlas budget.")
    atlas = Image.new("P",(width,height),224)
    atlas.putpalette(palette)
    atlas.paste(legacy,(0,0))
    for tile,box in tiles:
        atlas.paste(tile,tuple(box[:2]))
    atlas.save(target,transparency=opacity,compress_level=9)


def pack_thinking_gestures(staging, metadata):
    from thinking_gestures import gesture_frames
    from thinking_props import prop_frames
    # Store full gestures separately from the reversible legacy arm poses.
    # Include both resting endpoints so a half-finished fold never plays backwards.
    fps, scale = 50, .45
    paths = []
    with Image.open(SOURCE/"walklight-alert.png") as sheet:
        for name, duration, produce in (
            ("balance", 2.4, gesture_frames), ("angle", 2.6, gesture_frames),
            ("thread", 3.4, prop_frames), ("fold", 4.2, prop_frames),
        ):
            state = "think_" + name
            path = "walklight-think-" + name + ".png"
            count = round(duration * fps) + 1
            meta = {"image": path, "referenceHeight": round(590 * scale),
                    "fps": fps, "pingPong": False}
            pack({state: (produce(sheet, name, count), meta)}, staging/path, scale=scale)
            with Image.open(staging/path) as atlas:
                if max(atlas.size) > 4096 or len(meta["frames"]) != count:
                    raise ValueError(f"{name}: expected {count} frames in a texture of at most 4096 pixels per side")
            metadata[state] = meta
            paths.append(path)
    return paths


def dual_revolver_clip():
    from dual_revolvers import CLIP, COLUMNS, FOOT, FPS, SCALE, STAGE, TICKS

    width, height = STAGE
    frames = [[i % COLUMNS * width, i // COLUMNS * height, width, height] for i in range(TICKS)]
    # Classic cues sample both endpoints. Hold the last Rust cell until the cue ends.
    frames.append(frames[-1])
    return {"image": f"../../assets/packs/walklight/{CLIP}.png", "referenceHeight": round(590 * SCALE),
            "fps": FPS, "pingPong": False, "frames": frames, "anchors": [FOOT] * len(frames)}


def bake_walk(staging, sheet, name, gait, timing, scale):
    path = "walklight-walk.png" if gait is None else f"walklight-gaits-{gait.name}.png"
    frames, turns, contacts, turn_contacts = walking(sheet, gait)
    # pack() scales the whole canvas to integer dimensions before cropping. Retain
    # the same subpixel registration for the virtual point underneath each ankle.
    canvas, (ax, ay) = frames[0]
    sx = round(canvas.width*scale) / canvas.width
    sy = round(canvas.height*scale) / canvas.height
    def marks(points):
        return [[round((ax+x)*sx-round(ax*sx), 4), round((ay+y)*sy-round(ay*sy), 4)]
                for x, y in points]
    meta = {"image":path, "referenceHeight":round(580*scale), "fps":WALK_FRAMES/timing.period,
            "pingPong":False, "strideLength":round(timing.stride*sx, 4)}
    turning = {}
    pack({name:(frames,meta), "turn":(turns,turning)}, staging/path, scale=scale)
    entry = round(WALK_FRAMES*TURN_ENTRY)
    meta.update(turnEntryPhase=TURN_ENTRY, turnFrames=[meta["frames"][entry]]+turning["frames"],
                turnAnchors=[meta["anchors"][entry]]+turning["anchors"],
                contacts=marks(contacts), turnContacts=marks(turn_contacts))
    return meta


def bake_walks(staging):
    from gait_animation import Gait, Hands, NATURAL, STYLES, SCALE as gait_scale
    with Image.open(SOURCE/"走走灯-三种前进步态设计.png") as design:
        hands = Hands(design)
    with Image.open(SOURCE/"walklight-walk.png") as sheet:
        walks = {"working": bake_walk(staging, sheet, "working", None, NATURAL, SCALE)}
        for name, timing in STYLES.items():
            state = "walk_" + name
            walks[state] = bake_walk(staging, sheet, state, Gait(name, hands), timing, gait_scale)
    return walks


def main():
    files = {"alert":["waiting","attention"], "rest":["stopped","offline"]}
    timing = {"waiting":(590,9.6), "attention":(596,36),
              "stopped":(695,17), "offline":(695,5.32)}
    metadata = {}
    with tempfile.TemporaryDirectory(dir=OUT) as temporary:
        staging = Path(temporary)
        walks = bake_walks(staging)
        metadata["working"] = walks["working"]
        for name, states in files.items():
            path = "walklight-"+name+".png"
            with Image.open(SOURCE/path) as source:
                specs = {}
                for state in states:
                    poses = quiet_poses(source,state)
                    height, fps = timing[state]
                    meta = {"image":path,"referenceHeight":round(height*SCALE),"fps":fps}
                    if state=="stopped": meta["poster"]=len(poses)-1
                    specs[state] = poses,meta
                    metadata[state] = meta
                pack(specs, staging/path)
                if "waiting" in states:
                    append_thinking(staging/path,metadata["waiting"],thinking(source))
                    thinking_score = runpy.run_path(str(SCRIPTS/"thinking_cues.py"))
                    metadata["waiting"]["cues"] = thinking_score["THINKING_CUES"]
                    metadata["waiting"]["thinking"] = thinking_score["THINKING_POOL"]
        from tool_animation import TOOL_CLIPS, TOOL_SCALE, generate, save_palette
        tool_path = "walklight-tools.png"
        with Image.open(SOURCE/"walklight-walk.png") as source:
            tool_poses = generate(source)
        tool_specs = {}
        for name,(_,fps,poster) in TOOL_CLIPS.items():
            meta = {"image":tool_path,"referenceHeight":round(580*TOOL_SCALE),"fps":fps,
                    "poster":poster,"pingPong":False}
            metadata[name] = meta
            tool_specs[name] = tool_poses[name],meta
        pack(tool_specs,staging/tool_path,scale=TOOL_SCALE,save_colour_edges=save_palette)
        # Keep the original shared tool page intact for the network action.
        from solo_forge import bake_classic
        metadata["local_tool"] = bake_classic(staging)
        metadata.update(walks)
        thinking_paths = pack_thinking_gestures(staging, metadata)
        metadata["think_dual_revolvers"] = dual_revolver_clip()
        lines = ["// Generated by concepts/source/build_animation.py from the original painted keys.",
                 "window.WalklightFrames = {"]
        for state, fields in metadata.items():
            lines.append("  "+state+": {")
            for name, value in fields.items():
                if isinstance(value, list):
                    lines.append("    "+name+": [")
                    for i in range(0,len(value),5):
                        rows = ", ".join(json.dumps(item,separators=(",",":")) for item in value[i:i+5])
                        lines.append("      "+rows+",")
                    lines.append("    ],")
                else:
                    lines.append("    "+name+": "+json.dumps(value)+",")
            lines.append("  },")
        lines.append("};")
        (staging/"walklight-frames.js").write_text("\n".join(lines)+"\n", encoding="utf-8")
        for path in [*("walklight-"+name+".png" for name in files),tool_path,metadata["local_tool"]["image"],
                     *(spec["image"] for spec in walks.values()),*thinking_paths,"walklight-frames.js"]:
            dest = OUT/path
            if not dest.is_file() or (staging/path).read_bytes() != dest.read_bytes():
                (staging/path).replace(dest)


if __name__ == "__main__":
    main()
