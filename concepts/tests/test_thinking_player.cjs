// Run with node --test concepts/tests/test_thinking_player.cjs.
const { test } = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const assets = path.resolve(__dirname, "../../assets/classic");
const flush = () => new Promise(resolve => setImmediate(resolve));

function fixture({ reduced = false, hold = "", missing = "" } = {}) {
  let now = 0, sequence = 0, last, held;
  const raf = new Map(), switchErrors = [];
  const events = { addEventListener() {}, removeEventListener() {} };
  const window = { ...events, matchMedia: () => ({ ...events, matches: reduced }) };
  const doc = { ...events, hidden: false, baseURI: "https://fixture.local/" };
  class Image {
    set src(url) {
      this.file = path.posix.basename(new URL(url).pathname);
      if (this.file === missing) { queueMicrotask(() => this.onerror()); return; }
      const png = fs.readFileSync(path.join(assets, this.file));
      this.naturalWidth = png.readUInt32BE(16);
      this.naturalHeight = png.readUInt32BE(20);
      if (this.file === hold) held = () => this.onload();
      else queueMicrotask(() => this.onload());
    }
  }
  const runtime = vm.createContext({ window, document: doc, Image, URL, queueMicrotask,
    performance: { now: () => now }, requestAnimationFrame(cb) { raf.set(++sequence, cb); return sequence; },
    cancelAnimationFrame(id) { raf.delete(id); } });
  for (const file of ["walklight-frames.js", "walklight-player.js"])
    vm.runInContext(fs.readFileSync(path.join(assets, file), "utf8"), runtime, { filename: file });
  const context = new Proxy({
    drawImage(img, ...params) { last = { file: img.file, rect: params.slice(0, 4).join(",") }; },
    createRadialGradient() { return { addColorStop() {} }; }
  }, { get: (obj, field) => field in obj ? obj[field] : () => {} });
  const canvas = { getContext: () => context, dataset: {}, clientWidth: 140, clientHeight: 110 };
  const player = window.createWalklightPlayer(canvas, { deferInitial: true,
    onError: e => { throw e; }, onThoughtUnavailable: name => switchErrors.push(name) });
  function step(ms) {
    now += ms;
    const callbacks = Array.from(raf.values());
    raf.clear();
    for (const callback of callbacks) callback(now);
  }
  return { player, step, atlas: window.WalklightFrames, frame: () => last, release: () => held(),
    errors: switchErrors };
}

test("each named performance follows its authored frames forward and returns to the original wait", async () => {
  const { player, atlas, step, frame } = fixture();
  player.setState("waiting");
  await flush();
  for (const name of ["think_balance", "think_angle", "think_thread", "think_fold"]) {
    const sheet = atlas[name];
    assert.ok(sheet && sheet.fps >= 30 && sheet.pingPong === false, name);
    player.previewThinking(name);
    await flush();
    step(0);
    for (let i = 0; i < sheet.frames.length; i++) {
      if (i) step(1000 / sheet.fps);
      assert.equal(frame().file, sheet.image);
      assert.equal(frame().rect, sheet.frames[i].join(","), name + " frame " + i);
    }
    for (let i = 0; i < 10; i++) step(20);
    assert.equal(frame().file, atlas.waiting.image);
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

test("one chat sees both middle prop/hand acts over repeated waits, even with duplicate polls", async () => {
  const fx = fixture();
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
  for (const name of ["think_angle", "think_thread", "think_balance"]) assert.ok(files.has(fx.atlas[name].image), name);
  fx.player.destroy();
});

test("one folded paper per uninterrupted wait and a static gesture for reduced motion", async () => {
  const fx = fixture();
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
  for (const name of ["think_angle", "think_thread", "think_balance"]) assert.ok(longFiles.has(fx.atlas[name].image), name);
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
