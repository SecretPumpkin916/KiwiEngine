// Ask the generated page whether two welded boards are one rigid piece.
//
// A rod holds two centres 60 px apart and nothing else: the trailing board
// folds behind the leading one and the pair end up facing different ways. A
// weld also holds the direction between them and their relative yaw. Three
// numbers, checked against the page's own state after five seconds of the
// leading board spinning on a rope:
//
//   1. the centres are still 60 px apart;
//   2. the second board is still where it was in the first board's frame;
//   3. the two still face the same way, while the first has in fact turned.
//
//   node tools/test-weld.mjs games/box3d/dist/game.html

import { readFileSync } from "node:fs";
import { createContext, runInContext } from "node:vm";

const file = process.argv[2] || "games/box3d/dist/game.html";
const html = readFileSync(file, "utf8");

const ctx2d = new Proxy(
  {
    fill() {}, fillRect() {}, stroke() {}, moveTo() {}, lineTo() {},
    save() {}, restore() {}, translate() {}, rotate() {}, scale() {},
    beginPath() {}, closePath() {}, arcTo() {}, fillText() {},
  },
  { get: (t, p) => t[p], set: (t, p, v) => ((t[p] = v), true) },
);
const canvas = { width: 0, height: 0, style: {}, getContext: () => ctx2d };

const TOTAL = 300;
let frames = 0;
const raf = (fn) => {
  if (frames < TOTAL) {
    frames++;
    fn(16.7 * frames);
  }
  return frames;
};

const param = (value = 0) => ({
  value,
  setValueAtTime(v) { this.value = v; },
  exponentialRampToValueAtTime() {},
  linearRampToValueAtTime() {},
});
class FakeAudio {
  constructor() { this.currentTime = 0; this.sampleRate = 8000; this.state = "running"; }
  resume() {}
  createOscillator() { return { type: "", frequency: param(), connect() {}, start() {}, stop() {} }; }
  createGain() { return { gain: param(1), connect() {} }; }
  createBiquadFilter() { return { type: "", frequency: param(20000), connect() {} }; }
  createStereoPanner() { return { pan: param(0), connect() {} }; }
  createConvolver() { return { buffer: null, connect() {} }; }
  createBuffer(ch, len) {
    const data = Array.from({ length: ch }, () => new Float32Array(len));
    return { getChannelData: (i) => data[i] };
  }
  get destination() { return {}; }
}

const win = {
  devicePixelRatio: 1,
  AudioContext: FakeAudio,
  addEventListener: () => {},
  requestAnimationFrame: raf,
  innerWidth: 960,
  innerHeight: 540,
  performance: { now: () => 0 },
  localStorage: { getItem: () => null, setItem: () => {} },
  location: { hash: "" },
};
win.window = win;
win.document = {
  getElementById: () => canvas,
  createElement: () => canvas,
  addEventListener: () => {},
  body: { appendChild: () => {} },
  querySelector: () => null,
};

const ctx = createContext(win);
runInContext(
  html.match(/<script>([\s\S]*?)<\/script>/g).map((s) => s.replace(/<\/?script>/g, "")).join("\n"),
  ctx,
);

const wrap = (x) => {
  x %= 2 * Math.PI;
  if (x > Math.PI) x -= 2 * Math.PI;
  if (x < -Math.PI) x += 2 * Math.PI;
  return x;
};

const fails = [];
const beams = win.kiwi.ents().filter((e) => e.name === "Beam" && e.alive);
if (beams.length < 2) fails.push(`the scene has ${beams.length} welded boards, expected 2`);
else {
  const [a, b] = beams;
  const acx = a.x + a.w / 2, acz = a.z || 0;
  const bcx = b.x + b.w / 2, bcz = b.z || 0;
  const dist = Math.hypot(bcx - acx, bcz - acz);
  const bearing = wrap(Math.atan2(bcz - acz, bcx - acx) - (a.angle || 0));
  const rel = wrap((b.angle || 0) - (a.angle || 0));

  if (Math.abs(dist - 100) > 1.5) {
    fails.push(`the weld stretched to ${dist.toFixed(2)} px, expected 100`);
  }
  if (Math.abs(bearing) > 0.06) {
    fails.push(`the pair folded: ${bearing.toFixed(3)} rad off its original bearing`);
  }
  if (Math.abs(rel) > 0.02) {
    fails.push(`the boards face different ways: ${rel.toFixed(3)} rad apart`);
  }
  if (Math.abs(a.angle || 0) < 1) {
    fails.push(`the leading board never turned: angle ${(a.angle || 0).toFixed(2)}`);
  }
  if (Math.abs(b.x - 260) < 2) {
    fails.push(`the trailing board never moved from x=260: it is not being carried`);
  }
  console.log(
    `+ ${file}\n` +
      `  ${frames} frames: ${dist.toFixed(2)} px apart, ${bearing.toFixed(3)} rad bearing, ` +
      `${rel.toFixed(3)} rad yaw difference\n` +
      `  leading board turned ${(a.angle || 0).toFixed(2)} rad; trailing board at x=${b.x.toFixed(1)} angle=${(b.angle || 0).toFixed(2)}`,
  );
}
if (fails.length) {
  console.error(`x ${fails.join("\n  ")}`);
  process.exit(1);
}
