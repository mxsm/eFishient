/* Position and animate the session buttons without rotating their labels. */
(() => {
  "use strict";
  const TAU = Math.PI * 2;
  const clamp = (value, low, high) => Math.max(low, Math.min(high, value));

  function seededRandom(id) {
    let seed = 2166136261;
    for (const letter of String(id)) seed = Math.imul(seed ^ letter.codePointAt(0), 16777619);
    return () => {
      seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
      return seed / 4294967296;
    };
  }

  // Signed distance between rectangles. Negative means that the boxes overlap.
  function clearance(a, b) {
    const dx = Math.max(a.x - b.x - b.w, b.x - a.x - a.w);
    const dy = Math.max(a.y - b.y - b.h, b.y - a.y - a.h);
    return dx > 0 || dy > 0 ? Math.hypot(Math.max(0, dx), Math.max(0, dy)) : Math.max(dx, dy);
  }

  function createRoamer(stage) {
    const bodies = new Map();
    const media = window.matchMedia("(prefers-reduced-motion: reduce)");
    let mode = "bounce", paused = false, destroyed = false;
    let width = 0, height = 0, frame = null, previousTime = null;
    const observer = typeof ResizeObserver === "function" ? new ResizeObserver(layout) : null;
    const edge = 7, spacing = 11;

    const canMove = b => !b.hover && !b.focus && (b.state === "working" || b.state === "waiting");
    const stationary = () => paused || media.matches || document.hidden;

    function paint(b) {
      const element = b.el;
      element.style.transform = "translate3d(" + b.x.toFixed(2) + "px," + b.y.toFixed(2) + "px,0)";
      element.style.setProperty("--roam-tilt", b.tilt.toFixed(1) + "deg");
      element.style.setProperty("--roam-facing", String(b.facing));
      element.style.setProperty("--roam-pulse", b.pulse.toFixed(3));
      element.style.setProperty("--roam-impact", b.impact.toFixed(2));
      element.classList.toggle("is-bouncing", b.impact > 0);
      element.dataset.roamLocked = String(!canMove(b) || stationary());
    }

    function schedule() {
      const playing = !destroyed && !stationary() && width && height && [...bodies.values()].some(canMove);
      if (playing) {
        if (frame === null) frame = requestAnimationFrame(tick);
      } else {
        if (frame !== null) cancelAnimationFrame(frame);
        frame = null;
        previousTime = null;
      }
    }

    function refreshMotion() {
      for (const b of bodies.values()) {
        if (stationary() || !canMove(b)) {
          b.impact = 0;
          if (media.matches) b.tilt = 0;
        }
        paint(b);
      }
      schedule();
    }

    function attach(b) {
      const el = b.el;
      const enter = e => {
        if (e.pointerType !== "touch") { b.hover = true; refreshMotion(); }
      };
      const leave = () => { b.hover = false; refreshMotion(); };
      const focus = () => { b.focus = true; refreshMotion(); };
      const blur = e => {
        if (!el.contains(e.relatedTarget)) { b.focus = false; refreshMotion(); }
      };
      b.hover = window.matchMedia("(hover:hover)").matches && el.matches(":hover");
      b.focus = el.contains(document.activeElement);
      el.addEventListener("pointerenter", enter);
      el.addEventListener("pointerleave", leave);
      el.addEventListener("focusin", focus);
      el.addEventListener("focusout", blur);
      observer?.observe(el);
      b.detach = () => {
        observer?.unobserve(el);
        el.removeEventListener("pointerenter", enter);
        el.removeEventListener("pointerleave", leave);
        el.removeEventListener("focusin", focus);
        el.removeEventListener("focusout", blur);
        for (const key of ["transform", "--roam-tilt", "--roam-facing", "--roam-pulse", "--roam-impact"])
          el.style.removeProperty(key);
        el.classList.remove("is-bouncing");
        delete el.dataset.roamLocked;
      };
    }

    function place(b, placed) {
      const spread = () => .1 + .8 * b.random();
      b.x = b.left + spread() * (b.right - b.left);
      b.y = b.top + spread() * (b.bottom - b.top);
      if (!placed.length) return;
      let best = -Infinity, bestX = b.x, bestY = b.y;
      // Include edge and corner candidates so narrow mobile stages remain usable.
      for (let i = 0; i < 48; i++) {
        const u = i < 9 ? (i % 3) / 2 : b.random();
        const v = i < 9 ? Math.floor(i / 3) / 2 : b.random();
        b.x = b.left + u * (b.right - b.left);
        b.y = b.top + v * (b.bottom - b.top);
        let score = Infinity;
        for (const other of placed) score = Math.min(score, clearance(b, other));
        if (score > best) { best = score; bestX = b.x; bestY = b.y; }
      }
      b.x = bestX;
      b.y = bestY;
    }

    function layout() {
      if (destroyed) return;
      const w = stage.clientWidth, h = stage.clientHeight;
      if (!w || !h) { width = w; height = h; schedule(); return; }
      const resized = w !== width || h !== height;
      width = w;
      height = h;
      const known = [], placed = [], fresh = [];
      let geometryChanged = resized;
      for (const b of bodies.values()) {
        const ew = b.el.offsetWidth, eh = b.el.offsetHeight;
        if (resized || b.w !== ew || b.h !== eh) {
          geometryChanged = true;
          const u = b.right > b.left ? (b.x - b.left) / (b.right - b.left) : .5;
          const v = b.bottom > b.top ? (b.y - b.top) / (b.bottom - b.top) : .5;
          b.w = ew;
          b.h = eh;
          b.left = Math.min(edge, Math.max(0, (w - ew) / 2));
          b.top = Math.min(edge, Math.max(0, (h - eh) / 2));
          b.right = Math.max(b.left, w - ew - b.left);
          b.bottom = Math.max(b.top, h - eh - b.top);
          b.x = b.left + clamp(u, 0, 1) * (b.right - b.left);
          b.y = b.top + clamp(v, 0, 1) * (b.bottom - b.top);
        }
        (b.placed ? known : fresh).push(b);
      }
      // Preserve paused/focused locations first after a resize. Relocate a
      // second object only when its old box would actually cover another.
      if (geometryChanged) known.sort((a, b) => Number(canMove(a)) - Number(canMove(b)));
      for (const b of known) {
        if (geometryChanged && placed.some(other => clearance(b, other) < 0)) fresh.push(b);
        else placed.push(b);
      }
      for (const b of fresh) {
        place(b, placed);
        b.placed = true;
        placed.push(b);
      }
      refreshMotion();
    }

    function sync(entries, nextMode = mode) {
      if (destroyed) return;
      const ids = new Set(entries.map(e => e.id));
      for (const [id, b] of bodies) {
        if (!ids.has(id)) { b.detach(); bodies.delete(id); }
      }
      const changedMode = mode !== nextMode;
      mode = nextMode === "plane" || nextMode === "jelly" ? nextMode : "bounce";
      for (const {id, el, state} of entries) {
        let b = bodies.get(id);
        if (!b) {
          const random = seededRandom(id);
          const angle = (.38 + random() * .8) + Math.floor(random() * 4) * Math.PI / 2;
          b = {el, state, angle, random, x:0, y:0, w:-1, h:-1, left:0, top:0, right:0, bottom:0,
               phase:random() * TAU, drift:random() * TAU, turnSign:random() < .5 ? -1 : 1,
               pace:.91 + random() * .18, placed:false, hover:false, focus:false,
               tilt:0, facing:Math.cos(angle) < 0 ? -1 : 1, pulse:0, impact:0};
          bodies.set(id, b);
          attach(b);
        } else if (b.el !== el) {
          b.detach();
          b.el = el;
          attach(b);
        }
        b.state = state;
        if (changedMode) { b.impact = 0; b.tilt = 0; b.pulse = 0; }
      }
      layout();
    }

    // Turn before a wall or neighbour; heading changes are bounded so a plane
    // can bank through a wide curve without reversing in a single frame.
    function steer(b, all, speed, dt) {
      const dx = Math.cos(b.angle), dy = Math.sin(b.angle);
      const look = speed * 1.65 + 12;
      const strength = distance => clamp(1 - distance / look, 0, 1);
      let ax = strength(b.x - b.left) - strength(b.right - b.x);
      let ay = strength(b.y - b.top) - strength(b.bottom - b.y);
      for (const other of all) {
        if (other === b) continue;
        const near = strength(clearance(b, other) - spacing);
        if (!near) continue;
        const vx = b.x + b.w / 2 - other.x - other.w / 2;
        const vy = b.y + b.h / 2 - other.y - other.h / 2;
        const length = Math.max(1, Math.hypot(vx, vy));
        if (dx * vx + dy * vy <= 0) { ax += near * vx / length; ay += near * vy / length; }
      }
      if (Math.abs(ax) + Math.abs(ay) < .001) return;
      const target = Math.atan2(dy + 2.8 * ay, dx + 2.8 * ax);
      const delta = Math.atan2(Math.sin(target - b.angle), Math.cos(target - b.angle));
      b.angle += clamp(delta, -dt * 1.85, dt * 1.85);
    }

    function advance(b, all, dt) {
      if (!canMove(b)) return;
      const working = b.state === "working";
      let speed = (working ? 64 : 34) * b.pace;
      b.phase = (b.phase + dt * (working ? 2.65 : 1.85)) % TAU;
      b.drift = (b.drift + dt * .19) % TAU;
      if (mode === "plane") {
        b.angle += dt * b.turnSign * (.24 + .16 * Math.sin(b.drift));
        steer(b, all, speed, dt);
      } else if (mode === "jelly") {
        b.pulse = (1 - Math.cos(b.phase)) / 2;
        speed *= .28 + .45 * b.pulse;
        b.angle += dt * (.57 * Math.cos(b.phase) + .24 * Math.sin(b.drift));
        steer(b, all, speed, dt);
      }
      const x = b.x + Math.cos(b.angle) * speed * dt;
      const y = b.y + Math.sin(b.angle) * speed * dt;
      const hitX = b.left < b.right && (x < b.left || x > b.right);
      const hitY = b.top < b.bottom && (y < b.top || y > b.bottom);
      if (hitX) b.angle = Math.PI - b.angle;
      if (hitY) b.angle = -b.angle;
      // Reflect the excess distance, preserving bounce speed through contact.
      b.x = clamp(hitX ? 2 * clamp(x, b.left, b.right) - x : x, b.left, b.right);
      b.y = clamp(hitY ? 2 * clamp(y, b.top, b.bottom) - y : y, b.top, b.bottom);
      b.impact = mode === "bounce" && (hitX || hitY) ? 1 : Math.max(0, b.impact - dt / .32);
      const cosine = Math.cos(b.angle);
      if (Math.abs(cosine) > .18) b.facing = cosine < 0 ? -1 : 1;
      const tilt = mode === "plane" ? Math.sin(b.angle) * b.facing * 13 :
                   mode === "jelly" ? Math.sin(b.phase) * 4 : 0;
      b.tilt += (tilt - b.tilt) * Math.min(1, 5 * dt);
    }

    // Keep the whole button, including its label, outside other buttons.
    // Allocate displacement only to moving bodies and only into available room.
    function separate(a, b) {
      if (!canMove(a) && !canMove(b)) return;
      const dx = a.x + a.w / 2 - b.x - b.w / 2;
      const dy = a.y + a.h / 2 - b.y - b.h / 2;
      const ox = (a.w + b.w) / 2 + spacing - Math.abs(dx);
      const oy = (a.h + b.h) / 2 + spacing - Math.abs(dy);
      if (ox <= 0 || oy <= 0) return;
      function resolve(horizontal) {
        const distance = horizontal ? ox : oy;
        const sign = (horizontal ? dx : dy) < 0 ? -1 : 1;
        const key = horizontal ? "x" : "y";
        const low = horizontal ? "left" : "top", high = horizontal ? "right" : "bottom";
        const roomA = canMove(a) ? (sign > 0 ? a[high] - a[key] : a[key] - a[low]) : 0;
        const roomB = canMove(b) ? (sign > 0 ? b[key] - b[low] : b[high] - b[key]) : 0;
        if (roomA + roomB < distance - .01) return false;
        const moveA = Math.min(roomA, Math.max(distance - roomB, distance / 2));
        a[key] = clamp(a[key] + sign * moveA, a[low], a[high]);
        b[key] = clamp(b[key] - sign * (distance - moveA), b[low], b[high]);
        for (const [body, outward] of [[a, sign], [b, -sign]]) {
          const component = horizontal ? Math.cos(body.angle) : Math.sin(body.angle);
          if (canMove(body) && component * outward < 0)
            body.angle = horizontal ? Math.PI - body.angle : -body.angle;
        }
        return true;
      }
      if (!resolve(ox < oy)) resolve(ox >= oy);
    }

    function tick(now) {
      frame = null;
      if (destroyed || stationary()) { previousTime = null; return; }
      const dt = previousTime === null ? 0 : clamp((now - previousTime) / 1000, 0, .05);
      previousTime = now;
      const all = [...bodies.values()];
      for (const b of all) advance(b, all, dt);
      for (let i = 0; i < all.length; i++)
        for (let j = i + 1; j < all.length; j++) separate(all[i], all[j]);
      for (const b of all) if (canMove(b)) paint(b);
      schedule();
    }

    observer?.observe(stage);
    window.addEventListener("resize", layout);
    document.addEventListener("visibilitychange", refreshMotion);
    media.addEventListener("change", refreshMotion);
    return {
      sync,
      setPaused(value) { paused = Boolean(value); refreshMotion(); },
      destroy() {
        destroyed = true;
        schedule();
        observer?.disconnect();
        window.removeEventListener("resize", layout);
        document.removeEventListener("visibilitychange", refreshMotion);
        media.removeEventListener("change", refreshMotion);
        for (const b of bodies.values()) b.detach();
        bodies.clear();
      }
    };
  }
  window.createRoamer = createRoamer;
})();
