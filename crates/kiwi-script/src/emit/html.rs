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
      case 'add_score': score += args[0] || 0; return score;
      case 'vanish': if (args[0]) args[0].alive = false; return 0;
      case 'jump': if (args[0]) { args[0].vy = -(args[1] || 0); } return 0;
      case 'restart': restart(); return 0;
      case 'random': return Math.random() * (args[0] || 1);
      default: return 0;
    }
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

    for (var i = 0; i < ents.length; i++) {
      var e = ents[i];
      e.vx = e.speed;
      if (e.fall) e.vy += e.fall * dt;
      e.x += e.vx * dt;
      e.y += e.vy * dt;
      e.z += e.zspeed * dt;
      if (G.depthWorld > 0) {
        var lim = G.depthWorld / 2;
        if (e.z > lim) { e.z = lim; e.zspeed = 0; }
        if (e.z < -lim) { e.z = -lim; e.zspeed = 0; }
      }
      if (e.spins) e.angle += 1.8 * dt;
      e.on_ground = false;
    }

    for (var a = 0; a < ents.length; a++) {
      var m = ents[a];
      if (!m.alive || !m.fall) continue;
      for (var b = 0; b < ents.length; b++) {
        var s = ents[b];
        if (!s.alive || s === m || !s.still) continue;
        var across = m.x + m.w > s.x && m.x < s.x + s.w;
        if (!across) continue;
        // A floor is only under you if you are over it in depth too.
        var reach = ((m.d || 0) + (s.d || 0)) / 2;
        if (Math.abs((m.z || 0) - (s.z || 0)) > reach) continue;
        var mBottom = m.y + m.h, sTop = s.y;
        if (m.vy >= 0 && mBottom <= sTop + 0.5 && mBottom > sTop - Math.max(30, m.h)) {
          m.y = sTop - m.h;
          m.vy = 0;
          m.on_ground = true;
        }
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

  // ---- seeing in depth ----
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

  function shade(hex, k) {
    var h = String(hex).replace('#', '');
    if (h.length !== 6) return hex;
    var n = parseInt(h, 16);
    return 'rgb(' + Math.round(((n >> 16) & 255) * k) + ',' +
           Math.round(((n >> 8) & 255) * k) + ',' +
           Math.round((n & 255) * k) + ')';
  }

  // A box is two projected faces plus the four sides between them. Eight
  // corners, five fills: enough to read as solid, cheap enough per frame.
  function drawBox(e) {
    var hw = e.w / 2, hh = e.h / 2, hd = e.d / 2;
    var X = e.x + hw - W / 2, Y = H / 2 - (e.y + hh);
    // `spins` on a box is a turn around the vertical axis, not a flat spin.
    // Rotate the eight corners in world space, then project: the silhouette
    // changes the way a turning cube really does.
    var ca = Math.cos(e.angle || 0), sa = Math.sin(e.angle || 0);
    var turn = function (dx, dz) {
      return { x: dx * ca + dz * sa, z: -dx * sa + dz * ca };
    };
    var sides = [[-hw, -hh], [hw, -hh], [hw, hh], [-hw, hh]];
    var f = sides.map(function (p) {
      var r = turn(p[0], hd);
      return proj(X + r.x, Y + p[1], e.z + r.z);
    });
    var b = sides.map(function (p) {
      var r = turn(p[0], -hd);
      return proj(X + r.x, Y + p[1], e.z + r.z);
    });
    for (var i = 0; i < 4; i++) {
      var j = (i + 1) % 4;
      ctx.beginPath();
      ctx.moveTo(f[i].x, f[i].y); ctx.lineTo(f[j].x, f[j].y);
      ctx.lineTo(b[j].x, b[j].y); ctx.lineTo(b[i].x, b[i].y);
      ctx.closePath();
      ctx.fillStyle = shade(e.color, i === 1 ? 0.9 : 0.72);
      ctx.fill();
    }
    ctx.beginPath();
    ctx.moveTo(f[0].x, f[0].y);
    for (var k = 1; k < 4; k++) ctx.lineTo(f[k].x, f[k].y);
    ctx.closePath();
    ctx.fillStyle = e.color;
    ctx.fill();
    ctx.strokeStyle = shade(e.color, 0.62);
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
