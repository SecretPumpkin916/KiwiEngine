// Exercise the editor's canvas code without a browser.
//
// Usage: node tools/test-editor.mjs
//
// Why this exists: the two canvas views rewrite text, and text surgery is where
// an editor actually breaks — a stale line number, a regex that eats the wrong
// digit, a drag that writes the same value sixty times a second. A browser would
// test that too, but only by hand, only sometimes.
//
// So the DOM is stubbed, the script is the real one out of design/editor.html,
// and the graph/timeline data comes from `kiwi structure` — the same call the
// canvas makes. If the parser changes shape, this test notices before the canvas
// silently draws nothing.

import fs from 'node:fs';
import vm from 'node:vm';
import { execFileSync } from 'node:child_process';

const root = new URL('..', import.meta.url).pathname;
const html = fs.readFileSync(root + 'design/editor.html', 'utf8');
const scripts = [...html.matchAll(/<script>([\s\S]*?)<\/script>/g)].map((m) => m[1]);
if (!scripts.length) {
  console.error('x no <script> in design/editor.html');
  process.exit(1);
}
const script = scripts[scripts.length - 1];

function structure(path) {
  const bin = root + 'target/debug/kiwi';
  const args = ['structure', path];
  const out = fs.existsSync(bin)
    ? execFileSync(bin, args, { cwd: root, encoding: 'utf8' })
    : execFileSync('cargo', ['run', '-q', '-p', 'kiwi-cli', '--', ...args], {
        cwd: root,
        encoding: 'utf8'
      });
  return JSON.parse(out);
}

const warpPath = 'games/first-game/scripts/jump.kiwiwarp';
const starPath = 'games/first-game/scripts/level1.kiwistar';
const warp = structure(warpPath);
const star = structure(starPath);
const warpSrc = fs.readFileSync(root + warpPath, 'utf8');
const starSrc = fs.readFileSync(root + starPath, 'utf8');

// ---------------------------------------------------------------- the stub
let ops = 0;
const ctx2d = new Proxy(
  {},
  {
    get: (t, k) =>
      k === 'measureText'
        ? () => ({ width: 40 })
        : k in t
          ? t[k]
          : () => {
              ops++;
            },
    set: (t, k, v) => {
      t[k] = v;
      return true;
    }
  }
);

const els = {};
function el(id) {
  if (els[id]) return els[id];
  els[id] = {
    id,
    hidden: false,
    value: '',
    textContent: '',
    innerHTML: '',
    dataset: {},
    style: {},
    scrollTop: 0,
    scrollLeft: 0,
    classList: { toggle() {}, add() {}, remove() {}, contains: () => false },
    addEventListener() {},
    appendChild() {},
    focus() {},
    setSelectionRange() {},
    clientWidth: 900,
    clientHeight: 620,
    getContext: () => ctx2d,
    getBoundingClientRect: () => ({ left: 0, top: 0, width: 900, height: 620 }),
    querySelectorAll: () => [],
    closest: () => null
  };
  return els[id];
}

const sandbox = {
  console,
  Math,
  Date,
  JSON,
  Number,
  String,
  Object,
  Array,
  RegExp,
  isNaN,
  parseFloat,
  parseInt,
  setTimeout,
  Promise,
  Infinity,
  fetch: () => new Promise(() => {}), // boot() never resolves: no server needed
  document: {
    getElementById: el,
    createElement: () => el('tmp' + Math.random()),
    querySelectorAll: () => [],
    addEventListener() {}
  },
  window: { devicePixelRatio: 1, addEventListener() {}, prompt: () => 'Hop' }
};
sandbox.globalThis = sandbox;
vm.createContext(sandbox);
vm.runInContext(script, sandbox, { filename: 'design/editor.html' });

// Everything a real page would do for us.
sandbox.paintHighlight = () => {};
sandbox.markDirty = () => {};
sandbox.renderTabs = () => {};
// Keep the real drawing functions, then silence them for the edit tests: those
// tests are about text, and a redraw would need a canvas that is not there.
const realDraw = { warp: sandbox.drawWarp, star: sandbox.drawStar };
sandbox.drawWarp = () => {};
sandbox.drawStar = () => {};
sandbox.refreshCanvas = () => {};
sandbox.ensureStructure = (f, then) => then && then();
const logs = [];
sandbox.log = (kind, msg) => logs.push(kind + ': ' + msg);

const file = (path, content, kind, struct) => ({
  path,
  content,
  saved: content,
  dirty: false,
  kind,
  name: path.split('/').pop(),
  struct,
  structFor: content
});

let pass = 0;
let fail = 0;
function ok(name, cond, detail) {
  if (cond) {
    pass++;
    return;
  }
  fail++;
  console.log('x ' + name + (detail == null ? '' : '\n    ' + String(detail).replace(/\n/g, '\n    ')));
}

