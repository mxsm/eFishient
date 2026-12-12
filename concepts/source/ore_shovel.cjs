// 一铲鱼火 · Walklight animation study. Coordinates are in the 1920 x 1080 camera.
// See assets/design/walklight-ore-shovel.md for the render commands.
const { createCanvas, loadImage } = require("@napi-rs/canvas");
const { spawn } = require("node:child_process");
const { once } = require("node:events");
const fs = require("node:fs");
const path = require("node:path");
const assert = require("node:assert/strict");

const source = path.resolve(__dirname, "../../assets/source/ore-shovel");
const fps = 60, count = 240, width = 1920, height = 1080;
const { PI, sin, cos, hypot, sqrt, max, min } = Math;
const tau = 2 * PI, deg = PI / 180;
const clamp = x => min(1, max(0, x));
const mix = (a, b, t) => a + (b - a) * t;
const smooth = x => clamp(x) ** 2 * (3 - 2 * clamp(x));
const ramp = (a, b, t) => smooth((t - a) / (b - a));
const pulse = (t, a, b, c, d) => ramp(a, b, t) * ramp(d, c, t);
const phase = t => ((t % count) + count) % count;
const gripPressure = t => pulse(t, 31, 56, 105, 133);
const rearCenter = [368, 579], frontCenter = [1157, 648];
function random(seed) {
    return () => (seed = 16807 * seed % 2147483647) / 2147483647;
}

// Tick, hips, body lean, leading edge of the scoop, shaft angle.
// The edge lingers at ground level while the weight shifts between the boots.
const keys = [
    [  0, 415, 670,   5, 1015, 749,  8],
    [ 14, 377, 654,  -4,  968, 736,  9],
    [ 31, 368, 638,  24,  963, 929, 25.5],
    [ 38, 402, 644,  29,  995, 942, 26],
    [ 50, 501, 658,  33, 1110, 940, 23],
    [ 57, 503, 668,  26, 1118, 930, 21],
    [ 68, 468, 692,  10, 1112, 793,  4],
    [ 80, 418, 641,  -8, 1090, 608, -6],
    [ 88, 415, 655,  -9, 1094, 600, -7],
    [ 96, 512, 643,   8, 1180, 598, -9],
    [105, 581, 654,  19, 1330, 613, -8],
    [110, 588, 645,  20, 1341, 641, -3],
    [118, 574, 641,  15, 1314, 660, -1],
    [128, 537, 652,  10, 1288, 622, -8],
    [143, 468, 686,   4, 1112, 616, -9],
    [159, 420, 675,  -5, 1047, 681,  0],
    [181, 425, 645,  -9, 1010, 706,  5],
    [197, 425, 661,  -5, 1017, 729,  6],
    [219, 427, 688,   7, 1034, 774,  8],
];

// Periodic, shape-preserving Hermite interpolation. Zero speed only on reversals.
function pose(tick) {
    const t = phase(tick);
    const i = keys.findLastIndex(k => k[0] <= t);
    const key = j => keys[(j + keys.length) % keys.length];
    const [a, b, c, d] = [-1, 0, 1, 2].map(n => key(i + n));
    const dt = phase(c[0] - b[0]), u = (t - b[0]) / dt;
    return b.map((x, j) => {
        const rate = (p, q) => (q[j] - p[j]) / phase(q[0] - p[0]);
        const slope = (l, r) => l * r <= 0 ? 0 : 2 * l * r / (l + r);
        const v = rate(b, c);
        return mix(x, c[j], smooth(u)) + dt * u * (1 - u) *
            ((1 - u) * slope(rate(a, b), v) - u * slope(v, rate(c, d)));
    }).slice(1);
}

function joint([x, y], [u, v], upper, lower, side) {
    const dx = u - x, dy = v - y, len = max(1, hypot(dx, dy));
    const along = (len ** 2 + upper ** 2 - lower ** 2) / (2 * len);
    const normal = side * sqrt(max(16, upper ** 2 - along ** 2));
    return [x + (along * dx - normal * dy) / len, y + (along * dy + normal * dx) / len];
}

function pivot(x, y, degrees, scale, ox, oy) {
    const a = degrees * deg, s = sin(a) * scale, c = cos(a) * scale;
    return (u, v) => [x + (u - ox) * c - (v - oy) * s, y + (u - ox) * s + (v - oy) * c];
}

function rig(t) {
    const [hx, hy, lean, x, y, tilt] = pose(t);
    const body = pivot(hx, hy, lean, .78, 330, 790);
    const shovel = pivot(x, y, tilt, .60, 1507, 890);
    // Anchor each shoulder beside the amber lens. Solve to the handle so the
    // elbow can open under load without pulling the fingers off the wood.
    const rearArm = () => {
        const shoulder = body(174, 505), grip = shovel(177, 920);
        const reach = hypot(grip[0] - shoulder[0], grip[1] - shoulder[1]);
        const projected = 216 - 30 * ramp(350, 205, reach);
        const elbow = joint(shoulder, grip, 165, projected, 1);
        const forearm = Math.atan2(elbow[0] - grip[0], grip[1] - elbow[1]);
        const angle = forearm / deg + 16, scale = .25;
        const wrist = pivot(...grip, angle, scale, ...rearCenter)(274, 260);
        return { shoulder, elbow, grip, wrist, angle, scale };
    };
    const frontArm = () => {
        const shoulder = body(498, 505), grip = shovel(866, 920);
        // The thumb crosses the shaft toward the index finger. The wrist
        // approaches from above, with the fingertips carrying the load below.
        const angle = tilt - 29 - 5 * ramp(100, 174, grip[0] - shoulder[0]);
        const scale = .251;
        const wrist = pivot(...grip, angle, scale, ...frontCenter)(1208, 264);
        const span = hypot(wrist[0] - shoulder[0], wrist[1] - shoulder[1]);
        const load = ramp(10, 23, tilt);
        const direction = Math.atan2(wrist[0] - grip[0], grip[1] - wrist[1]);
        const turn = direction + (17 - 6 * load) * deg;
        const length = 50 + 42 * ramp(70, 175, span);
        const elbow = [wrist[0] + length * sin(turn), wrist[1] - length * cos(turn)];
        return { shoulder, elbow, grip, wrist, angle, scale };
    };
    return {
        hx, hy, lean, x, y, tilt, body, shovel,
        rear: rearArm(), front: frontArm(),
    };
}

