// Walk, and ask whether the floor answered.
//
// A footstep is the one sound in the engine with no event behind it: nothing
// lands, nothing is pressed. It is a distance walked, on a surface, heard from
// wherever the ear is. So the test is two numbers — steps taken while moving,
// and steps taken while standing still — plus the note the floor answered with.
//
//   node tools/test-walk.mjs games/box3d/dist/game.html

import { readFileSync } from "node:fs";
import { createContext, runInContext } from "node:vm";

const file = process.argv[2] || "games/box3d/dist/game.html";
const html = readFileSync(file, "utf8");

const noop = () => {};
const ctx2d = new Proxy(
  {
    fill() {}, fillRect() {}, stroke() {}, moveTo() {}, lineTo() {},
    save() {}, restore() {}, translate() {}, rotate() {}, scale() {},
    beginPath() {}, closePath() {}, arcTo() {}, fillText() {},
  },
  { get: (t, p) => t[p], set: (t, p, v) => ((t[p] = v), true) },
);
const canvas = { width: 0, height: 0, style: {}, getContext: () => ctx2d };

// A mixer that remembers which note each voice started on.
const notes = [];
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
    notes.push(o);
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

const listeners = {};
let next = null;
const raf = (fn) => { next = fn; return 1; };
const win = {
  devicePixelRatio: 1,
  AudioContext: FakeAudio,
  addEventListener: (n, fn) => (listeners[n] = fn),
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
  addEventListener: noop,
  body: { appendChild: noop },
  querySelector: () => null,
};

const ctx = createContext(win);
for (const s of html.matchAll(/<script>([\s\S]*?)<\/script>/g)) {
  runInContext(s[1], ctx);
}

let tick = 0;
const frames = (n) => {
  for (let i = 0; i < n; i++) {
    const fn = next;
    next = null;
    if (!fn) return;
    fn(16.7 * ++tick);
  }
};

frames(90); // land first: a falling player is not walking

const before = win.kiwi.steps("Player");
const down = listeners.keydown;
const up = listeners.keyup;
if (!down || !up) {
  console.error("x the page registered no key listeners");
  process.exit(1);
}

// Walk right for a second and a half.
notes.length = 0;
down({ code: "KeyD", preventDefault: noop });
frames(90);
up({ code: "KeyD", preventDefault: noop });
const walked = win.kiwi.steps("Player") - before;

// Then stand still for as long again.
const afterWalk = win.kiwi.steps("Player");
frames(90);
const idle = win.kiwi.steps("Player") - afterWalk;

const fails = [];
if (!(walked >= 2)) {
  fails.push(`walking took ${walked} step(s): the floor said nothing`);
}
if (idle !== 0) {
  fails.push(`standing still took ${idle} step(s): a footstep is not a timer`);
}
// The floor of this level is wood, so the footstep should be a wood footstep
// (210 Hz, and 220.5 on the other foot), not a stone knock or a glass tick.
const woodSteps = notes.filter((o) => o.frequency.value > 200 && o.frequency.value < 226).length;
if (!(woodSteps >= 2)) {
  fails.push(`no wood footsteps were played (${woodSteps} voices at 210 Hz)`);
}

if (fails.length) {
  console.error(`x ${fails.join("\n  ")}`);
  process.exit(1);
}
console.log(
  `+ ${file}\n  ${walked} steps walking, ${idle} standing still, ${woodSteps} on wood`,
);
