// Run the generated 3D page for a few seconds and ask the *world* what
// happened: did the crates land, and does one rest on another?
//
// A screenshot shows a shape that looks like a stack. This asserts the number,
// so a solver change that lets a crate sink halfway in cannot pass by looking
// convincing.
//
//   node tools/test-stack.mjs games/box3d/dist/game.html

import { readFileSync } from "node:fs";
import { createContext, runInContext } from "node:vm";

const file = process.argv[2] || "games/box3d/dist/game.html";
const html = readFileSync(file, "utf8");

const ctx2d = new Proxy(
  {
    fill() {},
    fillRect() {},
    stroke() {},
    moveTo() {},
    lineTo() {},
    save() {},
    restore() {},
    translate() {},
    rotate() {},
    scale() {},
    beginPath() {},
    closePath() {},
    arcTo() {},
    fillText() {},
  },
  {
    get: (t, p) => t[p],
    set: (t, p, v) => {
      t[p] = v;
      return true;
    },
  },
);
const canvas = { width: 0, height: 0, style: {}, getContext: () => ctx2d };
const listeners = {};

// Enough frames for every crate to fall, settle and stop.
const TOTAL = 240;
let frames = 0;
const raf = (fn) => {
  if (frames < TOTAL) {
    frames++;
    fn(16.7 * frames);
  }
  return frames;
};

const win = {
  devicePixelRatio: 2,
  addEventListener: (n, f) => {
    listeners[n] = f;
  },
  requestAnimationFrame: raf,
};
const doc = {
  getElementById: () => canvas,
  querySelector: () => null,
  createElement: () => canvas,
  addEventListener: () => {},
};
const sandbox = {
  document: doc,
  window: win,
  requestAnimationFrame: raf,
  devicePixelRatio: 2,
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
try {
  runInContext(scripts[0], vm, { filename: "game-data.js" });
  runInContext(scripts[1], vm, { filename: "game-runtime.js" });
} catch (e) {
  console.error(`x the page threw: ${e.message}`);
  process.exit(1);
}

if (!win.kiwi) {
  console.error("x the page exports no world to inspect");
  process.exit(1);
}

const ents = win.kiwi.ents();
const crates = ents.filter((e) => e.part === "Crate");
const hero = ents.find((e) => e.player);
const fails = [];

if (crates.length < 3) fails.push(`only ${crates.length} crates in the world`);

// Every crate should have landed: nothing is still falling at 4 seconds.
for (const c of crates) {
  if (!c.on_ground) fails.push(`${c.name} is still falling at y=${c.y.toFixed(1)}`);
}

// Two crates share x and z; one must sit exactly on the other.
const stacked = crates
  .slice()
  .sort((a, b) => b.y - a.y) // y grows downward, so the bottom crate first
  .filter((c, i, all) => all.some((o) => o !== c && Math.abs(o.x - c.x) < 1 && Math.abs(o.z - c.z) < 1));

if (stacked.length >= 2) {
  const [low, high] = [stacked[0], stacked[1]];
  const gap = low.y - (high.y + high.h);
  if (Math.abs(gap) > 1.5) {
    fails.push(`the stack has a ${gap.toFixed(2)} px gap: ${high.y} on ${low.y} (h=${low.h})`);
  }
} else {
  fails.push("no two crates ended up on the same column");
}

// The spinning solid box must land and stay put. A bad OBB solver does not
// fail loudly; it launches the box across the level.
const props = ents.filter((e) => e.part === "Prop");
for (const p of props) {
  if (!p.on_ground) fails.push(`${p.name} is still falling`);
  if (Math.abs(p.x) > 600) fails.push(`${p.name} was launched to x=${p.x.toFixed(1)}`);
}

// The player must be standing on something, not sunk into it.
if (!hero) fails.push("no player");
else if (!hero.on_ground) fails.push(`the player is falling at y=${hero.y.toFixed(1)}`);

if (fails.length) {
  console.error(`x ${fails.join("\n  ")}`);
  process.exit(1);
}

const [low, high] = stacked;
console.log(
  `+ ${file}\n` +
    `  ${crates.length} crates, all resting; ${high.name} sits on ${low.name} with a ` +
    `${(low.y - (high.y + high.h)).toFixed(2)} px gap\n` +
    `  player on_ground at y=${hero.y.toFixed(1)} after ${frames} frames` +
    (props.length ? `\n  spinning box rests at x=${props[0].x.toFixed(1)}, angle ${props[0].angle.toFixed(2)}` : ""),
);