let ctx, actor, furnace, gloves, backdrop;
function local(x, y, angle, scale, draw) {
    ctx.save();
    ctx.translate(x, y);
    ctx.rotate(angle * deg);
    ctx.scale(scale, scale);
    draw();
    ctx.restore();
}

function rgb(r, g, b, a) {
    return 'rgba(' + [r, g, b, clamp(a)].join(',') + ')';
}
function disc(x, y, rx, ry, style, angle = 0) {
    ctx.fillStyle = style;
    ctx.beginPath();
    ctx.ellipse(x, y, rx, ry, angle, 0, tau);
    ctx.fill();
}
function grade(gradient, ...colors) {
    colors.forEach((color, i) => gradient.addColorStop(i / (colors.length - 1), color));
    return gradient;
}
function glow(x, y, w, h, color, power, mode = "lighter") {
    if (power <= 0) return;
    ctx.save();
    ctx.globalCompositeOperation = mode;
    ctx.globalAlpha *= clamp(power);
    ctx.translate(x, y);
    ctx.scale(w, h);
    ctx.fillStyle = grade(ctx.createRadialGradient(0, 0, 0, 0, 0, 1),
        color, color + "99", color + "37", color + "0d", color + "00");
    ctx.fillRect(-1, -1, 2, 2);
    ctx.restore();
}
function line(points, color, weight) {
    ctx.beginPath();
    ctx.moveTo(...points[0]);
    for (let i = 1; i < points.length; i++) ctx.lineTo(...points[i]);
    ctx.strokeStyle = color;
    ctx.lineWidth = weight;
    ctx.stroke();
}

function makeStage() {
    backdrop = createCanvas(width, height);
    ctx = backdrop.getContext("2d");
    const rand = random(192);
    const pixels = ctx.createImageData(width, height);
    for (let y = 0, i = 0; y < height; y++) {
        for (let x = 0; x < width; x++, i += 4) {
            const shade = Math.exp(-(((x - 890) / 1050) ** 2 + ((y - 530) / 660) ** 2));
            const n = (rand() + rand() + rand() - 1.5) * 6.5;
            pixels.data.set([9 + 19 * shade + n, 13 + 20 * shade + n, 24 + 28 * shade + n, 255], i);
        }
    }
    ctx.putImageData(pixels, 0, 0);
    glow(1400, 878, 850, 365, "#b43a0f", .29);
    glow(1020, 965, 1100, 129, "#cb5d22", .37);
    glow(1310, 967, 560, 59, "#ff8b17", .78);
    for (let i = 0; i < 42000; i++) {
        const x = rand() * width, y = 968 + (rand() + rand() - 1) * 93;
        const a = sin(PI * x / width) * rand() * (1 - Math.abs(y - 968) / 96);
        const hot = rand() < .29;
        disc(x, y, rand() ** 3 * 6 + .3, rand() * 1.2 + .2,
            hot ? rgb(253, 159, 60, a) : rgb(12, 10, 25, a));
    }
    for (const [x, y, w, h] of [[268, 976, 234, 29], [653, 966, 264, 27],
        [969, 971, 274, 36], [1490, 955, 471, 44]]) {
        glow(x, y, w, h, "#05030b", 1, "source-over");
        disc(x, y, .52 * w, .33 * h, "#08060daa");
    }
}

// Smooth two-bone tube with a rounded turn at the joint and a moving enamel highlight.
function limb(a, b, c, radius, heat, seed, bow = 0) {
    const rand = random(seed);
    const points = [];
    for (let i = 0; i <= 46; i++) {
        const t = i / 46, f = .5 - sqrt((t - .5) ** 2 + .014 * sin(PI * t) ** 4);
        const p = a.map((v, j) => mix(v, c[j], t) + (2 * b[j] - v - c[j]) * f);
        // Keep the far sleeve visible where it curves around the lamp.
        if (t < .5) p[0] += bow * 9.5 * t * (1 - 2 * t) ** 1.36;
        points.push(p);
    }
    const edge = (i, r) => {
        const [x, y] = points[i], [u, v] = points[min(i + 1, 46)], [p, q] = points[max(i - 1, 0)];
        const s = r * radius / max(.001, hypot(u - p, v - q));
        return [x + (q - v) * s, y + (u - p) * s];
    };
    // Concentric enamel, with the gloss offset toward the upper right.
    line(points, "#110b19", radius * 2 + 10);
    for (let i = 0; i < 14; i++) {
        const u = i / 14, value = sin(PI * u * .72) ** .75;
        const pigment = rgb(33 + 43 * value, 23 + 51 * value, 45 + 66 * value, 1);
        const offset = points.map(([x, y]) => [x + u * radius * .33, y - u * radius * .52]);
        line(offset, pigment, radius * (2 - 1.89 * u));
    }
    const upper = points.map(([x, y]) => [x + 1.5, y - 4]);
    line(upper.slice(3, 19), "#ffc3801c", radius * 1.82);
    const outside = Math.sign((b[0]-a[0])*(c[1]-b[1]) - (b[1]-a[1])*(c[0]-b[0]));
    for (const [r, w, color] of [[.88, 3.8, "#bf9fff87"], [.93, 1.8, "#ffc68dcd"],
        [.74, 4.8, rgb(255, 127, 41, .14 + heat * .29)]]) {
        line(points.map((_, i) => edge(i, -outside * r)).slice(2, -2), color, w);
    }
    for (let i = 0; i < 360; i++) {
        const p = 1 + Math.floor(rand() * 45);
        const [x, y] = edge(p, rand() * 1.9 - .95);
        disc(x, y, 1 + 2.4 * rand(), .6 + 1.4 * rand(), i % 11 ? "#20163055" : "#ffad5e85", i);
    }
}