// ---------------------------------------------------------------- warp
{
  const f = file(warpPath, warpSrc, 'kiwiwarp', warp);
  sandbox.S.open = [f];
  sandbox.S.active = warpPath;
  const g = warp.graphs[0];
  sandbox.warpGraph = () => g;

  const node = g.nodes[0];
  ok('drag writes the position into the line', sandbox.setNodePos(f, node, 300, 140) === true);
  ok('the line carries @ (300, 140)', /@ \(300, 140\)/.test(f.content), f.content);
  ok(
    'nothing else on the line moved',
    f.content.includes('node gate when keys.pressed(Space) && self.on_ground @ (300, 140);'),
    f.content
  );

  const lines = f.content.split('\n').length;
  ok('a link is inserted', sandbox.addLink(f, g, 'lift', 'gate') === true);
  ok('it lands inside the braces', /\n {4}link lift -> gate;\n\}/.test(f.content), f.content);
  ok('the same link twice is refused', sandbox.addLink(f, g, 'lift', 'gate') === false);
  ok('exactly one line was added', f.content.split('\n').length === lines + 1);

  sandbox.addNode(f, g);
  ok('a node is added with a fresh id', /node n1 do \{ \}/.test(f.content), f.content);
  ok('the new node sits inside the graph', /node n1[^\n]*\n\}/.test(f.content), f.content);
}

{
  // Deleting a node must take its links with it, or the file no longer parses
  // into the graph the picture showed.
  const f = file(warpPath, warpSrc, 'kiwiwarp', warp);
  sandbox.S.open = [f];
  sandbox.S.active = warpPath;
  sandbox.S.warpSel = { node: warp.graphs[0].nodes[0] };
  sandbox.deleteWarpSel(f);
  ok('the node line is gone', !/node gate when/.test(f.content), f.content);
  ok('its link is gone too', !/link gate -> lift/.test(f.content), f.content);
  ok('the other node stays', /node lift do/.test(f.content), f.content);
  ok('the graph still closes', /\n\}\n?$/.test(f.content), f.content);
}

// ---------------------------------------------------------------- star
{
  const f = file(starPath, starSrc, 'kiwistar', star);
  sandbox.S.open = [f];
  sandbox.S.active = starPath;
  const t = star.timelines[0];
  const sp = t.spans[0];

  ok('a span can be retimed', sandbox.setSpanTimes(f, sp, 2, 14) === true);
  ok('both numbers are written', /span 2\.00 \.\. 14\.00/.test(f.content), f.content);
  ok('the graph name survived', /warp "Hop"/.test(f.content), f.content);

  sandbox.addSpan(f, t, 4.5, 6);
  ok('a span can be added', /span 4\.50 \.\. 6\.00 \{ warp "Hop"; \}/.test(f.content), f.content);
  ok('it lands inside the timeline', /span 4\.50[^\n]*\n\}/.test(f.content), f.content);
}

{
  // The geometry has to be invertible, or a drag drifts away from the cursor.
  const geo = sandbox.starGeom(900, { length: 12 });
  ok('time 0 is the left padding', geo.X(0) === geo.padL);
  ok('pixels go back to seconds', Math.abs(geo.S(geo.X(6)) - 6) < 1e-9);
  ok('a drag snaps to a quarter second', sandbox.snap(1.37, geo) === 1.25, sandbox.snap(1.37, geo));
  ok('a drag cannot leave the axis', sandbox.snap(99, geo) === 12 && sandbox.snap(-3, geo) === 0);
}

// ---------------------------------------------------------------- drawing
// The drawing code is where a missing helper hides: `fit` and `roundRect` were
// defined in the block that the rewrite replaced, and nothing but a real call
// would have noticed.
{
  sandbox.S.view = 'warp';
  sandbox.S.open = [file(warpPath, warpSrc, 'kiwiwarp', warp)];
  sandbox.S.active = warpPath;
  sandbox.paintBar = () => {};
  let threw = null;
  try {
    realDraw.warp();
  } catch (e) {
    threw = e.message;
  }
  ok('drawWarp runs', threw === null, threw);
  ok('drawWarp drew something', ops > 20, ops + ' canvas calls');

  sandbox.S.view = 'star';
  sandbox.S.open = [file(starPath, starSrc, 'kiwistar', star)];
  sandbox.S.active = starPath;
  threw = null;
  try {
    realDraw.star();
  } catch (e) {
    threw = e.message;
  }
  ok('drawStar runs', threw === null, threw);
  ok('drawStar drew something', ops > 20, ops + ' canvas calls');
}

console.log(`${pass}/${pass + fail} checks passed`);
process.exit(fail ? 1 : 0);
