// Run with node --test concepts/tests/test_thinking_player.cjs.
const { test } = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const assets = path.resolve(__dirname, "../../assets/classic");
const flush = () => new Promise(resolve => setImmediate(resolve));

function fixture({ reduced = false, hold = "", missing = "", legacy = false, names, random = () => 0 } = {}) {
  let now = 0, sequence = 0, held;
  const raf = new Map(), switchErrors = [];
  const events = { addEventListener() {}, removeEventListener() {} };
  const window = { ...events, matchMedia: () => ({ ...events, matches: reduced }) };
  const doc = { ...events, hidden: false, baseURI: "https://fixture.local/assets/classic/" };
  class Image {
    set src(url) {
      const pathname = new URL(url).pathname;
      this.file = path.posix.basename(pathname);
      if (this.file === missing) { queueMicrotask(() => this.onerror()); return; }
      const png = fs.readFileSync(path.join(assets, "../..", pathname));
      this.naturalWidth = png.readUInt32BE(16);
      this.naturalHeight = png.readUInt32BE(20);
      if (this.file === hold) held = () => this.onload();
      else queueMicrotask(() => this.onload());
    }
  }
  const runtime = vm.createContext({ window, document: doc, Image, URL, queueMicrotask,
    Math: Object.assign(Object.create(Math), { random }),
    performance: { now: () => now }, requestAnimationFrame(cb) { raf.set(++sequence, cb); return sequence; },
    cancelAnimationFrame(id) { raf.delete(id); } });
  for (const file of ["walklight-frames.js", "walklight-player.js"])
    vm.runInContext(fs.readFileSync(path.join(assets, file), "utf8"), runtime, { filename: file });
  const catalog = window.WalklightFrames.waiting;
  if (legacy) delete catalog.thinking;
  else if (names) catalog.thinking = catalog.thinking.filter(choice => names.includes(choice.action));
  function actor() {
    let last;
    const context = new Proxy({
      drawImage(img, ...params) { last = { file: img.file, rect: params.slice(0, 4).join(","), origin: params.slice(4, 6) }; },
      createRadialGradient() { return { addColorStop() {} }; }
    }, { get: (obj, field) => field in obj ? obj[field] : () => {} });
    const canvas = { getContext: () => context, dataset: {}, clientWidth: 140, clientHeight: 110 };
    const player = window.createWalklightPlayer(canvas, { deferInitial: true,
      onError: e => { throw e; }, onThoughtUnavailable: name => switchErrors.push(name) });
    return { player, frame: () => last };
  }
  function step(ms) {
    now += ms;
    const callbacks = Array.from(raf.values());
    raf.clear();
    for (const callback of callbacks) callback(now);
  }
  return { ...actor(), actor, step, atlas: window.WalklightFrames, release: () => held(),
    errors: switchErrors };
}

test("each named performance follows its authored frames forward and returns to the original wait", async () => {
  const { player, atlas, step, frame } = fixture();
  player.setState("waiting");
  await flush();
  for (const name of ["think_balance", "think_angle", "think_thread", "think_fold", "think_dual_revolvers"]) {
    const sheet = atlas[name];
    assert.ok(sheet && sheet.pingPong === false, name);
    assert.ok(sheet.fps >= 30, name);
    if (name === "think_dual_revolvers") {
      assert.equal(sheet.fps, 48);
      assert.equal(new Set(sheet.frames.map(rect => rect.join(","))).size, 192);
      assert.equal((sheet.frames.length - 1) / sheet.fps, 4);
    }
    player.previewThinking(name);
    await flush();
    step(0);
    for (let i = 0; i < sheet.frames.length; i++) {
      if (i) {
        step(500 / sheet.fps);
        step(500 / sheet.fps);
      }
      assert.equal(frame().file, path.posix.basename(sheet.image));
      assert.equal(frame().rect, sheet.frames[i].join(","), name + " frame " + i);
      assert.equal(frame().origin.join(","), sheet.anchors[i].map(v => -v).join(","), name + " foot " + i);
    }
    for (let i = 0; i < 10; i++) step(20);
    assert.notEqual(frame().file, path.posix.basename(sheet.image));
  }
  player.destroy();
});

test("an approval interrupts a pending prop texture and a failed optional texture can be reported", async () => {
  for (const failure of [false, true]) {
    const file = "walklight-think-thread.png";
    const fx = fixture(failure ? { missing: file } : { hold: file });
    fx.player.setState("waiting");
    await flush();
    fx.player.previewThinking("think_thread");
    if (failure) {
      await flush();
      assert.deepEqual(fx.errors, ["think_thread"]);
      assert.equal(fx.frame().file, fx.atlas.waiting.image);
    } else {
      fx.player.setSnapshot("attention");
      await flush();
      fx.release(); await flush(); fx.step(60);
      assert.equal(fx.frame().file, fx.atlas.attention.image);
      assert.deepEqual(fx.errors, []);
    }
    fx.player.destroy();
  }
});