function legs(r, heat) {
    const far = r.body(405, 737), near = r.body(238, 737);
    const knee = joint(far, [622, 797], 147, 127, -1);
    knee[1] = min(knee[1], 767);
    limb(far, knee, [622, 804], 42, heat, 87);
    limb(near, [mix(near[0], 252, .53) + 8, mix(near[1], 793, .45) - 19], [252, 796], 44, heat, 97);
    for (const [x, y, scale, left, top, w, h, ax, ay, bx, by, rot] of [
        [253, 978, .64, 620, 380, 365, 380, 797, 746, 807, 438, .24],
        [622, 968, .72, 1050, 420, 450, 310, 1240, 708, 1239, 471, .17],
    ]) {
        local(x, y, 0, scale, () => {
            ctx.translate(-ax, -ay);
            ctx.beginPath();
            ctx.rect(left, top, w, h);
            ctx.ellipse(bx, by, 58, 21, rot, 0, tau);
            ctx.clip("evenodd");
            ctx.drawImage(actor, left, top, w, h, left, top, w, h);
        });
    }
}

function figure(r, heat) {
    legs(r, heat);
    const { front, rear } = r;
    const reach = front.grip[0] - front.shoulder[0];
    limb(front.shoulder, front.elbow, front.wrist, 33, heat, 61, 10 - 6 * ramp(60, 170, reach));
    local(r.hx, r.hy, r.lean, .78, () => {
        ctx.drawImage(actor, 70, 0, 530, 844, 70 - 330, -790, 530, 844);
    });
    limb(rear.shoulder, rear.elbow, rear.wrist, 36, heat, 34);
}

// All loose ore shares the blade's transform until it crosses the cutting edge.
const rockCells = [[1138, 50, 320, 286], [1138, 355, 357, 270], [1138, 646, 357, 322]];
function rock(id, x, y, w, a) {
    const [sx, sy, sw, sh] = rockCells[id];
    local(x, y, a, w / sw, () => ctx.drawImage(furnace, sx, sy, sw, sh, -sw / 2, -sh / 2, sw, sh));
}
const stones = [
    // Cell, centre on blade, width, angle, roll start, free flight, impact, landing x
    [2, 1378, 831, 108,   7, 101, 106, 116, 1447],
    [0, 1194, 843, 116, -14, 105, 114, 125, 1399],
    [1, 1274, 775, 104, 13, 103, 110, 121, 1460],
    [0, 1308, 871,  87,  12, 108, 117, 128, 1360],
];
const pickup = rig(50);
function cargo(s, t, r) {
    const [id, u, v, w, a, roll, takeoff, hit, end] = s;
    const [px, py] = pickup.shovel(u, v);
    if (t < 50 || t > hit + 8) {
        // A few rocks tumble down the far side of the reserve after the scoop clears it.
        const restock = t < 50 ? 1 : ramp(hit + 16, hit + 48, t);
        const lift = ramp(32 + (u - 1150) / 31, 50, t < 50 ? t : 0);
        const settle = 1 - lift;
        return [id, mix(1085, px, restock), py + 38 * settle + (1 - restock) * 16
            - 7 * sin(restock * PI), w * (.18 + .82 * restock),
            a + 10 - settle * 16 + (1 - restock) * 115];
    }
    const p = ramp(roll, takeoff, t);
    const launch = t < takeoff ? r : rig(takeoff);
    const [x, y] = launch.shovel(mix(u, 1500, p), mix(v, 829, p));
    const f = clamp((t - takeoff) / (hit - takeoff));
    const sink = ramp(hit, hit + 8, t);
    return [id, mix(x, end, f), mix(y, 672, f) - 152 * f * (1 - f) + 67 * sink,
        w * (1 - .24 * f - .52 * sink), a + launch.tilt + 63 * p + f * 141];
}

// Keep the real shaft continuous beneath the knuckles. The short wooden
// samples in gloves.png locate the contact patches, but are never animated.
function frontHand(hand, near, pressure = 0) {
    local(...hand.grip, hand.angle, hand.scale, () => {
        ctx.translate(-frontCenter[0], -frontCenter[1]);
        const paint = () => {
            ctx.closePath();
            ctx.clip();
            ctx.drawImage(gloves, 820, 120, 640, 780, 820, 120, 640, 780);
        };
        if (!near) {
            // Palm, then the handle. Keep the web of the thumb on the far side.
            ctx.beginPath();
            ctx.moveTo(912, 128);
            ctx.lineTo(1420, 128);
            ctx.lineTo(1413, 682);
            ctx.lineTo(1366, 715);
            ctx.lineTo(1250, 639);
            ctx.lineTo(1100, 538);
            ctx.lineTo(996, 470);
            ctx.lineTo(941, 353);
            paint();
            return;
        }

        // The curled fingers tighten two pixels toward the shaft under load.
        // Draw the thumb last, overlapping the index finger.
        ctx.save();
        ctx.translate(5 * pressure, -7 * pressure);
        ctx.beginPath();
        ctx.moveTo(891, 638);
        ctx.quadraticCurveTo(914, 565, 966, 581);
        ctx.bezierCurveTo(1007, 548, 1063, 558, 1078, 604);
        ctx.lineTo(1131, 673);
        ctx.bezierCurveTo(1176, 680, 1207, 687, 1217, 737);
        ctx.bezierCurveTo(1256, 729, 1272, 764, 1277, 797);
        ctx.quadraticCurveTo(1290, 811, 1302, 810);
        ctx.lineTo(1260, 889);
        ctx.lineTo(897, 854);
        paint();
        ctx.restore();

        ctx.beginPath();
        ctx.moveTo(1074, 615);
        ctx.bezierCurveTo(1082, 556, 1123, 534, 1161, 500);
        ctx.bezierCurveTo(1177, 458, 1186, 398, 1278, 388);
        ctx.bezierCurveTo(1394, 379, 1379, 543, 1300, 593);
        ctx.lineTo(1245, 635);
        ctx.bezierCurveTo(1177, 699, 1071, 713, 1074, 615);
        paint();
    });
}

// Contact darkens the varnish at the edges of each glove.
function contact(hand, tilt) {
    local(...hand.grip, tilt, 1, () => {
        ctx.fillStyle = grade(ctx.createLinearGradient(-81, 0, 81, 0),
            "#2a0e0a00", "#2a0e0a65", "#2a0e0a92", "#2a0e0a65", "#2a0e0a00");
        ctx.fillRect(-81, -21, 162, 42);
    });
}

