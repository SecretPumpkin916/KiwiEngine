// A hinge is a pivot with two stops, not a weld and not a rope.
// Put the gate past each stop and ask the generated page to enforce it:
// the radius must remain 100 px and the relative yaw must return to +/-35 deg.
//   node tools/test-hinge.mjs games/box3d/dist/game.html
import { readFileSync } from "node:fs";
import { createContext, runInContext } from "node:vm";

const file = process.argv[2] || "games/box3d/dist/game.html";
const html = readFileSync(file, "utf8");
const ctx2d = new Proxy({
  fill() {}, fillRect() {}, stroke() {}, moveTo() {}, lineTo() {}, save() {},
  restore() {}, translate() {}, rotate() {}, scale() {}, beginPath() {},
  closePath() {}, arcTo() {}, fillText() {},
}, { get: (t, p) => t[p], set: (t, p, v) => ((t[p] = v), true) });
const canvas = { width: 0, height: 0, style: {}, getContext: () => ctx2d };
let queue = [];
const param = (value = 0) => ({ value, setValueAtTime(v) { this.value = v; },
  exponentialRampToValueAtTime() {}, linearRampToValueAtTime() {} });
class FakeAudio {
  constructor() { this.currentTime = 0; this.sampleRate = 8000; this.state = "running"; }
  resume() {}
  createOscillator() { return { type: "", frequency: param(), connect() {}, start() {}, stop() {} }; }
  createGain() { return { gain: param(1), connect() {} }; }
  createBiquadFilter() { return { type: "", frequency: param(), connect() {} }; }
  createStereoPanner() { return { pan: param(), connect() {} }; }
  createConvolver() { return { buffer: null, connect() {} }; }
  createBuffer(ch, len) {
    const data = Array.from({ length: ch }, () => new Float32Array(len));
    return { getChannelData: (i) => data[i] };
  }
  get destination() { return {}; }
}
const win = {
  devicePixelRatio: 1, AudioContext: FakeAudio, addEventListener() {},
  requestAnimationFrame(fn) { queue.push(fn); return queue.length; },
  innerWidth: 960, innerHeight: 540, performance: { now: () => 0 },
  localStorage: { getItem: () => null, setItem() {} }, location: { hash: "" },
};
win.window = win;
win.document = { getElementById: () => canvas, createElement: () => canvas,
  addEventListener() {}, body: { appendChild() {} }, querySelector: () => null };
const ctx = createContext(win);
runInContext(html.match(/<script>([\s\S]*?)<\/script>/g)
  .map((s) => s.replace(/<\/?script>/g, "")).join("\n"), ctx);

let now = 0;
function advance(frames) {
  for (let i = 0; i < frames; i++) {
    now += 1000 / 60;
    const pending = queue;
    queue = [];
    for (const fn of pending) fn(now);
  }
}
const wrap = (x) => {
  x %= 2 * Math.PI;
  if (x > Math.PI) x -= 2 * Math.PI;
  if (x < -Math.PI) x += 2 * Math.PI;
  return x;
};
const fails = [];
const gate = win.kiwi.ents().find((e) => e.name === "Gate" && e.alive);
const post = win.kiwi.ents().find((e) => e.name === "Post" && e.alive && (e.z || 0) < -550);
if (!gate || !post) fails.push("the scene has no post and gate");
else {
  const limit = 35 * Math.PI / 180;
  const check = (want, label) => {
    advance(90);
    const dist = Math.hypot(gate.x + gate.w / 2 - post.x - post.w / 2, (gate.z || 0) - (post.z || 0));
    const turn = wrap((gate.angle || 0) - (post.angle || 0));
    if (Math.abs(dist - 100) > 1) fails.push(`${label}: radius ${dist.toFixed(2)}, expected 100`);
    if (Math.abs(turn - want) > 0.02) fails.push(`${label}: yaw ${turn.toFixed(3)}, expected ${want.toFixed(3)}`);
  };
  // Capture the built pose before seeding an impossible angle.
  advance(2);
  gate.angle = 1.2;
  check(limit, "upper stop");
  gate.angle = -1.2;
  check(-limit, "lower stop");
  gate.angle = 0.3;
  check(0.3, "inside the range");
  console.log(`+ ${file}\n  gate held 100 px at both +/-35 deg stops and still turned inside the range`);
}
if (fails.length) {
  console.error(`x ${fails.join("\n  ")}`);
  process.exit(1);
}
