// Ask the generated page what it would *hear*, which a screenshot cannot show.
//
// The page exposes `window.kiwi.acoustics(x, y, z)`: the same function `hear`
// uses to decide how much of a sound gets through a wall and how much of its top
// is taken off. This test drives it with a level built by hand, so the three
// claims the acoustics module makes are checked in the target the player
// actually runs:
//
//   1. nothing in the way is untouched;
//   2. a wall between is quieter and duller;
//   3. a crate is not a wall, because the sound goes round it.
//
//   node tools/test-hear.mjs games/box3d/dist/game.html

import { readFileSync } from "node:fs";
import { createContext, runInContext } from "node:vm";

const file = process.argv[2] || "games/box3d/dist/game.html";
const html = readFileSync(file, "utf8");

// ---- a mixer that remembers ----
//
// The page's `hear` builds an oscillator, a gain, a low-pass and a panner. A
// stub that records all four turns "a wall makes a sound dull" from a claim into
// a measurement: the cutoff is a number, and the number has to change.
const voices = [];
let rooms = 0;
const param = (value = 0) => ({
  value,
  setValueAtTime(v) {
    this.value = v;
  },
  exponentialRampToValueAtTime() {},
  linearRampToValueAtTime() {},
});
class FakeAudio {
  constructor() {
    this.currentTime = 0;
    this.sampleRate = 8000;
    this.state = "running";
  }
  resume() {}
  createOscillator() {
    const o = {
      type: "",
      frequency: param(),
      connect() {},
      start(at) {
        this.startAt = at;
      },
      stop() {},
    };
    this.pending = o;
    return o;
  }
  createGain() {
    return { gain: param(1), connect() {} };
  }
  createBiquadFilter() {
    const f = { type: "", frequency: param(20000), connect() {} };
    // A voice has two filters now: the path's, and the tail's. They are recorded
    // separately so "a wall muffles the sound" and "a room colours the tail"
    // stay two different measurements.
    let v = voices.find((v) => v.osc === this.pending);
    if (!v) {
      v = { osc: this.pending };
      voices.push(v);
    }
    if (!v.filter) v.filter = f;
    else v.tail = f;
    return f;
  }
  createStereoPanner() {
    const p = { pan: param(0), connect() {} };
    if (voices.length) voices[voices.length - 1].panner = p;
    return p;
  }
  createConvolver() {
    rooms++;
    return { buffer: null, connect() {} };
  }
  createBuffer(ch, len) {
    const data = Array.from({ length: ch }, () => new Float32Array(len));
    return { getChannelData: (i) => data[i] };
  }
  get destination() {
    return {};
  }
}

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
    set: (t, p, v) => ((t[p] = v), true),
  },
);