function rearHand(hand) {
    local(...hand.grip, hand.angle, hand.scale, () => {
        ctx.translate(-rearCenter[0], -rearCenter[1]);
        ctx.beginPath();
        ctx.moveTo(54, 106);
        ctx.lineTo(658, 111);
        ctx.lineTo(673, 630);
        ctx.lineTo(594, 677);
        ctx.bezierCurveTo(558, 715, 531, 728, 463, 738);
        ctx.lineTo(444, 795);
        ctx.lineTo(133, 779);
        ctx.lineTo(137, 532);
        ctx.bezierCurveTo(128, 506, 123, 446, 139, 416);
        ctx.lineTo(63, 412);
        ctx.closePath();
        ctx.clip();
        ctx.drawImage(gloves, 0, 0);
    });
}

function tool(t, r) {
    const blade = lip => local(r.x, r.y, r.tilt, .60, () => {
        ctx.translate(-1507, -890);
        if (lip) {
            ctx.beginPath();
            ctx.moveTo(1054, 818);
            ctx.quadraticCurveTo(1074, 889, 1129, 939);
            ctx.lineTo(1509, 887);
            ctx.lineTo(1516, 1019);
            ctx.lineTo(1042, 1019);
            ctx.closePath();
            ctx.clip();
        }
        ctx.drawImage(actor, 14, 843, 1514, 181, 14, 843, 1514, 181);
        ctx.drawImage(actor, 987, 764, 541, 79, 987, 764, 541, 79);
    });
    frontHand(r.front, false);
    blade(false);
    for (const s of stones) {
        const pose = cargo(s, t, r);
        ctx.save();
        if (t >= s[6] && t <= s[7] + 8) {
            ctx.beginPath();
            ctx.rect(0, 0, width, 688);
            ctx.clip();
        }
        if (t <= s[7] + 8 || t >= s[7] + 16) rock(...pose);
        ctx.restore();
    }
    blade(true);
    contact(r.front, r.tilt);
    contact(r.rear, r.tilt);
    frontHand(r.front, true, gripPressure(t));
    rearHand(r.rear);
}

// Render a tighter camera directly from the original painted parts.
function render(tick, out, camera) {
    const t = phase(tick), r = rig(t);
    ctx = out.getContext("2d");
    if (!backdrop) ctx.clearRect(0, 0, out.width, out.height);
    ctx.save();
    if (camera) {
        const { x, y, zoom } = camera;
        ctx.translate(out.width / 2, out.height / 2);
        ctx.scale(zoom, zoom);
        ctx.translate(-x, -y);
    } else {
        ctx.scale(out.width / width, out.height / height);
    }
    ctx.lineJoin = ctx.lineCap = "round";
    ctx.imageSmoothingQuality = "high";
    if (backdrop) ctx.drawImage(backdrop, 0, 0);
    const heat = pulse(t, 109, 131, 148, 196);
    ctx.drawImage(furnace, 70, 0, 1010, 1024, 1056 + 70 * .745, 210, 1010 * .745, 1024 * .745);
    for (const s of [[1, 1028, 916, 166, -20], [2, 1095, 917, 120, -12],
        [0, 945, 923, 117, 8], [1, 866, 942, 76, -1]]) rock(...s);
    hearth(t, heat, false);
    glow(1250, 952, 622, 97, "#ff6b14", .38 * heat);
    figure(r, heat);
    tool(t, r);
    hearth(t, heat, true);
    glow(...r.front.grip, 178, 170, "#ff5609", .24 * heat);
    sparks(t);
    koi(t, r);
    fallingScale(t, r);
    for (const s of [[0, 991, 940, 91, 26], [2, 1073, 947, 65, 6],
        [1, 848, 963, 38, 26], [2, 924, 965, 31, -12], [0, 1135, 962, 42, -22]]) rock(...s);
    ctx.restore();
}

function desktopAtlas(dir) {
    const name = "ore_shovel_tool", atlas = name + ".png";
    const frameSize = [256, 152], columns = 15;
    const [w, h] = frameSize;
    const sheet = createCanvas(w * columns, h * Math.ceil(count / columns));
    const painter = sheet.getContext("2d");
    painter.imageSmoothingQuality = "high";
    // Keep the boots on the desktop baseline and leave room above the koi.
    const frame = createCanvas(width, width * h / w);
    const camera = { x: width / 2, y: 490, zoom: 1 };
    const frames = Array.from({ length: count }, (_, i) => i);
    for (const tick of frames) {
        render(tick, frame, camera);
        painter.drawImage(frame, tick % columns * w, Math.floor(tick / columns) * h, w, h);
    }
    fs.writeFileSync(path.join(dir, atlas), sheet.toBuffer("image/png"));
    return { name, atlas, frameSize, columns, frames, fps };
}

async function start() {
    [actor, furnace, gloves] = await Promise.all(["actor", "furnace", "gloves"]
        .map(name => loadImage(path.join(source, name + ".png"))));
    const [dir, mode, ...args] = process.argv.slice(2);
    if (!dir || !["film", "grip", "proof", "still", "board", "check", "atlas"].includes(mode)) {
        throw new Error("Expected DIRECTORY and film, grip, proof, still, board, check or atlas");
    }
    if (mode !== "atlas") makeStage();
    checkMotion();
    fs.mkdirSync(dir, { recursive: true });
    if (mode === "atlas") {
        console.log(JSON.stringify(desktopAtlas(dir)));
    } else if (mode === "film" || mode === "grip") {
        await film(dir, args[0] || "ffmpeg", mode === "grip");
    } else if (mode === "board") {
        storyboard(dir);
        handDetails(dir);
    } else if (mode === "proof") {
        const ticks = args.map(Number);
        const chart = createCanvas(1440, 405 * Math.ceil(ticks.length / 2));
        const cell = createCanvas(720, 405);
        ticks.forEach((t, i) => {
            render(t, cell);
            chart.getContext("2d").drawImage(cell, (i % 2) * 720, Math.floor(i / 2) * 405);
        });
        fs.writeFileSync(path.join(dir, "proof.jpg"), chart.toBuffer("image/jpeg", 94));
    } else if (mode === "still") {
        const canvas = createCanvas(width, height);
        for (const t of args) {
            render(+t, canvas);
            fs.writeFileSync(path.join(dir, t + ".png"), canvas.toBuffer("image/png"));
        }
    }
}
// A periodic, rising field at three scales carries the flame fronts upward.
// Colour comes from the density of hot gas and thin incandescent edges.
const noise = Float32Array.from({ length: 256 * 256 }, random(879));
function eddy(x, y) {
    const i = Math.floor(x), j = Math.floor(y), a = x - i, b = y - j;
    const u = i & 255, v = (i + 1) & 255, k = (j & 31) << 8, l = ((j + 1) & 31) << 8;
    return mix(mix(noise[u + k], noise[v + k], smooth(a)),
        mix(noise[u + l], noise[v + l], smooth(a)), smooth(b)) - .5;
}

