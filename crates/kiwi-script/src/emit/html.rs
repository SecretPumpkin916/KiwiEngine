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

  var keys = {
    held: function (k) { return !!held[k]; },
    pressed: function (k) { return !!just[k]; },
    released: function (k) { return !held[k]; }
  };

  function restart() {
    ents = G.things.map(function (t) {
      var f = t.fields || {};
      var isCube = !!(f.body && f.body.call === 'cube');
      var sq = f.body && (f.body.call === 'square' || isCube) ? f.body.args : null;
      var e = {
        part: t.part, name: t.part,
        x: t.at[0], y: t.at[1],
        z: typeof t.z === 'number' ? t.z : 0,
        vx: 0, vy: 0, zspeed: typeof f.zspeed === 'number' ? f.zspeed : 0,
        w: sq ? sq[0] : 0, h: sq ? sq[1] : 0,
        d: isCube ? sq[2] : 0,
        color: sq ? sq[isCube ? 3 : 2] : '#ffffff',
        fall: typeof f.fall === 'number' ? f.fall : 0,
        speed: typeof f.speed === 'number' ? f.speed : 0,
        still: !!f.ground || !!f.solid,
        player: !!f.player, spins: !!f.spins, edible: !!f.edible,
        text: typeof f.text === 'string' ? f.text : null,
        on_ground: false, alive: true, angle: 0, fields: f
      };
      return e;
    });
    score = 0; clock = 0; toasts = []; camX = 0; camZ = 0;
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
          args[0].vy = -(args[1] || 0);
          hear('jump', args[0].x + (args[0].w || 0) / 2,
               args[0].y + (args[0].h || 0) / 2, args[0].z);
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
  // here y points down, so gravity is +y and "landed" is the bottom edge
  // meeting a top edge. Sub-stepping lives inside `solveBox`, which is why a
  // slow frame cannot tunnel a fast fall through a thin floor.
  var MAX_STEP = 1 / 240, MAX_FALL = 1400;

  function solidAt(e) {
    return {
      x: e.x + e.w / 2, y: e.y + e.h / 2, z: e.z || 0,
      hw: e.w / 2, hh: e.h / 2, hd: (e.d || 0) / 2
    };
  }

  // An axis with no extent on either box cannot separate them: a flat game has
  // zero thickness in z, and pretending otherwise makes every pair of boxes
  // miss each other entirely.
  function hit(cx, cy, cz, hw, hh, hd, s) {
    var ax = hw + s.hw, ay = hh + s.hh, az = hd + s.hd;
    if (ax > 0 && Math.abs(cx - s.x) >= ax - 1e-4) return false;
    if (ay > 0 && Math.abs(cy - s.y) >= ay - 1e-4) return false;
    if (az > 0 && Math.abs(cz - s.z) >= az - 1e-4) return false;
    return true;
  }

  function solveBox(cx, cy, cz, hw, hh, hd, vx, vy, vz, solids, dt, bounce) {
    var steps = Math.max(1, Math.min(256, Math.ceil(dt / MAX_STEP)));
    var h = dt / steps, grounded = false;
    for (var st = 0; st < steps; st++) {
      // x, then z, then y. Each axis resolved alone: that is why standing on a
      // floor while walking along it does not catch on the floor's corner.
      if (vx !== 0) {
        var bx = cx; cx += vx * h;
        for (var i = 0; i < solids.length; i++) {
          var s = solids[i];
          if (!hit(cx, cy, cz, hw, hh, hd, s)) continue;
          cx = bx <= s.x ? s.x - s.hw - hw : s.x + s.hw + hw;
          vx = 0;
        }
      }
      if (vz !== 0) {
        var bz = cz; cz += vz * h;
        for (var i = 0; i < solids.length; i++) {
          var s = solids[i];
          if (!hit(cx, cy, cz, hw, hh, hd, s)) continue;
          cz = bz <= s.z ? s.z - s.hd - hd : s.z + s.hd + hd;
          vz = 0;
        }
      }
      if (vy !== 0) {
        var by = cy; cy += vy * h;
        for (var i = 0; i < solids.length; i++) {
          var s = solids[i];
          if (!hit(cx, cy, cz, hw, hh, hd, s)) continue;
          var wasAbove = by <= s.y;
          cy = wasAbove ? s.y - s.hh - hh : s.y + s.hh + hh;
          if (vy > 0 && wasAbove) {
            grounded = true;
            vy = bounce > 0 && vy > 160 ? -vy * bounce : 0;
          } else {
            vy = 0;
          }
        }
      }
    }
    // Resting is not the same as moving. A box on a floor has vy already zero,
    // so it never enters the collision branch; probe just below the feet.
    if (!grounded && vy <= 0) {
      for (var i = 0; i < solids.length; i++) {
        if (hit(cx, cy + 0.01, cz, hw, hh, hd, solids[i])) { grounded = true; break; }
      }
    }
    return { x: cx, y: cy, z: cz, vx: vx, vy: vy, vz: vz, grounded: grounded };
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

    // Coins are not solid: you walk through one to collect it. The player is
    // not solid to itself.
    var solids = [];
    for (var i = 0; i < ents.length; i++) {
      var e = ents[i];
      if (!e.alive || e.edible || e.player || !(e.w > 0) || !(e.h > 0)) continue;
      solids.push(solidAt(e));
    }

    for (var i = 0; i < ents.length; i++) {
      var e = ents[i];
      if (!e.alive) continue;
      // Spinning is visual, not physical: a crate that never moves still turns.
      if (e.spins) e.angle += 1.8 * dt;
      // Only things that can move are integrated. A ground slab has no speed
      // and no gravity, and moving it would push its own collision box around.
      if (!e.player && !(e.fall > 0)) continue;

      var wasGround = e.on_ground;
      e.vx = e.speed;
      if (e.fall) e.vy = Math.min(MAX_FALL, e.vy + e.fall * dt);

      var hw = e.w / 2, hh = e.h / 2, hd = (e.d || 0) / 2;
      var out = solveBox(e.x + hw, e.y + hh, e.z || 0, hw, hh, hd,
                         e.vx, e.vy, e.zspeed || 0, solids, dt, e.fields.bounce || 0);
      e.x = out.x - hw; e.y = out.y - hh; e.z = out.z;
      e.vx = out.vx; e.vy = out.vy; e.zspeed = out.vz;
      e.on_ground = out.grounded;

      // Landing is an event, and the harder the fall the louder it is.
      if (out.grounded && !wasGround && e.player) {
        hear('land', e.x + hw, e.y + hh, e.z, Math.min(1, Math.abs(out.vy) / 900 + 0.25));
      }

      if (G.depthWorld > 0) {
        var lim = G.depthWorld / 2;
        if (e.z > lim) { e.z = lim; e.zspeed = 0; }
        if (e.z < -lim) { e.z = -lim; e.zspeed = 0; }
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
  // No audio files: an oscillator, an envelope, and the two numbers that make
  // a sound feel located — how far away it is, and how far to one side.
  var actx = null;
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

  var REF_DISTANCE = 260;

  function hear(kind, x, y, z, force) {
    var a = ac();
    if (!a) return;
    wake();
    var dx = x - W / 2, dy = y - H / 2, dz = (z || 0) - camZ;
    var d = Math.sqrt(dx * dx + dy * dy + dz * dz);
    // Inverse square from a reference distance, the same curve as
    // kiwi-core::audio::attenuate. Never infinite at zero, never zero.
    var gain = 1 / (1 + Math.pow(d / REF_DISTANCE, 2));
    // A sound to the right is louder in the right ear. 400 px is roughly where
    // the pan reaches full, which is the width of the screen.
    var pan = Math.max(-1, Math.min(1, dx / 400));
    if (force) gain *= force;
    if (gain < 0.004) return;

    var t = a.currentTime;
    function voice(f0, f1, ms, type, level, delay) {
      var o = a.createOscillator(), g = a.createGain();
      o.type = type;
      o.frequency.setValueAtTime(f0, t + delay);
      o.frequency.exponentialRampToValueAtTime(Math.max(20, f1), t + delay + ms / 1000);
      // An exponential envelope is what turns a click into a sound.
      g.gain.setValueAtTime(0.0001, t + delay);
      g.gain.exponentialRampToValueAtTime(level, t + delay + 0.008);
      g.gain.exponentialRampToValueAtTime(0.0001, t + delay + ms / 1000);
      var out = g;
      if (a.createStereoPanner) {
        var p = a.createStereoPanner();
        p.pan.value = pan;
        g.connect(p);
        out = p;
      }
      o.connect(g);
      out.connect(a.destination);
      o.start(t + delay);
      o.stop(t + delay + ms / 1000 + 0.02);
    }

    if (kind === 'jump') {
      voice(420, 660, 130, 'sine', gain * 0.22, 0);
    } else if (kind === 'land') {
      voice(150, 90, 150, 'triangle', gain * 0.26, 0);
    } else {
      voice(880, 880, 60, 'square', gain * 0.09, 0);
      voice(1320, 1320, 90, 'square', gain * 0.09, 0.06);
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

  restart();
  requestAnimationFrame(frame);
})();
"##;
