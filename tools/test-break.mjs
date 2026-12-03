// Run the generated page and ask the world whether the glass is still there.
//
// A screenshot cannot tell "the crate is standing on a pane" from "the crate
// went through it": both are a crate near the floor. This asserts the two facts
// separately — the pane stopped existing, and the crate that broke it kept
// falling — so a break rule that removes the wrong box cannot pass.
//
//   node tools/test-break.mjs games/box3d/dist/game.html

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

const TOTAL = 240;
let frames = 0;
const raf = (fn) => {
  if (frames < TOTAL) {
    frames++;
    fn(16.7 * frames);
  }
  return frames;
};

// A mixer that only exists so `hear` has somewhere to put its voice.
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
runInContext(html.match(/<script>([\s\S]*?)<\/script>/g).map((s) => s.replace(/<\/?script>/g, "")).join("\n"), ctx);

const fails = [];
const ents = win.kiwi.ents();
const pane = ents.find((e) => e.name === "Pane");
const crate = ents.find((e) => e.name === "Crate" && Math.abs(e.x - 720) < 40);
if (!pane) fails.push("the scene has no Pane to break");
if (!crate) fails.push("the scene has no crate over the pane");

if (pane && pane.alive) {
  fails.push(`the pane survived a crate landing on it (y ${pane.y.toFixed(1)})`);
}
if (crate && crate.y < 380) {
  fails.push(`the crate stopped in mid-air at y ${crate.y.toFixed(1)}: it landed on a pane that should be gone`);
}

if (fails.length) {
  console.error(`x ${fails.join("\n  ")}`);
  process.exit(1);
}
console.log(
  `+ ${file}\n` +
    `  the pane is gone; the crate went through it to y=${crate.y.toFixed(1)} after ${frames} frames`,
);
