//! HTML backend: the lowered game, as one file you can double-click.
//!
//! The rules are embedded as the same lowered tree the Rust interpreter walks, and
//! a small JavaScript interpreter runs them. That is not laziness — it is the only
//! way the browser and the native build can be claimed to run *the same game*
//! rather than two games that happen to look alike.

use crate::emit::{json::string, rules_json, value_json};
use crate::v3::ir::{Game, Val};

pub fn generate(game: &Game) -> String {
    let title = escape_html(&game.scene.name);
    let data = data(game);

    let mut out = SHELL.to_string();
    out = out.replace("__TITLE__", &title);
    out = out.replace("__DATA__", &data);
    out = out.replace("__RUNTIME__", RUNTIME);
    let keys = if game.is_3d() {
        "<kbd>A</kbd> <kbd>D</kbd> left / right &nbsp; <kbd>W</kbd> <kbd>S</kbd> depth \
         &nbsp; <kbd>space</kbd> jump &nbsp; <kbd>R</kbd> restart"
    } else {
        "<kbd>A</kbd> <kbd>D</kbd> / <kbd>&larr;</kbd> <kbd>&rarr;</kbd> move \
         &nbsp; <kbd>space</kbd> jump &nbsp; <kbd>R</kbd> restart"
    };
    out = out.replace("__KEYS__", keys);
    out
}

fn data(game: &Game) -> String {
    let mut things = Vec::new();
    for t in &game.things {
        let at = match t.at {
            Some((x, y)) => format!("[{}, {}]", num(x), num(y)),
            None => "[0, 0]".into(),
        };
        let fields: Vec<String> = t
            .fields
            .iter()
            .map(|(n, v)| format!("{}: {}", string(n), value_json(v)))
            .collect();
        things.push(format!(
            "{{\"part\":{},\"at\":{at},\"z\":{},\"fields\":{{{}}}}}",
            string(&t.name),
            num(t.z),
            fields.join(",")
        ));
    }
    format!(
        "{{\"name\":{},\"width\":{},\"height\":{},\"background\":{},\"is3d\":{},\"depthWorld\":{},\"things\":[{}],\"rules\":{}}}",
        string(&game.scene.name),
        num(game.scene.width as f64),
        num(game.scene.height as f64),
        string(&game.scene.background),
        game.is_3d(),
        num(game.depth()),
        things.join(","),
        rules_json(game)
    )
}

