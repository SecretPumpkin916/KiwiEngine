// Measure the browser runtime without a browser.
//
//   node tools/bench-html.mjs games/first-game/dist/game.html [frames]
//
// The point is not an absolute number to brag about; it is a number that moves
// when the generated interpreter gets slower. Run it before and after a change
// to the HTML backend on the same machine.

import { readFileSync } from "node:fs";
import { createContext, runInContext } from "node:vm";
import { performance } from "node:perf_hooks";

const file = process.argv[2];
const frames = Number(process.argv[3] || 600);
if (!file) {
  console.error("usage: node tools/bench-html.mjs <game.html> [frames]");
  process.exit(2);
}

const html = readFileSync(file, "utf8");
const noop = () => {};
const ctx2d = new Proxy(
  {
    fill: noop,
    fillRect: noop,
    stroke: noop,
    moveTo: noop,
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
  { get: (t, p) => (p in t ? t[p] : t[p]), set: (t, p, v) => ((t[p] = v), true) },
);

const canvas = { width: 0, height: 0, style: {}, getContext: () => ctx2d };
let next = null;
const sandbox = {
  document: { getElementById: () => canvas, addEventListener: noop },
  window: {
    devicePixelRatio: 1,
    addEventListener: noop,
    requestAnimationFrame: (fn) => {
      next = fn;
      return 0;
    },
  },
  requestAnimationFrame: (fn) => {
    next = fn;
    return 0;
  },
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
  performance,
};
sandbox.globalThis = sandbox;
const vm = createContext(sandbox);

const scripts = [...html.matchAll(/<script>([\s\S]*?)<\/script>/g)].map((m) => m[1]);
runInContext(scripts[0], vm);
runInContext(scripts[1], vm);

// Warm up: JIT and lazy compilation would otherwise dominate the first frames.
for (let i = 0; i < 60; i++) {
  const fn = next;
  next = null;
  fn(16.7 * (i + 1));
}

const t0 = performance.now();
for (let i = 0; i < frames; i++) {
  const fn = next;
  next = null;
  fn(16.7 * (i + 61));
}
const ms = performance.now() - t0;

console.log(
  `${file}: ${frames} frames in ${ms.toFixed(1)} ms ` +
    `(${(ms / frames).toFixed(3)} ms/frame, ${(frames / (ms / 1000)).toFixed(0)} fps ceiling)`,
);
