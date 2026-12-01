"""The workshop hammer and short-wave transceiver, painted in the walking key's coordinates."""

import math

import numpy as np
from PIL import Image, ImageColor, ImageDraw, ImageFilter

from build_animation import key, cut, make_boot, sole, shin, place_rigid, smooth


INK = "#191b2a"
PAPER = "#ffe9b5"
TAU = math.tau
TOOL_SCALE = .58
TOOL_CLIPS = {"local_tool": (60, 36, 30), "network_tool": (72, 30, 28)}


def save_palette(atlas,target):
    """Preserve colored antialias samples on sparks and radio waves at desktop size."""
    rgba=np.asarray(atlas)
    alpha=rgba[:,:,3]
    accents=["#a44225","#ac6842","#fff1a6","#ffba3f","#eb9255","#f89024","#914129",
             "#fff4b2","#394b5d","#71dfc5","#795736","#ffbc61","#ffb042","#dc5931","#d6d4a0"]
    sample=rgba[::4,::4];sample=sample[sample[:,:,3]>=247,:3][::3]
    swatch=Image.fromarray(sample.reshape(-1,1,3)).quantize(colors=207-len(accents),method=Image.Quantize.MEDIANCUT)
    opaque=swatch.getpalette()[:(207-len(accents))*3]
    opaque.extend(channel for colour in accents for channel in ImageColor.getrgb(colour))
    lookup=Image.new("P",(1,1))
    lookup.putpalette(opaque+opaque[:3]*49)
    pixels=np.array(atlas.convert("RGB").quantize(palette=lookup,dither=Image.Dither.NONE))
    pixels[pixels>=207]=0
    pixels[alpha<5]=207
    edge=(alpha>=5)&(alpha<247)
    colors=rgba[edge,:3].astype(np.int32)
    inks=["#171a29","#855430","#ec8434","#ffcb67","#fbe6b3","#536880","#75d8bf","#a7babe"]
    hues=np.array([ImageColor.getrgb(colour) for colour in inks],dtype=np.int32)
    distance=np.full(len(colors),10**6)
    nearest=np.zeros(len(colors),dtype=np.uint8)
    for i,hue in enumerate(hues):
        error=np.sum((colors-hue)**2,axis=1)
        take=error<distance
        nearest[take]=i
        distance[take]=error[take]
    level=np.minimum(5,alpha[edge].astype(np.int32)*6//247)
    pixels[edge]=208+6*nearest+level
    indexed=Image.frombytes("P",atlas.size,pixels.tobytes())
    indexed.putpalette(opaque+[0,0,0]+hues.repeat(6,axis=0).ravel().tolist())
    indexed.save(target,transparency=bytes([255]*207+[0]+[21,62,103,145,186,231]*8),compress_level=9)


def curve(t, keys):
    """Cubic Hermite keys. Tangents are specified in units per complete cycle."""
    for (a,x,v),(b,y,w) in zip(keys,keys[1:]):
        if t <= b:
            u=(t-a)/(b-a)
            return (2*u**3-3*u*u+1)*x+(u**3-2*u*u+u)*(b-a)*v+(-2*u**3+3*u*u)*y+(u**3-u*u)*(b-a)*w
    return keys[-1][1]


def envelope(t, a, b, c, d):
    return smooth((t-a)/(b-a))*(1-smooth((t-c)/(d-c)))


def poly(draw, vertices, fill, ink=INK, width=4):
    draw.polygon(vertices,fill=fill)
    if ink:
        draw.line([*vertices, vertices[0]],fill=ink,width=width,joint="curve")


def bezier(a,b,c,d,count=23):
    t=np.linspace(0,1,count)[:,None]
    return ((1-t)**3*a+3*t*(1-t)**2*b+3*t*t*(1-t)*c+t**3*d)


def sleeve(im, shoulder, elbow, wrist, bend):
    a,b,c=[np.array(v,dtype=float) for v in (shoulder,elbow,wrist)]
    bisector=(c-a)/max(1,np.linalg.norm(c-a))
    one=bezier(a,a+np.array([23,4+bend]),b-bisector*17,b)
    two=bezier(b,b+bisector*17,c+np.array([-19,9]),c)
    points=np.vstack((one,two[1:]))
    delta=np.gradient(points,axis=0);norm=np.c_[-delta[:,1],delta[:,0]]/np.maximum(1,np.linalg.norm(delta,axis=1)[:,None])
    radius=np.interp(np.linspace(0,1,len(points)),[0,.40,.61,1],[14,17,16,13])[:,None]
    draw=ImageDraw.Draw(im)
    def band(low,high,colour):
        pts=np.vstack((points+norm*low,(points+norm*high)[::-1]))
        draw.polygon([tuple(p) for p in pts],fill=colour)
    band(-radius,radius,INK)
    band(-radius+4,radius-4,"#48577e")
    band(-radius+4,-radius+8,"#6678a4")
    band(radius-8,radius-4,"#343d5e")


def glove_part(image):
    region=image.crop((292,254,375,350))
    p=np.asarray(region);r,g,b=[p[:,:,i].astype(int) for i in range(3)]
    cream=(r>138)&(g>110)&(b>68)&(r>b*1.1)&(p[:,:,3]>100)
    allowed=Image.new("L",region.size)
    ImageDraw.Draw(allowed).polygon([(1,43),(9,30),(15,28),(16,17),(26,6),(43,4),(58,9),
                  (73,21),(81,38),(82,66),(73,77),(63,91),(50,94),(32,92),(23,87),
                  (20,78),(18,67),(9,59)],fill=255)
    black=(r<95)&(g<95)&(b<110)
    rim=np.asarray(Image.fromarray(np.uint8(cream)*255).filter(ImageFilter.MaxFilter(13)))>0
    take=(cream|(rim&black))&(np.asarray(allowed)>0)
    mask=Image.fromarray(np.uint8(take)).copy()
    ImageDraw.floodfill(mask,(0,0),2)
    rgba=np.array(region);rgba[np.asarray(mask)==2]=0
    return Image.fromarray(rgba)


def split_gaze(body):
    """Lift only the two dark pupils, retaining the hand-painted optics and mouth."""
    clean=np.array(body);orig=clean.copy()
    pupils=[]
    for x0,y0,x1,y1 in [(209,329,230,361),(252,323,275,357)]:
        layer=np.zeros((y1-y0,x1-x0,4),dtype=np.uint8)
        for row in range(y0,y1):
            rgb=orig[row,:,1]
            pos=np.flatnonzero(rgb[x0:x1]<108)+x0
            if not len(pos):continue
            l=max(x0,pos[0]-1);r=min(x1-1,pos[-1]+1)
            u=np.linspace(0,1,r-l+3)[1:-1,None]
            backing=(1-u)*orig[row,l-1,:3]+u*orig[row,r+1,:3]
            col=orig[row,l:r+1,:3].astype(float)
            alpha=np.clip((backing[:,1]-col[:,1])/np.maximum(1,backing[:,1]-24),0,1)[:,None]
            layer[row-y0,l-x0:r-x0+1,:3]=np.uint8(np.clip((col-(1-alpha)*backing)/np.maximum(.015,alpha),0,255))
            layer[row-y0,l-x0:r-x0+1,3]=np.uint8(alpha[:,0]*255)
            clean[row,l:r+1,:3]=np.uint8(backing)
        pupils.append((Image.fromarray(layer),x0,y0))
    return Image.fromarray(clean),pupils


def anvil(im, phase, contact):
    d=ImageDraw.Draw(im)
    age=(phase-contact)*60/36
    bounce=math.sin(max(0,age)*43)*math.exp(-max(0,age)*17)*2.0 if age>0 else 0
    # A squat oak block and steel railway anvil with a projecting, forged horn.
    poly(d,[(371,512),(458,507),(473,516),(471,549),(452,557),(367,556),(360,550),(361,520)],"#916545")
    poly(d,[(458,513),(471,515),(470,550),(451,556),(452,524)],"#72503f",None)
    d.line([(374,525),(372,548),(379,551)],fill="#b48354",width=3)
    d.line([(389,541),(399,538),(409,539)],fill="#71503e",width=3)
    d.line([(429,530),(428,548),(434,552)],fill="#74513b",width=3)
    poly(d,[(334,450),(348,449),(351,434),(463,432),(472,437),(531,438),
            (519,449),(498,457),(470,460),(452,470),(443,483),(443,490),
            (452,497),(470,501),(473,512),(457,519),(361,519),(353,513),
            (356,504),(377,500),(386,493),(386,487),(379,478),(366,468),(338,463)],"#657587")
    poly(d,[(340,446),(353,433),(463,431),(471,436),(528,438),(515,443),
            (461,445),(451,449),(337,452)],"#a7b5bd",INK,3)
    poly(d,[(365,463),(458,457),(445,469),(434,484),(434,495),(445,501),
            (378,503),(392,495),(393,484),(382,473)],"#475369",None)
    d.line([(390,475),(399,482),(399,492)],fill="#8393a1",width=3)
    d.line([(361,508),(456,507),(469,504)],fill="#aab6bb",width=3)
    d.line([(368,515),(452,515)],fill="#46516a",width=3)
    # Warm iron physically sits on the face; the thin scale breathes after a strike.
    dy=round(bounce)
    poly(d,[(379,431+dy),(399,424+dy),(448,424+dy),(470,429+dy),(466,437+dy),
            (401,439+dy),(379,437+dy)],"#dc5931",INK,3)
    d.polygon([(382,431+dy),(400,426+dy),(448,426+dy),(465,429+dy),
               (450,432+dy),(396,434+dy)],fill="#ffb042")
    if 0<=age<.40:
        r=3+int(12*(1-age/.4))
        d.ellipse((440-r,427+dy,440+r,431+dy),fill="#ffdc67")


def hammer(im, grip, angle):
    direction=np.array([math.cos(angle),math.sin(angle)])
    normal=np.array([-direction[1],direction[0]])
    def pos(x,y):
        return tuple(np.asarray(grip)+x*direction+y*normal)
    d=ImageDraw.Draw(im)
    def shape(pts,colour,edge=INK,n=4):
        poly(d,[pos(x,y) for x,y in pts],colour,edge,n)
    shape([(-28,-9),(5,-7),(78,-6),(109,-9),(111,8),(76,7),(4,9),(-25,12),(-31,7)],"#bd7546")
    d.line([pos(-22,-4),pos(36,-3),pos(77,-3)],fill="#efb971",width=3)
    d.line([pos(13,5),pos(65,3)],fill="#855039",width=3)
    # Cross-peen poll above the eye. Wide, flat polished striking face below.
    shape([(88,-30),(98,-38),(110,-35),(115,-22),(114,-12),(120,7),
           (120,22),(114,28),(94,28),(87,22),(88,8),(94,-9),(90,-18)],"#61738c")
    shape([(88,-30),(98,-38),(110,-35),(106,-27),(96,-22)],"#aebcc7",INK,2)
    shape([(113,-23),(114,-10),(119,9),(117,19),(110,17),(106,2)],"#45516c",None)
    shape([(88,19),(116,19),(120,22),(114,28),(94,28),(87,23)],"#c0cbd0",INK,3)
    d.line([pos(91,18),pos(109,16)],fill="#e6e6d9",width=2)


def sparks(im, phase, contact):
    age=(phase-contact)*60/36
    if age<0 or age>.64:return
    origin=np.array([440.,427.]);d=ImageDraw.Draw(im)
    # Lighter scale sprays forward, heavy fragments fly back. Each carries
    # its own launch offset, velocity, ballistic drop, cooling time and radius.
    grains=[(0,246,-280,.49,5.2),(.006,315,-210,.49,4.9),(.012,158,-359,.55,5.0),
            (.020,78,-366,.51,4.8),(.031,301,-83,.43,4.5),(.042,60,-245,.41,3.8),
            (.009,-160,-252,.46,4.7),(.026,-214,-152,.44,4.3),(.048,-78,-283,.42,3.7),
            (.063,228,-235,.45,4.2),(.084,146,-183,.41,3.5),(.108,-164,-195,.39,3.9),
            (.021,21,-296,.49,4.1),(.137,204,-124,.45,3.4)]
    for start,vx,vy,life,radius in grains:
        t=age-start
        if t<0 or t>life:continue
        q=t/life
        tip=origin+[vx*t,vy*t+410*t*t]
        velocity=np.array([vx,vy+820*t]);direction=velocity/max(1,np.linalg.norm(velocity))
        normal=np.array([-direction[1],direction[0]])
        length=(5+min(27,np.linalg.norm(velocity)*.074))*(1-q**1.5)
        radius=max(.45,radius*(1-q*q))
        tail=tip-direction*length;mid=tip-direction*(length*.42)
        outer=[tuple(tip+direction*2),tuple(mid+normal*(radius+1.8)),tuple(tail),tuple(mid-normal*(radius+1.8))]
        d.polygon(outer,fill="#a44225" if q<.72 else "#ac6842")
        d.polygon([tuple(tip),tuple(mid+normal*radius),tuple(tail+direction*2),tuple(mid-normal*radius)],
                  fill="#fff1a6" if q<.43 else "#ffba3f" if q<.77 else "#eb9255")
    if age<.10:
        power=1-age/.10
        rays=[(0,0),(19,-5),(6,-2),(18,-24),(3,-6),(2,-33),(-3,-6),
              (-24,-19),(-8,-4),(-27,-6),(-6,0),(-12,6),(2,2),(23,8),(9,2)]
        d.polygon([(440+dx*power,427+dy*power) for dx,dy in rays],fill="#f89024",outline="#914129",width=2)
        d.polygon([(440+dx*power*.75,427+dy*power*.75) for dx,dy in rays],fill="#fff4b2")


def radio(im, t, tune, active, echo):
    d=ImageDraw.Draw(im)
    pivot=np.array([354.,337.])
    angle=math.radians(-11+29*tune+2.2*math.sin(TAU*t)*tune)
    axis=np.array([math.sin(angle),-math.cos(angle)])
    side=np.array([axis[1],-axis[0]])
    tip=pivot+axis*(128+13*tune)
    def point(length,width=0): return tuple(pivot+axis*length+side*width)
    # Telescoping steel whip. The lacquered end bead remains visible on light desktops.
    for lo,hi,thickness in [(0,50,12),(49,92,9),(91,np.linalg.norm(tip-pivot),6)]:
        d.line([point(lo),point(hi)],fill=INK,width=thickness)
        d.line([point(lo,1),point(hi,1)],fill="#a7bac0",width=max(2,thickness-4))
        if lo:d.line([point(lo,-4),point(lo,4)],fill=INK,width=4)
    x,y=tip
    d.ellipse((x-6,y-6,x+6,y+6),fill="#e3a84f",outline=INK,width=3)
    # A substantial portable receiver: protective corners, speaker, analog
    # signal meter, tuning wheel and a separate transmit/status jewel.
    poly(d,[(326,329),(399,323),(419,334),(422,405),(413,427),(340,435),
            (320,421),(316,348)],"#556b77",INK,5)
    poly(d,[(399,325),(417,334),(420,405),(413,424),(402,421),(405,349)],"#38465b",INK,3)
    poly(d,[(320,345),(327,332),(395,326),(405,337),(405,413),(397,423),
            (338,428),(325,418)],"#819a98",INK,3)
    d.rounded_rectangle((329,344,390,373),radius=5,fill=INK)
    d.rounded_rectangle((333,348,386,369),radius=3,fill="#d6d4a0")
    for j in range(6):d.line((338+8*j,351,338+8*j,355+(j%2)),fill="#59665d",width=2)
    d.line([(356,368),(348+int(26*max(active*.55,echo)),353)],fill="#a14d38",width=3)
    for j in range(4):d.line([(332,383+7*j),(356,381+7*j)],fill="#374555",width=3)
    d.ellipse((363,378,394,409),fill="#344450",outline=INK,width=3)
    d.ellipse((367,381,389,404),fill="#bba776",outline=INK,width=2)
    dial=math.radians(-95+92*tune)
    d.line([(378,393),(378+9*math.cos(dial),393+9*math.sin(dial))],fill=INK,width=3)
    d.ellipse((388,331,400,343),fill="#ffbf5e" if echo>.15 else "#8be5c3" if active>.18 else "#344e4d",outline=INK,width=2)
    d.line([(336,422),(391,416)],fill="#c0c1a1",width=2)
    return tip


def signals(im, tip, phase):
    d=ImageDraw.Draw(im)
    # Outgoing twin mint wavefronts expand away from the tip. Warm broken
    # echo arcs and an inward arrow converge back on it after a quiet window.
    for start,duration,received in [(.235,.22,False),(.298,.22,False),(.367,.22,False),
                                    (.60,.22,True),(.67,.22,True)]:
        q=(phase-start)/duration
        if not 0<q<1:continue
        radius=17+83*(1-q if received else q)
        weight=math.sin(math.pi*q)**.60
        w=max(1,round(5*weight))
        ink="#394b5d" if not received else "#795736"
        colour="#71dfc5" if not received else "#ffbc61"
        for a,b in ([(-43,-28),(-20,-5),(4,19)] if received else [(-43,18)]):
            p=[(tip[0]+radius*math.cos(u),tip[1]+radius*math.sin(u)) for u in np.radians(np.linspace(a,b,15))]
            d.line(p,fill=ink,width=w+2,joint="curve");d.line(p,fill=colour,width=w,joint="curve")
        if received:
            x,y=tip+[radius*.92,-radius*.24]
            d.line([(x+7,y-6),(x,y),(x+8,y+5)],fill=ink,width=w+3,joint="curve")
            d.line([(x+7,y-6),(x,y),(x+8,y+5)],fill=colour,width=w,joint="curve")


def generate(sheet):
    upper=key(sheet,(139,3,376,571))
    torso=cut(upper,[(0,0),(376,0),(376,256),(287,256),(290,281),(298,294),
        (306,312),(307,332),(299,348),(294,353),(292,407),(312,433),
        (81,433),(91,404),(90,367),(88,329),(85,278),(0,278)])
    # Limit the bottom to the original housing silhouette (the legs are separate).
    torso=cut(torso,[(0,0),(376,0),(376,417),(278,421),(259,425),
                     (233,429),(184,431),(143,430),(124,426),(105,419),(0,417)])
    clean,eyes=split_gaze(torso)
    counter=cut(upper.crop((0,278,119,407)),[(0,0),(80,0),(118,10),(118,43),(80,57),(78,129),(0,129)])
    glove=glove_part(upper)
    far=make_boot(key(sheet,(791,3,325,576)),[(23,460),(69,460),(72,473),(103,475),(108,465),(125,465),
        (125,505),(117,513),(146,530),(151,577),(23,577)],(87,476))
    near=make_boot(key(sheet,(739,631,383,576)),[(187,461),(214,461),(220,474),(249,474),(256,465),
        (312,465),(312,577),(187,577)],(238,480))
    legs=[(far,sole(*far),148,137,True),(near,sole(*near),216,229,False)]
    def render(name,i):
        n,fps,_=TOOL_CLIPS[name];t=i/n
        canvas=Image.new("RGBA",(650,625));offset=np.array([28,24]);contact=.45
        if name=="local_tool":
            a=curve(t,[(0,-55,0),(.22,-108,0),(.29,-111,0),(contact,13,1080)] if t<=contact else
                      [(contact,13,-660),(.54,-23,0),(.61,-7,0),(.72,-18,-84),(1,-55,0)])
            # The shoulder leads the motion; the heavier steel head lags on
            # the upswing. The striking face meets the top of the work, not the handle.
            down=curve(t,[(0,.38,0),(.24,0,0),(.29,.012,0),(contact,1,7)] if t<=contact else
                         [(contact,1,-2.8),(.56,.82,0),(.62,.88,0),(.73,.74,-1.2),(1,.38,0)])
            angle=math.radians(a)
            impact=np.array([440.,427.])-np.array([math.cos(math.radians(13)),math.sin(math.radians(13))])*104-np.array([-math.sin(math.radians(13)),math.cos(math.radians(13))])*28
            grip=np.array([336+8*down,236+142*down])+(impact-np.array([344,378]))*down
            grip[0]+=12*math.sin(math.pi*down)
            elbow=(307+13*down,300+70*down)
            lean=math.radians(-2.8+6.2*down);dip=-1+9*down
            look=(3.6+2.3*down,-2.5+9*down)
            counter_angle=math.radians(8-20*down)
        else:
            tune=envelope(t,.035,.25,.69,.91)
            lift=envelope(t,.055,.23,.38,.56)
            active=envelope(t,.22,.27,.48,.57)
            echo=envelope(t,.60,.73,.84,.94)
            grip=np.array([396-31*lift+3*echo,392-55*lift-3*echo])
            elbow=(309+13*lift,387-41*lift)
            lean=math.radians(1-2.1*lift+1.4*echo);dip=2-3*lift+2*echo
            look=(3+5*lift+4*echo,3-9*lift-5*echo)
            counter_angle=math.radians(-3+5*lift-4*echo)
        hip=offset+np.array([188.,410+dip]);cos,sin=math.cos(lean),math.sin(lean)
        def joint(x,y):
            dx,dy=x-188,y-410
            return (hip[0]+dx*cos-dy*sin,hip[1]+dx*sin+dy*cos)
        for (boot,pivot),(sx,sy),hx,fx,rear in legs:
            ankle=(fx+offset[0],560+offset[1]-sy.max()-(3 if rear else 0))
            shin(canvas,joint(hx,411),ankle,0,0,rear)
            place_rigid(canvas,boot,pivot,ankle,0)
        place_rigid(canvas,counter,(100,25),joint(100,303),lean+counter_angle)
        sleeve(canvas,joint(285,319),offset+elbow,offset+grip,5)
        shell=clean.copy()
        for pupil,x,y in eyes:
            place_rigid(shell,pupil,(0,0),(x+look[0],y+look[1]),0)
        place_rigid(canvas,shell,(188,410),tuple(hip),lean)
        props=Image.new("RGBA",(618,590))
        if name=="local_tool":
            anvil(props,t,contact);hammer(props,grip,angle)
            hand_angle=math.radians(-11+29*down)
        else:
            tip=radio(props,t,tune,active,echo)
            hand_angle=math.radians(12-24*lift+3*echo)
        hand=glove.resize((round(glove.width*.77),round(glove.height*.77)),Image.Resampling.LANCZOS)
        place_rigid(props,hand,(32,43),tuple(grip),hand_angle)
        if name=="local_tool":sparks(props,t,contact)
        else:signals(props,tip,t)
        canvas.alpha_composite(props,tuple(offset))
        return canvas,(264+offset[0],560+offset[1])
    return {name:[render(name,i) for i in range(spec[0])] for name,spec in TOOL_CLIPS.items()}
