// Let the punchbag go and watch what it does.
//
// A rope is not a rod, and a screenshot cannot tell the two apart: both show a
// box near a hook. What separates them is the *arc* — a hung box is pulled in
// when the rope is over-taut, falls through the bottom of its own swing, and
// carries on out the other side, and the rope never stretches. So the test
// watches four numbers over two seconds and asks for all four.
//
//   node tools/test-swing.mjs games/box3d/dist/game.html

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

// Run the page one frame at a time, so the swing can be measured as it happens.
const TOTAL = 150;
let frames = 0;
let next = null;
const raf = (fn) => { next = fn; return 1; };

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
  localStorage: { getItem: () => null, setItem() {} },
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
const bag = win.kiwi.ents().find((e) => e.name === "Bag");
if (!bag) {
  console.error("x the scene has no Bag to hang");
  process.exit(1);
}
if (!bag.hook) {
  console.error("x the bag was built without a hook: `hangs:` never reached the solver");
  process.exit(1);
}
const hook = bag.hook.slice();
const rope = bag.rope;
const startX = bag.x + bag.w / 2;
const startY = bag.y + bag.h / 2;

let stretch = 0;
let under = false;      // did it pass under the hook, where the arc bottoms out
let furthest = Infinity; // smallest x: the far side of the swing
let backOut = -Infinity; // largest x after going out there
let lowest = -Infinity;  // largest y on screen: the bottom of the arc

for (let i = 0; i < TOTAL; i++) {
  const fn = next;
  next = null;
  if (!fn) break;
  fn(16.7 * (i + 1));
  frames++;
  const cx = bag.x + bag.w / 2;
  const cy = bag.y + bag.h / 2;
  const d = Math.hypot(cx - hook[0], cy - hook[1]);
  stretch = Math.max(stretch, d - rope);
  lowest = Math.max(lowest, cy);
  // Under the hook: the lowest point of the arc, which is the one place a
  // swinging rope passes through and a stretched (rod-like) one cannot.
  if (Math.abs(cx - hook[0]) < 8 && cy > hook[1] + rope - 3) under = true;
  furthest = Math.min(furthest, cx);
  if (furthest < hook[0] - 20) backOut = Math.max(backOut, cx);
}

if (!(stretch < 1.0)) {
  fails.push(`the rope stretched by ${stretch.toFixed(1)} px: this is a rod, not a rope`);
}
if (!under) {
  fails.push(`the bag never passed under its hook: it did not swing, it hung`);
}
// Out to the other side, which is the half of the arc it never started on...
if (!(furthest < hook[0] - 20)) {
  fails.push(
    `the bag never crossed its hook: furthest x ${furthest.toFixed(1)} vs hook ${hook[0].toFixed(1)}`,
  );
}
// ...and back, because a pendulum comes back rather than staying out there.
if (!(backOut > hook[0] + 10)) {
  fails.push(`the bag did not swing back: it got to x ${backOut.toFixed(1)}`);
}
// A rope, not a balloon: it stays where it was hung.
if (!(lowest < 420)) {
  fails.push(`the bag fell to the floor at y ${lowest.toFixed(1)}`);
}

if (fails.length) {
  console.error(`x ${fails.join("\n  ")}`);
  process.exit(1);
}
console.log(
  `+ ${file}\n` +
    `  rope ${rope} px, stretched ${stretch.toFixed(2)}; ` +
    `swung from x ${startX.toFixed(0)} to ${furthest.toFixed(0)} ` +
    `and back to ${backOut.toFixed(0)} in ${frames} frames`,
);