const fire = createCanvas(306, 306);
function burn(t, heat, front) {
    const painter = fire.getContext("2d");
    const layer = painter.createImageData(306, 306);
    const travel = t / count * 32;
    const roots = front ? 687 : 665;
    const jets = [];
    for (let i = 0; i < 306; i++) {
        const u = i / 305;
        const waves = sin(26 * u + 3 * cos(PI * u + 2 * tau * t / count)) + .63 * cos(41 * u - 4 * tau * t / count);
        jets[i] = (63 + 45 * sin(PI * u) + 31 * waves + heat * (86 + 21 * waves)) *
            (front ? .28 + .28 * heat : 1);
    }
    for (let j = front ? 138 : 0; j < 306; j++) {
        const z = roots - 396 - j;
        if (z < -12) break;
        const lift = smooth(z / 132);
        for (let i = 0; i < 306; i++) {
            const d = eddy(i / 46, j / 76 + travel);
            const f = eddy(i / 17 + 2.6 * d, j / 37 + travel);
            const p = eddy(i / 7 + 5 * d + f * 2, j / 14 + travel * 2);
            const bend = (d * 78 + f * 16 + p * 5) * (.3 + lift);
            const x = min(305, max(0, Math.round(i + bend)));
            const gas = 1 - z / jets[x] + (.8 * d + 1.03 * f + p * .51) * (.34 + lift);
            if (gas < -.13) continue;
            const vein = .36 * smooth(1 - Math.abs(f + d * .4 + p * .15) * 9);
            const temp = clamp(.20 + .78 * gas + p * .2 + vein);
            const weight = smooth((gas + .13) / .43) * smooth((z + 12 + 19 * p) / 17);
            const k = (j * 306 + i) * 4;
            layer.data[k] = 255;
            layer.data[k + 1] = 53 + 199 * temp;
            layer.data[k + 2] = 1 + 182 * temp ** 4;
            layer.data[k + 3] = (front ? 168 * smooth((i - 8) / 94) : 237) * weight;
        }
    }
    painter.putImageData(layer, 0, 0);
    ctx.drawImage(fire, 1216, 396);
}

function hearth(t, heat, front) {
    ctx.save();
    ctx.beginPath();
    ctx.moveTo(1223, 714);
    ctx.bezierCurveTo(1224, 520, 1251, 412, 1387, 404);
    ctx.bezierCurveTo(1522, 410, 1545, 529, 1509, 709);
    ctx.closePath();
    ctx.clip();
    if (front) {
        // The sill hides ore once it has sunk into the bed.
        ctx.drawImage(furnace, 220, 634, 426, 46, 1056 + 220 * .745, 210 + 634 * .745, 426 * .745, 46 * .745);
    } else {
        glow(1375, 640, 233, 257, "#ff4907", .33 + .33 * heat);
    }
    burn(t, heat, front);
    ctx.restore();
    if (front) {
        glow(1370, 672, 284, 183, "#ff6409", .18 + .31 * heat);
        glow(1359, 683, 165, 41, "#ffd735", .38 * heat);
    }
}

function star(x, y, size, strength) {
    glow(x, y, 8 * size, 8 * size, "#ff620c", .7 * strength);
    ctx.save();
    ctx.globalAlpha *= strength;
    ctx.translate(x, y);
    ctx.rotate(-.17);
    for (let i = 0; i < 2; i++) {
        ctx.rotate(PI / 2);
        ctx.fillStyle = "#fff8bd";
        ctx.beginPath();
        ctx.moveTo(-5 * size, 0);
        ctx.lineTo(0, -.56 * size);
        ctx.lineTo(5 * size, 0);
        ctx.lineTo(0, .56 * size);
        ctx.fill();
    }
    ctx.restore();
}

function sparks(t) {
    for (const [,,,,,,, hit, end] of stones) {
        const age = t - hit;
        if (age < 0 || age > 62) continue;
        const rand = random(724 * hit);
        star(end, 665, 9, ramp(8, 0, age));
        for (let i = 0; i < 20; i++) {
            const k = age - 4 * rand();
            const vx = -21 + rand() * 31, vy = -8 - rand() * 12, size = .9 + rand() * 2.4;
            const life = 18 + 36 * rand();
            if (k < 0 || k >= life) continue;
            const f = k / life, a = (1 - f) ** .63;
            const point = dt => {
                const m = 25 * (1 - Math.exp(-max(0, k - dt) / 25));
                return [end + m * vx, 664 + m * vy + .065 * (k - dt) ** 2];
            };
            const head = point(0), trail = [point(2.6), point(1.4), head];
            if (head[1] > 674) continue;
            line(trail, rgb(251, 79, 4, a * .35), 2.2 * size * a);
            line(trail, rgb(255, 251 - 139 * f, 181, a), 1.1 * size * a);
            glow(...head, 5 * size, 5 * size, "#ff5d08", a * .62);
        }
    }
}


