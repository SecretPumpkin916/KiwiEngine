# Changelog

All notable changes to this project. Format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions follow
[SemVer](https://semver.org/).

## [Unreleased]

## [0.2.0] - 2026-12-05

- **A surface that gives.** `soft:` makes a face dent under a hit, spring most
  of the way back and keep a permanent set. The dented extent drives both the
  collision and the drawing; a soft surface also absorbs restitution and
  answers with one dull whump instead of the material's hard knock. Added
  `tools/test-soft.mjs` and the same assertion in the Godot and LÖVE probes.
- **A reflection off three surfaces.** Early echoes now enumerate a third order
  after first and second order have taken their share of the three-voice budget.
  One recursive image-source implementation replaces the hand-written pair loop:
  mirror across the travel path in reverse, then validate every crossing against
  its chosen face and every segment against the walls that did not take part.
  The nearest five surfaces (four for a third bounce) are permuted without
  repetition; lower orders always
  win, so a third bounce never crowds out a first. `Bounce.order` records the path
  length, and the browser, Godot and LÖVE probes each construct a three-surface
  pocket and require a valid third-order result. The native test checks the same
  geometry, delay, gain and surface placement.

- **A hinge that knows where to stop.** `weld` fixes a pair's whole relative
  pose; `hinge: 100` fixes only the pivot's radius and bearing and lets the
  leaf turn. `limit: 35` permits 35 degrees either way from the built pose
  (90 by default, and zero locks the angle). The native solver clamps after
  contacts too, shares the stop impulse by inverse inertia, and removes only
  radial speed that would pull the leaf off its pivot — tangential speed is
  the swing, and must survive. The browser implements the same constraints;
  Godot and LÖVE, which have no angular velocity, enforce the range on their
  yaw field. `box3d` gained a post and gate, `tools/test-hinge.mjs` forces the
  gate past both stops and checks the 100 px radius, and both native probes
  check the same boundary. The Rust test turns a hinge through both ±30°
  stops and verifies that it arrives at the limit without crossing it.

- **A weld, which fixes an angle as well as a distance.** `tie`, `rod` and
  `spring` all answer one question — how far apart are these two centres — and
  leave the pair free to fold about each other and end up facing different
  ways. `weld: 100` answers the other two as well: it remembers the bearing
  between the centres in the first body's own frame and the difference between
  their yaw when the joint is made, then holds all three with the same
  inverse-mass weighting the contacts use. Spins are weighted by inverse
  *inertia* instead, so a box that cannot turn is not swung round by a lighter
  one that can; the speed constraint includes the sweep from the first body's
  spin, or the pair shivers instead of turning together. The frame is measured
  once — recomputing it every frame made the weld chase its own error, which is
  why `Tied` now carries it as two fields and the generated page caches it on
  the entity. Godot and LÖVE have no angular velocity, so there it holds the
  two centres' relative place and copies the yaw; the same sentence with less
  physics. `box3d` gained a pair of boards welded into one piece on the end of
  a spinning rope, and `tools/test-weld.mjs` checks all three numbers after
  five seconds (100.00 px, 0.015 rad bearing, 0.015 rad yaw); the Rust test
  compares a weld against a rod under the same sideways hit, and both native
  probes check the same claim. 600 frames cost 2.3–2.5 ms against 1.6–1.9 ms
  before, with two more bodies in the level.
- **A hit that is not a landing.** The solver kept only the vertical contacts,
  so a crate shoved into a wall, a swinging bag clipping a post and a door
  struck side-on all happened in silence: the world answered from below and
  nowhere else. `Thud` now carries the contact normal and the body that arrived,
  and any approach past 120 px/s is reported whichever direction it came from.
  A sideways one is a **knock**, and a knock is not a landing played quieter — it
  touches an edge rather than a broad face, so `Material::knock` gives it a
  shorter, higher waveform on every surface (wood 320→170 Hz over 55 ms, stone
  240→130, glass 2100→1600, metal 1100→980), and it breaks glass from the side
  as readily as from above, because `gives_way` was never about direction. The
  one thing a knock needed that a landing did not is a clock: a rule that drives
  a body into a wall rewrites its speed every frame, and thirty honest arrivals
  a second is a scrape, so the listener lets each body speak once per 120 ms.
  `box3d` gained a stone corridor with something running back and forth in it at
  420 px/s — under the walker's 90 it would arrive in silence; at 420 the posts
  answer every trip — and `tools/test-knock.mjs` reads the page's own count,
  checks it is not one per frame, and compares the knock's waveform against the
  landing's, so "a different sound" is a number rather than a hope.
- **A thing that walks by itself, and everyone's footsteps are heard.** `walks:
  90` asks the solver for 90 px/s every frame; when the solver refuses — a wall,
  the edge of the world — the body turns round. That is the whole behaviour, and
  it is deliberately not a rule: a rule would have to know what a collision is.
  Footsteps stopped belonging to the player: any body with feet owes a step every
  110 px of ground covered, so a walker can be heard coming, placed left or
  right, and muffled by whatever is between you and it. `box3d` gained a walker
  between two posts at the back of the level, and `tools/test-patrol.mjs` checks
  that it walks, turns, takes steps of its own, and that those steps arrive
  off-centre. Per-body step counts (`kiwi.steps(name)`) came with it, because
  "did the player walk" and "did anything walk" are now different questions.
- **The ground probe no longer assumes which way is up.** `standing_on` found a
  surface by taking the *lower* edge of the box, which is the top of a floor in
  the generated targets' screen coordinates and the *bottom* of one in the
  native build's y-up world — so the native build's footsteps never fired. It
  now takes whichever edge is nearer the feet, which is the same sentence in
  both conventions.

- **Two more words for a joint: `rod:` and `spring:`.** `tie:` is a rope — it
  holds two bodies apart and lets them come together. `rod:` is the same join
  with the "only stretch" test removed, so it pushes back, and a row of rods is a
  structure instead of a chain. `spring:` is a force rather than a correction:
  the rope and the rod are positional and so inextensible by construction, while
  a spring's give depends on how long the force has had to act, so it is
  integrated with the step (`pull = k·(length − rest) + c·rel`, k = 240, c = 28).
  That also makes the same numbers mean the same thing in all four targets, which
  run different numbers of passes per frame — a stiffness written as "a fraction
  of the error per pass" would have been four different springs. The `box3d`
  chain now carries one of each, and `tools/test-chain.mjs` reads each joint's
  own field and holds it to its own rule: rope +0.00 px, rod +0.00 px, spring
  sags 37.7 px at its peak and goes back.

- **The tail is made of six surfaces, not four.** The room's colour was measured
  with four horizontal rays, so a glass ceiling over a stone floor baked exactly
  the same tail as a stone ceiling over the same floor — in every target. The
  vertical rays are new (`facing_in` / `ray_hit` take a "same height" flag: a
  horizontal ray must only see walls at the ear's height, or the floor ends every
  one of them 20 px away, while a vertical ray exists *for* the floor and the
  ceiling). Measured in the browser probe: in one unchanged four-wall room, a
  glass ceiling reads 4 052 Hz against stone's 3 015, and a glass floor 5 077
  against stone's 3 057. A/B on the same scene: 0.972 ms/frame before, 0.943
  after — two more ray casts per sound is not measurable.

- **A rope between two bodies, which is what a chain is.** `tie: 40` ties a box
  to the thing spawned before it, with 40 px of rope between their centres, so a
  chain is a row of boxes where the first hangs and the rest hold it — a joint
  made of a number and an order, with no rigid body and no new syntax. The rule
  is the same as the rope-to-a-hook one, except that a hook cannot move and a
  body can: each end of a tie is pushed back by the other's share of the inverse
  mass, the same weighting the contacts use, or a chain of equal links would hang
  from its top link like beads glued to a wall. `box3d` now has a four-link chain
  swinging off a hook, and `tools/test-chain.mjs` (plus both native probes) watch
  every joint every frame: the worst opening measured is 0.04 px.

- **A body can hang.** `hangs: 130` ties a box to a hook by a rope of that
  length, and `sway:` puts the hook to one side so a level can start something
  already swinging. It is a rope, not a rod: the position is projected back onto
  the circle only when the body is *further* than the rope, and the velocity that
  survives is the part around the arc — so a hung crate swings through the bottom
  and back instead of orbiting, and a slack rope lets it fall. The hook is fixed
  at spawn, which is the difference between hanging and being dragged, and the
  body is otherwise an ordinary body: `fall`, `mass`, contacts, thuds and the
  material under it all still apply. No new syntax: `hangs` and `sway` are plain
  fields.
- **Four bugs the rope found, all of them older than the rope.** The browser
  target rebuilt every body's horizontal speed from `speed` — the field a rule
  writes for the *player* — so a pushed crate (and a swinging bag) lost its
  momentum at every frame boundary; only the player ever had any. LÖVE and Godot
  applied their sliding friction in mid-air as well as on the ground, which
  quietly killed the swing in those two targets. And `sway: -70` — a negative
  number anywhere in a spawn block — became the *string* `"-70.0"` in the Godot
  output, was dropped entirely in the LÖVE output, and read as zero in the
  browser one: three targets, three different ways of losing a number the author
  wrote. All four now agree, and `tools/test-swing.mjs` plus the Godot and LÖVE
  probes each watch a hung bag swing.

- **The player walks.** Movement used to be silent: a step is not an event the
  solver discovers and not a key press, so nothing played. A footstep is now
  owed by *distance walked* — 110 px, about two body widths — on whatever surface
  is under the feet, so walking into a wall takes no steps, walking off a ledge
  takes none, and standing still is silent. `Material::step` adds four more
  waveforms, higher and shorter than the landing of the same material because a
  foot is lighter than a crate, and the two feet alternate a 5 % pitch so a run
  is not a metronome (a counter, not a random number, so all four targets step in
  the same order). Steps get no early reflections on purpose: at four a second
  the early field would be footsteps. The native build probes downwards with
  `acoustics::standing_on`; the generated ones read the body they are already
  standing on. Covered by `tools/test-walk.mjs` (steps while walking, none while
  standing, at the floor's own frequency) and by the Godot and LÖVE probes.

- **A surface can give way.** `breaks: true` on a box makes it permanent only
  until something lands on it hard enough for its material: glass at 320 px/s (a
  crate dropped from waist height), wood at 760, stone at 1300, metal at 1900.
  The impact is the approach speed the solver already measures, so a heavy crate
  and a light one break the same window at the same speed; `Material::toughness`
  is the one table, repeated in all four targets. Breaking despawns the box, and
  because occlusion, diffraction, reflections and the room's colour are all
  computed from the boxes that still exist, the sound of the room opens up the
  moment the glass does — there is no separate hole model. A break gets its own
  longer, dirtier sound per material (`Material::crack`), and the surface that
  broke does not block the sound of it breaking. One hit, not a health bar:
  per-box state in four targets would buy a mechanic no level here uses.
- **Two bugs the above found.** The browser solver reset `impact` and `grounded`
  once per *sub-step* instead of once per frame, so a box that landed in the
  first of four sub-steps reported the gentle resting contact rather than the
  fall: its thud was up to four times quieter than the native one, and a hard
  landing on glass did not break it. And the LÖVE build called
  `room_of(enclosure(ear))` — passing a distance where a point was wanted — so
  any *other* body landing while a player existed crashed the game. Both fixed,
  both now covered: `tools/test-break.mjs` drops a crate through a pane in the
  browser, and the Godot and LÖVE probes each build a pane with a weight above it.

- **The tail is made of the walls.** Reverb used to be chosen by room *size*
  alone: a stone room and a glass room of the same dimensions baked the same
  tail. `acoustics::tail` now looks at the four surfaces the listener stands
  between — the same rays `aperture` casts, keeping the material instead of just
  the distance — and returns two numbers: how much of the tail comes back
  (`send`) and how dark it is (`dull`). Glass gives it back and keeps its top,
  stone swallows it, a field has almost nothing to give. The path's muffling and
  the room's colour compose (`1 − (1−a)(1−b)`) instead of being the same number.
  Native, Godot and LÖVE crossfade their existing bright/dull wet pair; the
  browser gives the wet path its own filter and send gain, so the direct sound
  stays open while the room does not. Measured in the browser probe: the same
  four walls read 2.8 kHz / 0.79 in stone and 15.9 kHz / 1.10 in glass.

- **A corner answers a third time.** The image-source method now runs twice:
  after the first reflections have taken the voices they need, whatever is left
  of the three-voice budget goes to paths that bounced off one wall and then
  another. Mirror the source across the first wall, mirror that across the
  second, and the line from the ear to the twice-mirrored point crosses both
  boxes where the sound actually bounced — the two crossings validate each
  other, which is what "one bounce, then another" needs and why it was left out
  before. Only the five surfaces nearest the sound are paired (pairs are
  quadratic), and a path that would have to pass through a third wall is dropped
  rather than bent round it. A second bounce arrives later and duller because it
  was absorbed twice; it fills empty slots rather than displacing a first
  reflection, and it never adds a fourth voice. Ported term for term to the
  browser, Godot and LÖVE, with new Rust tests for the third answer, for the
  drop-a-wall case, and for the third wall that must not be crossed.

- **A corridor answers twice.** Reflections were one per sound; they are now one
  per surface, up to three, loudest first. A corridor answers from both walls, a
  corner from two, and a room with twelve surfaces still answers three times
  because `MAX_ECHOES` says so in all four targets.

- **A wall answers.** Sound now has one early reflection, computed by the
  image-source method: mirror the source across the nearest wall's face, and the
  line from the ear to the mirror is the path the bounce took. The bounce point
  is played as a separate, later voice in all four targets — panned from where it
  bounced, so a wall on the left answers on the left, which a delay effect can
  never do. Delay is `(path − direct) / 2400` px/s, the same game-speed-of-sound
  the Doppler uses; a physical 20 ms echo would be heard as a filter, not a wall.
  Glass reflects less and dulls less than stone. A box never reflects off itself,
  which is the bug that made every landing echo off the crate that made it.
- **Godot and LÖVE schedule echoes** through a small queue in the frame loop
  (`_play_due_echoes` / the `echoes` table), so `_play` stays a single function.
  Both are checked: the Godot probe counts reflections played (2 off the test
  wall), the LÖVE probe asks the engine for the reflection and checks it landed
  on the wall at x = 520 rather than 40 px short of it.

- **A landing is made by what it lands on.** `Thud` now carries the surface's
  material, and each material gets its own synthesised impact — stone knocks low
  and dead, metal rings for 300 ms, glass ticks at 1.4 kHz — instead of the same
  thud at a different volume. Four waveforms, one per material, in all four
  targets; the table is `Material::impact` and the numbers are repeated number
  for number in the browser, Godot and LÖVE.
- **A real bug in the browser build: every sound was NaN.** The panning code in
  the generated page declared `var p = a.createStereoPanner()`, and `var`
  hoists: it shadowed the outer `p` (the pitch), so every
  `frequency.setValueAtTime(f0 * p)` was `setValueAtTime(NaN)`. The headless
  audio test now reads the oscillator frequency the page actually sets, which is
  how this was found.
- **`Body` gained a material and a `Default`.** The solver reads friction and
  bounce from it, and test bodies are now `..Default::default()` instead of six
  fields of zeros.

- **A corridor is not a cupboard.** The room used to be one number: how far the
  nearest wall is. That cannot tell the two apart, because a corridor's wall is
  as near as a cupboard's — it just has somewhere to run. `room_of` now casts
  four horizontal rays and looks at both ways down both axes: walled in on every
  side is a closet, walled in across one axis and open along the other is a
  corridor (longer tail than a room, because the tail runs away down it), and one
  long sightline is the open. Four rooms are baked per sound in all four targets
  — 30 buffers in Godot and LÖVE instead of 24 — and `tools/test-hear.mjs` checks
  the measurement: 40 px walls either side read as a corridor, close the ends and
  it is a cupboard again.
- **Materials move, not just sound.** `stone:`, `glass:` and `metal:` now carry
  friction and restitution as well as two acoustic numbers, so a crate shoved
  across stone scrubs to a halt in a third of the distance it needs on glass, and
  a crate dropped on a steel plate comes back up. `bounce:` and `drag:` still win
  if a script says them; a player is not made of anything, so it lands rather
  than bouncing. The table is in `crates/kiwi-core/src/material.rs` and repeated
  number for number in the browser, Godot and LÖVE solvers.
- **`Material` moved out of `acoustics`.** It is no longer only a sound concept,
  so it lives in its own module with four numbers; `acoustics` re-exports it, and
  `physics` reads it through `material_of(extra)` — a pure function with a test,
  rather than a closure buried in the query.

- **Every landing is audible, not just yours.** `solve_world` now returns the
  frame's thuds — where something hit and how fast — and the audio system plays
  them; the old path only ever heard the player, because only the player carries
  `Standing`. A crate falling behind a wall is the one sound that proves the wall
  is there, and it could not be heard while the solver kept quiet about it.
  Only vertical contacts count: sliding along a wall is a contact, not a landing,
  and gravity alone (3.75 px/s per sub-step) stays under the 120 px/s threshold,
  so a settled level does not hum.
- **Walls have a material.** A box has no material, but a wall and a crate are not
  the same obstacle to a sound, so `stone: true`, `glass: true` and `metal: true`
  are now read where acoustics are computed — plain fields, the same way `mass:`
  and `spins:` work, so the language did not grow a word. Wood is the default and
  is 1.0×. Stone blocks 1.6×, glass 0.35×, metal 2.2×, and the *treble* is a
  separate number: glass takes 0.3× of the top, which is why a window passes a
  voice and a door does not. The example level's ledge is now stone.
- **The Bevy target stopped dropping boolean fields.** `stone: true` lowered to
  nothing there, so the native build heard a stone ledge as wood while every
  other target heard stone. Found by adding the field to `games/box3d`.
- **The room is measured, not assumed.** There are three of them now — a closet,
  a room, the open — baked per sound in all four targets, and which one plays is
  decided when the sound happens. `acoustics::enclosure` is the distance to the
  nearest *wall* from the ear: measured in x and z only, and only against boxes
  at the ear's height. Both of those are load-bearing. A 3D distance to the
  nearest surface would call every side-on level a closet, because the ground is
  twenty pixels under your feet, and it would call the inside of a crate a
  cathedral. The cost is about 200 ms of startup in a debug build spent baking
  wet buffers; the release profile is where that belongs, and the sound of a
  crate landing in a corridor and in a field is no longer the same.
- **The ears followed the world, not the player.** The `SpatialListener` sat at
  the origin while the camera followed the player, so on a level wider than one
  screen every sound was placed relative to the middle of the map: a coin two
  screens to the right arrived from the right when it was off to your left.
  `move_ears` now copies the player's transform onto the listener before anything
  is heard, and the occlusion path is measured from there too.
- **Godot and LÖVE have the room too**, from the same Schroeder network written
  in their own languages (delays divided by their sample rate), so all four
  runnable targets play four baked buffers per sound. The tail scales with the
  window in every target: a 1920 px level rings twice as long as a 960 px one.
- **A frame may sound four landings, and no more.** Collapsing a shelf sent eight
  boxes down in one frame, and eight thuds times four baked voices is thirty-two
  new players at once: a click, not a rumble. Each frame keeps the loudest four
  and drops anything below 0.01 gain, measured as the mixer will hear it, in all
  four targets. `audible_landings` is a pure function and has a test.
- **The native build has a room.** `audio::room` runs a Schroeder network — four
  comb filters with Freeverb's delays, two all-passes, a damped feedback path —
  over each buffer at startup, and every sound is now baked four ways: bright,
  dull, wet, wet-dull. A muffled sound in a room is still in a room. Reverb was
  the last "not done, and here is why" in `docs/LANG.md` that could be closed
  honestly without a delay network in the mixer.
- **LÖVE pans.** Sources are placed 100 px in front of the listener and offset by
  the sound's x, with LÖVE's own distance attenuation switched off — two
  attenuation models in series is a sound that vanishes at the wrong distance.
  `tools/test-love.lua` asserts that two landings at different places are placed
  at different points, and that the model is `none`.
- **The loudness curve is the same in all four targets**: `0.25 + 0.75·v/900`.
  It used to be a clamp in two of them and a different formula in the third.
- **`tools/test-hear.mjs` listens, instead of asking.** A stub `AudioContext`
  records the low-pass cutoff the page actually sets: 20 kHz in the open, 6.3 kHz
  behind a wall, and the panner puts a sound on the right on the right.

- **Sound has a room, not a wall count.** `crates/kiwi-core/src/acoustics.rs` is
  the new single source of truth: the *span* of the ear-to-sound path inside each
  box sets how much gets through (`1 − Π(1 − t/(t+48))`), and the detour around
  the nearest corner sets how much comes back by diffraction (`1/(1+(δ/220)²)`).
  A 40 px crate is nearly transparent, a 200 px wall is not, and walking out
  from behind a wall gives the highs back gradually instead of at a click. The
  native build, which has no per-voice filter, bakes every sound twice — bright
  and through a 12 dB/oct low-pass — and crossfades; the browser maps the same
  numbers onto a `BiquadFilter` from 20 kHz to 500 Hz.
- **Godot and LÖVE got the engine's physics, not a lookalike.** Both now run the
  PBD solver in 1/240 s sub-steps with inverse masses: a crate is pushed by the
  player (and keeps sliding), a wall is not, and the push is threaded through a
  `skip` parameter so the pushed box cannot push back and cancel it. The contact
  epsilon is 0.1 px, because gravity is integrated before contacts are solved and
  a crate resting 0.06 px inside the floor was being told the floor was a wall.
- **Godot and LÖVE make noise**, from the same synthesised buffers: landings
  (louder the harder the fall, pitched by Doppler), jumps, coins. Both bake the
  bright and dull pair and crossfade, and both ask the same acoustics model how
  much of another thing's landing reaches the player. LÖVE stays mono — its
  spatial audio wants a 3D listener — and says so.
- **The targets are driven, not just loaded.** `tools/test-godot.mjs` runs the
  Godot build headless, builds a stage, holds `d` for 1.5 s through the generated
  `_debug_frame` seam, and asserts the crate moved 180 px, the wall did not, and
  the crate rests on the floor. `tools/test-love.lua` does the same against a
  stubbed `love`, and counts 6 baked buffers and the voices played.
  `tools/test-hear.mjs` asks the browser page what it would hear: open, 40 px
  wall, 200 px wall, 40 px crate.
- **`kiwi bundle` produces something you can move.** It builds *release* by
  default (`--debug` opts out), copies the editor into `Contents/MacOS` so
  deleting `target/` does not break it, resolves its own directory in the
  launcher instead of hard-coding one, records the project in
  `Contents/Resources/project` (overridable with `KIWI_PROJECT`), and ad-hoc
  signs the result. `dist/Kiwi.app` is 2.5 MB and opens from `/tmp`.
- **The LICENSE no longer has a placeholder.** `Original location` pointed at
  `[REPOSITORY URL]`, which was never filled in because this repository has no
  remote; it now says what is true instead of what is missing.

- **Names are resolved across files.** A typo in a rule used to lower to a field
  nobody had, which the interpreter read as `0.0`: the game ran, just wrong.
  `Query<&mut Playr>`, `p.speeed`, `keys.heald(...)` and `nera(...)` are now errors
  with did-you-mean, from a pass that sees every file before it judges any of
  them. Engine fields (`x`, `y`, `vx`, `vy`, `speed`, `fall`, `on_ground`) are
  known even though no script declares them, because scripts set `vy` and nobody
  writes a struct for it.
- **`kiwi bench [game] [frames]`** runs the generated browser game against a stub
  canvas and reports ms/frame — no browser, no GPU, no compositor noise. The
  2D path no longer copies and sorts the entity list every frame when there is
  no depth to sort (`0.011 → 0.010 ms/frame`, measured over 600 frames here).
- **`kiwi bundle` builds a real `Kiwi.app`**: `Contents/MacOS`, `Info.plist`, and
  a `.icns` drawn from `tools/make-icon.py` rather than committed as a blob. The
  launcher `cd`s to the project, because a .app double-clicked in Finder inherits
  `/` as its working directory and the editor would otherwise find no project.
  Verified with `open dist/Kiwi.app`, not just by listing files.

- **Depth became playable, not just visible.** Rules can read and write `z`,
  give a thing `zspeed` to walk through depth, and use `keys.held(Up/Down)` to
  drive it. `near` now measures x, y and z — in a flat game the two z's are
  zero, so old games are unchanged — and the camera follows the player in the
  native and browser builds. `games/box3d` needs the third axis: its crates sit
  at three depths and cannot be collected by walking past them on one plane.
  `tools/test-play.mjs` holds W in the generated page and compares drift: idle
  0.01 px, walking 4745 px.
- **`Thing::field(name, value)` exists.** The Bevy backend has been emitting
  `.field(...)` for custom spawn numbers all along, so `spawn X { lives: 3.0 }`
  generated Rust that did not compile; no bundled game used one, so it stayed
  hidden until a `zspeed` field exposed it.

- **A box spins in 3D, and the floor is under you only when you are over it.**
  `spins` turns a box around y instead of rotating its flat picture; the depth is
  bounded by the deepest box in the scene; and landing now checks the x/z
  footprint, so walking off the side of a slab in depth makes you fall. The
  browser draws a turning box by rotating its eight corners before projection,
  which is why the idle-drift check in `test-play.mjs` now measures the spin
  (563 px) and still sees W as much larger (4428 px).

- **Godot is a 3D target now.** A scene with a `Cube` produces a `Node3D`
  scene with `BoxMesh` geometry, a `DirectionalLight3D`, a `Camera3D` that
  follows the player in x/z, and a label for the score; a flat scene still gets
  the old `Node2D` project. LÖVE cannot do GPU 3D, so it draws the same eight
  projected corners in Lua and says in a warning that there is no depth
  testing. Both generated projects were checked with Godot 4.7 (`--check-only`
  and 90 headless frames) and `luac -p`.
- **A cube marked `ground` is a platform.** Landing checks the x/z footprint
  in all four runtimes, so `box3d` now has a blue ledge you can jump onto.
  Walking off it in depth drops you, because the slab is only under you while
  you are over it.

- **Physics is a solver now, not six habits.** `crates/kiwi-core/src/physics.rs`
  is a pure, tested function: gravity, sub-steps of at most 1/240 s, and
  axis-separated AABB collision in x, z and y. Sub-stepping lives *inside* the
  function, so no caller can forget it — a 3000 px/s fall can no longer cross a
  32 px floor in one frame. Solids stop you sideways as well as downward
  (edible things do not), `bounce: 0.6` in a spawn block makes a rubber ball,
  and the terminal velocity is 1400 px/s. The browser runs the same algorithm;
  Godot and LÖVE resolve all axes too, one frame at a time.
- **Light that is computed, in both builds.** The native side now actually uses
  `bevy_pbr`: three shadow cascades, 4x MSAA, a named filmic tonemapper, and a
  roughness per material. The browser computes per-face lighting itself —
  Lambert against the face's rotated normal, a hemisphere ambient term
  (`0.28 + 0.14·N.y`), a Blinn-Phong highlight, and distance haze. Five faces of
  a turning cube are now five different colours instead of two hard-coded ones.
- **Sound, synthesised.** No audio files: a jump sweeps up, a landing down, a
  coin is two tones a fifth apart, all generated as PCM at startup. Attenuation
  is inverse square from a 260 px reference, panning follows the sound's x, and
  the three events are jumps, landings and coins — a hard landing is louder than
  a soft one. `bevy_audio` on the native side, WebAudio in the browser.
- **The player can no longer stand on air.** Landing checks the x/z footprint,
  and the platform's sides are solid too — so walking off a ledge in depth
  drops you, and walking into one stops you.

- **The solver is multi-body now.** Two crates dropped one above the other
  stack, with a measured **0.00 px gap**; a player walking into a crate pushes
  it. Position-based dynamics: integrate, then four passes of "separate along
  the axis of least penetration and remove the approaching velocity", with
  inverse masses (a floor is 0, the player 100, a crate 20, `mass:` overrides
  it) and friction for anything no rule drives. `tools/test-stack.mjs` asserts
  the gap and that every crate is resting, rather than trusting a screenshot.
- **Sound is occluded and reverberated in the browser.** A segment test from the
  ear to the source against every solid box; each wall multiplies the volume by
  0.45 and drops the low-pass cutoff, so a crate behind a wall is quieter *and*
  duller. A 0.4 s convolution impulse gives the scene a room. The native build
  gets the attenuation but not the filter — `rodio` has none.
- **The player no longer falls through the world forever.** `parts::rescue` was
  never registered, which was invisible while the only floor was a body that
  blocked it. It is registered now, and `Standing` is optional in the solver's
  query — requiring it silently excluded every crate and floor from the world.

- **Boxes are oriented boxes now, with torque.** Collision uses SAT over the
  four edge normals in the horizontal plane plus the vertical one, so a tilted
  crate occupies the space it is drawn in — a 16 px square at 45° reaches
  `8√2` along x, and the solver stops you there rather than at 8. An impulse
  away from the centre has a lever arm, so an off-centre hit turns the crate
  (`I = m(w² + d²)/12`). A planet-sized spin cannot happen: angular velocity is
  clamped and damped. Axis-aligned boxes degenerate to the old behaviour, which
  is why every earlier test still passes unchanged. A tilted box in `box3d`
  (`Prop`) lands and spins in place instead of being launched.
- **Godot and LÖVE let a box stand on a box.** Their landing test now treats any
  body with gravity as a surface, so the crates stack there too — without
  momentum exchange, which they still do not have.

- The solver caches `cos`/`sin` per body. Calling them per pair per axis was
  1 300 trig calls a frame for seven boxes; `kiwi bench` went 0.57 → 0.27
  ms/frame.

- **Doppler, and a landing that is actually loud.** The landing volume was read
  from a velocity the solver had already zeroed, so every landing was the same
  quiet thud; the impact speed is now recorded at the contact. Pitch follows the
  relative speed with a deliberately exaggerated speed of sound (2 400 px/s,
  where air would be ~89 000 at this scale), so a hard landing arrives sharper
  than a soft one.

### Added

- **`kiwi editor --window`** — the editor in a real window, not a tab. It is not
  Tauri: `wry` is the WebView Tauri uses, and Tauri on top of it is a build
  script, a frontend build step, a capabilities file, an IPC allow-list and a
  bundler that this project has nothing to put in. Fifty lines in
  `crates/kiwi-cli/src/window.rs` share the browser mode's accept loop, and the
  port comes from the OS (`127.0.0.1:0`), so a second editor is no longer
  "address already in use". Gated behind `--features desktop` because the
  WebView is a system library and on Linux that means libwebkit2gtk; the macOS
  CI job now builds it so the feature cannot rot unnoticed.
- Views are addressable: `#warp` / `#star` / `#preview` open that view on a file
  that can show it (a link to the timeline lands on a `.kiwistar`, not on a
  `.kiwi` that has none). `KIWI_PROBE=1` makes the page report its DOM, its
  visible view and its canvas pixel counts to the terminal — which is how the
  next two fixes were found.
- **KiwiWarp and KiwiStar are real now.** `graph "Hop" for Player` names the part
  the nodes act on and binds `self`, so a graph can move a thing and not only ask
  about the world. A `do` node may hold a block (`do { self.vy = -600.0; }`), so a
  jump is one node. The gate is lowered *inside* the declared loop — `self.on_ground`
  is a question about one player, and asking it once for the world answers a
  different question.
- The two editor canvases were rewritten against the parser instead of against a
  regular expression. New endpoint `POST /api/structure` returns nodes, links,
  spans and canvas positions exactly as the compiler sees them; the canvas draws
  that, so it cannot disagree with the build. Drag a node, drag its port onto
  another node to make a link, double-click to jump to the code; on the timeline,
  drag to move, drag the edge to stretch, drag the empty lane to make a span,
  double-click to choose its graph. `Delete` removes what is selected.
- `kiwi structure <file>` — the same JSON on stdout, so the canvas can be tested
  without a browser. `tools/test-editor.mjs` runs the real page's script against a
  stubbed DOM and 26 assertions, including "the drawing code runs and draws".
- Three new diagnostics, each with a test: `for Part` that is not a part
  (did-you-mean), `self` in a graph with no `for` (instead of a rule that quietly
  does nothing), and a span that ends past its axis (warning, both numbers named).
- `tools/play-html.mjs` now measures the jump: it presses space once the player has
  landed and asserts the player left the floor. The old check pressed space at
  0.5s, while the player was still 300px in the air, and passed because a coin
  happened to be at head height — a test that passes for the wrong reason.

- **3D, without a second language.** `at (x, y, z)` and `Cube { w, h, d }` — a
  box instead of a rectangle, a depth instead of nothing. One `Cube` in a scene
  makes the scene 3D; there is no mode to set, and no existing file changes,
  because a missing `z` means `0.0` and a missing `Cube` means `Square`. The Bevy
  build spawns real cuboids behind a perspective camera placed exactly far enough
  that one pixel at `z = 0` is still one pixel, so a 3D level keeps the
  coordinates of a flat one. The browser gets the same camera maths on canvas
  (eight corners, five faces, painter's order). Godot and LÖVE draw the front
  face and say so in a warning rather than pretending. Rules never change:
  `near`, gravity and `speed` still work on x and y, because depth is where a
  thing sits, not what it does. `games/box3d` is the demo, and
  `tools/test-3d.mjs` runs its generated page against a stub canvas and counts
  the faces.
- **`kiwi new` writes v3.** It had been scaffolding the v1 syntax long after the
  compiler stopped reading it, so the first thing a new project did was fail to
  compile — `kiwi new demo && kiwi check demo` now ends in `+ demo: clean`.
- The workspace builds with `bevy_pbr`, `tonemapping_luts` and `zstd_rust`. The
  LUTs are not optional: without them Bevy's tonemapper paints every box magenta,
  which is what the first 3D build did.

### Fixed

- **The editor's Build button compiled the project with the v2 pipeline.** So
  `kiwi build first-game` said clean while the window's PROBLEMS panel said
  "81 errors, 1 warning" about the same files — 82 `unknown word` diagnostics
  from a parser the language no longer uses, on a file the real compiler accepts.
  `kiwi export` had the same wrong turn. Both now call `compile_v3`, and the old
  entry point is renamed `compile_legacy` so the next person cannot pick it by
  accident: the name `compile` was the whole bug.

- The Play panel was painted on top of every other view, as a black rectangle.
  `hidden` was doing the switching, and `.preview{display:flex}` beats the
  `[hidden]` default, so the attribute was silently ignored. One
  `[hidden]{display:none !important}` rule, and the Play view is a view again.
  Nothing outside a real browser could have caught this: the element was there,
  the class was right, and the logic tests passed.
- Node text ran under the port circle on the right edge of a `.kiwiwarp` box —
  the clip width allowed 24px of margin where the circle occupies 14. Text is
  clipped 36px from the edge now.
- The node box is 208px wide and stays 208: it is a contract with the `@ (x, y)`
  the editor writes, and widening it made every existing graph overlap. The
  lesson is in the comment, because the next person will want to widen it too.

- A graph played by a timeline used to emit **two** rules, one standing and one
  timed, so its body ran twice a frame. It is now one rule: the timed one.
- `tools/play-html.mjs` pressed jump before the player had landed.

- **All five backends read v3.** A `.kiwi` rule body is lowered once
  (`crates/kiwi-script/src/v3/ir.rs`) into operations every target can run, and
  `kiwi build --target bevy|html|godot|love|json` emits from that one tree. No
  second parser, no second semantics.
- `v3::program` — several files joined into one project, with graphs and timeline
  spans reduced to rules. A graph's gate becomes the rule's condition, so a node
  editor and a function are the same thing downstream.
- The Bevy output is now real Bevy shape: `#[derive(Component)]`-free data rules,
  a scene built with `Thing::new(..).at(..).moves(..)`, and the rules installed as
  `RuleIr` values that `kiwi-core::ir` interprets. `games/first-game/src/main.rs`
  compiles.
- `kiwi-core::ir` — the one interpreter. Snapshot the things, judge each rule,
  run what holds, write the photo back.
- `tools/play-html.mjs` and `tools/play-love.lua` — headless runners. "It
  compiles" is not "the player lands on the floor"; both now press right, jump,
  and assert the score went up.

- **The language is now a slice of Rust** (`kiwi-script/src/v3`). Braces, never
  indentation; Rust's tokens, Rust's statements, Rust's expressions; Bevy's own
  names passed straight through. `#![scene(…)]` marks a file as a level,
  `#[part]` marks a struct as a component, `#[rule("name")]` marks a function as a
  system. Spec: `docs/LANG.md`. The lexer, the parser and the expression renderer
  are in, with 30 tests; the five backends still read the v1 tree (`PLAN.md` §2.3 is
  the exit test for the migration).
- **`spawn`** — `spawn Player at (100.0, 100.0) { speed: 220.0 }` is the one word
  v3 adds to Rust: sugar over `const PLAYER: Player = Player { pos: …, … }`. It is
  checked against the struct like the long form would be (`speeed` →
  "did you mean `speed`?"), `at` needs a `pos` field to land in, and a spawn of a
  struct that lives in another file is accepted in silence rather than guessed at.
- **Error recovery that behaves.** One broken signature used to cost eight errors,
  one per leftover token. The item is dropped whole now and the declaration after
  it still parses, so a mistake costs one message. `<T>` and `<'a>` are refused
  with the corrected line already written in the hint.
- `Expr::render` — an expression puts itself back into source form, and
  `parse → render → parse` is tested to be stable. That is the editor's write-back
  path for graph nodes.
- Diagnostics for the things v3 refuses: a lifetime (``'a``) is reported where it
  stands, with the fix in the hint.

- **`.KiwiCat`** — a whole project in one file. A real container (magic, version,
  JSON index, per-entry CRC-32, per-entry deflate), not a renamed zip. `kiwi pack`,
  `kiwi unpack`, and the `kiwi-cat` crate so other tools can read it.
- **Native executables** — `kiwi export <game> --os native|macos|linux|windows|
  freebsd|netbsd|openbsd` writes a self-contained Rust crate (engine source
  copied in) and builds it. Verified on macOS: a 52 MB arm64 Mach-O binary.
- **Two more backends** — `--target godot` (a Godot 4 project: `project.godot`,
  `main.tscn`, one GDScript interpreter) and `--target love` (`conf.lua`,
  `main.lua`).
- Backends now return a list of files instead of one string, because exporting to
  another engine is a project, not a blob.
- The editor gained a five-way target picker and a **Pack** button, plus
  `POST /api/pack`.

### Changed

- **MIT is gone; the license is the Reciprocal Source License v1.0.** Kiwi is
  source-available now, not OSI open source: run, modify, redistribute and sell
  are still granted, but conditioned on keeping the notices, publishing the files
  you changed (Section 3, file-level), and the AI-ingestion terms in Section 4.
  Closed-source distribution and closed-source SaaS need a separate written
  license. The workspace declares `license = "LicenseRef-RSL-1.0"` — an SPDX
  `LicenseRef`, because no OSI identifier would be true here — and `kiwi export`
  now copies `LICENSE` into every bundle it writes, a bundle that links the
  engine being a copy of the engine. `robots.txt` carries the Section 4.4
  text-and-data-mining reservation.

- **The compiler is a compiler.** `kiwi-script` was a line splitter; it is now a
  lexer (`lexer.rs`) feeding a parser (`parser.rs`) that builds a real tree
  (`ast.rs`) and reports every problem it can find as structured data
  (`diag.rs`: file, line, column, length, message, hint).
- Diagnostics carry exact spans, so the editor underlines the token that is
  wrong, not the line.
- Parse errors no longer stop a build: the best tree we can build is still
  generated, which is what an editor needs to keep showing you the file.
- Project-level checks: unknown thing names, duplicate names, graphs without a
  gate or without levers, timelines pointing at missing graphs, segments past the
  end of the axis.
- `kiwi build` gained `--target bevy|html|json`; `kiwi check` compiles and prints
  diagnostics without writing anything.
- The editor is no longer a mock.

### Added

- **Three backends, one tree.** `gen/bevy.rs` (native Rust), `gen/html.rs` (one
  self-contained playable HTML file with a real 1/120s interpreter) and
  `gen/json.rs` (a documented IR for other tools).
- **A real editor backend** in Rust (`crates/kiwi-cli/src/server.rs`): `GET
  /api/tree`, `GET /api/file`, `PUT /api/file`, `POST /api/build`,
  `POST /api/new`, `GET /api/health`. Paths are resolved and confined to the
  project; traversal returns 403 and is covered by a test.
- The editor page now reads the real file tree, saves files, builds through the
  API, shows clickable problems, drags nodes in `.kiwiwarp` and writes the new
  `@ x y` back into the file, drags timeline segments and writes the new times
  into `.kiwistar`, and plays the HTML build in an iframe.
- Tests for token positions, "did you mean", multi-error reporting, both new
  backends, and path confinement.


## [0.1.0]

First public shape. Not stable; APIs will move.

### Added

- `kiwi-core`: a plain-word layer over Bevy 0.20 — `Kiwi`, `Thing`, `Rule`,
  parts (`moves`, `falls`, `square`, `player`, `ground`, `spins`, `edible`,
  `text`), settings (`WorldSize`, `Score`, `SpawnPoint`).
- `kiwi-script`: a zero-dependency compiler for three source formats into one
  `RuleRow` table.
  - `.kiwi` — text scene and rules
  - `.kiwiwarp` — node graphs (`node`, `link`)
  - `.kiwistar` — timelines (`star`, `axis`, `segment ... use ...`)
- Multilingual keywords: English is canonical; 简体中文 / 日本語 / Español /
  Deutsch / Français are aliases in a `VOCAB` table. Translated scripts compile
  to byte-identical Rust.
- Conditions: `always`, `hold`, `release`, `press`, idle (release with no key),
  `grounded`, `hits`, `offscreen`, and `and` / `or` (or binds looser).
- Actions: set `speed`, `jump`, `vanish`, `respawn`, `score += n`, `say`.
- `rust { ... }` blocks copied verbatim into the generated file, so you can drop
  to raw Bevy without leaving the script.
- `kiwi` CLI: `new`, `build`, `run`, `list`, `editor`, `doctor`, `help`.
  `--lang zh` scaffolds Chinese keywords.
- `design/editor.html`: VSCode-shaped editor with script / node / timeline /
  concept views, English by default with a Chinese toggle.
- `tools/kiwiwatch`: Go file watcher that restarts the game on change.
- Tests covering cross-language equivalence, implicit player resolution, and
  warp + star composition.
