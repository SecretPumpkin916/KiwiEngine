// Ask the generated page whether a surface can dent, recover and stay dented.
//
// Three facts have to hold, none of which a screenshot can tell you:
//
//   1. the falling box actually dents the cushion's top face, and only that
//      face;
//   2. the elastic part springs back towards a permanent set — the cushion is
//      not just a box that got shorter;
//   3. the hit is played as a dull give, not as the material's hard landing.
//
//   node tools/test-soft.mjs games/box3d/dist/game.html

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

const TOTAL = 220;
let frames = 0;
let peak = 0;
let sample = () => {};
const raf = (fn) => {
  if (frames < TOTAL) {
    frames++;
    // The frames recurse: `sample` before `fn` sees the world after the
    // previous frame, while one after it would only run on the way out.
    sample();
    fn(16.7 * frames);
  }
  return frames;
};

const freqs = [];
const param = (value = 0) => ({
  value,
  setValueAtTime(v) { this.value = v; freqs.push(v); },
  exponentialRampToValueAtTime() {},
  linearRampToValueAtTime() {},
});
class FakeAudio {
  constructor() { this.currentTime = 0; this.sampleRate = 8000; this.state = "running"; }
  resume() {}
  createOscillator() {
    return { type: "", frequency: param(), connect() {}, start() {}, stop() {} };
  }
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
  devicePixelRatio: 1, AudioContext: FakeAudio,
  addEventListener: () => {}, requestAnimationFrame: raf,
  innerWidth: 960, innerHeight: 540,
  performance: { now: () => 0 },
  localStorage: { getItem: () => null, setItem: () => {} },
  location: { hash: "" },
};
win.window = win;
win.document = {
  getElementById: () => canvas, createElement: () => canvas,
  addEventListener: () => {}, body: { appendChild: () => {} },
  querySelector: () => null,
};

sample = () => {
  const d = win.kiwi.dent("Cushion");
  if (d) peak = Math.max(peak, d[1]);
};

const ctx = createContext(win);
runInContext(
  html.match(/<script>([\s\S]*?)<\/script>/g).map((s) => s.replace(/<\/?script>/g, "")).join("\n"),
  ctx,
);

const fails = [];
const dent = win.kiwi.dent("Cushion");
if (!dent) {
  fails.push("the cushion carries no dent state: `soft:` was not read");
} else {
  if (!(dent[1] > 0.02)) {
    fails.push(`the top face dented only ${dent[1].toFixed(4)} of its half extent`);
  }
  if (!(peak > dent[1] + 0.005)) {
    fails.push(`the dent never recovered: peak ${peak.toFixed(4)}, now ${dent[1].toFixed(4)}`);
  }
  if (dent[0] !== 0 || dent[2] !== 0) {
    fails.push(`a landing dented the cushion's sides: ${JSON.stringify(dent)}`);
  }
  if (!(win.kiwi.dent("Dropper") === null)) {
    fails.push("a rigid box was given dent state");
  }
}
const softs = win.kiwi.softs();
if (!(softs >= 1)) {
  fails.push(`no dull landing was played: softs = ${softs}`);
}

const probe = (kind) => {
  freqs.length = 0;
  win.kiwi.hear(kind, 480, 260, 0, 1, 1, "wood");
  return freqs[0];
};
const softHz = probe("soft");
const landHz = probe("land");
if (!(softHz > 90 && softHz < 102)) {
  fails.push(`a give played at ${softHz} Hz, not 96 — it is not the soft table`);
}
if (softHz === landHz) {
  fails.push("the soft give is the landing at a different volume");
}

if (fails.length) {
  console.error(`x ${fails.join("\n  ")}`);
  process.exit(1);
}
console.log(
  `+ ${file}\n` +
    `  cushion dent peaked ${peak.toFixed(4)}, settled at ${dent[1].toFixed(4)}\n` +
    `  ${softs} soft landing(s); give ${softHz} Hz vs wood landing ${landHz} Hz`,
);