// Build the fish on an arc-length spine. Its fins and forked tail trail the
// head along the same path, with a travelling lateral beat from the gills.
function pathOfFish(u) {
    return [1557 - 750 * (.15 * u + .85 * u ** 1.21), 242 - 633 * u + 818 * u * u];
}
function fishSpine(t) {
    const u = clamp((t - 145) / 65);
    const samples = [pathOfFish(u)];
    let available = 0;
    for (let k = 1; k <= 160 && available < 540; k++) {
        const p = pathOfFish(max(0, u - k / 160)), [x, y] = samples.at(-1);
        const length = hypot(p[0] - x, p[1] - y);
        if (!length) break;
        const offset = 1 - (available % 1);
        for (let d = offset; d <= length; d++) {
            samples.push([mix(x, p[0], d / length), mix(y, p[1], d / length)]);
        }
        available += length;
    }
    const base = i => samples[min(samples.length - 1, max(0, Math.round(i)))];
    const point = (s, h = 0) => {
        const [x, y] = base(s), [x0, y0] = base(s - 10), [x1, y1] = base(s + 10);
        const offset = h + ramp(32, 330, s) * 24 * sin(.026 * s - t * .23);
        const m = offset / max(1, hypot(x1 - x0, y1 - y0));
        return [x + (y0 - y1) * m, y + (x1 - x0) * m];
    };
    return { point, available };
}

function koi(t, r) {
    const light = pulse(t, 125, 139, 144, 163);
    glow(1692, 498, 107, 93, "#ff7b09", light * .71);
    star(1669, 491, 10, pulse(t, 131, 141, 144, 155));
    glow(1555, 232, 148, 104, "#ff8015", .87 * pulse(t, 133, 149, 171, 192));
    if (t <= 145 || t >= 210) return;
    const { point, available } = fishSpine(t);
    const strength = pulse(t, 145, 151, 194, 210);
    const [x, y] = point(0);
    glow(x, y, 205, 161, "#ff5507", strength * .48);
    glow(...r.body(345, 94), 134, 120, "#ff8b21", .28 * pulse(t, 181, 194, 197, 213));
    const trail = (a, b, fn) => {
        const points = [];
        for (let s = a; s <= min(available, b); s += 2) points.push(point(s, fn(s)));
        return points;
    };
    const ribbon = (near, far, fn, span, fill, edge) => {
        if (near + 3 > available) return;
        const upper = trail(near, far, s => fn(s) - span(s));
        const lower = trail(near, far, s => fn(s) + span(s));
        ctx.beginPath();
        for (const p of upper.concat(lower.reverse())) ctx.lineTo(...p);
        ctx.closePath();
        ctx.fillStyle = fill;
        ctx.fill();
        line(upper, edge, 1.7);
        line(lower, edge, 1.25);
    };
    ctx.save();
    ctx.globalAlpha = strength;
    ctx.beginPath();
    ctx.rect(0, 0, width, 238);
    ctx.rect(0, 238, 1420, 400);
    ctx.clip();

    // Filaments separate near the tip instead of ending in a solid fan.
    for (const [start, end, lift, w] of [[172, 411, -39, 22], [160, 497, 35, 22],
        [65, 174, -62, 15], [68, 147, 54, 12], [113, 193, 31, 8]]) {
        const f = s => (s - start) / (end - start);
        const mid = s => lift * (start > 150
            ? sin(f(s) * 2.8) ** 1.4 + .46 * sin(f(s) * 9 + t * .22) * f(s)
            : sin(f(s) * 2.42 + .21 + .16 * sin(t * .35)));
        const span = s => w * (sin(PI * f(s)) ** .84 + .04)
            * (.83 + .28 * sin(f(s) * 11 - .25 * t) + .08 * cos(f(s) * 17 + .38 * t));
        const gradient = grade(ctx.createLinearGradient(...point(start), ...point(end)),
            "#fffa90", "#ff9d11ed", "#fe360996", "#ff400300");
        for (let s = start; s < min(end, available); s += 25) {
            glow(...point(s, mid(s)), 58, 48, "#ff5508", strength * .27);
        }
        ribbon(start, end, mid, span, gradient, "#ffbe45bd");
        for (let k = -2; k <= 2; k++) {
            const filaments = trail(start, end - (k + 2) * 12,
                s => mid(s) + k * span(s) * .53 + 6 * cos(.063 * s - t * .34 + k)
                    + k * 7 * f(s) ** 1.4);
            if (filaments.length > 2) line(filaments, k ? "#ffdc527b" : "#fff5aaed", k ? 1.4 : 3);
        }
    }
    // A rounded head, deep chest and tapering tail stock, all in spine space.
    const breadth = s => 47 * sqrt(max(0, 1 - ((s - 72) / (s < 72 ? 72 : 148)) ** 2))
        * (s < 72 ? 1 : 1 - .0044 * (s - 72));
    const pigment = grade(ctx.createLinearGradient(x, y, ...point(220)),
        "#ffe579", "#ff9f0b", "#d33104", "#ff6002", "#ffc025");
    glow(...point(97), 185, 122, "#ff5b0a", .55);
    ribbon(0, 220, () => 0, breadth, pigment, "#fff59a");
    for (let side of [-1, 1]) {
        const edge = trail(2, 208, s => side * .98 * breadth(s));
        line(edge, "#ffb03260", 8);
        line(edge, "#fff6b7", 2.25);
    }
    for (let i = 4; i >= 0; i--) {
        const s = 66 + i * 22;
        for (let j = -2; j <= 2; j++) {
            const start = s + (Math.abs(j) % 2) * 11;
            if (start + 21 > available) continue;
            const pts = [];
            for (let k = 0; k <= 14; k++) {
                const theta = PI * k / 14;
                const d = start + 16 * sin(theta);
                pts.push(point(d, (.372 * j + .198 * cos(theta)) * breadth(d)));
            }
            line(pts, "#b34815a0", 4.6);
            line(pts, "#ffe38b", 1.85);
        }
    }
    if (available > 42) {
        const [ex, ey] = point(34, -1);
        glow(ex - 5, ey + 10, 69, 55, "#ff8b19", .72);
        disc(ex, ey, 11, 11, "#fff3b4");
        disc(ex, ey, 8.8, 8.8, "#602407");
        disc(ex - 3, ey - 3, 3.1, 3.1, "#fffffb");
        line(trail(2, 21, s => 10 + 6 * sin(s / 8) + .22 * s), "#ac4716", 2.7);
    }
    if (available > 74) {
        const gill = [];
        for (let k = -16; k <= 16; k++) gill.push(point(43 + 22 * cos(k / 12), k * 2.47));
        line(gill, "#f88d09", 5);
        line(gill, "#fffdaf", 2);
    }
    ctx.restore();
    const rand = random(87943);
    for (let i = 0; i < 118; i++) {
        const birth = 146 + 54 * rand(), life = 8 + rand() * 17;
        const f = (t - birth) / life;
        const [px, py] = pathOfFish((birth - 145) / 65);
        const dx = 236 * rand() - 124, dy = 208 * rand() - 122;
        if (f < 0 || f > 1) continue;
        const size = (2.2 + 2.3 * sin(i)) * sin(f * PI) + 1.3;
        const cx = px + dx * f, cy = py + dy * f + 33 * f * f;
        glow(cx, cy, size * 5, size * 4, "#ff5d0d", (1 - f ** 2) * strength);
        disc(cx, cy, size, size * .69, rgb(255, 232, 134, (1 - f ** 2) * strength), i);
    }
}


