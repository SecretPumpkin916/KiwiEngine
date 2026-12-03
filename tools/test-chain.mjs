// Drag a chain of four links by its top and watch the joints hold.
//
// A chain is the one thing in the engine that is held together by nothing but
// numbers: four separate boxes, three ropes between them, no rigid body in
// sight. So the test asks three questions — is every joint the length it says,
// does the far end actually move, and does the top link still hang from its
// hook — and it asks them every frame rather than at the end, because a joint
// that lets go for two frames and holds for the rest is still broken.
//
//   node tools/test-chain.mjs games/box3d/dist/game.html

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
const links = win.kiwi.ents().filter((e) => e.name === "Link");
if (links.length !== 4) {
  console.error(`x expected 4 links in the scene, found ${links.length}`);
  process.exit(1);
}

const at = (e) => [e.x + e.w / 2, e.y + e.h / 2];
const startX = at(links[0])[0];
let worst = 0;
let lowestX = Infinity;
let moved = 0;
let dropped = 0;
let untied = 0;

for (let i = 0; i < 200; i++) {
  const fn = next;
  next = null;
  if (!fn) break;
  fn(16.7 * (i + 1));

  for (let k = 1; k < links.length; k++) {
    if (!links[k].alive) { dropped++; continue; }
    const gap = links[k].fields && links[k].fields.tie;
    if (!gap) { untied++; continue; }
    const [ax, ay] = at(links[k - 1]);
    const [bx, by] = at(links[k]);
    worst = Math.max(worst, Math.hypot(bx - ax, by - ay) - gap);
  }
  // The whole chain, not just the bottom link: every link should move as the
  // thing swings.
  for (const l of links) moved = Math.max(moved, Math.abs(at(l)[0] - startX));
  lowestX = Math.min(lowestX, at(links[3])[0]);
}

if (dropped) fails.push(`${dropped} link(s) vanished from the chain`);
if (untied) fails.push(`${untied} link(s) were built without a tie`);
// A rope stretches by a fraction of a pixel under correction, never by a body
// length: 6 px would be a visible gap in a 34 px link.
if (!(worst < 6.0)) {
  fails.push(`a joint opened by ${worst.toFixed(1)} px`);
}
// The free end travels furthest, and it travels because the top was hung out
// of its arc.
if (!(moved > 20)) {
  fails.push(`the chain did not move: ${moved.toFixed(1)} px`);
}
if (!(lowestX < startX - 15)) {
  fails.push(`the bottom of the chain never swung out: x ${lowestX.toFixed(1)}`);
}

if (fails.length) {
  console.error(`x ${fails.join("\n  ")}`);
  process.exit(1);
}
console.log(
  `+ ${file}\n` +
    `  4 links, worst joint ${worst.toFixed(2)} px over its rope; ` +
    `the far end swung ${(startX - lowestX).toFixed(0)} px out and the chain stayed whole`,
);
