//! HTML backend: the same tree, as one file you can double-click.
//!
//! Why this exists: a game description that can only become Bevy Rust is a
//! description of *our* engine. A game description that also becomes a playable
//! web page is a description of a game. Same rules, same semantics, one file,
//! no toolchain on the other side.

use crate::ast::Project;
use crate::gen::json;

pub fn generate(project: &Project) -> String {
    let data = data(project);
    let title = escape_html(&project.scene.name);

    let mut out = SHELL.to_string();
    out = out.replace("__TITLE__", &title);
    out = out.replace("__DATA__", &data);
    out = out.replace("__RUNTIME__", RUNTIME);
    out
}

/// The whole project as one JSON object, matching the IR the JSON target emits.
fn data(project: &Project) -> String {
    let player = project.player_name();
    let s = &project.scene;

    let mut things = Vec::new();
    for t in &s.things {
        things.push(format!(
            "{{\"name\":{},\"x\":{},\"y\":{},\"moves\":{},\"falls\":{},\"square\":{},\"player\":{},\"static\":{},\"spins\":{},\"edible\":{},\"text\":{}}}",
            json::string(&t.name),
            json::num(t.x),
            json::num(t.y),
            match t.moves {
                Some(v) => json::num(v),
                None => "null".into(),
            },
            match t.falls {
                Some(v) => json::num(v),
                None => "null".into(),
            },
            match &t.square {
                Some(r) => format!(
                    "{{\"w\":{},\"h\":{},\"color\":{}}}",
                    json::num(r.w),
                    json::num(r.h),
                    json::string(&r.color)
                ),
                None => "null".into(),
            },
            t.is_player,
            t.is_static,
            t.spins,
            t.edible,
            match &t.text {
                Some(x) => json::string(x),
                None => "null".into(),
            }
        ));
    }

    let rules = project.all_rules();
    let rules: Vec<String> = rules
        .iter()
        .map(|r| {
            format!(
                "{{\"name\":{},\"when\":{},\"run\":[{}]}}",
                json::string(&r.name),
                json::when(&r.when, &player),
                r.run
                    .iter()
                    .map(|d| json::action(d, &player))
                    .collect::<Vec<_>>()
                    .join(",")
            )
        })
        .collect();

    format!(
        "{{\"name\":{},\"width\":{},\"height\":{},\"background\":{},\"things\":[{}],\"rules\":[{}]}}",
        json::string(&s.name),
        json::num(s.width),
        json::num(s.height),
        json::string(&s.background),
        things.join(","),
        rules.join(",")
    )
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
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
    <span><kbd>A</kbd> <kbd>D</kbd> / <kbd>&larr;</kbd> <kbd>&rarr;</kbd> move &nbsp; <kbd>space</kbd> jump &nbsp; <kbd>R</kbd> restart</span>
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

/// The runtime: a small interpreter for the same rule table the Rust engine uses.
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
    Space: 'space', Enter: 'enter'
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

  var ents = [], score = 0, clock = 0, toasts = [], player = null;

  function restart() {
    ents = G.things.map(function (t) {
      var sq = t.square || { w: 0, h: 0, color: '#ffffff' };
      return {
        name: t.name, x: t.x, y: t.y, w: sq.w, h: sq.h, color: sq.color,
        vx: 0, vy: 0, gravity: t.falls == null ? 0 : t.falls,
        player: !!t.player, still: !!t.static, spins: !!t.spins,
        edible: !!t.edible, text: t.text, angle: 0, onGround: false, alive: true
      };
    });
    player = null;
    for (var i = 0; i < ents.length; i++) if (ents[i].player) { player = ents[i]; break; }
    score = 0; clock = 0; toasts = [];
  }

  function find(name) {
    for (var i = 0; i < ents.length; i++) if (ents[i].alive && ents[i].name === name) return ents[i];
    return null;
  }

  function overlap(a, b) {
    if (!a || !b) return false;
    return Math.abs((a.x + a.w / 2) - (b.x + b.w / 2)) < (a.w + b.w) / 2 &&
           Math.abs((a.y + a.h / 2) - (b.y + b.h / 2)) < (a.h + b.h) / 2;
  }

  function offscreen(e) {
    return !!e && (e.y > H + 80 || e.x < -240 || e.x > W + 240);
  }

  // ---- conditions ----
  function test(w) {
    switch (w.t) {
      case 'always': return true;
      case 'hold': return !!held[w.key];
      case 'press': return !!just[w.key];
      case 'release': return !held[w.key];
      case 'idle': return !held.left && !held.right;
      case 'grounded': return !!(find(w.who) || {}).onGround;
      case 'hits': return overlap(find(w.who), find(w.what));
      case 'offscreen': return offscreen(find(w.who));
      case 'time': return clock >= w.from && clock < w.to;
      case 'and': return test(w.a) && test(w.b);
      case 'or': return test(w.a) || test(w.b);
      default: return false;
    }
  }

  // ---- actions ----
  function run(d) {
    switch (d.t) {
      case 'speed': { var e = find(d.who); if (e) e.vx = d.value; break; }
      case 'jump': { var j = find(d.who); if (j) { j.vy = -d.value; j.onGround = false; } break; }
      case 'vanish': { var v = find(d.who); if (v) v.alive = false; break; }
      case 'score': score += d.value; break;
      case 'say': toasts.push({ text: d.text, life: 1.4 }); break;
      case 'respawn': {
        var r = find(d.who);
        if (r) { r.x = d.x; r.y = d.y; r.vx = 0; r.vy = 0; }
        break;
      }
    }
  }

  // ---- physics ----
  function step(dt) {
    clock += dt;

    for (var i = 0; i < ents.length; i++) {
      var e = ents[i];
      if (!e.alive) continue;
      if (e.gravity) e.vy += e.gravity * dt;
      e.x += e.vx * dt;
      e.y += e.vy * dt;
      if (e.spins) e.angle += 1.8 * dt;
      e.onGround = false;
    }

    // landing: resolve against anything static
    for (var a = 0; a < ents.length; a++) {
      var m = ents[a];
      if (!m.alive || !m.gravity) continue;
      for (var b = 0; b < ents.length; b++) {
        var s = ents[b];
        if (!s.alive || s === m || !s.still) continue;
        // AABB overlap is zero at the exact moment of touching, so test the
        // horizontal span and the vertical gap instead.
        var across = m.x + m.w > s.x && m.x < s.x + s.w;
        if (!across) continue;
        var mBottom = m.y + m.h, sTop = s.y;
        if (m.vy >= 0 && mBottom <= sTop + 0.5 && mBottom > sTop - Math.max(30, m.h)) {
          m.y = sTop - m.h;
          m.vy = 0;
          m.onGround = true;
        }
      }
    }

    // rules, in the order they were written
    for (var r = 0; r < G.rules.length; r++) {
      var rule = G.rules[r];
      if (!test(rule.when)) continue;
      for (var k = 0; k < rule.run.length; k++) run(rule.run[k]);
    }

    for (var t = 0; t < toasts.length; t++) toasts[t].life -= dt;
    toasts = toasts.filter(function (t) { return t.life > 0; });
    just = Object.create(null);
  }

  // ---- drawing ----
  function draw() {
    ctx.fillStyle = G.background || '#f2f5fb';
    ctx.fillRect(0, 0, W, H);

    for (var i = 0; i < ents.length; i++) {
      var e = ents[i];
      if (!e.alive) continue;
      if (e.w && e.h) {
        ctx.save();
        ctx.translate(e.x + e.w / 2, e.y + e.h / 2);
        if (e.angle) ctx.rotate(e.angle);
        ctx.fillStyle = e.color;
        roundRect(-e.w / 2, -e.h / 2, e.w, e.h, Math.min(8, e.w / 4));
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

    // score
    ctx.fillStyle = '#17232e';
    ctx.font = '700 22px ui-sans-serif, system-ui, sans-serif';
    ctx.textBaseline = 'top';
    ctx.fillText(String(score), 20, 18);

    // toasts
    for (var t = 0; t < toasts.length; t++) {
      var msg = toasts[t];
      ctx.globalAlpha = Math.min(1, msg.life * 2);
      ctx.fillStyle = '#17a34a';
      ctx.font = '600 18px ui-sans-serif, system-ui, sans-serif';
      ctx.fillText(msg.text, 20, 52 + t * 24);
      ctx.globalAlpha = 1;
    }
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

  // ---- loop ----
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