// A single luminous scale falls from the koi into the empty scoop. After
// contact, the flash and its last reflection travel with the steel.
function fallingScale(t, r) {
    const birth = 198, impact = 222;
    if (t < birth) return;
    const [x0, y0] = fishSpine(birth).point(90, 31);
    const [x1, y1] = rig(impact).shovel(1290, 874);
    const point = k => {
        const u = clamp((k - birth) / (impact - birth));
        return [mix(x0, x1, u) - 30 * sin(PI * u), mix(y0, y1, u * u)];
    };
    if (t < impact) {
        const [x, y] = point(t);
        const f = ramp(birth, birth + 5, t);
        glow(x, y, 86, 83, "#ff7409", .8 * f);
        for (let k = 0; k < 13; k++) {
            const [u, v] = point(t - k * .23);
            disc(u, v, 7 - k * .45, 8, rgb(255, 145, 15, f * (13 - k) / 20));
        }
        local(x, y, -11 * t, f, () => {
            const outline = [[0, -18], [11, 0], [0, 18], [-11, 0], [0, -18]];
            line(outline, "#ffc72d", 4);
            ctx.fillStyle = "#ffffcb";
            ctx.fill();
        });
    } else {
        const [x, y] = r.shovel(1290, 874), a = t - impact;
        glow(x, y, 168, 100, "#ff790b", ramp(17, 0, a));
        star(x, y, 14, ramp(10, 0, a));
        for (let j = 0; j < 8; j++) {
            const bx = x + 6 * a * sin(13 * j), by = y - a * (4 + 6 * cos(j)) + .22 * a * a;
            if (by < y) {
                glow(bx, by, 17, 17, "#ff6205", ramp(17, 1, a));
                disc(bx, by, 3, 4, rgb(255, 239, 111, ramp(17, 2, a)));
            }
        }
    }
}

function checkMotion() {
    const distance = (a, b) => hypot(a[0] - b[0], a[1] - b[1]);
    const heading = (a, b) => Math.atan2(b[1] - a[1], b[0] - a[0]);
    for (let t = 0; t < count; t++) {
        const r = rig(t), previous = rig(t - 1);
        const [x, y] = r.body(416, 679);
        const clearance = (r.y - y) * cos(deg * r.tilt) + (x - r.x) * sin(deg * r.tilt) + 18;
        assert(clearance > 99, "The shaft crosses the lit lens at " + t);
        assert(r.body(348, 9)[1] > 25 && r.shovel(42, 917)[0] > 30, "Clipped pose " + t);
        assert(Math.abs(distance(r.rear.grip, r.front.grip) - 413.4) < .001);
        for (const side of ["rear", "front"]) {
            const { shoulder, elbow, wrist, grip, angle } = r[side];
            assert(elbow[1] >= shoulder[1], side + " elbow lifts above shoulder at " + t);
            // Project the cuff onto the handle's normal, even as the scoop tips.
            const offset = (wrist[1] - grip[1]) * cos(r.tilt * deg)
                - (wrist[0] - grip[0]) * sin(r.tilt * deg);
            assert(offset < -35, side + " wrist crossed the shaft at " + t);
            const bend = heading(elbow, wrist) - heading(wrist, grip);
            assert(Math.cos(bend) > cos(20 * deg), side + " wrist kinks at " + t);
            assert(Math.abs(angle - previous[side].angle) < 5, side + " glove snaps at " + t);
        }
        // The fingertips must project over the actual shaft, including at
        // the shallowest angle on the return stroke.
        const pressure = gripPressure(t);
        const dx = 5 * pressure, dy = -7 * pressure;
        const hand = r.front;
        const point = pivot(...hand.grip, hand.angle, hand.scale, ...frontCenter);
        for (const [u, v] of [[1143, 682], [1015 + dx, 569 + dy], [1240 + dx, 743 + dy]]) {
            const [px, py] = point(u, v);
            const normal = (py - hand.grip[1]) * cos(r.tilt * deg)
                - (px - hand.grip[0]) * sin(r.tilt * deg);
            assert(Math.abs(normal) < 21, "Detached fingertip at " + t);
        }
        const camera = gripCamera(t);
        assert(camera.x >= 400 && camera.y < height - 225, "Close-up outside stage at " + t);
        for (const s of stones) {
            if (t >= 50 && t <= s[5]) {
                assert(distance(cargo(s, t, r).slice(1, 3), r.shovel(s[1], s[2])) < .001);
            }
            if (t === s[7]) {
                const [, x, y] = cargo(s, t, r);
                assert(x > 1230 && x < 1507 && y === 672, "Missed furnace at " + t);
            }
        }
    }
    const canvas = createCanvas(256, 144);
    render(0, canvas);
    const first = Buffer.from(canvas.data());
    render(count, canvas);
    assert(first.equals(canvas.data()), "Loop seam differs at desktop scale");
}

// Both hands travel together through the close shot. Retain a little more
// room on the blade side and keep the camera level as the handle pitches.
function gripCamera(t) {
    const { front, rear } = rig(t);
    const center = i => mix(rear.grip[i], front.grip[i], .54);
    return { x: max(400, center(0)), y: center(1) - 54, zoom: 2 };
}

