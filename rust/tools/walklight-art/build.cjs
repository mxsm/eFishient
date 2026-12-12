// Run on Windows with Node and @napi-rs/canvas, the .NET Framework SDK, and Python with Pillow and NumPy.
const fs = require("node:fs");
const path = require("node:path");
const os = require("node:os");
const vm = require("node:vm");
const { execFileSync } = require("node:child_process");

const project = path.resolve(__dirname, "../../..");
const art = path.join(project, "assets", "classic");
const desktop = path.join(project, "python", "desktop");
const destination = path.join(project, "assets", "packs", "walklight");
const context = { window: {} };
vm.runInNewContext(fs.readFileSync(path.join(art, "walklight-frames.js"), "utf8"), context);
const specs = context.window.WalklightFrames;
const dualRevolvers = "think_dual_revolvers";
const dualFps = specs[dualRevolvers].fps;
const thoughts = specs.waiting.thinking;
// The classic player shares the finished atlas. Generate it directly below.
delete specs[dualRevolvers];
const names = {
    working: "自然步", walk_patrol: "背手巡街", walk_brisk: "摆臂赶路", walk_scout: "抬靴探步",
    waiting: "托腮呼吸", legacy_ponder: "托腮沉思", blink: "托腮眨眼", glance: "抬眼思索",
    tap: "轻点脸颊", temple: "揉太阳穴", stretch: "松肩伸臂",
    think_balance: "掌心天平", think_angle: "换个角度", think_thread: "理顺线头", think_fold: "把难题折小",
    local_tool: "打铁与火星", network_tool: "发报与回波", attention: "举手提醒", stopped: "收工坐下", offline: "熄灯休息",
};
const slots = {
    working: "working", waiting: "waiting", attention: "attention", stopped: "stopped", offline: "offline",
    "tool.local": "local_tool", "tool.network": "network_tool", "lifecycle.deleted": "delete_working",
};
const playback = {
    gaits: [],
    thinking: thoughts.map(choice => choice.action),
    departures: {},
    settles: {},
};
const takes = [];
function add(name, label, source, count, fps, loop, mode = "act", start = 0, span = 0) {
    takes.push({ name, label, source, count, fps, loop, mode, start, span });
}

for (const key of ["working", "walk_patrol", "walk_brisk", "walk_scout"]) {
    const s = specs[key], turn = "turn_" + key;
    add(key, names[key], key, s.frames.length, s.fps, true);
    add(turn, names[key] + " · 收步转身", key, s.turnFrames.length, 30, false, "turn",
        s.turnEntryPhase * s.frames.length / s.fps);
    playback.gaits.push({ clip: key, turn, entry: s.turnEntryPhase });
}
for (const key of ["local_tool", "network_tool"]) {
    const s = specs[key], slot = key === "local_tool" ? "tool.local" : "tool.network";
    add(key, names[key], key, s.frames.length, s.fps, true);
    const settle = "settle_" + key.split("_")[0];
    add(settle, names[key] + " · 收势", key, 11, 11 / .18, false, "settle", (s.frames.length - .5) / s.fps);
    playback.settles[slot] = settle;
}
// The flashed lens uses a 2.15s clock and the raised hand uses a 3.8s clock.
// Export two waves at 30 Hz, fading to the original base light across the seam.
add("attention", names.attention, "attention", 228, 30, true);
const seatedIndex = takes.length;
add("stopped", names.stopped, "stopped", 0, 0, false, "seated");
add("offline", names.offline, "offline", 106, 20, true);
add("waiting", names.waiting, "waiting", 47, 10, true);

// Give the legacy painter fixed cue times to render each clip on its own.
specs.waiting.actions.legacy_ponder = [0, 12];
specs.waiting.cues = { intro: [], middle: [], long: [] };
const cueTakes = thoughts.filter(choice => choice.action !== dualRevolvers);
cueTakes.push({ action: "legacy_ponder", duration: 2.2 });
let at = 0;
for (const {action: key, duration} of cueTakes) {
    const count = specs[key]?.frames.length || Math.ceil(duration * 30) + 1;
    specs.waiting.cues.middle.push({ at, jitter: 0, action: key, duration });
    // Keep the last sample inside its cue to preserve the actor's landing frame.
    add(key, names[key], "waiting", count, count / duration, false, "act", 15 + at + 1e-9, duration - 2e-9);
    at += duration + .01;
}
if (at > 30) throw Error("The export-specific cue sheet exceeds its 30-second stage");

