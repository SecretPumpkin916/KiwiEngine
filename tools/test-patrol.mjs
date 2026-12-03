// Put something in the level that walks by itself, and listen.
//
// This is the one test in the suite that is about the *other* side of the
// engine: everything else checks that the player's own sounds are right, and
// this checks that a thing nobody is driving can be located by ear. So it asks
// three questions — does it walk, does it turn round when the world stops it,
// and can its footsteps be heard (and placed) from where the player stands.
//
//   node tools/test-patrol.mjs games/box3d/dist/game.html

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

// A mixer that remembers where each voice was put.
const voices = [];
const param = (value = 0) => ({
  value,
  setValueAtTime(v) { this.value = v; },
  exponentialRampToValueAtTime() {},
  linearRampToValueAtTime() {},
});
class FakeAudio {
  constructor() { this.currentTime = 0; this.sampleRate = 8000; this.state = "running"; }
  resume() {}
  createOscillator() {
    const o = { type: "", frequency: param(), connect() {}, start() {}, stop() {} };
    voices.push({ osc: o, pan: null, gain: null });
    return o;
  }
  createGain() {
    const g = { gain: param(1), connect() {} };
    if (voices.length) voices[voices.length - 1].gain = g;
    return g;
  }
  createBiquadFilter() { return { type: "", frequency: param(20000), connect() {} }; }
  createStereoPanner() {
    const p = { pan: param(0), connect() {} };
    if (voices.length) voices[voices.length - 1].pan = p;
    return p;
  }
  createConvolver() { return { buffer: null, connect() {} }; }
  createBuffer(ch, len) {
    const data = Array.from({ length: ch }, () => new Float32Array(len));
    return { getChannelData: (i) => data[i] };
  }
  get destination() { return {}; }
}

let next = null;
const raf = (fn) => { next = fn; return 1; };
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
const walker = win.kiwi.ents().find((e) => e.name === "Walker");
if (!walker) {
  console.error("x the level has nothing that walks by itself");
  process.exit(1);
}
const startX = walker.x;
const startSteps = win.kiwi.steps("Walker");

let furthest = startX;
let cameBack = startX;
// A turn is a *reversal*: it went out to some x and then came back from it by
// more than a body length. Tracking the minimum after the maximum is what makes
// this a fact about the walker rather than about the passage of time.
let turned = false;
for (let i = 0; i < 260; i++) {
  const fn = next;
  next = null;
  if (!fn) break;
  fn(16.7 * (i + 1));
  if (walker.x > furthest) {
    furthest = walker.x;
    cameBack = walker.x;
  } else if (walker.x < cameBack) {
    cameBack = walker.x;
    if (furthest - cameBack > 40) turned = true;
  }
}

const steps = win.kiwi.steps("Walker") - startSteps;
if (!(furthest > startX + 60)) {
  fails.push(`the walker did not walk: ${startX.toFixed(0)} -> ${furthest.toFixed(0)}`);
}
if (!turned) {
  fails.push(`the walker never turned round: furthest ${furthest.toFixed(0)}, back to ${cameBack.toFixed(0)}`);
}
// Its own footsteps, not the player's: the player is asleep in this test.
if (!(steps >= 2)) {
  fails.push(`a walker of ${steps} steps is a walker nobody can hear`);
}

// And they are *placed*: the walker is off to one side of the player, so its
// steps must not arrive dead centre. This is the payoff of the whole stereo
// path — a sound you can point at without seeing it.
const panned = voices.filter((v) => v.pan && Math.abs(v.pan.pan.value) > 0.15).length;
if (!(panned >= 2)) {
  fails.push(`${panned} voice(s) were placed off-centre: a walker sounds like it is inside your head`);
}

if (fails.length) {
  console.error(`x ${fails.join("\n  ")}`);
  process.exit(1);
}
console.log(
  `+ ${file}\n` +
    `  walked ${(furthest - startX).toFixed(0)} px, turned and came back ` +
    `${(furthest - cameBack).toFixed(0)} px, ${steps} steps of its own, ` +
    `${panned} placed off-centre`,
);
