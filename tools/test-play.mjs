// Does depth do anything? Run the generated page, hold W, and check that the
// picture changes — the player moves in z and the camera follows.
//
//   node tools/test-play.mjs games/box3d/dist/game.html

import { readFileSync } from "node:fs";
import { createContext, runInContext } from "node:vm";

const file = process.argv[2] || "games/box3d/dist/game.html";
const html = readFileSync(file, "utf8");
const noop = () => {};
let moves = [];
const ctx2d = new Proxy(
  {
    moveTo(x, y) {
      moves.push([x, y]);
    },
    fill: noop,
    fillRect: noop,
    stroke: noop,
    lineTo: noop,
    save: noop,
    restore: noop,
    translate: noop,
    rotate: noop,
    scale: noop,
    beginPath: noop,
    closePath: noop,
    arcTo: noop,
    fillText: noop,
  },
  { get: (t, p) => t[p], set: (t, p, v) => ((t[p] = v), true) },
);
const canvas = { width: 0, height: 0, style: {}, getContext: () => ctx2d };
const listeners = {};
let next = null;
const raf = (fn) => {
  next = fn;
  return 0;
};
const sandbox = {
  document: { getElementById: () => canvas, addEventListener: noop },
  window: {
    devicePixelRatio: 1,
    addEventListener: (n, fn) => (listeners[n] = fn),
    requestAnimationFrame: raf,
  },
  requestAnimationFrame: raf,
  console,
  Math,
  Object,
  Array,
  String,
  Number,
  JSON,
  parseInt,
  parseFloat,
  isNaN,
  Date,
};
sandbox.globalThis = sandbox;
const vm = createContext(sandbox);
const scripts = [...html.matchAll(/<script>([\s\S]*?)<\/script>/g)].map((m) => m[1]);
runInContext(scripts[0], vm);
runInContext(scripts[1], vm);

let tick = 0;
const frames = (n) => {
  for (let i = 0; i < n; i++) {
    const fn = next;
    next = null;
    fn(16.7 * ++tick);
  }
};

const snapshot = () => {
  moves = [];
  frames(1);
  return moves.map(([x, y]) => `${x.toFixed(2)},${y.toFixed(2)}`).join("|");
};

const coords = () => {
  moves = [];
  frames(1);
  return moves.map(([x, y]) => [x, y]);
};
const drift = (a, b) => {
  let sum = 0;
  for (let i = 0; i < Math.min(a.length, b.length); i++) {
    sum += Math.abs(a[i][0] - b[i][0]) + Math.abs(a[i][1] - b[i][1]);
  }
  return sum;
};

frames(120); // let the player land; a falling player would move without any key
const a = coords();
frames(60);
const b = coords();
const idle = drift(a, b);

const down = listeners.keydown;
const up = listeners.keyup;
if (!down || !up) {
  console.error("x the page registered no key listeners");
  process.exit(1);
}
down({ code: "KeyW", preventDefault: noop });
frames(60);
up({ code: "KeyW", preventDefault: noop });
const c = coords();
const walking = drift(b, c);

if (a.length === 0) {
  console.error("x the page never drew anything");
  process.exit(1);
}
if (walking <= idle * 2 || walking < 1) {
  console.error(`x W is decoration: idle drift ${idle.toFixed(2)}, walking drift ${walking.toFixed(2)}`);
  process.exit(1);
}
console.log(
  `+ ${file}: idle ${idle.toFixed(2)} px of drift, W ${walking.toFixed(2)} px — depth is playable`,
);