const canvas = { width: 0, height: 0, style: {}, getContext: () => ctx2d };
// Two frames is enough: the scene builds and the rules run once. The cap is
// load-bearing — an honest `requestAnimationFrame` calls back, and an uncapped
// one recurses until the stack goes.
let frames = 0;
const raf = (fn) => {
  if (frames < 2) {
    frames++;
    fn(16.7 * frames);
  }
  return frames;
};
const win = {
  devicePixelRatio: 1,
  AudioContext: FakeAudio,
  addEventListener: () => {},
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
  devicePixelRatio: 1,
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
if (scripts.length < 2) {
  console.error(`no game script in ${file}: found ${scripts.length} <script> blocks`);
  process.exit(1);
}

try {
  runInContext(scripts[0], vm, { filename: "game-data.js" });
  runInContext(scripts[1], vm, { filename: "game-runtime.js" });
} catch (e) {
  console.error(`the page threw before it could be heard: ${e.message}`);
  process.exit(1);
}

const kiwi = sandbox.window.kiwi;
if (!kiwi || typeof kiwi.acoustics !== "function") {
  console.error("the page does not expose window.kiwi.acoustics: nothing to test");
  process.exit(1);
}

const { w: W, h: H } = kiwi.units();
const ents = kiwi.ents();
const fails = [];

// The page's own level is in the way of a hand-built test, so clear it and put
// back exactly one box at a time.
for (const e of ents) e.alive = false;

// The ear is wherever the page put it: the centre of the screen.
const hear = (x, y, z) => kiwi.acoustics(x, y, z);

// A point 300 px to the right of the ear and 40 px below, so a wall across the
// middle of the screen is genuinely between the two.
const sx = W / 2 + 300;
const sy = H / 2 - 40;

function box(x, y, z, w, h, d) {
  ents.push({ alive: true, still: true, x, y, z, w, h, d });
  return ents[ents.length - 1];
}

const near = (a, b, eps = 1e-6) => Math.abs(a - b) < eps;

// 1. Nothing in the way.
let air = hear(sx, sy, 0);
if (!near(air.through, 1) || !near(air.dull, 0)) {
  fails.push(`an empty room muffled the sound: ${JSON.stringify(air)}`);
}

// 2. A wall between: 40 px thick, 300 px tall, and wide in depth.
const wall = box(W / 2 + 150, H / 2 - 40 - 150, 0, 40, 300, 300);
const blocked = hear(sx, sy, 0);
if (!(blocked.through < 0.9)) {
  fails.push(`a wall did not quieten: through = ${blocked.through.toFixed(3)}`);
}
if (!(blocked.dull > 0.05)) {
  fails.push(`a wall did not dull: dull = ${blocked.dull.toFixed(3)}`);
}
if (!(blocked.through > 0)) {
  fails.push("a wall silenced the sound completely, which no wall does");
}

// 3. Thicker stone is worse than a door.
wall.w = 200;
const thick = hear(sx, sy, 0);
if (!(thick.through < blocked.through) || !(thick.dull > blocked.dull)) {
  fails.push(
    `a 200 px wall was not worse than a 40 px one: ` +
      `${thick.through.toFixed(3)}/${thick.dull.toFixed(3)} vs ` +
      `${blocked.through.toFixed(3)}/${blocked.dull.toFixed(3)}`,
  );
}

// 4. A crate is not a wall: same place, 40 px of wood instead of 300.
wall.w = 40;
wall.h = 40;
wall.d = 40;
wall.y = sy - 20;
const crate = hear(sx, sy, 0);
if (!(crate.through > thick.through + 0.1)) {
  fails.push(
    `a crate blocked as much as a wall: ${crate.through.toFixed(3)} vs ${thick.through.toFixed(3)}`,
  );
}

// 5. And the geometry is not a count: the same wall moved out of the line
//    leaves the sound alone.
wall.x = W / 2 + 150;
wall.y = H / 2 + 400;
const aside = hear(sx, sy, 0);
if (!near(aside.through, 1)) {
  fails.push(`a wall beside the line muffled the sound: ${aside.through.toFixed(3)}`);
}

// 6. And the page actually plays it that way: a sound on the other side of a
//    wall comes out of a low-pass set low, and one in the open does not.
const voicesHeard = (x, y) => {
  voices.length = 0;
  kiwi.hear("land", x, y, 0, 1, 1);
  return voices[0];
};

wall.x = W / 2 + 150;
wall.y = H / 2 - 40 - 150;
wall.w = 40;
wall.h = 300;
wall.d = 300;
const blockedVoice = voicesHeard(sx, sy);
const openVoice = voicesHeard(W / 2 + 5, H / 2 - 5);

if (!blockedVoice) {
  fails.push("the page played nothing: hear() built no voice");
} else {
  const dullCutoff = blockedVoice.filter.frequency.value;
  const openCutoff = openVoice.filter.frequency.value;
  if (!(dullCutoff < openCutoff * 0.5)) {
    fails.push(
      `a wall did not dull the sound: cutoff ${dullCutoff.toFixed(0)} vs ${openCutoff.toFixed(0)}`,
    );
  }
  // A sound on the right is louder in the right ear.
  const pan = blockedVoice.panner && blockedVoice.panner.pan.value;
  if (pan === undefined || !(pan > 0)) {
    fails.push(`a sound on the right was not panned right: pan = ${pan}`);
  }
}

// 6b. And a wall of stone is not a wall of wood: same box, different material,
//     more of the sound stopped.
wall.x = W / 2 + 150;
wall.y = H / 2 - 40 - 150;
wall.w = 40;
wall.h = 300;
wall.d = 300;
wall.fields = {};
const wood = hear(sx, sy, 0);
wall.fields = { stone: true };
const stone = hear(sx, sy, 0);
wall.fields = { glass: true };
const glass = hear(sx, sy, 0);
if (!(stone.through < wood.through)) {
  fails.push(`stone passed more than wood: ${stone.through} vs ${wood.through}`);
}
if (!(glass.through > wood.through)) {
  fails.push(`glass passed less than wood: ${glass.through} vs ${wood.through}`);
}
if (!(glass.dull < wood.dull)) {
  fails.push(`glass dulled more than wood: ${glass.dull} vs ${wood.dull}`);
}

// 7. And the room is measured, not assumed: a wall 80 px from the ear is a
//    small room, an empty level is the open, and the page bakes three of them.
const beside = box(W / 2 + 80, H / 2 - 150, 0, 40, 300, 300);
const nearRoom = kiwi.enclosure(W / 2, H / 2, 0);
if (!(Math.abs(nearRoom - 80) < 1)) {
  fails.push(`the nearest wall is not 80 px away: enclosure = ${nearRoom}`);
}
for (const e of ents) e.alive = false;
const openRoom = kiwi.enclosure(W / 2, H / 2, 0);
if (!(openRoom >= 500)) {
  fails.push(`an empty level was not open: enclosure = ${openRoom}`);
}
if (rooms < 4) {
  fails.push(`the page baked ${rooms} room(s): a closet, a corridor, a room and the open`);
}

// 7b. A landing on stone is not a landing on glass: the page picks a different
//     waveform, not a different volume.
const landAt = (material) => {
  voices.length = 0;
  kiwi.hear("land", W / 2 + 5, H / 2 - 5, 0, 1, 1, material);
  if (!voices[0]) console.error("dbg: no voice for", material);
  else if (!voices[0].osc) console.error("dbg: no osc", Object.keys(voices[0]));
  return voices[0] && voices[0].osc ? voices[0].osc.frequency.value : 0;
};
const fWood = landAt("wood");
const fStone = landAt("stone");
const fGlass = landAt("glass");
const fMetal = landAt("metal");
if (!(fStone < fWood && fWood < fMetal && fMetal < fGlass)) {
  fails.push(
    `landings are not distinct: wood ${fWood}, stone ${fStone}, metal ${fMetal}, glass ${fGlass}`,
  );
}

// 7b-2. A wall giving way is not a landing: glass scatters its top end, and it
//       is a different voice from the tick of something landing on it.
voices.length = 0;
kiwi.hear("crack", W / 2 + 20, H / 2 - 20, 0, 1, 1, "glass");
const fCrack = voices[0] && voices[0].osc ? voices[0].osc.frequency.value : 0;
if (!(fCrack > fGlass * 1.2)) {
  fails.push(`a shatter was not above a tick: ${fCrack} Hz vs ${fGlass} Hz`);
}

// 7c. A wall answers: the page places a second, later voice at the bounce point.
for (const e of ents) e.alive = false;
const reflect = box(W / 2 - 20, H / 2 - 150, 120, 40, 300, 20);
const echo = kiwi.echo(W / 2 + 20, H / 2 - 20, 0);
if (!echo) {
  fails.push("a wall 130 px away produced no reflection");
} else {
  if (!(echo.delay > 0.004 && echo.delay < 0.28)) fails.push(`echo delay ${echo.delay}`);
  if (!(echo.gain > 0.02 && echo.gain < 0.6)) fails.push(`echo gain ${echo.gain}`);
  if (Math.abs(echo.at[2] - 110) > 2) fails.push(`echo bounced at z ${echo.at[2]}, not the near face`);
}

voices.length = 0;
kiwi.hear("land", W / 2 + 20, H / 2 - 20, 0, 1, 1, "wood");
if (voices.length < 2) {
  fails.push(`a landing in front of a wall built ${voices.length} voice(s), expected direct + echo`);
} else {
  const starts = voices.map((v) => (v.osc && v.osc.startAt) || 0).sort((a, b) => a - b);
  if (!(starts[1] > starts[0])) {
    fails.push(`the reflection was not delayed: starts ${starts.join(", ")}`);
  }
}
for (const e of ents) e.alive = false;

// 8. And a corridor is not a cupboard, even though its near wall is 40 px away:
//    walled in across z, open along x.
for (const e of ents) e.alive = false;
// Two side walls 60 px either side in depth, running the width of the level at
// the player's height: a corridor, open along x.
const sideA = box(W / 2 - 400, H / 2 - 150, -60, 1100, 300, 20);
const sideB = box(W / 2 - 400, H / 2 - 150, 60, 1100, 300, 20);
if (kiwi.room(W / 2, H / 2, 0) !== 1) {
  fails.push(`a corridor was read as room ${kiwi.room(W / 2, H / 2, 0)}`);
}
// And it answers from both walls: two first reflections, and — if the budget
// has room left — a third that went off one wall and then the other.
const corridorEchoes = kiwi.echoes(W / 2 + 20, H / 2, 0);
if (corridorEchoes.length < 2) {
  fails.push(`a corridor built ${corridorEchoes.length} reflection(s), expected 2`);
} else {
  const sides = corridorEchoes.slice(0, 2).map((e) => Math.sign(e.at[2]));
  if (sides[0] === sides[1]) {
    fails.push(`both corridor reflections came off the same wall: ${JSON.stringify(sides)}`);
  }
  for (const late of corridorEchoes.slice(2)) {
    // A second bounce is a lap of the corridor: later than the first answer and
    // duller, because it was absorbed twice.
    if (!(late.delay > corridorEchoes[0].delay)) {
      fails.push(`a twice-bounced reflection arrived too early: ${late.delay}`);
    }
    if (!(late.dull > corridorEchoes[0].dull)) {
      fails.push(`a twice-bounced reflection was not duller: ${late.dull} vs ${corridorEchoes[0].dull}`);
    }
  }
}
// Close the ends and it is a cupboard again.
const endA = box(W / 2 - 110, H / 2 - 150, -200, 20, 300, 400);
const endB = box(W / 2 + 110, H / 2 - 150, -200, 20, 300, 400);
if (kiwi.room(W / 2, H / 2, 0) !== 0) {
  fails.push(`a cupboard was read as room ${kiwi.room(W / 2, H / 2, 0)}`);
}
sideA.alive = false;
sideB.alive = false;
endA.alive = false;
endB.alive = false;

// 9. The tail is made of the walls. Same four walls, same places, same size —
//    only the material changes. Glass gives the tail back and keeps its top;
//    stone swallows most of it and returns what is left low. Until this
//    existed, the two rooms baked the same tail.
for (const e of ents) e.alive = false;
const squareRoom = (material) => {
  const walls = [
    box(W / 2 - 205, H / 2 - 150, 0, 10, 300, 300),
    box(W / 2 + 195, H / 2 - 150, 0, 10, 300, 300),
    box(W / 2 - 150, H / 2 - 150, -205, 300, 300, 10),
    box(W / 2 - 150, H / 2 - 150, 195, 300, 300, 10),
  ];
  for (const w of walls) w.fields = material ? { [material]: true } : {};
  return walls;
};
squareRoom("stone");
const stoneTail = kiwi.tail(W / 2, H / 2, 0);
for (const e of ents) e.alive = false;
squareRoom("glass");
const glassTail = kiwi.tail(W / 2, H / 2, 0);
if (!(glassTail.dull < stoneTail.dull)) {
  fails.push(`a stone room was not darker than a glass one: ${glassTail.dull} vs ${stoneTail.dull}`);
}
if (!(glassTail.send > stoneTail.send)) {
  fails.push(`a glass room did not give the tail back: ${glassTail.send} vs ${stoneTail.send}`);
}
// And it reaches the mixer: the tail's own filter is dark in that stone room,
// while the dry path stays open — a room does not muffle the sound, it colours
// what comes back.
const tailCutoff = (material) => {
  for (const e of ents) e.alive = false;
  squareRoom(material);
  voices.length = 0;
  kiwi.hear("land", W / 2 + 20, H / 2 - 20, 0, 1, 1, "wood");
  const v = voices.find((v) => v.tail);
  return v ? v.tail.frequency.value : 0;
};
const stoneCut = tailCutoff("stone");
const glassCut = tailCutoff("glass");
if (!(glassCut > stoneCut * 1.5)) {
  fails.push(`the tail was not coloured by the room: glass ${glassCut} Hz vs stone ${stoneCut} Hz`);
}
// 10. Six surfaces, not four. The same four walls and the same stone floor; the
//     only thing that changes is what the ceiling is made of. A glass ceiling
//     keeps the tail's top, a stone one takes it, and until this existed the two
//     rooms baked the same buffer because the room was measured with four
//     horizontal rays and nothing else.
const roomWith = (ceiling) => {
  for (const e of ents) e.alive = false;
  const walls = squareRoom("wood");
  const floor = box(W / 2 - 200, H / 2 + 60, 0, 400, 20, 400);
  floor.fields = { stone: true };
  const top = box(W / 2 - 200, H / 2 - 180, 0, 400, 20, 400);
  top.fields = { [ceiling]: true };
  return walls;
};
const ceilingCutoff = (ceiling) => {
  roomWith(ceiling);
  voices.length = 0;
  kiwi.hear("land", W / 2 + 20, H / 2 - 20, 0, 1, 1, "wood");
  const v = voices.find((v) => v.tail);
  return v ? v.tail.frequency.value : 0;
};
const glassCeiling = ceilingCutoff("glass");
const stoneCeiling = ceilingCutoff("stone");
if (!(glassCeiling > stoneCeiling * 1.2)) {
  fails.push(
    `the ceiling did not colour the tail: glass ${glassCeiling.toFixed(0)} Hz ` +
      `vs stone ${stoneCeiling.toFixed(0)} Hz`,
  );
}
// And the floor counts too: swap only the floor's material.
const floorCutoff = (material) => {
  for (const e of ents) e.alive = false;
  squareRoom("wood");
  const floor = box(W / 2 - 200, H / 2 + 60, 0, 400, 20, 400);
  floor.fields = { [material]: true };
  voices.length = 0;
  kiwi.hear("land", W / 2 + 20, H / 2 - 20, 0, 1, 1, "wood");
  const v = voices.find((v) => v.tail);
  return v ? v.tail.frequency.value : 0;
};
const glassFloor = floorCutoff("glass");
const stoneFloor = floorCutoff("stone");
if (!(glassFloor > stoneFloor * 1.2)) {
  fails.push(
    `the floor did not colour the tail: glass ${glassFloor.toFixed(0)} Hz ` +
      `vs stone ${stoneFloor.toFixed(0)} Hz`,
  );
}
// 11. Three surfaces in one path. A U-shaped pocket has a route that touches
//     the near wall, the far wall and the end wall; two bounces cannot describe
//     it. Lower orders keep priority, and every path still has to clear the
//     walls that did not take part.
for (const e of ents) e.alive = false;
box(W / 2, H / 2, -100, 240, 200, 10);
box(W / 2, H / 2, 100, 240, 200, 10);
box(W / 2 + 100, H / 2, 0, 10, 200, 200);
const thirdOrder = kiwi.reflections(W / 2, H / 2, -60, 3);
const third = thirdOrder.filter((e) => e.order === 3);
if (!third.length) {
  fails.push(`a three-surface pocket produced no third-order path: ${JSON.stringify(thirdOrder)}`);
} else {
  if (thirdOrder.length > 3) fails.push(`the three-voice budget grew to ${thirdOrder.length}`);
  for (const b of third) {
    if (!(b.delay >= 0.004 && b.delay <= 0.5)) fails.push(`third-order delay ${b.delay}`);
    if (!(b.gain > 0 && b.gain < 0.1)) fails.push(`third-order gain ${b.gain}`);
  }
}
for (const e of ents) e.alive = false;

if (fails.length) {
  console.error(`x ${fails.join("\n  ")}`);
  process.exit(1);
}

console.log(
  `+ ${file}\n` +
    `  open       through ${air.through.toFixed(2)}  dull ${air.dull.toFixed(2)}\n` +
    `  40 px wall through ${blocked.through.toFixed(2)}  dull ${blocked.dull.toFixed(2)}\n` +
    `  200 px wall through ${thick.through.toFixed(2)}  dull ${thick.dull.toFixed(2)}\n` +
    `  40 px crate through ${crate.through.toFixed(2)}  dull ${crate.dull.toFixed(2)}\n` +
    `  in the open the page plays at ${openVoice ? openVoice.filter.frequency.value.toFixed(0) : "?"} Hz` +
    `, behind a wall at ${blockedVoice ? blockedVoice.filter.frequency.value.toFixed(0) : "?"} Hz\n` +
    `  rooms baked: ${rooms}; nearest wall 80 px vs ${openRoom.toFixed(0)} px\n` +
    `  same wall: wood ${wood.through.toFixed(2)}, stone ${stone.through.toFixed(2)}, ` +
    `glass ${glass.through.toFixed(2)} (dull ${glass.dull.toFixed(2)})\n` +
    `  landings: wood ${fWood.toFixed(0)} Hz, stone ${fStone.toFixed(0)}, ` +
    `metal ${fMetal.toFixed(0)}, glass ${fGlass.toFixed(0)}\n` +
    `  reflection: ${echo ? `${(echo.delay * 1000).toFixed(0)} ms late, gain ${echo.gain.toFixed(2)}` : "none"}\n` +
    `  tail: stone ${stoneCut.toFixed(0)} Hz / send ${stoneTail.send.toFixed(2)}, ` +
    `glass ${glassCut.toFixed(0)} Hz / send ${glassTail.send.toFixed(2)}\n` +
    `  ceiling: glass ${glassCeiling.toFixed(0)} Hz vs stone ${stoneCeiling.toFixed(0)} Hz; ` +
    `floor: glass ${glassFloor.toFixed(0)} Hz vs stone ${stoneFloor.toFixed(0)} Hz\n` +
    `  three-surface paths: ${third.length}, gain ${third.length ? third[0].gain.toFixed(3) : "?"}`,
);
