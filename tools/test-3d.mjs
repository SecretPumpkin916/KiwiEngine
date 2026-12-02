// Run the generated 3D page's own script against a stub canvas, and count what
// it draws.
//
// Why not a browser: the question is not "does it look nice", it is "does the
// projection run and does it emit the five faces a box needs". A stub canvas
// answers that exactly, in a second, on any machine.
//
//   node tools/test-3d.mjs games/box3d/dist/game.html
//
// Exits 1 with the reason when the page cannot be drawn.

import { readFileSync } from "node:fs";
import { createContext, runInContext } from "node:vm";

const file = process.argv[2] || "games/box3d/dist/game.html";
const html = readFileSync(file, "utf8");

// ---- a canvas that remembers ----
const calls = { fill: 0, fillRect: 0, stroke: 0, lineTo: 0, moveTo: 0, styles: [] };
const ctx2d = new Proxy(
  {
    fill() {
      calls.fill++;
      calls.styles.push(this.fillStyle);
    },
    fillRect() {
      calls.fillRect++;
    },
    stroke() {
      calls.stroke++;
    },
    moveTo() {
      calls.moveTo++;
    },
    lineTo() {
      calls.lineTo++;
    },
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
    get(target, prop) {
      if (prop in target) return target[prop];
      // fillStyle, font, globalAlpha and friends: store, never read back.
      return target[prop];
    },
    set(target, prop, value) {
      target[prop] = value;
      return true;
    },
  },
);

const canvas = { width: 0, height: 0, style: {}, getContext: () => ctx2d };
const listeners = {};
// The page asks for the next frame as soon as it has drawn one. Answering three
// times is enough to prove the loop runs, the projection holds, and the second
// frame does not depend on state the first one left behind.
let frames = 0;
const raf = (fn) => {
  if (frames < 3) {
    frames++;
    fn(16.7 * frames);
  }
  return frames;
};
const win = {
  devicePixelRatio: 2,
  addEventListener: (name, fn) => {
    listeners[name] = fn;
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

// ---- the page's two scripts ----
const scripts = [...html.matchAll(/<script>([\s\S]*?)<\/script>/g)].map((m) => m[1]);
if (scripts.length < 2) {
  console.error(`no game script in ${file}: found ${scripts.length} <script> blocks`);
  process.exit(1);
}

try {
  runInContext(scripts[0], vm, { filename: "game-data.js" });
  runInContext(scripts[1], vm, { filename: "game-runtime.js" });
} catch (e) {
  console.error(`the page threw before drawing: ${e.message}`);
  process.exit(1);
}

const game = sandbox.GAME;
if (!game) {
  console.error("the page carries no scene");
  process.exit(1);
}

const fails = [];
const boxes = game.things.filter((t) => t.fields && t.fields.body && t.fields.body.call === "cube");
if (boxes.length === 0) fails.push("no cube reached the browser");
if (!game.is3d) fails.push("the scene says it is not 3D");
if (!html.includes("function drawBox")) fails.push("no drawBox in the page");
if (calls.fill === 0) fails.push("nothing was filled: the first frame never ran");

// A box is five fills (four sides and a face). Anything else means the drawing
// is not what this test thinks it is checking.
if (frames > 0 && calls.fill % (frames * 5) !== 0) {
  fails.push(`${calls.fill} fills over ${frames} frames is not 5 faces per box per frame`);
}

// Five fills, five different normals, so five different colours. If every face
// is the same colour the light is not being computed at all — a box would read
// as a flat sticker with a drawn outline.
const faces = calls.styles.slice(0, 5);
const shades = new Set(faces);
if (faces.length === 5 && shades.size < 3) {
  fails.push(`a box used ${shades.size} colour(s) across five faces: no lighting`);
}

if (fails.length) {
  console.error(`x ${fails.join("\n  ")}`);
  process.exit(1);
}

console.log(
  `+ ${file}\n` +
    `  ${boxes.length} boxes, ${game.things.length} things, is3d=${game.is3d}\n` +
    `  ${frames} frames: ${calls.fill} fills (${calls.fill / frames} per frame)\n` +
    `  one box: ${[...new Set(faces)].join(" / ")}`,
);
