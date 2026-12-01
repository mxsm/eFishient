/* WalklightFrames[state] = {image, frames:[[x,y,w,h],...], anchors?:[[ax,ay],...], lens?:[[cx,cy,rx,ry],...],
   bodyMarks?:[[crownX,crownY],[footX,footY]], referenceHeight?, scale?, fps?, pingPong?, poster?}.
   Anchors use local frame pixels. Body marks are relative to the final frame's anchor. */
(() => {
  "use strict";
  const scriptBase = document.currentScript?.src || document.baseURI;
  const imageCache = new Map();
  const clipCache = new WeakMap();
  const thoughtArt = new Map();
  const states = ["working", "waiting", "attention", "stopped", "offline"];
  const gaits = ["working", "walk_patrol", "walk_brisk", "walk_scout"];
  const missingGaits = new Set();
  const TAU = 2 * Math.PI;
  const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
  const positive = (v, fallback) => Number.isFinite(v) && v > 0 ? v : fallback;
  const settle = .95;
  // Measured in packed pixels relative to each foot anchor: crown centre and
  // the midpoint between the soles. The tool crops also include their props.
  const bodyMarks = {
    local_tool:[[-55,-320],[-44,-1]], network_tool:[[-50,-320],[-44,-1]],
    waiting:[[-15,-458],[11,-1]]
  };

  function loadImage(source) {
    const url = new URL(source, scriptBase).href;
    if (!imageCache.has(url)) {
      const promise = new Promise((resolve, reject) => {
        const image = new Image();
        image.onload = () => resolve(image);
        image.onerror = () => {
          imageCache.delete(url);
          reject(new Error("角色图集未能加载：" + source));
        };
        image.src = url;
      });
      imageCache.set(url, promise);
    }
    return imageCache.get(url);
  }

  function readClip(spec, image, atlas) {
    if (!Array.isArray(spec.frames) || !spec.frames.length) throw Error("角色图集缺少帧坐标");
    const frames = spec.frames.map((rect, i) => {
      if (!Array.isArray(rect) || rect.length !== 4 || !rect.every(Number.isFinite))
        throw Error("角色图集帧坐标无效");
      const [x, y, w, h] = rect;
      if (x < 0 || y < 0 || w <= 0 || h <= 0 || x + w > image.naturalWidth || y + h > image.naturalHeight)
        throw Error("角色图集帧超出了图片边界");
      const a = spec.anchors?.[i];
      const ax = a && Number.isFinite(a[0]) ? clamp(a[0], 0, w) : w / 2;
      const ay = a && Number.isFinite(a[1]) ? clamp(a[1], 0, h) : h;
      return {x, y, w, h, ax, ay};
    });
    // Sitting and standing poses in the same source keep the same pixel scale.
    // Using each tight crop's own height would make a seated character grow.
    let reference = 1;
    for (const other of Object.values(atlas)) {
      if (other?.image !== spec.image || !Array.isArray(other.frames)) continue;
      for (const rect of other.frames) reference = Math.max(reference, positive(rect?.[3], 1));
    }
    const marks = spec.bodyMarks;
    const hasMarks = Array.isArray(marks) && marks.length === 2
      && marks.every(p => Array.isArray(p) && p.length === 2 && p.every(Number.isFinite))
      && marks[1][1] > marks[0][1];
    return {
      image, spec, frames, reference:positive(spec.referenceHeight, reference),
      bodyMarks:hasMarks ? marks : null,
      stopTime:Math.max(settle, (frames.length - 1) / positive(spec.fps, Infinity)),
      left:Math.max(...frames.map(f => f.ax)), right:Math.max(...frames.map(f => f.w - f.ax)),
      above:Math.max(...frames.map(f => f.ay)), below:Math.max(...frames.map(f => f.h - f.ay))
    };
  }

  function loadClip(name) {
    const atlas = window.WalklightFrames, spec = atlas?.[name];
    if (typeof spec?.image !== "string") return Promise.reject(new Error("缺少该状态的角色图集"));
    if (!clipCache.has(spec)) {
      const promise = loadImage(spec.image).then(image => readClip(spec, image, atlas))
        .catch(error => {clipCache.delete(spec); throw error;});
      clipCache.set(spec, promise);
    }
    return clipCache.get(spec);
  }

  function indexAt(position, count, pingPong) {
    if (count === 1) return 0;
    const length = pingPong ? 2 * count - 2 : count;
    const i = Math.floor(position) % length;
    return i < count ? i : length - i;
  }

  function sessionVariation(id) {
    if (!id) return 0;
    let hash = 2166136261;
    for (let i = 0; i < id.length; i++) hash = Math.imul(hash ^ id.charCodeAt(i), 16777619);
    return ((hash >>> 0) % 1021) / 1021;
  }

  function resolveThinkingCue(cue, lap, variation, actions) {
    if (cue.choices?.length) {
      if (cue.once && lap === Math.floor(variation * 3)) return cue.once;
      const n = cue.choices.length;
      return cue.choices[(Math.floor(variation * n) + (cue.offset || 0) + lap) % n];
    }
    if (cue.action !== "alternate") return cue;
    if (lap % 3 === 2 && actions.stretch) return {action:"stretch", duration:3.8};
    if (lap % 2) return {action:"glance", duration:3.15};
    return {action:"tap", duration:cue.duration};
  }

  function thinkingGesture(spec, t, variation) {
    const long = t >= 45;
    const cues = long ? spec.cues.long : t >= 15 ? spec.cues.middle : spec.cues.intro;
    const local = long ? (t - 45) % 18 : t >= 15 ? t - 15 : t;
    const lap = long ? Math.floor((t - 45) / 18) : 0;
    for (const cue of cues || []) {
      const time = local - cue.at - variation * cue.jitter;
      if (time < 0) break;
      const {action, duration} = resolveThinkingCue(cue, lap, variation, spec.actions);
      if (time < duration) return {action, progress:time / duration};
    }
    return null;
  }

  function shuffledThoughts(spec, previous) {
    const names = new Set();
    const pool = Array.isArray(spec?.thinking) && spec.thinking.filter(({action, duration}) => {
      if (names.has(action) || !Number.isFinite(duration) || Math.round(duration * 1000) <= 0 ||
          !(spec.actions?.[action] || window.WalklightFrames[action]?.frames?.length)) return false;
      names.add(action);
      return true;
    });
    if (!pool?.length) return null;
    const seed = Math.floor(Math.random() * 0x100000000);
    const period = pool.reduce((sum, choice) => sum + Math.round(choice.duration * 1000), 0);
    const cache = [];
    function shuffle(round) {
      // A round contains each gesture once, so a late snapshot or a clock
      // rewind can find its round directly without replaying earlier choices.
      let random = (seed + Math.imul(round, 0x9e3779b9)) >>> 0;
      const order = pool.slice();
      for (let i = order.length - 1; i > 0; i--) {
        random = (Math.imul(random, 1664525) + 1013904223) >>> 0;
        const j = Math.floor(random / 0x100000000 * (i + 1));
        [order[i], order[j]] = [order[j], order[i]];
      }
      return order;
    }
    function orderFor(round) {
      if (pool.length <= 2) round = 0; // Two different choices can only alternate.
      const slot = round % 2;
      if (cache[slot]?.round === round) return cache[slot].order;
      const order = shuffle(round);
      const avoid = round ? shuffle(round - 1).at(-1).action : previous;
      if (order.length > 1 && order[0].action === avoid) [order[0], order[1]] = [order[1], order[0]];
      cache[slot] = {round, order};
      return order;
    }
    return t => {
      const ms = Math.max(0, t) * 1000;
      let within = ms % period;
      const order = orderFor(Math.floor(ms / period));
      for (const {action, duration} of order) {
        const length = Math.round(duration * 1000);
        if (within < length) return {action, progress:within / length};
        within -= length;
      }
      return {action:order.at(-1).action, progress:1};
    };
  }

  function thinkingFrame(spec, gesture) {
    const name = gesture?.action, range = spec.actions?.[name];
    if (!range || range[0] < 0 || range[1] < range[0] || range[1] >= spec.frames.length) return spec.poster || 0;
    const [first, last] = range, p = gesture.progress;
    const up = name === "blink" ? .44 : .31, down = name === "blink" ? .56 : .66;
    let amount;
    if (p < up || p > down) {
      const s = p < up ? p / up : (1 - p) / (1 - down);
      amount = s * s * (3 - 2 * s);
    } else {
      const q = (p - up) / (down - up);
      amount = name === "temple" ? 1 - .18 * Math.sin(TAU * q) ** 2
             : name === "tap" ? 1 - .14 * Math.sin(Math.PI * q) ** 2 : 1;
    }
    return first + Math.round((last - first) * amount);
  }

  // Request only the sheets this session will actually use. Each response is
  // shared by the preview and all other players on this page.
  function prepareThought(name) {
    if (!name?.startsWith("think_") || !window.WalklightFrames?.[name]) return null;
    if (!thoughtArt.has(name)) {
      const art = {clip:null};
      thoughtArt.set(name, art);
      art.ready = loadClip(name).then(clip => { art.clip = clip; }, () => {});
    }
    return thoughtArt.get(name);
  }

  function choreography(state, t, clip, poster, variation, gesture) {
    const n = clip.frames.length;
    const spec = clip.spec;
    const restingFrame = clamp(Number.isInteger(spec.poster) ? spec.poster : (state === "stopped" ? n - 1 : 0), 0, n - 1);
    // x is a fraction of available travel; y is a fraction of standing height.
    const p = {frame:restingFrame, x:0, y:0, sx:1, sy:1, tilt:0, signal:0, dim:0};
    if (poster) return p;
    const ping = typeof spec.pingPong === "boolean" ? spec.pingPong : state !== "working";
    if (state === "working") {
      const fps = positive(spec.fps, clamp(n * 1.65, 5, 12));
      // Weight shifts and foot contacts are painted into the anchored gait.
      p.frame = indexAt(t * fps, n, ping);
    } else if (state === "waiting") {
      if (spec.cues && spec.actions) {
        p.frame = thinkingFrame(spec, gesture);
        p.sy += .002 * (1 - Math.cos(TAU * (t / 4.7 + variation)));
        return p;
      }
      const breath = Math.sin(t * TAU / 4.2);
      p.frame = indexAt(t * positive(spec.fps, 1.25), n, ping);
      p.x = .075 * breath;
      p.tilt = .013 * breath;
      p.sy = 1 + .005 * Math.sin(t * TAU / 3.4);
    } else if (state === "attention") {
      // A short wave, then a long quiet hold until acknowledged.
      const beat = t % 3.8;
      p.dim = .58 * (1 - Math.cos(t * TAU / 2.15)) / 2;
      if (beat < 1.45) {
        const envelope = Math.sin(Math.PI * beat / 1.45);
        const wave = Math.sin(beat * TAU * 1.45);
        const gesture = (1 - Math.cos(TAU * beat / 1.45)) / 2;
        const farFrame = restingFrame < n / 2 ? n - 1 : 0;
        p.frame = Math.round(restingFrame + (farFrame - restingFrame) * gesture);
        p.tilt = -.023 * envelope * wave;
        p.y = -.007 * envelope;
        p.signal = envelope * (.45 + .55 * Math.abs(wave));
      }
    } else if (state === "stopped") {
      const phase = clamp(t / clip.stopTime, 0, 1);
      if (phase >= 1) return p;
      const nod = Math.sin(Math.PI * phase) ** 2;
      p.frame = Math.min(n - 1, Math.floor(phase * n));
      p.sx = 1 + nod * .008;
      p.sy = 1 - nod * .024;
      p.tilt = nod * .012;
    } else {
      // Unlit, resting on the floor. The lens never receives a painted glow.
      const breath = (1 - Math.cos(t * TAU / 5.3)) / 2;
      p.frame = indexAt(t * positive(spec.fps, .7), n, ping);
      p.sx = 1 - .003 * breath;
      p.sy = 1 + .008 * breath;
    }
    return p;
  }

  function drawSignal(ctx, x, y, size, alpha) {
    ctx.save();
    ctx.translate(x, y);
    ctx.globalAlpha = .75 * alpha;
    ctx.strokeStyle = "#c45142";
    ctx.lineWidth = size * .009;
    ctx.lineCap = "round";
    ctx.beginPath();
    ctx.moveTo(0, 0); ctx.lineTo(size * .018, -size * .025);
    ctx.moveTo(size * .015, size * .024); ctx.lineTo(size * .043, size * .014);
    ctx.stroke();
    ctx.restore();
  }

  window.createWalklightPlayer = function createWalklightPlayer(canvas, options = {}) {
    const ctx = canvas.getContext("2d");
    const media = window.matchMedia("(prefers-reduced-motion: reduce)");
    const sessionSeed = sessionVariation(options.sessionId);
    let variation = sessionSeed, waitBout = -1, reportedWaiting = false;
    let facing = options.facing === "left" ? "left" : "right";
    canvas.dataset.walklightFacing = facing;
    let waitingSince = 0, sample = null;
    let thoughtAt = null;
    let state, clipName, clip = null, ticket = 0, elapsed = 0;
    let activeGait, lastGait, gaitBag = [];
    let paused = false, disposed = false, showPoster = false;
    let raf = null, previous = null, nextPaint = null;
    let finish = null;
    const fadeMs = 180;

    function cancel() {
      if (raf !== null) cancelAnimationFrame(raf);
      raf = null; previous = null; nextPaint = null;
    }
    function schedule() {
      if (disposed || !clip || paused || media.matches || document.hidden) { cancel(); return; }
      if (state === "stopped" && elapsed >= clip.stopTime) { cancel(); return; }
      if (finish?.ended && !finish.yellow) { cancel(); return; }
      if (raf === null) raf = requestAnimationFrame(tick);
    }
    function clear() {
      if (!ctx) return;
      ctx.setTransform(1, 0, 0, 1, 0, 0);
      ctx.clearRect(0, 0, canvas.width, canvas.height);
    }
    function paint() {
      if (!clip || disposed) return;
      const w = canvas.clientWidth, h = canvas.clientHeight;
      if (w <= 0 || h <= 0) return;
      const dpr = clamp(window.devicePixelRatio || 1, 1, 3);
      const pixelsW = Math.round(w * dpr), pixelsH = Math.round(h * dpr);
      if (canvas.width !== pixelsW || canvas.height !== pixelsH) {
        canvas.width = pixelsW;
        canvas.height = pixelsH;
      }
      // Mirror the illustrated scene about the canvas centre, including the
      // two registered handoff layers and the separately drawn signal rays.
      const left = facing === "left";
      ctx.setTransform((left ? -1 : 1) * canvas.width / w, 0, 0, canvas.height / h, left ? canvas.width : 0, 0);
      ctx.clearRect(0, 0, w, h);
      ctx.imageSmoothingEnabled = true;
      ctx.imageSmoothingQuality = "high";
      if (finish?.mix > 0) {
        const tool = placement(clip,state,finish.lastFrameTime,false,w,h);
        const waiting = placement(finish.yellow,"waiting",Math.max(0,(performance.now()-finish.waitingAt)/1000),false,w,h);
        const from = landmarks(tool,clip.bodyMarks || bodyMarks[clipName]);
        const to = landmarks(waiting,finish.yellow.bodyMarks || bodyMarks.waiting);
        const mix = finish.mix;
        const shared = from.map(([x,y],i) => [x+(to[i][0]-x)*mix,y+(to[i][1]-y)*mix]);
        drawPose(clip,tool,1-mix,w,registration(from,shared));
        ctx.save();
        // The two premultiplied layers sum to full opacity over the shared ink.
        ctx.globalCompositeOperation = "lighter";
        drawPose(finish.yellow,waiting,mix,w,registration(to,shared));
        ctx.restore();
      } else {
        const poster = (showPoster || media.matches) && !sample;
        drawPose(clip,placement(clip,state,finish?.ended ? finish.lastFrameTime : elapsed,poster,w,h),1,w);
      }
    }
    function placement(clip, state, time, poster, w, h) {
      let gesture = null;
      if (state === "waiting" && !poster && clip.spec.cues) {
        gesture = sample ? {action:sample.name, progress:clamp(time / sample.duration, 0, 1)} :
          thoughtAt ? thoughtAt(time) : thinkingGesture(clip.spec, time, variation);
      }
      const p = choreography(state, time, clip, poster, variation, gesture);
      const artwork = prepareThought(gesture?.action)?.clip || clip;
      if (artwork !== clip) p.frame = Math.round(gesture.progress * (artwork.frames.length - 1));
      const f = artwork.frames[p.frame];
      const reach = Math.max(clip.left, clip.right);
      const scale = Math.min(h * .865 / clip.reference * positive(clip.spec.scale, 1),
        h * .89 / (clip.above + clip.below), w * .445 / reach);
      const size = clip.reference * scale;
      const space = Math.max(0, w * .455 - reach * scale);
      const x = w / 2 + p.x * Math.min(space, w * .11);
      const y = h * .948 - clip.below * scale + p.y * size;
      const frameScale = scale * clip.reference / artwork.reference;
      return {p,f,scale,frameScale,artwork,size,x,y};
    }
    function landmarks(layer, marks) {
      const {p,scale,x,y} = layer, c = Math.cos(p.tilt), s = Math.sin(p.tilt);
      return marks.map(([u,v]) => [x+scale*(c*p.sx*u-s*p.sy*v),y+scale*(s*p.sx*u+c*p.sy*v)]);
    }
    function registration([[x,y],[bx,by]], [[tx,ty],[ux,uy]]) {
      const scale=(uy-ty)/(by-y), shear=(ux-tx-(bx-x)*scale)/(by-y);
      return [scale,0,shear,scale,tx-x*scale-y*shear,ty-y*scale];
    }
    function drawPose(clip, layer, alpha, w, matrix) {
      const {p,f,scale,frameScale,artwork,size,x,y} = layer;
      ctx.save();
      ctx.globalAlpha = alpha;
      if (matrix) ctx.transform(...matrix);
      ctx.translate(x, y);
      ctx.rotate(p.tilt);
      ctx.scale(p.sx * frameScale, p.sy * frameScale);
      ctx.drawImage(artwork.image, f.x, f.y, f.w, f.h, -f.ax, -f.ay, f.w, f.h);
      const lens = clip.spec.lens?.[p.frame];
      if (p.dim > .001 && Array.isArray(lens) && lens.length === 4 && lens.every(Number.isFinite)
          && lens[2] > 0 && lens[3] > 0) {
        // Multiply the existing painted face, preserving its dark features;
        // feather the perimeter into the red ring instead of blinking the sprite.
        ctx.translate(lens[0] - f.ax, lens[1] - f.ay);
        ctx.scale(lens[2], lens[3]);
        ctx.globalCompositeOperation = "multiply";
        ctx.globalAlpha = p.dim;
        const shade = ctx.createRadialGradient(0, 0, 0, 0, 0, 1);
        shade.addColorStop(0, "#201723");
        shade.addColorStop(.81, "#201723");
        shade.addColorStop(1, "rgba(32,23,35,0)");
        ctx.fillStyle = shade;
        ctx.fillRect(-1, -1, 2, 2);
      }
      ctx.restore();
      if (p.signal > .02) {
        const rayX = Math.min(w * .93 - size * .043, x + clip.right * scale * .78);
        const rayY = Math.max(canvas.clientHeight * .065, y - clip.above * scale * .80);
        drawSignal(ctx, rayX, rayY, size, p.signal);
      }
    }
    function tick(now) {
      raf = null;
      if (disposed || !clip || paused || document.hidden || media.matches) { cancel(); return; }
      if (state === "waiting") {
        // A live character tracks wall time. A requested preview plays each
        // gesture even if uploading the first texture stalls a browser frame.
        if (!sample) elapsed = Math.max(0, (now - waitingSince) / 1000);
        else if (!sample.loading && previous !== null) {
          elapsed += clamp((now - previous) / 1000, 0, .04);
          if (elapsed >= sample.duration + .12) {
            thoughtAt = shuffledThoughts(clip.spec, sample.name);
            sample = null; waitingSince = now; elapsed = 0;
          }
        }
      }
      else if (previous !== null) elapsed += Math.max(0, now - previous) / 1000;
      previous = now;
      if (finish && elapsed >= finish.end) {
        finish.ended = true;
        elapsed = finish.end;
        if (finish.walkAfter && finish.waitingAt === null) {
          setState("working");
          return;
        }
        if (finish.yellow) {
          if (finish.fadeAt === null) finish.fadeAt = now;
          const t = clamp((now-finish.fadeAt)/fadeMs,0,1);
          finish.mix = t*t*(3-2*t);
          if (t === 1) {
            waitingSince = finish.waitingAt;
            elapsed = Math.max(0,(now-waitingSince)/1000);
            clip = finish.yellow;
            state = clipName = "waiting";
            finish = null;
            canvas.dataset.walklightState = state;
            paint();
            options.onReady?.(state);
            schedule();
            return;
          }
        }
      }
      let waitingAtRest = false;
      if (state === "waiting" && clip.spec.cues && !sample) {
        const nextGesture = thoughtAt ? thoughtAt(elapsed + 1.1) : thinkingGesture(clip.spec, elapsed + 1.1, variation);
        prepareThought(nextGesture?.action);
        waitingAtRest = !thoughtAt && !thinkingGesture(clip.spec, elapsed, variation);
      }
      const resting = state === "offline" || waitingAtRest;
      const end = state === "stopped" && elapsed >= clip.stopTime;
      if (!resting || end) {
        paint();
      } else {
        const interval = 1000 / 30;
        if (nextPaint === null) nextPaint = now;
        if (now + .5 >= nextPaint) {
          paint();
          nextPaint += (Math.floor((now + .5 - nextPaint) / interval) + 1) * interval;
        }
      }
      schedule();
    }
    function fail(id, error) {
      if (disposed || id !== ticket) return;
      if (finish?.waitingAt != null) { snapToWaiting(); return; }
      clip = null;
      cancel();
      clear();
      canvas.dataset.walklightError = "true";
      options.onError?.(error, state);
    }
    function visualFor(next, toolKind) {
      const name = (toolKind === "local" || toolKind === "network") && toolKind + "_tool";
      return next === "working" && window.WalklightFrames?.[name] ? name : next;
    }
    function drawGait() {
      gaitBag = gaitBag.filter(name => !missingGaits.has(name));
      if (!gaitBag.length) {
        gaitBag = gaits.filter(name => window.WalklightFrames?.[name] && !missingGaits.has(name));
        for (let i = gaitBag.length - 1; i > 0; i--) {
          const j = Math.floor(Math.random() * (i + 1));
          [gaitBag[i], gaitBag[j]] = [gaitBag[j], gaitBag[i]];
        }
        const end = gaitBag.length - 1;
        if (end > 0 && gaitBag[end] === lastGait) {
          const j = Math.floor(Math.random() * end);
          [gaitBag[end], gaitBag[j]] = [gaitBag[j], gaitBag[end]];
        }
      }
      return gaitBag.pop() || "working";
    }
    function observeWaiting(next) {
      if (next === "waiting" && !reportedWaiting) {
        waitBout = (waitBout + 1) % 3;
        variation = (sessionSeed + waitBout / 3) % 1;
        thoughtAt = shuffledThoughts(window.WalklightFrames?.waiting);
      }
      reportedWaiting = next === "waiting";
    }
    function setState(next, initialAge = 0, toolKind = "", restart = false, previewGait = "") {
      if (disposed || !states.includes(next)) return;
      observeWaiting(next);
      let nextClip = visualFor(next,toolKind);
      if (nextClip === "working") {
        if (gaits.includes(previewGait)) activeGait = previewGait;
        else if (!activeGait || restart) activeGait = drawGait();
        lastGait = activeGait;
        nextClip = activeGait;
      } else activeGait = null;
      const same = nextClip === clipName;
      // A new active call of the same kind can preempt a held last frame, too.
      if (finish && same) restart = true;
      finish = null;
      if (same && !restart) return;
      const id = ++ticket;
      state = next;
      clipName = nextClip;
      clip = null;
      sample = null;
      elapsed = next === "waiting" && Number.isFinite(initialAge) ? Math.max(0, initialAge) : 0;
      waitingSince = performance.now() - elapsed * 1000;
      showPoster = paused || media.matches;
      cancel();
      clear();
      options.onLoading?.(state);
      canvas.dataset.walklightState = state;
      delete canvas.dataset.walklightGait;
      delete canvas.dataset.walklightError;
      if (!ctx) {
        queueMicrotask(() => fail(id, new Error("无法使用 Canvas 2D")));
        return;
      }
      let promise;
      let paintClip = nextClip;
      try {
        // Older, already-running receivers only serve the original artwork.
        if (missingGaits.has(paintClip)) paintClip = "working";
        promise = loadClip(paintClip);
        if (paintClip.startsWith("walk_")) promise = promise.catch(() => {
          missingGaits.add(nextClip);
          paintClip = "working";
          return loadClip(paintClip);
        });
      }
      catch (error) { queueMicrotask(() => fail(id, error)); return; }
      promise.then(loaded => {
        if (disposed || id !== ticket) return;
        try {
          clip = loaded;
          if (gaits.includes(paintClip)) canvas.dataset.walklightGait = paintClip;
          paint();
        }
        catch (error) { fail(id, error); return; }
        schedule();
        options.onReady?.(state);
      }, error => fail(id, error));
    }
    function snapToWaiting() {
      const age = Math.max(0,(performance.now()-finish.waitingAt)/1000);
      setState("waiting",age);
    }
    function setSnapshot(next, initialAge = 0, toolKind = "", observation = "", newWait = false) {
      if (disposed || !states.includes(next)) return;
      if (newWait && next === "waiting") {
        reportedWaiting = false;
        setState(next, initialAge, toolKind, true);
        return;
      }
      observeWaiting(next);
      const recent = next === "working" && observation === "recent_tool";
      const visual = visualFor(next,toolKind);
      // A completion can omit the kind. Finish any tool animation already in
      // progress, but use footsteps for new work until its kind is known.
      const finishCurrent = recent && visual === "working" && finish?.waitingAt == null &&
        (clipName === "local_tool" || clipName === "network_tool");
      if (finishCurrent && finish?.ended) {
        setState("working");
        return;
      }
      if (recent && !finishCurrent && (visual !== clipName || finish?.waitingAt != null)) setState(next,0,toolKind);
      const toolOnScreen = clipName === "local_tool" || clipName === "network_tool";
      if (!toolOnScreen || !(recent || next === "waiting") ||
          paused || media.matches || document.hidden || canvas.dataset.walklightError) {
        setState(next, initialAge, toolKind);
        return;
      }
      if (!finish) {
        const spec = window.WalklightFrames[clipName];
        const fps = positive(spec.fps,1), cycle = spec.frames.length/fps;
        // Elapsed refers to this actor's last painted pose. Once chosen, the
        // boundary stays fixed across repeated polls and late texture loads.
        const end = (Math.floor(elapsed/cycle)+1)*cycle;
        finish = {end,lastFrameTime:end-.5/fps,ended:false,waitingAt:null,yellow:null,fadeAt:null,mix:0};
      }
      if (recent) finish.walkAfter = finishCurrent;
      if (next === "waiting" && finish.waitingAt === null) {
        const pending = finish;
        pending.waitingAt = performance.now() - (Number.isFinite(initialAge) ? Math.max(0,initialAge) : 0)*1000;
        loadClip("waiting").then(loaded => {
          if (disposed || finish !== pending) return;
          pending.yellow = loaded;
          schedule();
        }, () => {if (!disposed && finish === pending) snapToWaiting();});
      }
    }
    function updatePlayback() {
      if (finish?.waitingAt != null && (paused || media.matches || document.hidden)) snapToWaiting();
      if (media.matches) paint();
      if (!paused && !media.matches && !document.hidden) showPoster = false;
      schedule();
    }
    const observer = typeof ResizeObserver === "function" ? new ResizeObserver(paint) : null;
    observer?.observe(canvas);
    window.addEventListener("resize", paint);
    media.addEventListener("change", updatePlayback);
    document.addEventListener("visibilitychange", updatePlayback);
    if (!options.deferInitial) setState("working");
    return {
      setState, setSnapshot,
      setFacing(next) {
        if (disposed || (next !== "left" && next !== "right") || next === facing) return;
        facing = next;
        canvas.dataset.walklightFacing = next;
        paint();
      },
      previewThinking(name) {
        const spec = window.WalklightFrames?.waiting;
        if (state !== "waiting" || disposed || !spec?.cues) return;
        const art = prepareThought(name);
        if (!art && !spec.actions?.[name]) { options.onThoughtUnavailable?.(name); return; }
        const optionsForPreview = Object.values(spec.cues).flatMap(cues =>
          cues.flatMap(cue => [cue, ...(cue.choices || []), cue.once]));
        const selected = spec.thinking?.find(choice => choice.action === name) ||
          optionsForPreview.find(choice => choice?.action === name);
        const duration = selected?.duration || (name === "stretch" ? 3.8 : 2.2);
        const request = sample = {name, duration, loading:!!art && !art.clip};
        elapsed = media.matches ? duration * .58 : 0;
        previous = null;
        paint();
        if (request.loading) art.ready.then(() => {
          if (disposed || sample !== request) return;
          request.loading = false; previous = null;
          if (!art.clip) { sample = null; options.onThoughtUnavailable?.(name); }
          paint(); schedule();
        });
      },
      setPaused(value) {
        if (disposed || paused === Boolean(value)) return;
        paused = Boolean(value);
        updatePlayback();
      },
      destroy() {
        disposed = true;
        finish = null;
        ticket++;
        cancel();
        observer?.disconnect();
        window.removeEventListener("resize", paint);
        media.removeEventListener("change", updatePlayback);
        document.removeEventListener("visibilitychange", updatePlayback);
        clip = null;
        clear();
        delete canvas.dataset.walklightState;
        delete canvas.dataset.walklightGait;
        delete canvas.dataset.walklightError;
      }
    };
  };
})();