function handDetails(dir) {
    const chart = createCanvas(3200, 1800), sheet = chart.getContext("2d");
    sheet.fillStyle = "#101522";
    sheet.fillRect(0, 0, 3200, 1800);
    const label = (text, x, y, size, color, font = "Microsoft YaHei") => {
        sheet.font = 'bold ' + size + 'px "' + font + '"';
        sheet.fillStyle = color;
        sheet.fillText(text, x, y);
    };
    const panel = (tick, x, y, w, h, camera) => {
        const cell = createCanvas(w, h);
        render(tick, cell, camera);
        sheet.drawImage(cell, x, y);
        sheet.strokeStyle = "#765942";
        sheet.lineWidth = 2;
        sheet.strokeRect(x + 1, y + 1, w - 2, h - 2);
    };
    const cream = "#ffe3b7", gold = "#ffad54";
    label("一铲鱼火", 72, 150, 115, cream);
    label("双手握铲", 2660, 145, 74, cream);
    label("eFishient", 587, 146, 69, gold, "Georgia");
    sheet.fillStyle = "#886542";
    sheet.fillRect(80, 193, 3040, 2);
    panel(50, 80, 239, 1916, 1360, { x: 619, y: 657, zoom: 2.31 });
    label("F050", 80, 1709, 53, gold, "Consolas");
    label("俯身铲矿，前手托、后手压。", 261, 1711, 61, cream);
    const detail = (t, side, y, note) => {
        const { grip: [x, v] } = rig(t)[side];
        panel(t, 2036, y, 1084, 600, { x, y: v - 34, zoom: 2.76 });
        label("F" + String(t).padStart(3, "0"), 2036, y + 710, 53, gold, "Consolas");
        label(note, 2212, y + 712, 52, cream);
    };
    detail(83, "rear", 239, "后手扣紧柄尾，带起铲斗。");
    detail(110, "front", 999, "拇指斜压，四指从下方托住。");
    fs.writeFileSync(path.join(dir, "walklight-ore-shovel-grip-details.jpg"),
        chart.toBuffer("image/jpeg", 96));
}

async function film(dir, ffmpeg, close) {
    const canvas = close ? createCanvas(1600, 900) : createCanvas(width, height);
    const rate = close ? fps / 3 : fps;
    const filename = close ? "walklight-ore-shovel-grip.mp4" : "ore-shovel.mp4";
    const child = spawn(ffmpeg, ["-y", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "rgba",
        "-s", canvas.width + "x" + canvas.height, "-r", String(rate), "-i", "-", "-an", "-c:v", "libx264",
        "-crf", "15", "-pix_fmt", "yuv420p", "-movflags", "+faststart",
        path.join(dir, filename)], { stdio: ["pipe", "inherit", "inherit"] });
    const done = once(child, "close");
    const [first, end] = close ? [30, 142] : [0, count];
    for (let t = first; t < end; t++) {
        render(t, canvas, close ? gripCamera(t) : undefined);
        if (!child.stdin.write(Buffer.from(canvas.data()))) await once(child.stdin, "drain");
        if (t % fps === 0) console.log("F" + t);
    }
    child.stdin.end();
    const [code] = await done;
    assert.equal(code, 0, "Video encoding failed");
}

function storyboard(dir) {
    const chart = createCanvas(3840, 2160);
    const sheet = chart.getContext("2d");
    const still = createCanvas(1184, 666);
    const gold = "#ffad54", cream = "#ffe3b7";
    sheet.fillStyle = "#101522";
    sheet.fillRect(0, 0, 3840, 2160);
    const label = (text, font, color, x, y, align = "left") => {
        sheet.font = font;
        sheet.textAlign = align;
        sheet.fillStyle = color;
        sheet.fillText(text, x, y);
    };
    const rule = (x, y, length, color) => {
        sheet.fillStyle = color;
        sheet.fillRect(x, y, length, 2);
    };
    label("一铲鱼火", 'bold 148px "Microsoft YaHei"', cream, 91, 182);
    label("eFishient", 'italic bold 74px Georgia', gold, 743, 172);
    label("走走灯   /   动作分镜", 'bold 54px "Microsoft YaHei"', cream, 3738, 119, "right");
    label("04.00 s    /    60 fps    /    240 frames", "42px Consolas", gold, 3738, 184, "right");
    rule(96, 250, 3648, "#886542");
    const beats = [
        [50,  "贴地铲矿", "弯下前膝，让铲刃贴着地面滑进矿堆。"],
        [83,  "托柄起铲", "前手四指托紧，拇指斜扣，后手压柄。"],
        [115, "刹铲落矿", "铲子停在炉口，四块矿石先后滚进炭床。"],
        [142, "鱼徽点睛", "炉火蹿高，黄铜鱼徽的眼睛跟着亮了一下。"],
        [185, "炉火跃鲤", "一尾火鲤跃出烟囱，尾鳍拖出两缕金焰。"],
        [222, "金鳞回铲", "火鲤散去，最后一片鳞落在空铲上。"],
    ];
    beats.forEach(([t, name, note], i) => {
        const x = 96 + (i % 3) * 1232, y = 298 + Math.floor(i / 3) * 928;
        render(t, still);
        sheet.drawImage(still, x, y);
        sheet.lineWidth = 2;
        sheet.strokeStyle = "#524641";
        sheet.strokeRect(x + 1, y + 1, still.width - 2, still.height - 2);
        label(name, 'bold 62px "Microsoft YaHei"', cream, x + 2, y + 752);
        const mark = "F" + String(t).padStart(3, "0") + "   /   " + (t / fps).toFixed(2) + " s";
        label(mark, "bold 44px Consolas", gold, x + still.width - 3, y + 747, "right");
        label(note, '44px "Microsoft YaHei"', "#d2c9bd", x + 2, y + 830);
    });
    fs.writeFileSync(path.join(dir, "walklight-ore-shovel-keys.jpg"), chart.toBuffer("image/jpeg", 96));
}

start().catch(error => { console.error(error); process.exitCode = 1; });