test("legacy cue sheets still rotate the middle-stage performances on repeated waits", async () => {
  const fx = fixture({ legacy:true });
  const files = new Set();
  for (let visit = 0; visit < 3; visit++) {
    fx.player.setSnapshot("waiting", 0);
    await flush();
    for (let tick = 0; tick < 40; tick++) {
      fx.player.setSnapshot("waiting", 0);
      fx.step(500); await flush();
      files.add(fx.frame().file);
    }
    fx.player.setSnapshot("working");
    await flush();
  }
  for (const name of ["think_angle", "think_thread", "think_balance", "think_dual_revolvers"])
    assert.ok(files.has(path.posix.basename(fx.atlas[name].image)), name);
  fx.player.destroy();
});

test("legacy long waits still fold paper once, and reduced motion keeps a static manual preview", async () => {
  const fx = fixture({ legacy:true });
  fx.player.setState("waiting");
  await flush();
  let episodes = 0, folding = false;
  const longFiles = new Set();
  for (let tick = 0; tick < 430; tick++) {
    fx.step(500); await flush();
    const active = fx.frame().file === fx.atlas.think_fold.image;
    if (tick >= 90) longFiles.add(fx.frame().file);
    if (active && !folding) episodes++;
    folding = active;
  }
  assert.equal(episodes, 1);
  for (const name of ["think_angle", "think_thread", "think_balance", "think_dual_revolvers"])
    assert.ok(longFiles.has(path.posix.basename(fx.atlas[name].image)), name);
  fx.player.destroy();

  const still = fixture({ reduced: true });
  still.player.setState("waiting"); await flush();
  still.player.previewThinking("think_fold"); await flush();
  const image = still.frame();
  assert.equal(image.file, still.atlas.think_fold.image);
  assert.notEqual(image.rect, still.atlas.think_fold.frames[0].join(","));
  still.step(5000);
  assert.deepEqual(still.frame(), image);
  still.player.destroy();
});

test("new waits draw from the full pool independently; repeated polls preserve the current clip", async () => {
  const seeds = [.075, .4, .25, .075];
  const fx = fixture({ random:() => seeds.shift() });
  const sibling = fx.actor();
  fx.player.setSnapshot("waiting", 0);
  sibling.player.setSnapshot("waiting", 0);
  await flush(); fx.step(0);
  const gun = path.basename(fx.atlas.think_dual_revolvers.image);
  assert.equal(fx.frame().file, gun);
  assert.equal(sibling.frame().file, fx.atlas.think_angle.image);
  fx.step(1000);
  fx.player.setSnapshot("waiting", 200);
  assert.equal(fx.frame().rect, fx.atlas.think_dual_revolvers.frames[48].join(","));
  fx.player.setSnapshot("attention");
  await flush();
  assert.equal(fx.frame().rect, fx.atlas.attention.frames[0].join(","));
  assert.equal(sibling.frame().file, fx.atlas.think_angle.image);
  fx.player.setSnapshot("waiting");
  await flush(); fx.step(0);
  assert.equal(fx.frame().file, fx.atlas.think_thread.image);
  fx.player.setSnapshot("waiting", 0, "", "", true);
  await flush(); fx.step(0);
  assert.equal(fx.frame().file, gun);
  assert.equal(seeds.length, 0);
  fx.player.destroy(); sibling.player.destroy();
});

test("long waits finish every selected clip, reshuffle without adjacent repeats, and survive time jumps", async () => {
  const names = ["think_thread", "think_fold", "think_dual_revolvers"];
  const fx = fixture({ names, random:() => .075 });
  fx.player.setState("waiting");
  const poseAt = async delta => { fx.step(delta); await flush(); fx.step(0); return fx.frame(); };
  await flush();
  const first = await poseAt(0);
  let prior, time = 0;
  for (let lap = 0; lap < 4; lap++) {
    const seen = new Set();
    for (let i = 0; i < names.length; i++) {
      const active = fx.frame().file;
      const name = names.find(key => path.basename(fx.atlas[key].image) === active);
      assert.ok(name); assert.notEqual(name, prior); seen.add(name);
      const duration = fx.atlas.waiting.thinking.find(choice => choice.action === name).duration;
      assert.equal((await poseAt(duration*1000 - 1)).file, active);
      await poseAt(1);
      prior = name; time += duration*1000;
    }
    assert.equal(seen.size, names.length);
  }
  await poseAt(86400000);
  assert.deepEqual(await poseAt(-86400000 - time), first);
  fx.player.destroy();
});
