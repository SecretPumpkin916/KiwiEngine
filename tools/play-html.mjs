// Run a generated game.html without a browser, and report what happened.
//
// Usage: node tools/play-html.mjs games/first-game/dist/game.html [seconds]
//
// This is the check that keeps the HTML backend honest. "It compiles" is not the
// same as "the player lands on the floor", and the only way to know is to press
// the key and look at where things end up.

import fs from 'node:fs';
import vm from 'node:vm';

const file = process.argv[2];
const seconds = Number(process.argv[3] || 3);

const html = fs.readFileSync(file, 'utf8');
const scripts = [...html.matchAll(/<script>([\s\S]*?)<\/script>/g)].map((m) => m[1]);
if (scripts.length < 2) {
  console.error('x no scripts found in', file);
  process.exit(1);
}

const drawn = [];
const translations = [];
const ctx = {
  fillStyle: '',
  font: '',
  textBaseline: '',
  globalAlpha: 1,
  scale() {},
  fillRect() {},
  save() {},
  restore() {},
  translate(x, y) {
    translations.push([x, y]);
  },
  rotate() {},
  beginPath() {},
  moveTo() {},
  arcTo() {},
  closePath() {},
  fill() {},
  fillText(text) {
    drawn.push(String(text));
  },
};

const listeners = {};
const raf = [];
const canvas = { width: 0, height: 0, style: {}, getContext: () => ctx };

const sandbox = {
  console,
  Math,
  Number,
  String,
  Object,
  Array,
  JSON,
  document: { getElementById: () => canvas },
  window: {
    devicePixelRatio: 1,
    addEventListener: (name, fn) => {
      (listeners[name] ||= []).push(fn);
    },
  },
  requestAnimationFrame: (fn) => {
    raf.push(fn);
    return raf.length;
  },
};
sandbox.globalThis = sandbox;
vm.createContext(sandbox);

for (const src of scripts) {
  vm.runInContext(src, sandbox, { filename: file });
}

function key(code, down) {
  const name = down ? 'keydown' : 'keyup';
  for (const fn of listeners[name] || []) {
    fn({ code, preventDefault() {} });
  }
}

// A fixed 60Hz clock, so the result is the same on every machine.
const DT = 1000 / 60;
let now = 0;
function tick(count) {
  for (let i = 0; i < count; i++) {
    now += DT;
    const due = raf.splice(0, raf.length);
    for (const fn of due) fn(now);
  }
}

tick(1); // first frame: dt is 0, just starts the clock

// The score is drawn as a string every frame; the last drawing is the current one.
function score() {
  const n = Number(drawn[drawn.length - 1]);
  return Number.isFinite(n) ? n : 0;
}

const before = score();

// Walk right, wait for the fall to end, then jump. Pressing space at 0.5s does
// nothing, and should do nothing: the player is still 300px above the floor
// and `on_ground` is false. A test that presses too early passes for the wrong
// reason, which is how "the jump works" survives a broken jump.
key('ArrowRight', true);
tick(80);
// Where the player sits on the floor, measured over the last frame only: the
// smallest y in the whole history would be the spawn point 300px up, and the
// jump would look like it lifted nothing.
const mark = translations.length;
const rest = minY(mark - 8);
key('Space', true);
tick(2);
key('Space', false);
tick(Math.round(seconds * 60));

const after = score();
key('ArrowRight', false);
tick(4);

const apex = minY(mark);
const lift = rest - apex;

const last = translations.slice(-4).map(([x, y]) => `(${x.toFixed(0)},${y.toFixed(0)})`);
console.log(`thing centres (last frame): ${last.join(' ')}`);
console.log(`ran ${(seconds + 0.5).toFixed(1)}s of frames`);
console.log(`score ${before} -> ${after}`);
console.log(`jump: ${lift.toFixed(0)}px up from the floor`);

let ok = true;
if (after <= before) {
  console.error('x no score change: either the walk or `eat` is broken');
  ok = false;
} else {
  console.log('+ the player walked into a coin and ate it');
}
// Space is pressed at 0.5s on purpose: the jump lives inside a timeline span,
// so a jump that fires only before the span, or never, shows up right here.
if (lift < 40) {
  console.error('x the player never left the floor: the graph, or the span that plays it, is dead');
  ok = false;
} else {
  console.log('+ space lifted the player off the floor');
}
process.exit(ok ? 0 : 1);

function minY(from) {
  let m = Infinity;
  for (let i = from; i < translations.length; i++) m = Math.min(m, translations[i][1]);
  return m;
}