for (const [slot, source] of Object.entries(slots)) {
    if (slot === "lifecycle.deleted") continue;
    const name = "delete_" + slot.split(".").pop();
    const start = source === "waiting" ? .5 : source === "working" ? .25 :
        source === "local_tool" || source === "network_tool" ? specs[source].poster / specs[source].fps :
        source === "stopped" ? 1.2 : 0;
    add(name, "灯芯开花 · " + names[source], source, 55, 55 / .9, false, "delete", start);
    takes[takes.length - 1].state = slot.startsWith("tool.") ? "working" : slot;
    playback.departures[slot] = name;
}

const temp = fs.mkdtempSync(path.join(os.tmpdir(), "efishient-art-"));
try {
    const combined = "local_tool_attention";
    const combinedSlot = "tool.local.attention";
    const legacy = path.join(temp, "walklight-frames.json");
    const plans = path.join(temp, "takes.json"), index = path.join(temp, "result.json");
    const exe = path.join(temp, "Bake.exe");
    // Bake the approved seated key directly, including the copy used to seed its bloom.
    const seated = JSON.parse(execFileSync("python", ["-B", path.join(project, "concepts/source/stopped.py"), temp],
        { encoding: "utf8" }));
    takes[seatedIndex].count = seated.frames.length;
    takes[seatedIndex].fps = seated.fps;
    fs.writeFileSync(legacy, JSON.stringify(specs));
    fs.writeFileSync(plans, JSON.stringify(takes.filter(take => take.mode !== "seated")));
    const framework = path.join(process.env.SystemRoot, "Microsoft.NET/Framework64/v4.0.30319");
    const wpf = path.join(framework, "WPF");
    const images = [...new Set(Object.values(specs).map(s => s.image))];
    const args = ["/nologo", "/optimize+", "/platform:x64", "/codepage:65001", "/out:" + exe,
        "/reference:System.Drawing.dll", "/reference:System.Web.Extensions.dll", "/reference:System.Xaml.dll",
        ...["WindowsBase.dll", "PresentationCore.dll"].map(n => "/reference:" + path.join(wpf, n)),
        "/resource:" + legacy + ",walklight-frames.json",
        ...images.map(n => "/resource:" + path.join(art, n) + "," + n),
        ...["SpritePainter.cs", "ToolPlayback.cs", "DeletionBloom.cs", "SessionFacing.cs"].map(n => path.join(desktop, n)),
        path.join(__dirname, "Bake.cs")];
    execFileSync(path.join(framework, "csc.exe"), args, { stdio: "inherit" });
    execFileSync(exe, [plans, temp, index], { stdio: "inherit" });
    const result = JSON.parse(fs.readFileSync(index, "utf8").replace(/^\uFEFF/, ""));
    result.splice(seatedIndex, 0, seated);
    // The compound reel is inked in the storyboard itself. Bake its registered
    // RGBA keys directly so the glove, light and sparks get only one resampling.
    const generator = path.join(project, "concepts", "source", "forge_attention.py");
    const reel = JSON.parse(execFileSync("python", ["-B", generator, temp], { encoding: "utf8" }));
    add(combined, "边打铁，边举手", combined, specs.local_tool.frames.length, specs.local_tool.fps, true);
    result.push(reel);
    slots[combinedSlot] = combined;
    playback.departures[combinedSlot] = playback.departures.attention;
    const revolverGenerator = path.join(project, "concepts", "source", "dual_revolvers.py");
    const revolverAtlas = JSON.parse(execFileSync("python", ["-B", revolverGenerator, temp], { encoding: "utf8" }));
    result.push(revolverAtlas);
    add(dualRevolvers, "双左轮转花", "waiting", revolverAtlas.frames.length, dualFps, false);
    const bellows = JSON.parse(execFileSync("python", ["-B", path.join(project, "concepts/source/bellows.py"), temp],
        { encoding: "utf8" }));
    result.push(bellows);
    add("bellows_tool", "风箱炼铁", "bellows_tool", bellows.frames.length, bellows.fps, true);
    const [ride, bank] = JSON.parse(execFileSync("python",
        ["-B", path.join(project, "concepts/source/tomahawk.py"), temp], { encoding: "utf8" }));
    result.push(ride, bank);
    add(ride.name, "战斧巡航", "working", ride.frames.length, ride.fps, true);
    add(bank.name, "战斧巡航 · 压弯折返", "working", bank.frames.length, bank.fps, false, "turn");
    playback.gaits.push({ clip: ride.name, turn: bank.name, entry: 0, rollDistance: 141 });
    const shovel = JSON.parse(execFileSync(process.execPath,
        [path.join(project, "concepts/source/ore_shovel.cjs"), temp, "atlas"], { encoding: "utf8" }));
    result.push(shovel);
    add(shovel.name, "一铲鱼火", shovel.name, shovel.frames.length, shovel.fps, true);
    playback.localTools = [
        { clip: slots["tool.local"], attention: combined, settle: playback.settles["tool.local"],
            departure: playback.departures["tool.local"] },
        { clip: bellows.name },
        { clip: shovel.name },
    ];
    const pages = [], clips = {};
    let decodedBytes = 0;
    for (const [i, take] of takes.entries()) {
        const { name, atlas, frameSize, columns, frames } = result[i];
        if (take.name !== name || frames.length !== take.count) throw Error("Incomplete clip " + take.name);
        const bytes = fs.readFileSync(path.join(temp, atlas));
        const size = bytes.readUInt32BE(16) * bytes.readUInt32BE(20) * 4;
        if (size > 64 * 1024 * 1024) throw Error("Atlas exceeds 64 MiB: " + atlas);
        decodedBytes += size;
        pages.push({ atlas, frameSize, columns });
        const gait = playback.gaits.find(g => g.clip === name);
        if (gait && !gait.rollDistance) {
            const source = specs[name];
            const [x, y, scale] = result[i].registration;
            const rounded = value => Number(value.toFixed(4));
            const points = marks => marks.map(([dx, dy]) => [rounded(x + dx*scale), rounded(y + dy*scale)]);
            gait.stride = { length: rounded(source.strideLength * scale),
                contacts: points(source.contacts), turnContacts: points(source.turnContacts) };
        }
        const group = take.mode === "delete" ? "退场" : take.mode === "settle" || name.endsWith("_tool") || name === combined ? "工具" :
            take.mode === "turn" || take.source.startsWith("walk_") || take.source === "working" ? "步态与折返" :
            take.source === "waiting" ? "思考" : "状态";
        clips[name] = { label: take.label, group, page: i, frames, fps: take.fps, loop: take.loop };
        if (take.mode === "seated") clips[name].countdown = seated.countdown;
    }
    if (decodedBytes > 512 * 1024 * 1024) throw Error("Decoded pack exceeds 512 MiB: " + decodedBytes);
    fs.mkdirSync(destination, { recursive: true });
    for (const page of pages) fs.copyFileSync(path.join(temp, page.atlas), path.join(destination, page.atlas));
    const pack = { schemaVersion: 2, id: "walklight-full", name: "走走灯 · 完整动画", pages, slots, clips, playback };
    fs.writeFileSync(path.join(destination, "pack.json"), JSON.stringify(pack, null, 2) + "\n");
    console.log(takes.length + " clips, " + takes.reduce((s, c) => s + c.count, 0) +
        " samples, " + (decodedBytes / (1024 * 1024)).toFixed(1) + " MiB RGBA");
} finally {
    // The scratch directory belongs exclusively to this invocation.
    if (path.dirname(temp) === os.tmpdir() && path.basename(temp).startsWith("efishient-art-"))
        fs.rmSync(temp, { recursive: true });
}