fn num(n: f64) -> String {
    crate::v3::ir::num(n)
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// A `Square { … }` arrives as `Call("square", [w, h, color])`. The browser needs
/// the numbers, so pull them out once here instead of in the middle of the loop.
fn _square_of(v: &Val) -> Option<(f64, f64, String)> {
    match v {
        Val::Call(name, args) if name == "square" && args.len() == 3 => Some((
            args[0].num()?,
            args[1].num()?,
            match &args[2] {
                Val::Text(t) => t.clone(),
                _ => "#ffffff".into(),
            },
        )),
        _ => None,
    }
}

const SHELL: &str = r##"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>__TITLE__</title>
<style>
  :root { color-scheme: light; }
  html, body { margin: 0; height: 100%; }
  body {
    display: grid; place-items: center; min-height: 100%;
    background: #0f1419; font: 14px/1.5 ui-sans-serif, system-ui, -apple-system, "Segoe UI", sans-serif;
  }
  .frame { padding: 18px; border-radius: 18px; background: #151b22; box-shadow: 0 24px 60px rgba(0,0,0,.45); }
  canvas { display: block; border-radius: 12px; max-width: min(92vw, 1100px); height: auto; }
  .bar { display: flex; align-items: center; justify-content: space-between; gap: 16px; margin-top: 10px; color: #8b98a8; font-size: 12px; }
  .bar b { color: #dbe4ee; font-weight: 600; }
  kbd { border: 1px solid #2b3542; border-bottom-width: 2px; border-radius: 6px; padding: 1px 6px; color: #dbe4ee; font: inherit; font-size: 11px; }
</style>
</head>
<body>
<div class="frame">
  <canvas id="game"></canvas>
  <div class="bar">
    <span>__KEYS__</span>
    <span>compiled by <b>Kiwi</b> to one HTML file</span>
  </div>
</div>
<script>var GAME = __DATA__;</script>
<script>
__RUNTIME__
</script>
</body>
</html>
"##;

/// The interpreter. Same tree shape as `kiwi-core`'s, so the two can be compared
/// line by line when a rule behaves differently in a browser.
const RUNTIME: &str = r##"
(function () {
  'use strict';
  var G = GAME;
  var W = G.width, H = G.height;
  var cvs = document.getElementById('game');
  var ctx = cvs.getContext('2d');
  var dpr = Math.max(1, Math.min(3, window.devicePixelRatio || 1));
  cvs.width = W * dpr;
  cvs.height = H * dpr;
  cvs.style.width = W + 'px';
  cvs.style.height = H + 'px';
  ctx.scale(dpr, dpr);

  var held = Object.create(null);
  var just = Object.create(null);
  var CODE = {
    ArrowLeft: 'left', KeyA: 'left',
    ArrowRight: 'right', KeyD: 'right',
    ArrowUp: 'up', KeyW: 'up',
    ArrowDown: 'down', KeyS: 'down',
    Space: 'space', Enter: 'enter', Escape: 'escape'
  };

  window.addEventListener('keydown', function (e) {
    // The first key press is the gesture that lets the page make sound.
    wake();
    var k = CODE[e.code];
    if (k) { if (!held[k]) just[k] = true; held[k] = true; e.preventDefault(); }
    if (e.code === 'KeyR') restart();
  });
  window.addEventListener('keyup', function (e) {
    var k = CODE[e.code];
    if (k) { held[k] = false; e.preventDefault(); }
  });
  window.addEventListener('blur', function () { held = Object.create(null); });

  var ents = [], score = 0, clock = 0, toasts = [];
  // Steps taken: the probes ask this instead of listening, and it is the only
  // state a footstep has.
  var stepsTaken = 0;

  var keys = {
    held: function (k) { return !!held[k]; },
    pressed: function (k) { return !!just[k]; },
    released: function (k) { return !held[k]; }
  };

  // A number a script wrote, which may be a unary minus around one: `sway: -70`
  // arrives as {un:'-', value:70}, not as -70. Reading only `typeof === 'number'`
  // silently turned every negative field into a zero in this target.
  function numOf(v) {
    if (typeof v === 'number') return v;
    if (v && typeof v === 'object') {
      if (v.un === '-' && v.value !== undefined) return -numOf(v.value);
      if (typeof v.value === 'number') return v.value;
    }
    return 0;
  }

  function restart() {
    ents = G.things.map(function (t) {
      var f = t.fields || {};
      var isCube = !!(f.body && f.body.call === 'cube');
      var sq = f.body && (f.body.call === 'square' || isCube) ? f.body.args : null;
      var e = {
        part: t.part, name: t.part,
        x: t.at[0], y: t.at[1],
        z: typeof t.z === 'number' ? t.z : 0,
        vx: 0, vy: 0, zspeed: numOf(f.zspeed),
        w: sq ? sq[0] : 0, h: sq ? sq[1] : 0,
        d: isCube ? sq[2] : 0,
        color: sq ? sq[isCube ? 3 : 2] : '#ffffff',
        fall: numOf(f.fall),
        speed: numOf(f.speed),
        // A thing that walks by itself: a speed to ask for, and a direction it
        // turns round from when the solver will not give it.
        walks: numOf(f.walks), dir: 1, walkedOnce: false,
        still: !!f.ground || !!f.solid,
        player: !!f.player, spins: !!f.spins, edible: !!f.edible,
        text: typeof f.text === 'string' ? f.text : null,
        on_ground: false, alive: true, angle: 0, fields: f
      };
      // A surface that gives remembers its spawn size, the elastic dent and
      // the permanent set. `e.w/h/d` are rewritten from these every frame, so
      // the same dented numbers drive collision and drawing.
      var give = numOf(f.soft);
      if (give > 0 && (sq || isCube)) {
        e.give = give;
        e.base = [e.w, e.h, e.d];
        e.dent = [0, 0, 0];
        e.set = [0, 0, 0];
      }
      // A rope: the hook is `hangs` px above the box and does not move with it.
      // That is the whole difference between hanging and being dragged.
      if (numOf(f.hangs) > 0) {
        e.rope = numOf(f.hangs);
        // `sway` is how far to the side the hook is, and the hook is always
        // exactly `hangs` away — so a level can hang something already out of
        // its arc and the rope is taut from the first frame, not stretched.
        var sw = Math.max(-0.95 * e.rope, Math.min(0.95 * e.rope, numOf(f.sway)));
        e.hook = [e.x + e.w / 2 + sw,
                  e.y + e.h / 2 - Math.sqrt(e.rope * e.rope - sw * sw), e.z];
      }
      return e;
    });
    score = 0; clock = 0; toasts = []; camX = 0; camZ = 0; stepsTaken = 0; knocksHeard = 0; softsHeard = 0;
  }

  function alive() { return ents.filter(function (e) { return e.alive; }); }
  function named(n) {
    for (var i = 0; i < ents.length; i++) if (ents[i].alive && ents[i].name === n) return ents[i];
    return null;
  }

  // ---- values ----
  function ev(v, env) {
    if (v === null || typeof v === 'number' || typeof v === 'string' || typeof v === 'boolean') return v;
    if (Array.isArray(v)) return v;
    if (v.var !== undefined) return env[v.var];
    if (v.key !== undefined) return v.key;
    if (v.field !== undefined) {
      var base = ev(v.of, env);
      if (!base) return 0;
      if (v.field === 'pos') return [base.x, base.y];
      return base[v.field];
    }
    if (v.un !== undefined) {
      var x = ev(v.value, env);
      return v.un === '-' ? -x : !x;
    }
    if (v.bin !== undefined) {
      var a = ev(v.a, env), b = ev(v.b, env);
      switch (v.bin) {
        case '+': return a + b;
        case '-': return a - b;
        case '*': return a * b;
        case '/': return b === 0 ? 0 : a / b;
        case '%': return a % b;
        case '==': return a === b;
        case '!=': return a !== b;
        case '<': return a < b;
        case '<=': return a <= b;
        case '>': return a > b;
        case '>=': return a >= b;
        case '&&': return a && b;
        case '||': return a || b;
        default: return 0;
      }
    }
    if (v.call !== undefined) {
      var args = (v.args || []).map(function (a) { return ev(a, env); });
      return call(v.call, args, env);
    }
    if (v.method !== undefined) {
      var recv = ev(v.of, env);
      var margs = (v.args || []).map(function (a) { return ev(a, env); });
      if (recv && typeof recv[v.method] === 'function') return recv[v.method].apply(recv, margs);
      return 0;
    }
    return 0;
  }

  function call(name, args, env) {
    switch (name) {
      case 'say': {
        toasts.push({ text: String(args[0]), life: 1.4 });
        return 0;
      }
      case 'near': {
        var a = args[0], b = args[1], d = args[2] || 20;
        if (!a || !b) return false;
        var dx = (a.x + a.w / 2) - (b.x + b.w / 2);
        var dy = (a.y + a.h / 2) - (b.y + b.h / 2);
        var dz = (a.z || 0) - (b.z || 0);
        return dx * dx + dy * dy + dz * dz <= d * d;
      }
      case 'add_score': {
        score += args[0] || 0;
        // A coin is a world event, heard where the player is — which is where
        // the coin was when it vanished.
        var hero = heroAt();
        if (hero) hear('bite', hero.x + hero.w / 2, hero.y + hero.h / 2, hero.z);
        return score;
      }
      case 'vanish': if (args[0]) args[0].alive = false; return 0;
      case 'jump':
        if (args[0]) {
          var power = args[1] || 0;
          args[0].vy = -power;
          // Moving away from the floor: the sound arrives flat.
          hear('jump', args[0].x + (args[0].w || 0) / 2,
               args[0].y + (args[0].h || 0) / 2, args[0].z, 1,
               1 - Math.min(0.12, power / GAME_SPEED_OF_SOUND));
        }
        return 0;
      case 'restart': restart(); return 0;
      case 'random': return Math.random() * (args[0] || 1);
      default: return 0;
    }
  }

  function heroAt() {
    for (var i = 0; i < ents.length; i++) {
      if (ents[i].alive && ents[i].player) return ents[i];
    }
    return null;
  }

  // ---- setting a field ----
  function put(target, value, env) {
    if (target.var !== undefined) { env[target.var] = value; return; }
    var base = ev(target.of, env);
    if (!base) return;
    if (target.field === 'pos' && Array.isArray(value)) {
      base.x = value[0]; base.y = value[1]; return;
    }
    base[target.field] = value;
  }

  function by(op, oldValue, value) {
    switch (op) {
      case null: case undefined: return value;
      case '+': return oldValue + value;
      case '-': return oldValue - value;
      case '*': return oldValue * value;
      case '/': return value === 0 ? oldValue : oldValue / value;
      case '%': return oldValue % value;
      default: return value;
    }
  }

  // ---- operations ----
  function run(ops, env) {
    for (var i = 0; i < ops.length; i++) {
      var o = ops[i];
      switch (o.op) {
        case 'let': env[o.name] = ev(o.value, env); break;
        case 'set': {
          var old = ev(o.target, env);
          put(o.target, by(o.by, old, ev(o.value, env)), env);
          break;
        }
        case 'expr': ev(o.value, env); break;
        case 'if':
          if (ev(o.cond, env)) run(o.then, env);
          else run(o.else, env);
          break;
        case 'each': {
          var list = alive().filter(function (e) { return e.part === o.part; });
          for (var k = 0; k < list.length; k++) {
            env[o.as] = list[k];
            run(o.body, env);
          }
          break;
        }
        case 'while': {
          var guard = 0;
          while (ev(o.cond, env) && guard++ < 1000) run(o.body, env);
          break;
        }
        case 'return': return true;
        case 'break': return 'break';
        case 'continue': return 'continue';
      }
    }
    return false;
  }

  function truth(v) { return !!v; }

  // ---- physics ----
  //
  // The same solver as kiwi-core's physics.rs, in the browser's coordinates:
  // here y points down, so gravity is +y and "standing" means being above
  // something with a smaller y. Position-based dynamics: integrate, then a few
  // passes of "separate and stop the approach" over every pair.
  var MAX_STEP = 1 / 240, MAX_FALL = 1400, ITER = 4, RELAX = 0.8, CONTACT = 0.02;

  // The corner of b furthest along n: the point that touches first, and
  // therefore the point a torque is measured from.
  function support(b, n) {
    var u = [b.c, 0, -b.s], v = [b.s, 0, b.c];
    var du = n[0] * u[0] + n[2] * u[2];
    var dv = n[0] * v[0] + n[2] * v[2];
    var sx = du >= 0 ? 1 : -1, sz = dv >= 0 ? 1 : -1, sy = n[1] >= 0 ? 1 : -1;
    return [
      b.p[0] + sx * b.h[0] * u[0] + sz * b.h[2] * v[0],
      b.p[1] + sy * b.h[1],
      b.p[2] + sx * b.h[0] * u[2] + sz * b.h[2] * v[2]
    ];
  }

  // How far a box reaches along a direction in the horizontal plane. This is
  // the number that makes a tilted crate wider than an upright one.
  function extent(b, ax) {
    return b.h[0] * Math.abs(ax[0] * b.c - ax[1] * b.s) +
           b.h[2] * Math.abs(ax[0] * b.s + ax[1] * b.c);
  }

  // Separating axis test over the four edge normals in the horizontal plane,
  // plus the vertical axis. Four directions instead of two is the whole
  // difference between a rectangle and a box.
  // Which local face of a body a world normal strikes, and how far that face
  // caves in. Same three numbers and the same fractions as `dent`/`face_axis`
  // in kiwi-core: the browser dent must be the dent the native solver makes.
  function faceAxis(n, a) {
    var lx = n[0] * Math.cos(a) - n[2] * Math.sin(a);
    var lz = n[0] * Math.sin(a) + n[2] * Math.cos(a);
    if (Math.abs(n[1]) >= Math.abs(lx) && Math.abs(n[1]) >= Math.abs(lz)) return 1;
    return Math.abs(lx) >= Math.abs(lz) ? 0 : 2;
  }

  function dentBody(body, axis, force) {
    var e = body.e;
    if (!(e.give > 0)) return;
    var add = Math.min(0.45, force * e.give / 2600);
    e.dent[axis] = Math.min(0.45, e.dent[axis] + add);
    e.set[axis] = Math.min(0.225, e.set[axis] + add * 0.5);
    body.h[axis] = e.base[axis] * 0.5 * (1 - e.dent[axis]);
  }

  function resolvePair(a, b) {
    if (a.inv <= 0 && b.inv <= 0) return;

    var axes = [[a.c, -a.s], [a.s, a.c], [b.c, -b.s], [b.s, b.c]];

    var best = Infinity, n = [0, 0, 0];
    for (var k = 0; k < 4; k++) {
      var ax = axes[k];
      var span = extent(a, ax) + extent(b, ax);
      // A degenerate axis (a flat game has no depth) cannot separate them.
      if (span <= 0) continue;
      var d = (b.p[0] - a.p[0]) * ax[0] + (b.p[2] - a.p[2]) * ax[1];
      var ov = span - Math.abs(d);
      if (ov < -CONTACT) return;
      if (ov < best) {
        best = ov;
        var sgn = d >= 0 ? -1 : 1;
        n = [ax[0] * sgn, 0, ax[1] * sgn];
      }
    }

    var spanY = a.h[1] + b.h[1];
    if (spanY > 0) {
      var dy = b.p[1] - a.p[1];
      var ovy = spanY - Math.abs(dy);
      if (ovy < -CONTACT) return;
      if (ovy < best) { best = ovy; n = [0, dy >= 0 ? -1 : 1, 0]; }
    }
    if (best === Infinity) return;

    var pen = Math.max(0, best);
    var wa = a.inv, wb = b.inv, ws = wa + wb;
    if (ws <= 0) return;

    var corr = pen * RELAX / ws;
    for (var i = 0; i < 3; i++) {
      a.p[i] += n[i] * corr * wa;
      b.p[i] -= n[i] * corr * wb;
    }

    var vn = (a.v[0] - b.v[0]) * n[0] +
             (a.v[1] - b.v[1]) * n[1] +
             (a.v[2] - b.v[2]) * n[2];
    if (vn < 0) {
      // Remember how hard it hit: the velocity is about to be zeroed, and a
      // landing that reads zero speed is a landing that is always quiet. A
      // vertical arrival is a landing; anything else is a knock into a wall,
      // which is a different sound and also breaks glass from the side.
      if (Math.abs(n[1]) > 0.5) {
        if (-vn > a.impact) a.impact = -vn;
        if (-vn > b.impact) b.impact = -vn;
        if (-vn > 120) {
          // `n[1] > 0` means b is standing on a, so a is the surface.
          var floor = n[1] > 0 ? a : b;
          dentBody(floor, faceAxis(n, floor.a), -vn);
        }
      } else if (-vn > 120) {
        // The surface is the body that did *not* do the hitting, and the body
        // that did is the one the listener will hear.
        var hitter = a.inv > 0 ? a : b;
        var target = a.inv > 0 ? b : a;
        dentBody(target, faceAxis(n, target.a), -vn);
        if (-vn > hitter.knock) {
          hitter.knock = -vn;
          hitter.kn = [n[0], n[1], n[2]];
          hitter.ksurf = target.e;
        }
      }
      // A soft surface eats most of the return; otherwise a crate would bounce
      // off a cushion exactly as it bounced off stone.
      var give = Math.min(1, Math.max(a.e.give || 0, b.e.give || 0));
      var e = Math.max(a.bounce, b.bounce) * (1 - 0.6 * give);
      var j = -(1 + e) * vn / ws;
      for (var i = 0; i < 3; i++) {
        a.v[i] += j * n[i] * wa;
        b.v[i] -= j * n[i] * wb;
      }
      // An impulse away from the centre has a lever arm, so the box turns.
      if (a.inertia > 0 || b.inertia > 0) {
        var hit = support(a, n);
        var rx = hit[0] - a.p[0], rz = hit[2] - a.p[2];
        var tq = rz * (j * n[0]) - rx * (j * n[2]);
        if (a.inertia > 0) a.omega += tq / a.inertia;
        if (b.inertia > 0) b.omega -= tq / b.inertia;
      }
    }

    // `n` points from a to b, so a positive y means b is standing on a — and
    // the sound of that landing is a's material, not b's.
    if (n[1] > 0.5) {
      b.grounded = true;
      b.surface = a.e;
    } else if (n[1] < -0.5) {
      a.grounded = true;
      a.surface = b.e;
    }
  }

  // Hold a body inside its rope's reach. A rope pulls and never pushes, so a
  // body closer than its length is free — that is what makes a hung crate
  // swing instead of orbit.
  function tieBody(b, brakes) {
    if (!b.hook) return;
    var d = [b.p[0] - b.hook[0], b.p[1] - b.hook[1], b.p[2] - b.hook[2]];
    var dist = Math.sqrt(d[0] * d[0] + d[1] * d[1] + d[2] * d[2]);
    if (dist <= 1e-4) return;
    var taut = dist >= b.rope - 0.01;
    if (dist > b.rope) {
      var k = b.rope / dist;
      b.p[0] = b.hook[0] + d[0] * k;
      b.p[1] = b.hook[1] + d[1] * k;
      b.p[2] = b.hook[2] + d[2] * k;
    }
    if (!brakes || !taut) return;
    var n = [d[0] / dist, d[1] / dist, d[2] / dist];
    var out = b.v[0] * n[0] + b.v[1] * n[1] + b.v[2] * n[2];
    if (out > 0) {
      b.v[0] -= n[0] * out;
      b.v[1] -= n[1] * out;
      b.v[2] -= n[2] * out;
    }
  }

  // What joins this thing to the one before it. One field, five words: a rope
  // pulls, a rod also pushes, a spring is a force, a weld locks the pose, and
  // a hinge locks the pivot but limits the turn.
  function tieOf(e, before, a) {
    var t = numOf(e.fields.tie), r = numOf(e.fields.rod);
    var sp = numOf(e.fields.spring), w = numOf(e.fields.weld);
    var h = numOf(e.fields.hinge);
    var len = t || r || sp || w || h;
    if (!(len > 0) || before === 0 || !a) return null;
    var kind = h > 0 ? 4 : (w > 0 ? 3 : (sp > 0 ? 2 : (r > 0 ? 1 : 0)));
    var bearing = 0, rel = 0;
    if (kind === 3 || kind === 4) {
      // A weld or hinge remembers the pose it was made in: where this centre
      // sat in the body before it, and how far their yaw differed. The other
      // joints only need a number of pixels. The frame is made once — if it
      // were rebuilt every frame it would follow the very error it is meant
      // to correct, and the pair would drift apart forever.
      if (!e._weldFrame) {
        e._weldFrame = [
          Math.atan2((e.z || 0) - a.p[2], e.x + e.w / 2 - a.p[0]) - a.a,
          (e.angle || 0) - a.a
        ];
      }
      bearing = e._weldFrame[0];
      rel = e._weldFrame[1];
    }
    var asked = numOf(e.fields.limit);
    var limit = asked >= 0 && e.fields.limit !== undefined ? asked : 90;
    return { p: before - 1, len: len, kind: kind, bearing: bearing, rel: rel,
             limit: limit * Math.PI / 180 };
  }

  // A rope between two bodies: the same rule as a rope to a hook, except that
  // this hook can move, so each end is pushed back by the other's share of the
  // weight. Without that a chain of equal links would hang from its top link
  // like beads glued to a wall.
  // How hard a spring pulls per px of stretch, and how fast its bounce dies.
  // A spring is integrated with the sub-step, so the same numbers mean the same
  // thing here and in the native build.
  var SPRING_STIFFNESS = 240;
  var SPRING_DAMPING = 28;

  function springPair(a, b, len, h) {
    if (a.inv + b.inv <= 0) return;
    var d = [b.p[0] - a.p[0], b.p[1] - a.p[1], b.p[2] - a.p[2]];
    var dist = Math.sqrt(d[0] * d[0] + d[1] * d[1] + d[2] * d[2]);
    if (dist <= 1e-4) return;
    var n = [d[0] / dist, d[1] / dist, d[2] / dist];
    var rel = (b.v[0] - a.v[0]) * n[0] + (b.v[1] - a.v[1]) * n[1] + (b.v[2] - a.v[2]) * n[2];
    var pull = SPRING_STIFFNESS * (dist - len) + SPRING_DAMPING * rel;
    for (var i = 0; i < 3; i++) {
      a.v[i] += n[i] * pull * h * a.inv;
      b.v[i] -= n[i] * pull * h * b.inv;
    }
  }

  function tiePair(a, b, len, brakes) {
    var weight = a.inv + b.inv;
    if (weight <= 0) return;
    var d = [b.p[0] - a.p[0], b.p[1] - a.p[1], b.p[2] - a.p[2]];
    var dist = Math.sqrt(d[0] * d[0] + d[1] * d[1] + d[2] * d[2]);
    if (dist <= 1e-4 || dist <= len) return;
    var n = [d[0] / dist, d[1] / dist, d[2] / dist];
    var over = dist - len;
    var wa = a.inv / weight, wb = b.inv / weight;
    for (var i = 0; i < 3; i++) {
      a.p[i] += n[i] * over * wa;
      b.p[i] -= n[i] * over * wb;
    }
    if (!brakes) return;
    // Only the speed that is stretching it; the rest is the swing.
    var rel = (b.v[0] - a.v[0]) * n[0] + (b.v[1] - a.v[1]) * n[1] + (b.v[2] - a.v[2]) * n[2];
    if (rel > 0) {
      for (var i = 0; i < 3; i++) {
        a.v[i] += n[i] * rel * wa;
        b.v[i] -= n[i] * rel * wb;
      }
    }
  }

  // Keep the shortest turn between two yaw angles: a body that has been
  // spinning for a while can be several whole turns ahead of the other.
  function wrapAngle(x) {
    x = x % (2 * Math.PI);
    if (x > Math.PI) x -= 2 * Math.PI;
    if (x < -Math.PI) x += 2 * Math.PI;
    return x;
  }

  // A weld: two boxes that move and turn as one piece. Same three corrections
  // as the native build — centre, yaw and spin — with the same inverse-mass
  // and inverse-inertia weights, so the pair cannot fold the way a rod can.
  function weldPair(a, b, t, brakes) {
    var wsum = a.inv + b.inv;
    var face = a.a + t.bearing;
    var want = [a.p[0] + t.len * Math.cos(face), a.p[1], a.p[2] + t.len * Math.sin(face)];
    if (wsum > 0) {
      for (var i = 0; i < 3; i++) {
        var err = want[i] - b.p[i];
        a.p[i] -= err * a.inv / wsum;
        b.p[i] += err * b.inv / wsum;
      }
    }
    var ia = a.inertia > 0 ? 1 / a.inertia : 0;
    var ib = b.inertia > 0 ? 1 / b.inertia : 0;
    var twist = ia + ib;
    if (twist > 0) {
      var da = wrapAngle(a.a + t.rel - b.a);
      a.a -= da * ia / twist;
      b.a += da * ib / twist;
      a.c = Math.cos(a.a); a.s = Math.sin(a.a);
      b.c = Math.cos(b.a); b.s = Math.sin(b.a);
    }
    if (!brakes) return;
    if (twist > 0) {
      var spin = b.omega - a.omega;
      a.omega += spin * ia / twist;
      b.omega -= spin * ib / twist;
    }
    if (wsum > 0) {
      var rx = b.p[0] - a.p[0], rz = b.p[2] - a.p[2];
      var swept = [a.v[0] + a.omega * rz, a.v[1], a.v[2] - a.omega * rx];
      for (var i = 0; i < 3; i++) {
        var err = swept[i] - b.v[i];
        a.v[i] -= err * a.inv / wsum;
        b.v[i] += err * b.inv / wsum;
      }
    }
  }

  // A hinge fixes the pivot's radius and bearing, but lets the leaf turn.
  // The stop is relative to the pose it was built in, in both directions.
  function hingePair(a, b, t, brakes) {
    var wsum = a.inv + b.inv;
    var face = a.a + t.bearing;
    var want = [a.p[0] + t.len * Math.cos(face), a.p[1], a.p[2] + t.len * Math.sin(face)];
    if (wsum > 0) {
      for (var i = 0; i < 3; i++) {
        var err = want[i] - b.p[i];
        a.p[i] -= err * a.inv / wsum;
        b.p[i] += err * b.inv / wsum;
      }
    }
    var ia = a.inertia > 0 ? 1 / a.inertia : 0;
    var ib = b.inertia > 0 ? 1 / b.inertia : 0;
    var twist = ia + ib;
    if (twist > 0) {
      var turn = wrapAngle(b.a - a.a - t.rel);
      var clamped = Math.max(-t.limit, Math.min(t.limit, turn));
      var da = clamped - turn;
      a.a -= da * ia / twist;
      b.a += da * ib / twist;
      a.c = Math.cos(a.a); a.s = Math.sin(a.a);
      b.c = Math.cos(b.a); b.s = Math.sin(b.a);
      if (brakes) {
        var spin = b.omega - a.omega;
        var upper = (da < -1e-6 && spin > 0) || (turn >= t.limit - 1e-3 && turn >= 0 && spin > 0);
        var lower = (da > 1e-6 && spin < 0) || (turn <= -t.limit + 1e-3 && turn <= 0 && spin < 0);
        if (upper || lower) {
          a.omega += spin * ia / twist;
          b.omega -= spin * ib / twist;
        }
      }
    }
    if (!brakes || wsum <= 0) return;
    var rx = b.p[0] - a.p[0], rz = b.p[2] - a.p[2];
    var d = Math.sqrt(rx * rx + rz * rz);
    var nx = d > 1e-4 ? rx / d : 1, nz = d > 1e-4 ? rz / d : 0;
    var relx = b.v[0] - a.v[0] - a.omega * rz;
    var relz = b.v[2] - a.v[2] + a.omega * rx;
    var out = relx * nx + relz * nz;
    a.v[0] += out * nx * a.inv / wsum;
    a.v[2] += out * nz * a.inv / wsum;
    b.v[0] -= out * nx * b.inv / wsum;
    b.v[2] -= out * nz * b.inv / wsum;
    var rely = b.v[1] - a.v[1];
    a.v[1] += rely * a.inv / wsum;
    b.v[1] -= rely * b.inv / wsum;
  }

  function tieAll(bodies, brakes) {
    for (var i = 0; i < bodies.length; i++) {
      var t = bodies[i].tie;
      if (!t || t.p >= bodies.length) continue;
      if (t.kind === 3) weldPair(bodies[t.p], bodies[i], t, brakes);
      else if (t.kind === 4) hingePair(bodies[t.p], bodies[i], t, brakes);
      else if (t.kind !== 2) tiePair(bodies[t.p], bodies[i], t.len, brakes);
    }
  }

  function springAll(bodies, h) {
    for (var i = 0; i < bodies.length; i++) {
      var t = bodies[i].tie;
      if (t && t.kind === 2 && t.p < bodies.length) springPair(bodies[t.p], bodies[i], t.len, h);
    }
  }

  function solveWorld(bodies, dt) {
    var steps = Math.max(1, Math.min(256, Math.ceil(dt / MAX_STEP)));
    var h = dt / steps;
    // Once per *frame*, not per sub-step: a box that lands in the first of four
    // sub-steps is standing still by the fourth, and resetting here would report
    // the gentle contact instead of the fall — the thud would be a quarter as
    // loud as the one the native solver makes for the same landing.
    for (var i = 0; i < bodies.length; i++) {
      bodies[i].grounded = false;
      bodies[i].impact = 0;
    }
    for (var s = 0; s < steps; s++) {
      for (var i = 0; i < bodies.length; i++) {
        var b = bodies[i];
        if (b.inv <= 0) continue;
        b.v[1] = Math.max(-MAX_FALL, Math.min(MAX_FALL, b.v[1] + b.g * h));
        b.p[0] += b.v[0] * h; b.p[1] += b.v[1] * h; b.p[2] += b.v[2] * h;
        if (b.inertia > 0) {
          // Damping, or a box that lands on a corner keeps spinning for the
          // rest of the level.
          b.omega = Math.max(-14, Math.min(14, b.omega * 0.995));
          b.a += b.omega * h;
          b.c = Math.cos(b.a); b.s = Math.sin(b.a);
        }
      }
      // Springs first: they change speed, and the contact passes want to see
      // the speed they produced.
      springAll(bodies, h);
      for (var it = 0; it < ITER; it++) {
        for (var i = 0; i < bodies.length; i++) if (bodies[i].inv > 0) tieBody(bodies[i], false);
        tieAll(bodies, false);
        for (var i = 0; i < bodies.length; i++) {
          for (var j = i + 1; j < bodies.length; j++) {
            resolvePair(bodies[i], bodies[j]);
          }
        }
      }
      // A contact may have spun the leaf after its joint pass. The stop gets
      // the last word on the angle, just as it does in the native solver.
      for (var i = 0; i < bodies.length; i++) {
        var t = bodies[i].tie;
        if (t && t.kind === 4 && t.p < bodies.length) hingePair(bodies[t.p], bodies[i], t, false);
      }
      // The rope's say on the speed, once per sub-step.
      for (var i = 0; i < bodies.length; i++) if (bodies[i].inv > 0) tieBody(bodies[i], true);
      tieAll(bodies, true);
      for (var i = 0; i < bodies.length; i++) {
        var b = bodies[i];
        if (b.inv > 0 && b.grounded && b.drag > 0) {
          var d = Math.max(0, 1 - b.drag * h);
          b.v[0] *= d; b.v[2] *= d;
        }
      }
    }
  }

  function step(dt) {
    clock += dt;

    // The native build moves its Camera3d; here we move the world the other
    // way. Same easing constant, so the two feel the same.
    if (G.is3d) {
      var hero = null;
      for (var h = 0; h < ents.length; h++) {
        if (ents[h].alive && ents[h].player) { hero = ents[h]; break; }
      }
      if (hero) {
        var k = 1 - Math.exp(-7 * dt);
        camX += ((hero.x + hero.w / 2 - W / 2) - camX) * k;
        camZ += (hero.z - camZ) * k;
      }
    }

    // A dent recovers toward its permanent set once per frame, the same
    // exponential as `solve_world`. The box is shrunk about its centre so the
    // dented dimensions that follow are the ones drawn and collided with.
    for (var i = 0; i < ents.length; i++) {
      var e = ents[i];
      if (!(e.give > 0) || !e.base) continue;
      var keep = Math.exp(-DENT_HEAL * dt);
      var cx = e.x + e.w / 2, cy = e.y + e.h / 2;
      for (var k = 0; k < 3; k++) {
        e.dent[k] = e.set[k] + (e.dent[k] - e.set[k]) * keep;
      }
      e.w = e.base[0] * (1 - e.dent[0]);
      e.h = e.base[1] * (1 - e.dent[1]);
      e.d = e.base[2] * (1 - e.dent[2]);
      e.x = cx - e.w / 2;
      e.y = cy - e.h / 2;
    }

    // What takes part is decided by whether a thing is solid, not by whether
    // it is edible: a coin has no body, a crate has one and can still be eaten.
    var bodies = [];
    for (var i = 0; i < ents.length; i++) {
      var e = ents[i];
      if (!e.alive) continue;
      // Spinning is visual: a prop that never moves still turns.
      if (e.spins) e.angle += 1.8 * dt;
      // Walking is a speed it asks for every frame. If the frame before it did
      // not get that speed, something is in the way, so it turns round — the
      // same rule as `parts::patrol` in the native build.
      if (e.walks > 0) {
        if (e.walkedOnce && e.dir * e.vx < e.walks * 0.5) e.dir = -e.dir;
        e.vx = e.dir * e.walks;
        e.walkedOnce = true;
      }
      if (!(e.still || e.player || e.fall > 0)) continue;

      var inv = (e.still && !(e.fall > 0)) ? 0 : 1 / (e.fields.mass || (e.player ? 100 : 20));
      bodies.push({
        e: e,
        p: [e.x + e.w / 2, e.y + e.h / 2, e.z || 0],
        h: [e.w / 2, e.h / 2, (e.d || 0) / 2],
        // The player is *driven* — a rule writes `speed` every frame — and
        // everything else carries its own momentum. Reading `speed` for both
        // meant a pushed crate lost its speed the moment the frame turned over,
        // and a hung one lost its swing the same way.
        v: [e.player ? (e.speed || 0) : (e.speed || e.vx || 0), e.vy || 0, e.zspeed || 0],
        inv: inv,
        g: e.fall || 0,
        // What it is made of changes how it moves as well as how it sounds. A
        // script that says `bounce:` still wins.
        // A player is not made of anything: it lands, it does not bounce.
        bounce: e.fields.bounce !== undefined ? e.fields.bounce
          : (e.player ? 0 : materialOf(e).restitution),
        drag: e.player ? 0 : 6 * materialOf(e).friction,
        a: e.angle || 0,
        c: Math.cos(e.angle || 0),
        s: Math.sin(e.angle || 0),
        omega: 0,
        // Only a solid box that is meant to turn has inertia; everything else
        // stays axis-locked, exactly like the native solver.
        inertia: ((e.spins || numOf(e.fields.weld) > 0 || numOf(e.fields.hinge) > 0) && (e.d || 0) > 0)
          ? (1 / inv) * (e.w * e.w + e.d * e.d) / 12
          : 0,
        impact: 0,
        // The hardest *sideways* arrival this frame, if any: how fast, and what
        // it hit. A knock is a different fact from a landing — it becomes a
        // different sound, and it can break glass from the side.
        knock: 0, kn: null, ksurf: null,
        grounded: false,
        surface: null,
        hook: e.hook || null,
        rope: e.rope || 0,
        // Tied to the body built just before this one: a chain in a level is a
        // row of crates, and "the one above" is simply "the one spawned first".
        tie: tieOf(e, bodies.length, bodies[bodies.length - 1])
      });
    }

    solveWorld(bodies, dt);

    // Landings are collected, not played as they are found: a shelf collapsing
    // sends eight boxes down in one frame, and eight thuds at once is a click.
    // The loudest four survive, and "loudest" is measured the way `hear` will
    // measure it, so a box behind a wall does not crowd out one beside you.
    var landings = [];

    for (var i = 0; i < bodies.length; i++) {
      var b = bodies[i], e = b.e;
      var was = e.on_ground;
      e.x = b.p[0] - e.w / 2;
      e.y = b.p[1] - e.h / 2;
      e.z = b.p[2];
      e.vx = b.v[0]; e.vy = b.v[1]; e.zspeed = b.v[2];
      if (b.inertia > 0) e.angle = b.a;
      e.on_ground = b.grounded;

      // Footsteps: a *distance*, not a timer, and made by whatever is under the
      // feet. Walking into a wall takes no steps, because the body does not
      // move; walking off a ledge takes none either, because there is no
      // surface. One step every `STEP_LENGTH` px, alternating pitch, and no
      // reflection — at four steps a second the early field would be footsteps.
      if (e.player || e.walks > 0) {
        var walk = Math.abs(b.v[0]) + Math.abs(b.v[2]);
        if (b.grounded && b.surface && walk > 40) {
          e.walked = (e.walked || 0) + walk * dt;
          while (e.walked >= STEP_LENGTH) {
            e.walked -= STEP_LENGTH;
            stepsTaken++;
            // Counted per body as well as in total: "did the player walk" and
            // "did anything walk" are different questions, and the walker makes
            // the difference visible.
            e.steps = (e.steps || 0) + 1;
            hear('step', e.x + e.w / 2, e.y + e.h, e.z || 0,
                 Math.min(1, Math.max(0.35, walk / 220)) * 0.55,
                 stepsTaken % 2 ? 1.05 : 1.0, materialName(b.surface));
          }
        } else if (!b.grounded) {
          e.walked = 0;
        }
      }

      if (G.depthWorld > 0) {
        var lim = G.depthWorld / 2;
        if (e.z > lim) { e.z = lim; e.zspeed = 0; }
        if (e.z < -lim) { e.z = -lim; e.zspeed = 0; }
      }

      // Landing is an event, and the harder the fall the louder it is. Every
      // body makes one, not just the player: a crate falling behind a wall is
      // the whole point of the acoustics model, and it can only be heard if the
      // crate speaks. Gravity alone is 120 px/s under this threshold, so a
      // settled level is silent.
      if (b.grounded && !was && b.impact > 120) {
        var lx = e.x + e.w / 2, ly = e.y + e.h, lz = e.z;
        var force = Math.min(1, 0.25 + 0.75 * b.impact / 900);
        var surface = materialName(b.surface);
        // A surface that can break, breaks: the same landing, and the thing it
        // landed on is not there afterwards. Its own box has already stopped
        // blocking the sound of it, because `alive` is what the acoustics loop
        // looks at.
        var canBreak = b.surface && b.surface.fields && b.surface.fields.breaks;
        if (canBreak && b.impact >= (MATERIALS[surface] || MATERIALS.wood).toughness) {
          b.surface.alive = false;
          hear('crack',
               b.surface.x + b.surface.w / 2,
               b.surface.y + b.surface.h / 2,
               b.surface.z || 0, 1.3, 1, surface);
        }
        var air = acoustics(lx, ly, lz);
        var dx = lx - W / 2, dy = ly - H / 2, dz = lz - camZ;
        var loud = air.through / (1 + (dx * dx + dy * dy + dz * dz) / (REF_DISTANCE * REF_DISTANCE)) * force;
        if (loud > 0.01) {
          landings.push({ x: lx, y: ly, z: lz, force: force, surface: surface,
                          soft: (b.surface && b.surface.give) || 0,
                          pitch: 1 + b.impact / GAME_SPEED_OF_SOUND, loud: loud });
        }
      }
    }

    if (landings.length) {
      landings.sort(function (a, b) { return b.loud - a.loud; });
      var cap = Math.min(landings.length, MAX_THUDS);
      for (var i = 0; i < cap; i++) {
        var l = landings[i];
        hear(l.soft > 0 ? 'soft' : 'land', l.x, l.y, l.z, l.force, l.pitch, l.surface);
        if (l.soft > 0) softsHeard++;
      }
    }

    // A knock is a hit into a *wall*, not a floor. Collected and capped the
    // same way, because a shelf sliding sideways is eight boxes at once and
    // eight knocks is a click. One clock per body, so a rule holding a crate
    // against a wall gets a knock and then silence rather than a buzz.
    var knocks = [];
    for (var i = 0; i < bodies.length; i++) {
      var b = bodies[i];
      if (b.knock <= 120) continue;
      var e = b.e;
      if (e.knockAt !== undefined && clock - e.knockAt < KNOCK_COOLDOWN) continue;
      e.knockAt = clock;
      var surface = materialName(b.ksurf);
      // A surface that can break, breaks from the side too — the same fact,
      // the same `breaks:` field, a different direction of arrival.
      var canBreak = b.ksurf && b.ksurf.fields && b.ksurf.fields.breaks;
      if (canBreak && b.knock >= (MATERIALS[surface] || MATERIALS.wood).toughness) {
        b.ksurf.alive = false;
        hear('crack',
             b.ksurf.x + b.ksurf.w / 2,
             b.ksurf.y + b.ksurf.h / 2,
             b.ksurf.z || 0, 1.3, 1, surface);
      }
      var kx = e.x + e.w / 2, ky = e.y + e.h / 2, kz = e.z || 0;
      var kforce = Math.min(1, 0.25 + 0.75 * b.knock / 900);
      var kair = acoustics(kx, ky, kz);
      var kdx = kx - W / 2, kdy = ky - H / 2, kdz = kz - camZ;
      var kloud = kair.through /
        (1 + (kdx * kdx + kdy * kdy + kdz * kdz) / (REF_DISTANCE * REF_DISTANCE)) * kforce;
      if (kloud > 0.01) {
        knocks.push({ x: kx, y: ky, z: kz, force: kforce, surface: surface,
                      soft: (b.ksurf && b.ksurf.give) || 0,
                      pitch: 1 + b.knock / GAME_SPEED_OF_SOUND, loud: kloud });
      }
    }
    if (knocks.length) {
      knocks.sort(function (a, b) { return b.loud - a.loud; });
      var kcap = Math.min(knocks.length, MAX_THUDS);
      for (var i = 0; i < kcap; i++) {
        var k = knocks[i];
        hear(k.soft > 0 ? 'soft' : 'knock', k.x, k.y, k.z, k.force, k.pitch, k.surface);
        if (k.soft > 0) softsHeard++; else knocksHeard++;
      }
    }

    var env = { keys: keys, clock: clock, score: score };
    for (var r = 0; r < G.rules.length; r++) {
      var rule = G.rules[r];
      if (rule.window && (clock < rule.window[0] || clock >= rule.window[1])) continue;
      if (rule.when && !truth(ev(rule.when, env))) continue;
      // `add_score` writes the outer `score` directly. Copying `env.score` back
      // here would undo it every frame, which is exactly what it did.
      run(rule.body, env);
    }

    for (var t = 0; t < toasts.length; t++) toasts[t].life -= dt;
    toasts = toasts.filter(function (t) { return t.life > 0; });
    just = Object.create(null);
  }

  function roundRect(x, y, w, h, r) {
    ctx.beginPath();
    ctx.moveTo(x + r, y);
    ctx.arcTo(x + w, y, x + w, y + h, r);
    ctx.arcTo(x + w, y + h, x, y + h, r);
    ctx.arcTo(x, y + h, x, y, r);
    ctx.arcTo(x, y, x + w, y, r);
    ctx.closePath();
  }

  // ---- hearing ----
  //
  // No audio files: an oscillator, an envelope, and the numbers that make a
  // sound feel located — how far, which side, and what is in the way.
  var actx = null;
  var bus = null;

  function ac() {
    if (actx) return actx;
    var C = window.AudioContext || window.webkitAudioContext;
    if (!C) return null;
    try { actx = new C(); } catch (e) { return null; }
    return actx;
  }

  // Browsers refuse to start audio before a gesture. The first key press is
  // that gesture; calling this from the key handler is what unblocks it.
  function wake() {
    var a = ac();
    if (a && a.state === 'suspended') a.resume();
  }

  // A room, in 0.4 seconds of noise — longer for a bigger level, because it is
  // a bigger room. Reverb is not decoration: it is the only cue that tells you
  // a sound happened *somewhere* rather than in your ear.
  function makeIR(a, scale) {
    var len = Math.floor(a.sampleRate * 0.4 * scale);
    var buf = a.createBuffer(2, len, a.sampleRate);
    for (var ch = 0; ch < 2; ch++) {
      var d = buf.getChannelData(ch);
      for (var i = 0; i < len; i++) {
        var t = i / len;
        d[i] = (Math.random() * 2 - 1) * Math.pow(1 - t, 3.2) * 0.6;
      }
    }
    return buf;
  }

  // Three rooms, because a level is not one room: a closet, a normal room, and
  // the open. The right one is chosen per sound from how far the nearest wall is
  // (see `enclosure`), so the same crate landing sounds tight up close to a wall
  // and open in the middle of a field.
  // Closet, corridor, room, open. A corridor's tail is longer than a room's
  // even though its wall is nearer: it has somewhere to run.
  var ROOM_SCALES = [0.5, 1.6, 1.0, 2.0];

  function audioBus(a) {
    if (bus) return bus;
    var dry = a.createGain();
    dry.gain.value = 1.0;
    dry.connect(a.destination);
    var wet = [];
    for (var i = 0; i < ROOM_SCALES.length; i++) {
      var conv = a.createConvolver();
      conv.buffer = makeIR(a, ROOM_SCALES[i]);
      var send = a.createGain();
      // The reference send. Each voice scales it by what the room gives back
      // (`tailAt`), so a glass room rings and a stone one does not.
      send.gain.value = WET;
      conv.connect(send);
      send.connect(a.destination);
      wet.push(conv);
    }
    bus = { dry: dry, wet: wet };
    return bus;
  }

  var REF_DISTANCE = 260;

  // Doppler, deliberately exaggerated. The real speed of sound is 343 m/s —
  // at this scale 89 000 px/s — and a fall at 900 px/s would shift the pitch by
  // one percent, which no one can hear. 2 400 px/s is the smallest value where
  // a landing sounds like it arrived. It is a game's Doppler, not air's.
  var GAME_SPEED_OF_SOUND = 2400;

  // How many landings one frame may sound, and how quiet is too quiet to play.
  // Same numbers as `kiwi_core::audio`, because a frame with eight boxes landing
  // in it should be a pile falling in both builds, not a click in one.
  var MAX_THUDS = 4;
  // How far a player walks between steps, in px — about two body widths.
  var STEP_LENGTH = 110;
  var AUDIBLE = 0.01;

  // ---- acoustics ----
  //
  // The same model as kiwi-core's `acoustics` module, term for term. A browser
  // build that hears a different room is a different game, so the derivation
  // lives in that file and this is the transcription: how much of the path is
  // solid, and how cheaply the sound can go round what is in the way.
  var WALL_THICKNESS = 48;   // px: the thickness that counts as "half solid"
  var BEND = 220;            // px: the detour at which "round" stops being cheap

  // A box has no material, but a wall and a crate are not the same obstacle.
  // `opacity` is how much of the path it blocks (wood = 1); `absorption` is how
  // much of the top it takes, and it is a *different* number: glass blocks some
  // sound and almost none of the treble, which is why you can hear through a
  // window and not through a door.
  // The same four materials the native build has, with the same four numbers:
  // how much sound they block, how much treble they take, how quickly something
  // sliding on them stops, and how much of an impact comes back.
  // `toughness` is the impact speed at which a surface gives way, in px/s — the
  // same number as `Material::toughness` in the engine. A window is not a wall.
  var MATERIALS = {
    wood:  { opacity: 1.0,  absorption: 1.0,  friction: 1.0,  restitution: 0.12, toughness: 760 },
    stone: { opacity: 1.6,  absorption: 1.05, friction: 1.7,  restitution: 0.03, toughness: 1300 },
    glass: { opacity: 0.35, absorption: 0.3,  friction: 0.3,  restitution: 0.25, toughness: 320 },
    metal: { opacity: 2.2,  absorption: 1.2,  friction: 0.6,  restitution: 0.55, toughness: 1900 }
  };

  function materialName(e) {
    if (!e || !e.fields) return "wood";
    if (e.fields.metal) return "metal";
    if (e.fields.stone) return "stone";
    if (e.fields.glass) return "glass";
    return "wood";
  }

  // What a material sounds like when something hits it: a different waveform
  // per material, not the same thud at a different volume. Stone knocks low and
  // short, metal rings, glass ticks.
  var IMPACTS = {
    wood:  { from: 150,  to: 90,   ms: 140, level: 0.26, type: "triangle" },
    stone: { from: 105,  to: 58,   ms: 110, level: 0.22, type: "triangle" },
    glass: { from: 1400, to: 1050, ms: 80,  level: 0.14, type: "sine" },
    metal: { from: 620,  to: 540,  ms: 300, level: 0.20, type: "sine" }
  };

  // What a material sounds like when it *fails*: longer and dirtier than being
  // hit, because a wall coming apart is not a knock.
  var CRACKS = {
    wood:  { from: 520,  to: 180,  ms: 220, level: 0.34, type: "sawtooth" },
    stone: { from: 180,  to: 70,   ms: 280, level: 0.38, type: "square" },
    glass: { from: 2600, to: 1500, ms: 340, level: 0.28, type: "sine" },
    metal: { from: 380,  to: 260,  ms: 460, level: 0.32, type: "sawtooth" }
  };

  // A step is the same event as a landing, smaller: higher and shorter. The
  // table is `Material::step` in kiwi-core.
  var STEPS = {
    wood:  { from: 210,  to: 120,  ms: 70,  level: 0.30, type: "triangle" },
    stone: { from: 160,  to: 90,   ms: 60,  level: 0.28, type: "triangle" },
    glass: { from: 1800, to: 1400, ms: 45,  level: 0.16, type: "sine" },
    metal: { from: 900,  to: 800,  ms: 130, level: 0.22, type: "sine" }
  };

  // A *sideways* hit: a crate shoved into a wall, a bag clipping a post. Same
  // surface, same place, different event — an edge touches, so it is shorter
  // and higher than a landing. The table is `Material::knock` in kiwi-core.
  var KNOCKS = {
    wood:  { from: 320,  to: 170,  ms: 55,  level: 0.30, type: "triangle" },
    stone: { from: 240,  to: 130,  ms: 45,  level: 0.28, type: "triangle" },
    glass: { from: 2100, to: 1600, ms: 35,  level: 0.18, type: "sine" },
    metal: { from: 1100, to: 980,  ms: 120, level: 0.24, type: "sine" }
  };

  // How long a body must be quiet before its next knock counts. A rule that
  // drives a body into a wall rewrites its speed every frame; without one clock
  // per body the wall would answer sixty times a second.
  var KNOCK_COOLDOWN = 0.12;
  var knocksHeard = 0;

  // A surface that gives has one dull whump, not four material knocks. A
  // cushion swallows the click whatever it is made of; `Material::soft` in
  // kiwi-core is the single source of these numbers.
  var SOFT = { from: 96, to: 46, ms: 170, level: 0.30, type: "triangle" };
  var softsHeard = 0;
  var DENT_HEAL = 2.6;

  function materialOf(e) {
    var f = e.fields || {};
    if (f.metal) return MATERIALS.metal;
    if (f.stone) return MATERIALS.stone;
    if (f.glass) return MATERIALS.glass;
    return MATERIALS.wood;
  }

  function dist3(a, b) {
    var dx = a[0] - b[0], dy = a[1] - b[1], dz = a[2] - b[2];
    return Math.sqrt(dx * dx + dy * dy + dz * dz);
  }

  // The span of the segment a→b inside the box (centre c, half-size h), as
  // [t0, t1], or null when the segment misses. Slab method, same as the
  // solver's AABB test.
  function crossing(a, b, c, h) {
    var t0 = 0, t1 = 1;
    for (var k = 0; k < 3; k++) {
      var dir = b[k] - a[k];
      if (Math.abs(dir) < 1e-6) {
        if (a[k] < c[k] - h[k] || a[k] > c[k] + h[k]) return null;
        continue;
      }
      var ta = (c[k] - h[k] - a[k]) / dir;
      var tb = (c[k] + h[k] - a[k]) / dir;
      if (ta > tb) { var tmp = ta; ta = tb; tb = tmp; }
      if (ta > t0) t0 = ta;
      if (tb < t1) t1 = tb;
      if (t0 > t1) return null;
    }
    return [t0, t1];
  }

  // How far the nearest wall is from the ear, in px. Measured in x and z only,
  // and only against boxes at the ear's height: the floor is not a wall, or every
  // side-on level in the world would be a closet. `OPEN` is a field, not a
  // mathematical accident.
  var OPEN_ROOM = 600;

  function enclosure(x, y, z) {
    var ear = [W / 2, H / 2, camZ];
    var point = [x, y, z];
    var nearest = OPEN_ROOM;
    for (var i = 0; i < ents.length; i++) {
      var e = ents[i];
      if (!e.alive || !e.still || !(e.w > 0)) continue;
      var c = [e.x + e.w / 2, e.y + e.h / 2, e.z || 0];
      var h = [e.w / 2, e.h / 2, (e.d || 0) / 2];
      if (point[1] < c[1] - h[1] || point[1] > c[1] + h[1]) continue;
      var d2 = 0;
      for (var k = 0; k < 3; k += 2) {
        var lo = c[k] - h[k], hi = c[k] + h[k];
        var over = point[k] < lo ? lo - point[k] : (point[k] > hi ? point[k] - hi : 0);
        d2 += over * over;
      }
      var d = Math.sqrt(d2);
      if (d < nearest) nearest = d;
    }
    return nearest;
  }

  // The nearest surface along a ray, and what it is made of. A distance sizes a
  // room; it cannot colour one.
  //
  // `any_height` is what a ceiling and a floor need: a horizontal ray must only
  // see walls at the ear's height, or the floor — which runs the length of the
  // level — ends every one of them 20 px away, while a vertical ray is *for* the
  // floor and the ceiling and must be allowed to leave the ear's own band.
  function rayHit(from, to, anyHeight) {
    var best = null;
    for (var i = 0; i < ents.length; i++) {
      var e = ents[i];
      if (!e.alive || !e.still || !(e.w > 0)) continue;
      var c = [e.x + e.w / 2, e.y + e.h / 2, e.z || 0];
      var h = [e.w / 2, e.h / 2, (e.d || 0) / 2];
      if (!anyHeight && (from[1] < c[1] - h[1] || from[1] > c[1] + h[1])) continue;
      var span = crossing(from, to, c, h);
      if (!span) continue;
      var d = Math.min(OPEN_ROOM, span[0] * OPEN_ROOM);
      if (!best || d < best.d) best = { d: d, mat: materialOf(e) };
    }
    return best;
  }

  function facingAt(from, dx, dz) {
    return rayHit(from, [from[0] + dx * OPEN_ROOM, from[1], from[2] + dz * OPEN_ROOM], false);
  }

  // How far a horizontal ray gets before it meets a wall, capped at OPEN_ROOM.
  // The same segment test the solver uses, against walls at the ear's height.
  function freePath(from, dx, dz) {
    var hit = facingAt(from, dx, dz);
    return hit ? hit.d : OPEN_ROOM;
  }

  // What the room does to the tail — which is not what one wall does to the
  // direct sound. The four surfaces the ear stands between, weighted by how
  // near they are: a glass room keeps the tail bright and gives it back, a stone
  // room swallows most of it and returns the rest low.
  var WET = 0.22;

  function tailAt(x, y, z) {
    var ear = [x, y, z];
    var weight = 0, dark = 0;
    var hits = [];
    var dirs = [[1, 0], [-1, 0], [0, 1], [0, -1]];
    for (var i = 0; i < dirs.length; i++) {
      var h = facingAt(ear, dirs[i][0], dirs[i][1]);
      if (h) hits.push(h);
    }
    // Six surfaces, not four: the floor you stand on and the ceiling above are
    // part of the room, and a glass one of either sounds different from stone.
    hits.push(rayHit(ear, [x, y - OPEN_ROOM, z], true));
    hits.push(rayHit(ear, [x, y + OPEN_ROOM, z], true));
    for (var i = 0; i < hits.length; i++) {
      if (!hits[i]) continue;
      var w = 1 / (1 + Math.pow(hits[i].d / 220, 2));
      weight += w;
      dark += w * Math.min(1, Math.max(0, (hits[i].mat.absorption - 0.2) / 1.6));
    }
    if (weight < 1e-3) return { send: 0.45, dull: 0.3 };
    dark /= weight;
    var enclosed = weight / (weight + 1);
    return { send: (0.55 + 0.75 * (1 - dark)) * (0.6 + 0.4 * enclosed), dull: dark };
  }

  // Which of the four rooms this is. One number cannot tell a cupboard from a
  // corridor: a cupboard is walled in every direction, a corridor is walled in
  // across one axis and open along the other. So it looks both ways down both
  // axes, and the pair of numbers decides.
  function roomAt(x, y, z) {
    var ear = [x, y, z];
    var px = freePath(ear, 1, 0), nx = freePath(ear, -1, 0);
    var pz = freePath(ear, 0, 1), nz = freePath(ear, 0, -1);
    var near = Math.min(px, nx, pz, nz);
    var far = Math.max(px, nx, pz, nz);
    var xOpen = Math.min(px, nx), zOpen = Math.min(pz, nz);
    var xNear = Math.max(px, nx), zNear = Math.max(pz, nz);
    if (far < 120) return 0;                       // walled in: a cupboard
    if ((xOpen > 300 && zNear < 150) || (zOpen > 300 && xNear < 150)) return 1;
    if (near < 280) return 2;                      // an ordinary room
    return 3;                                      // a field
  }

  // What the level does to a sound on its way from (x, y, z) to the ear.
  function acoustics(x, y, z) {
    var a = [W / 2, H / 2, camZ];
    var b = [x, y, z];
    var L = dist3(a, b);
    if (L < 1e-3) return { through: 1, dull: 0 };

    var solid = 0, thick = 0, detour = Infinity;
    for (var i = 0; i < ents.length; i++) {
      var e = ents[i];
      if (!e.alive || !e.still || !(e.w > 0)) continue;
      var c = [e.x + e.w / 2, e.y + e.h / 2, e.z || 0];
      var h = [e.w / 2, e.h / 2, (e.d || 0) / 2];
      var span = crossing(a, b, c, h);
      if (!span) continue;

      // How much of this path was that material rather than air. A wall you
      // cross for 20 px is not the same obstacle as one you go straight through,
      // and stone is not wood.
      var inside = (span[1] - span[0]) * L;
      var share = inside / (inside + WALL_THICKNESS);
      var mat = materialOf(e);
      var blocked = Math.min(0.98, share * mat.opacity);
      var absorbed = Math.min(0.98, share * mat.absorption);
      solid = 1 - (1 - solid) * (1 - blocked);
      thick = 1 - (1 - thick) * (1 - absorbed);

      // And the shortest way round it: the nearest corner. That detour is what
      // diffraction gives back — a crate has one of 5 px and is transparent, a
      // room-sized wall has one of 400 px and is not.
      for (var k = 0; k < 8; k++) {
        var corner = [
          c[0] + ((k & 1) ? h[0] : -h[0]),
          c[1] + ((k & 2) ? h[1] : -h[1]),
          c[2] + ((k & 4) ? h[2] : -h[2])
        ];
        var around = dist3(a, corner) + dist3(corner, b) - L;
        if (around < detour) detour = around;
      }
    }

    if (solid <= 1e-4) return { through: 1, dull: 0 };
    var bend = 1 / (1 + Math.pow(Math.max(0, detour) / BEND, 2));
    return {
      through: Math.min(1, (1 - solid) + solid * bend),
      dull: Math.min(1, Math.max(0, thick * (1 - 0.55 * bend)))
    };
  }

  // The first reflection off a wall: image-source at first order. Mirror the
  // sound across a wall's near face; the straight line from the ear to the
  // mirror is the path the bounce took. The earliest surviving reflection wins,
  // because that is the one you hear as a separate event.
  var ECHO_SPEED = 2400;
  var MAX_ECHOES = 3;
  var MAX_ORDER = 3;
  // Higher bounces use only the nearest few surfaces: permutations grow
  // factorially, and far walls only ever land in the tail.
  var NEAR_WALLS = 5;
  var NEAR_TRIPLE = 4;

  // Every box a sound can bounce off, minus the one it is inside: a thing does
  // not reflect off itself.
  function echoSurfaces(src) {
    var list = [];
    for (var i = 0; i < ents.length; i++) {
      var e = ents[i];
      if (!e.alive || !e.still || !(e.w > 0)) continue;
      var c = [e.x + e.w / 2, e.y + e.h / 2, e.z || 0];
      var h = [e.w / 2, e.h / 2, (e.d || 0) / 2];
      if (Math.abs(src[0] - c[0]) <= h[0] + 1 &&
          Math.abs(src[1] - c[1]) <= h[1] + 1 &&
          Math.abs(src[2] - c[2]) <= h[2] + 1) continue;
      list.push({ c: c, h: h, mat: materialOf(e) });
    }
    return list;
  }

  // Distance from a point to a box, zero inside: how close a wall is to the
  // sound, for picking which ones are worth pairing up.
  function boxGap(w, p) {
    var d = 0;
    for (var k = 0; k < 3; k++) {
      var lo = w.c[k] - w.h[k], hi = w.c[k] + w.h[k];
      var out = Math.max(0, lo - p[k], p[k] - hi);
      d += out * out;
    }
    return Math.sqrt(d);
  }

  function lerp3(a, b, t) {
    return [a[0] + (b[0] - a[0]) * t,
            a[1] + (b[1] - a[1]) * t,
            a[2] + (b[2] - a[2]) * t];
  }

  // One bounce per surface, loudest first: a corridor answers from both walls,
  // and twelve surfaces must not answer twelve times.
  function firstEchoes(ear, src, walls) {
    var direct = dist3(ear, src);
    var found = [];
    for (var i = 0; i < walls.length; i++) {
      var w = walls[i];
      var best = null;
      for (var k = 0; k < 3; k += 2) {
        for (var side = -1; side <= 1; side += 2) {
          var face = w.c[k] + side * w.h[k];
          var mirror = [src[0], src[1], src[2]];
          mirror[k] = 2 * face - src[k];
          var span = crossing(ear, mirror, w.c, w.h);
          if (!span) continue;
          var path = dist3(ear, mirror);
          if (path <= direct + 1) continue;
          var delay = (path - direct) / ECHO_SPEED;
          if (delay < 0.004 || delay > 0.28) continue;
          var absorb = 0.18 * w.mat.absorption;
          var loud = 0.5 * (direct / path) * Math.max(0, 1 - absorb);
          if (loud < 0.02) continue;
          if (best && best.gain >= loud) continue;
          var t0 = span[0];
          best = {
            at: lerp3(ear, mirror, t0),
            delay: delay,
            gain: loud,
            dull: Math.min(0.6, absorb * 2),
            order: 1
          };
        }
      }
      if (best) found.push(best);
    }
    found.sort(function (a, b) { return b.gain - a.gain; });
    return found;
  }

  // Higher orders use the same image-source rule: mirror the source across the
  // surfaces in reverse travel order, then walk the unfolded line back to the
  // source. The face and occlusion checks are per segment, not per candidate.
  function lateEchoes(ear, src, walls, budget, order) {
    var direct = dist3(ear, src), found = [];
    if (walls.length < order) return found;
    var near = walls.map(function (w, i) { return i; }).sort(function (a, b) {
      return boxGap(walls[a], src) - boxGap(walls[b], src);
    }).slice(0, order === 3 ? NEAR_TRIPLE : NEAR_WALLS);
    var chosen = [], used = [];
    var faces = [[0, -1], [0, 1], [2, -1], [2, 1]];
    function walk() {
      if (chosen.length < order) {
        for (var i = 0; i < near.length; i++) {
          if (used[near[i]]) continue;
          used[near[i]] = true; chosen.push(near[i]);
          walk();
          chosen.pop(); used[near[i]] = false;
        }
        return;
      }
      for (var code = 0; code < Math.pow(4, order); code++) {
        var bits = code, picked = [], image = src.slice();
        for (var k = 0; k < order; k++) {
          picked.push(faces[bits & 3]); bits >>= 2;
        }
        for (var k = order - 1; k >= 0; k--) {
          var w = walls[chosen[k]], f = picked[k], face = w.c[f[0]] + f[1] * w.h[f[0]];
          image[f[0]] = 2 * face - image[f[0]];
        }
        var from = ear, path = 0, segments = [], points = [], valid = true;
        for (var k = 0; k < order; k++) {
          var w = walls[chosen[k]], f = picked[k], face = w.c[f[0]] + f[1] * w.h[f[0]];
          var span = crossing(from, image, w.c, w.h);
          if (!span) { valid = false; break; }
          var at = lerp3(from, image, span[0]);
          if (Math.abs(at[f[0]] - face) > 1.5) { valid = false; break; }
          path += dist3(from, at); segments.push([from, at]); points.push(at); from = at;
          image[f[0]] = 2 * face - image[f[0]];
        }
        if (!valid) continue;
        path += dist3(from, src); segments.push([from, src]);
        var delay = (path - direct) / ECHO_SPEED;
        if (delay < 0.004 || delay > 0.5 || inTheWay(walls, chosen, segments)) continue;
        var loud = Math.pow(0.5, order - 1) * direct / path, dull = 0;
        for (var k = 0; k < order; k++) {
          var absorb = 0.18 * walls[chosen[k]].mat.absorption;
          loud *= Math.max(0, 1 - absorb); dull += absorb * 4;
        }
        if (loud < 0.008) continue;
        found.push({ at: points[0], delay: delay, gain: loud,
          dull: Math.min(order === 2 ? 0.75 : 0.85, dull), order: order });
      }
    }
    walk();
    found.sort(function (a, b) { return b.gain - a.gain; });
    return found.slice(0, budget);
  }

  // Does any wall that did not take part stand across one of these segments?
  function inTheWay(walls, used, segments) {
    for (var i = 0; i < walls.length; i++) {
      if (used.indexOf(i) >= 0) continue;
      for (var s = 0; s < segments.length; s++) {
        if (crossing(segments[s][0], segments[s][1], walls[i].c, walls[i].h)) return true;
      }
    }
    return false;
  }

  function echoesAt(x, y, z) {
    var ear = [W / 2, H / 2, camZ];
    var src = [x, y, z || 0];
    var direct = dist3(ear, src);
    if (direct < 1) return [];
    var walls = echoSurfaces(src);
    var found = firstEchoes(ear, src, walls).slice(0, MAX_ECHOES);
    // Lower orders always get first claim on the voice budget. Only a spare
    // slot pays for a longer path; a fourth voice is never added for it.
    for (var order = 2; order <= MAX_ORDER && found.length < MAX_ECHOES; order++) {
      found = found.concat(lateEchoes(ear, src, walls, MAX_ECHOES - found.length, order));
    }
    return found;
  }


  function hear(kind, x, y, z, force, pitch, material) {
    var a = ac();
    if (!a) return;
    wake();

    var dx = x - W / 2, dy = y - H / 2, dz = (z || 0) - camZ;
    var d = Math.sqrt(dx * dx + dy * dy + dz * dz);
    // Inverse square from a reference distance. Never infinite at zero.
    var gain = 1 / (1 + Math.pow(d / REF_DISTANCE, 2));

    // A wall does two things to a sound: it makes it quieter, and it takes the
    // top off it. Both come from the same geometry, because both are the same
    // physical event — and both fade rather than switch, so walking out from
    // behind a wall gives the highs back gradually.
    var air = acoustics(x, y, z);
    gain *= air.through;
    // 20 kHz in the open, 500 Hz in the middle of a shadow: two and a half
    // decades of "muffled", which is as far as one biquad can honestly go.
    // A soft surface is dull even in the open: it swallows the treble the
    // same way a wall does, without needing a wall.
    var cutoff = 20000 * Math.pow(0.025, air.dull + (kind === 'soft' ? 0.45 : 0));

    // A sound to the right is louder in the right ear. 400 px is roughly where
    // the pan reaches full, which is the width of the screen.
    var pan = Math.max(-1, Math.min(1, dx / 400));
    if (force) gain *= force;
    if (gain < 0.004) return;

    var t = a.currentTime;
    var out = audioBus(a);
    var p = pitch || 1;
    var room = roomAt(W / 2, H / 2, camZ);
    // The room's answer, computed once per sound: how much comes back and how
    // dark it is. Not the same question as how muffled the path was.
    var roomTail = tailAt(W / 2, H / 2, camZ);
    var heard = 1 - (1 - air.dull) * (1 - roomTail.dull);

    function voice(f0, f1, ms, type, level, delay, panAt, cutoffAt) {
      var o = a.createOscillator(), g = a.createGain(), f = a.createBiquadFilter();
      o.type = type;
      o.frequency.setValueAtTime(f0 * p, t + delay);
      o.frequency.exponentialRampToValueAtTime(Math.max(20, f1 * p), t + delay + ms / 1000);
      // An exponential envelope is what turns a click into a sound.
      g.gain.setValueAtTime(0.0001, t + delay);
      g.gain.exponentialRampToValueAtTime(level, t + delay + 0.008);
      g.gain.exponentialRampToValueAtTime(0.0001, t + delay + ms / 1000);
      f.type = 'lowpass';
      f.frequency.value = cutoffAt === undefined ? cutoff : cutoffAt;
      o.connect(g); g.connect(f);

      var tail = f;
      if (a.createStereoPanner) {
        // Not `p`: that name belongs to the pitch, and `var` would shadow it
        // inside this function — every frequency would be NaN and the sound
        // would silently keep the oscillator's default.
        var panNode = a.createStereoPanner();
        panNode.pan.value = panAt === undefined ? pan : panAt;
        f.connect(panNode);
        tail = panNode;
      }
      tail.connect(out.dry);
      // The tail is its own filter: a muffled path and a dead room are
      // different events, and they compose rather than add.
      var wf = a.createBiquadFilter();
      wf.type = 'lowpass';
      wf.frequency.value = 20000 * Math.pow(0.025, heard);
      var wg = a.createGain();
      wg.gain.value = roomTail.send;
      tail.connect(wf);
      wf.connect(wg);
      wg.connect(out.wet[room]);
      o.start(t + delay);
      o.stop(t + delay + ms / 1000 + 0.02);
    }

    if (kind === 'jump') {
      voice(420, 660, 130, 'sine', gain * 0.22, 0);
    } else if (kind === 'land') {
      var im = IMPACTS[material] || IMPACTS.wood;
      voice(im.from, im.to, im.ms, im.type, gain * im.level, 0);
    } else if (kind === 'soft') {
      voice(SOFT.from, SOFT.to, SOFT.ms, SOFT.type, gain * SOFT.level, 0);
    } else if (kind === 'knock') {
      var kn = KNOCKS[material] || KNOCKS.wood;
      voice(kn.from, kn.to, kn.ms, kn.type, gain * kn.level, 0);
    } else if (kind === 'crack') {
      var cr = CRACKS[material] || CRACKS.wood;
      voice(cr.from, cr.to, cr.ms, cr.type, gain * cr.level, 0);
    } else if (kind === 'step') {
      var st = STEPS[material] || STEPS.wood;
      voice(st.from, st.to, st.ms, st.type, gain * st.level, 0);
    } else {
      voice(880, 880, 60, 'square', gain * 0.09, 0);
      voice(1320, 1320, 90, 'square', gain * 0.09, 0.06);
    }

    // And the wall answers. A separate voice at the bounce point, panned from
    // where it bounced, through the same room — because a reflection you hear
    // in the middle of your head is a delay effect, not a room.
    var echoes = echoesAt(x, y, z);
    for (var n = 0; n < echoes.length; n++) {
      var echo = echoes[n];
      var ex = echo.at[0] - W / 2;
      var epan = Math.max(-1, Math.min(1, ex / 400));
      var ecut = cutoff * 0.7;
      var egain = gain * echo.gain;
      if (kind === 'land') {
        var em = IMPACTS[material] || IMPACTS.wood;
        voice(em.from, em.to, em.ms, em.type, egain * em.level, echo.delay, epan, ecut);
      } else if (kind === 'soft') {
        voice(SOFT.from, SOFT.to, SOFT.ms, SOFT.type, egain * SOFT.level, echo.delay, epan, ecut);
      } else if (kind === 'knock') {
        var ek = KNOCKS[material] || KNOCKS.wood;
        voice(ek.from, ek.to, ek.ms, ek.type, egain * ek.level, echo.delay, epan, ecut);
      } else if (kind === 'jump') {
        voice(420, 660, 130, 'sine', egain * 0.22, echo.delay, epan, ecut);
      } else {
        voice(880, 880, 60, 'square', egain * 0.09, echo.delay, epan, ecut);
      }
    }
  }

  // ---- seeing ----
  //
  // The camera is exactly far enough that a pixel at z = 0 is a pixel on
  // screen: the same rule kiwi-core uses, so both targets frame a 3D scene the
  // same way. Positive z is nearer the viewer, so it draws bigger.
  var FOV = Math.PI / 4;
  var CAM = (H / 2) / Math.tan(FOV / 2);
  var camX = 0, camZ = 0;

  function proj(x, y, z) {
    var s = CAM / Math.max(1, CAM - (z - camZ));
    return { x: W / 2 + (x - camX) * s, y: H / 2 - y * s, s: s };
  }

  // ---- light ----
  //
  // One key light from above, right and in front — the same direction as the
  // DirectionalLight kiwi-core spawns, so the two builds are lit from the same
  // place and a screenshot of one predicts the other.
  //
  // Three terms, and each is there for a reason:
  //   * Lambert diffuse — a face turned away from the light is dark.
  //   * Hemisphere ambient — a face pointing up catches more sky.
  //   * Blinn-Phong highlight — a box reads as a solid, not a folded drawing.
  //   * Distance haze — far things wash toward the background, which is how
  //     depth is read in a real scene that has air in it.
  var LIGHT = (function () {
    var l = [0.4, 0.9, 1.2];
    var n = Math.sqrt(l[0] * l[0] + l[1] * l[1] + l[2] * l[2]);
    return [l[0] / n, l[1] / n, l[2] / n];
  })();
  var HALF = (function () {
    // Halfway between the light and the eye (0,0,1): the vector a highlight is
    // measured against.
    var h = [LIGHT[0], LIGHT[1], LIGHT[2] + 1];
    var n = Math.sqrt(h[0] * h[0] + h[1] * h[1] + h[2] * h[2]);
    return [h[0] / n, h[1] / n, h[2] / n];
  })();

  function rgbOf(hex) {
    var h = String(hex).replace('#', '');
    if (h.length !== 6) return null;
    var n = parseInt(h, 16);
    return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
  }

  function lit(hex, normal, fog) {
    var c = rgbOf(hex) || [255, 255, 255];
    var d = 0, spec = 0, sky = 0.30;
    if (normal) {
      d = normal[0] * LIGHT[0] + normal[1] * LIGHT[1] + normal[2] * LIGHT[2];
      if (d < 0) d = 0;
      sky = 0.28 + 0.14 * normal[1];
      if (d > 0) {
        var s = normal[0] * HALF[0] + normal[1] * HALF[1] + normal[2] * HALF[2];
        if (s > 0) spec = Math.pow(s, 28) * 0.30;
      }
    }
    var k = sky + 0.68 * d;
    var r = c[0] * k + 255 * spec;
    var g = c[1] * k + 255 * spec;
    var b = c[2] * k + 255 * spec;
    if (fog > 0) {
      var bg = rgbOf(G.background || '#f2f5fb') || [242, 245, 251];
      r += (bg[0] - r) * fog;
      g += (bg[1] - g) * fog;
      b += (bg[2] - b) * fog;
    }
    return 'rgb(' + Math.min(255, Math.round(r)) + ',' +
           Math.min(255, Math.round(g)) + ',' +
           Math.min(255, Math.round(b)) + ')';
  }

  // A box is two projected faces plus the four walls between them. Eight
  // corners, five fills — but each fill now takes its colour from its own
  // normal, so the five faces are five different shades for a reason.
  function drawBox(e) {
    var hw = e.w / 2, hh = e.h / 2, hd = e.d / 2;
    var X = e.x + hw - W / 2, Y = H / 2 - (e.y + hh);
    var z = e.z || 0;
    // `spins` on a box is a turn around the vertical axis, not a flat spin.
    // Rotate the eight corners in world space, then project.
    var ca = Math.cos(e.angle || 0), sa = Math.sin(e.angle || 0);
    function turn(dx, dz) { return [dx * ca + dz * sa, -dx * sa + dz * ca]; }

    var fog = G.is3d
      ? Math.max(0, Math.min(0.35, (CAM - (z - camZ) - 750) / 1800))
      : 0;

    var sides = [[-hw, -hh], [hw, -hh], [hw, hh], [-hw, hh]];
    var near = [], far = [];
    for (var i = 0; i < 4; i++) {
      var a = turn(sides[i][0], hd);
      near[i] = proj(X + a[0], Y + sides[i][1], z + a[1]);
      var b = turn(sides[i][0], -hd);
      far[i] = proj(X + b[0], Y + sides[i][1], z + b[1]);
    }

    // Wall normals, in the box's own frame: bottom, right, top, left.
    var walls = [[0, -1, 0], [1, 0, 0], [0, 1, 0], [-1, 0, 0]];
    for (var i = 0; i < 4; i++) {
      var j = (i + 1) % 4;
      var w = walls[i], r = turn(w[0], w[2]);
      ctx.beginPath();
      ctx.moveTo(near[i].x, near[i].y); ctx.lineTo(near[j].x, near[j].y);
      ctx.lineTo(far[j].x, far[j].y); ctx.lineTo(far[i].x, far[i].y);
      ctx.closePath();
      ctx.fillStyle = lit(e.color, [r[0], w[1], r[1]], fog);
      ctx.fill();
    }

    // The face toward the viewer, straight on.
    var f = turn(0, 1);
    ctx.beginPath();
    ctx.moveTo(near[0].x, near[0].y);
    for (var k = 1; k < 4; k++) ctx.lineTo(near[k].x, near[k].y);
    ctx.closePath();
    ctx.fillStyle = lit(e.color, [f[0], 0, f[1]], fog);
    ctx.fill();
    ctx.strokeStyle = lit(e.color, [f[0], 0, f[1]], fog);
    ctx.lineWidth = 1;
    ctx.stroke();
  }

  function draw() {
    ctx.fillStyle = G.background || '#f2f5fb';
    ctx.fillRect(0, 0, W, H);

    // Far to near, so a nearer box covers a farther one. A flat scene has no
    // depth to sort: copying and sorting the list there is a per-frame tax on
    // every game that never asked for 3D.
    var order = G.is3d
      ? ents.slice().sort(function (a, b) {
          return (a.z - (a.d || 0) / 2) - (b.z - (b.d || 0) / 2);
        })
      : ents;

    for (var i = 0; i < order.length; i++) {
      var e = order[i];
      if (!e.alive) continue;
      if (e.d) {
        drawBox(e);
      } else if (e.w && e.h) {
        ctx.save();
        var p = proj(e.x + e.w / 2 - W / 2, H / 2 - (e.y + e.h / 2), e.z);
        var sc = G.is3d ? p.s : 1;
        ctx.translate(p.x, p.y);
        if (e.angle) ctx.rotate(e.angle);
        ctx.fillStyle = e.color;
        roundRect(-e.w * sc / 2, -e.h * sc / 2, e.w * sc, e.h * sc, Math.min(8, e.w * sc / 4));
        ctx.fill();
        ctx.restore();
      }
      if (e.text) {
        ctx.fillStyle = '#3c4a5a';
        ctx.font = '600 20px ui-sans-serif, system-ui, sans-serif';
        ctx.textBaseline = 'top';
        ctx.fillText(e.text, e.x, e.y);
      }
    }

    ctx.fillStyle = '#17232e';
    ctx.font = '700 22px ui-sans-serif, system-ui, sans-serif';
    ctx.textBaseline = 'top';
    ctx.fillText(String(score), 20, 18);

    for (var t = 0; t < toasts.length; t++) {
      var msg = toasts[t];
      ctx.globalAlpha = Math.min(1, msg.life * 2);
      ctx.fillStyle = '#17a34a';
      ctx.font = '600 18px ui-sans-serif, system-ui, sans-serif';
      ctx.fillText(msg.text, 20, 52 + t * 24);
      ctx.globalAlpha = 1;
    }
  }

  var FIXED = 1 / 120, acc = 0, last = 0;
  function frame(now) {
    if (!last) last = now;
    var dt = Math.min(0.25, (now - last) / 1000);
    last = now;
    acc += dt;
    var guard = 0;
    while (acc >= FIXED && guard < 8) { step(FIXED); acc -= FIXED; guard++; }
    if (guard >= 8) acc = 0;
    draw();
    requestAnimationFrame(frame);
  }

  // A read-only window onto the world, for tools/ and for a browser console.
  // It is the only thing the page exports, and it cannot change anything.
  // A read-only view for tooling. `acoustics` is here because a room cannot be
  // seen in a screenshot: a headless test has to be able to ask the page what
  // it would hear, or "sound is occluded" is a claim with no evidence.
  window.kiwi = {
    ents: function () { return ents; },
    score: function () { return score; },
    units: function () { return { w: W, h: H, is3d: !!G.is3d }; },
    acoustics: function (x, y, z) { return acoustics(x, y, z); },
    enclosure: function (x, y, z) { return enclosure(x, y, z); },
    room: function (x, y, z) { return roomAt(x, y, z); },
    tail: function (x, y, z) { return tailAt(x, y, z); },
    echo: function (x, y, z) { return echoesAt(x, y, z)[0] || null; },
    echoes: function (x, y, z) { return echoesAt(x, y, z); },
    reflections: function (x, y, z, order) {
      var src = [x, y, z || 0];
      return lateEchoes([W / 2, H / 2, camZ], src, echoSurfaces(src), 3, order || 2);
    },
    steps: function (name) {
      if (!name) return stepsTaken;
      var e = named(name);
      return e ? (e.steps || 0) : 0;
    },
    knocks: function () { return knocksHeard; },
    softs: function () { return softsHeard; },
    dent: function (name) {
      var e = named(name);
      return e && e.dent ? e.dent.slice() : null;
    },
    hear: function (kind, x, y, z, force, pitch, material) {
      hear(kind, x, y, z, force, pitch, material);
    }
  };

  restart();
  requestAnimationFrame(frame);
})();
"##;
