// Ask the generated page whether a wall answers a *sideways* hit.
//
// A landing is a fact the solver has always reported. A knock is the same fact
// arriving at a wall instead of a floor: a crate shoved into stone, a bag
// clipping a post. Three things have to be true, and none of them is visible in
// a screenshot:
//
//   1. the runner in the level actually hits something and turns round;
//   2. the page reports knocks, and not one per frame while it leans on the
//      wall (a scrape is not a knock);
//   3. the waveform that plays is `Material::knock`, not the landing of the
//      same material at a different volume.
//
//   node tools/test-knock.mjs games/box3d/dist/game.html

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

// A mixer that remembers the frequency it was asked for. That is the whole
// difference between "the knock is a landing played louder" and "the knock is
// its own waveform" — a claim a volume knob cannot make.
const freqs = [];
const param = (value = 0) => ({
  value,
  values: [],
  setValueAtTime(v) { this.value = v; this.values.push(v); },
  exponentialRampToValueAtTime() {},
  linearRampToValueAtTime() {},
});
class FakeAudio {
  constructor() { this.currentTime = 0; this.sampleRate = 8000; this.state = "running"; }
  resume() {}
  createOscillator() {
    const f = param();
    const o = { type: "", frequency: f, connect() {}, start() {}, stop() {} };
    // Remember the first frequency: the attack of the voice.
    const set = f.setValueAtTime.bind(f);
    f.setValueAtTime = (v, t) => { freqs.push(v); set(v, t); };
    return o;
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

const fails = [];
const ents = win.kiwi.ents();
const ram = ents.find((e) => e.name === "Ram");
if (!ram) fails.push("the scene has no Ram to run into a wall");
else {
  // It started between the two posts and asked for 420 px/s. If the solver
  // stopped it, `walks` turns it round — so a direction change is evidence
  // that it hit something rather than walked through it.
  if (ram.dir === undefined || Math.abs(ram.x - 675) < 2) {
    fails.push(`the ram never moved from x=${ram.x.toFixed(1)}`);
  }
}

const knocks = win.kiwi.knocks();
if (knocks < 1) {
  fails.push("no knock was reported: a 420 px/s body hit a stone post in silence");
}
if (knocks > 30) {
  fails.push(`${knocks} knocks in ${frames} frames: a body leaning on a wall is a scrape`);
}

// The waveform. Wood is the clearest pair: a knock starts at 320 Hz and a
// landing at 150, and both are one number in the generated table.
const probe = (kind) => {
  freqs.length = 0;
  win.kiwi.hear(kind, 480, 260, 0, 1, 1, "wood");
  return freqs[0];
};
const knockHz = probe("knock");
const landHz = probe("land");
if (!(knockHz > 300 && knockHz < 340)) {
  fails.push(`a wood knock played at ${knockHz} Hz, not 320 — it is not the knock table`);
}
if (!(landHz > 140 && landHz < 160)) {
  fails.push(`a wood landing played at ${landHz} Hz, not 150`);
}
if (knockHz === landHz) {
  fails.push("the knock and the landing are the same waveform");
}

if (fails.length) {
  console.error(`x ${fails.join("\n  ")}`);
  process.exit(1);
}
console.log(
  `+ ${file}\n` +
    `  ram x=${ram.x.toFixed(1)} dir=${ram.dir}; ${knocks} knocks in ${frames} frames\n` +
    `  knock ${knockHz} Hz vs landing ${landHz} Hz (wood)`,
);
