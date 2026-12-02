# PLAN — from "it compiles" to "it is an engine"

Written 2026-12-01, after the compiler and the editor backend landed.
This is the "what I want to cut open" document, not a promise list.

---

## 0. Where Kiwi actually stands

Honest inventory. Everything in the left column is verified by a test or a run;
everything on the right is missing, borrowed, or a lie if I say it too loudly.

| Real today | Not real today |
|---|---|
| lexer → parser → AST → 5 backends, diagnostics with spans | only 2D; no depth, no perspective, no lights |
| Bevy runtime (2D), HTML runtime, Godot runtime, LÖVE runtime | no model import, no textures, no animation |
| `.KiwiCat` container, `pack` / `unpack` | no scene hierarchy (things are a flat list) |
| native export (`--os`), verified Mach-O on macOS | no audio, no UI, no save/load, no gamepad |
| editor with real backend (read/write/build/drag) | **done** — a real window via `--features desktop` |
| lexer + parser for the new Rust-subset language (77 tests) | no name resolution: a misspelled field writes 0 in silence |
| all five backends read the v3 tree | no skybox, no fog, no shadows, no post-processing |
| graphs and timelines compile to rules, and to one rule each | the v1 parser and keyword table are still in the tree, unused |

The user's summary was accurate: it is a game engine for rectangles. The next
version has to stop being that.

### 0.1 Verified today, not assumed

A scratch crate in `/tmp` compiled offline against the cached registry, which
settles the three questions that would otherwise make this plan fiction:

1. **The 3D stack is available offline.** `bevy_pbr`, `bevy_light`, `bevy_camera`,
   `bevy_gltf`, `bevy_animation`, `bevy_scene`, `bevy_audio`, `png`, `hdr`,
   `vorbis`, `tonemapping_luts` all resolve and compile from the local cache.
2. **`bevy_gltf` needs a zstd backend**, or the build dies with
   `Choosing a zstd backend is required`. `zstd_rust` works offline (`ruzstd`, no
   C toolchain), so the feature list must include it. That is a trap I would have
   hit in hour two otherwise.
3. **The API names are not the ones in my memory**: shadows are
   `DirectionalLight { shadow_maps_enabled }`, not `shadows_enabled`; a glTF
   scene is loaded as `WorldAssetRoot(asset_server.load(GltfAssetLabel::Scene(0)
   .from_asset("x.glb")))`, not `SceneRoot`.

So 3D is **work, not research**. The research is in §6.

---

## 1. What "really usable" means — the checklist

Read off what Godot, Unity, and Bevy give a person on day one. This is the bar
I am measuring against, not "more features".

| Area | What other engines hand you | Kiwi now |
|---|---|---|
| 3D | camera (perspective/orbit), directional + point + spot lights, shadows, ambient, skybox, fog | ✗ |
| Graphs + timelines | a node canvas and a track view that cannot drift from the build | ✅ as of this pass |
| Models | glTF/OBJ import, sub-mesh selection, node hierarchy, instancing | ✗ |
| Materials | PBR, textures (albedo/normal/roughness), emissive, transparency | ✗ |
| Animation | imported clips, playback, looping, blend, animation state | ✗ |
| Audio | play/loop/volume/pitch, positional 3D sound | ✗ |
| Physics | AABB/capsule collision, gravity, triggers, raycast | 2D AABB only |
| Scenes | nested groups, prefabs, spawn at runtime, per-object overrides | flat list |
| Camera | follow/look-at, shake, zoom, second camera | fixed centred camera |
| Game feel | particles, tween/ease, timers, screen shake, transitions | ✗ |
| Tooling | scene tree, inspector, asset browser, live reload, profiler | text editor + 3 canvases |
| Shipping | `.exe`/`.app`/`.AppImage`, installers | bare binaries, folder bundles |

Trying to match that list feature for feature is how engines die. So the plan is
not "all of it" — it is the **minimum set that makes a 3D game possible**, then
the tooling that makes the set usable.

Minimum viable 3D, in my judgement:

1. `camera` with position/look-at/fov
2. `light` (directional, point, ambient) + shadows on by default
3. `sky` (cubemap + IBL so materials are not black)
4. `model "…glb"` with a transform, parented into a hierarchy
5. `texture` / `material` overrides on top of glTF materials
6. `animate "clip" loop` on a model
7. collision primitives + gravity + a `hits` that works in 3D

Everything else (particles, post FX, terrain, physics joints) comes after that
set is genuinely pleasant to use.

---

## 2. The language is now a slice of Rust

Decided after the v2 draft below was written. **v2 is dead**; it is kept at the end
of this section as a note on why it lost, because the reason matters more than the
plan did.

Full spec: [`docs/LANG.md`](LANG.md). Working parser: `crates/kiwi-script/src/v3`,
30 tests, `clippy -D warnings` clean.

### 2.1 The decision

> A `.kiwi` file is a Rust file — a subset of Rust, using Rust's tokens, Rust's
> blocks, Rust's expressions. Braces, never indentation.

v1 invented its own words (`thing`, `rule`, `when … -> …`). Every invented word is
a word that the highlighter, the formatter, the docs, the completion list and the
user each have to learn separately — and it forced the compiler into the one job I
did not want it to have: *translating*.

Three things fall out of the change, and all three were previous blockers:

| Before | Now |
|---|---|
| Bevy was one of five backends | Bevy is the default front door: `Query<&mut Transform>` means what it says |
| a keyword table in 6 languages | no table; `fn` / `let` / `struct` are already in every editor and every Rust book |
| `.kiwiwarp` / `.kiwistar` were their own languages | they add two items (`graph`, `timeline`) and reuse the same expressions |

And the thing v1 truly could not do — **nesting** — now comes for free. 3D is a
tree (mesh → material → texture), and in v3 a tree is just a struct in a struct in
a const:

```rust
spawn Island at (0.0, -1.0, 0.0) {
    body: Body {
        model: Model { path: "models/island.glb", scale: 1.0 },
        collide: Collide::Box { size: (20.0, 1.0, 20.0) },
    },
    fixed: true,
};
```

No `player_head_material_texture` naming convention. No second format to keep in
sync. That is the whole argument for braces and structs over a flat line list.

### 2.2 What it costs

| Piece | Work | State |
|---|---|---|
| lexer (Rust tokens, whole file) | rewritten | **done**, 12 tests |
| parser (items, statements, Pratt expressions) | rewritten | **done**, 18 tests |
| `Expr::render` (editor write-back) | new | **done**, round-trip tested |
| gen backends read the new tree | 5 backends | **done** |
| `graph … for Part`, block node bodies, one rule per graph | semantics | **done** |
| the two canvases read the parser, not a regex | editor | **done** |
| name resolution (`Speed` must exist) | new pass | **next** |
| example game migrated to v3 | 4 files | **done** |
| delete v1 parser + keyword table | removal | last, once nothing imports it |

The risky part was not the parser — it was that five backends had to be re-pointed
at a tree with real expressions in it. It cost what I said it would: the Godot and
LÖVE backends walk the lowered tree instead of emitting it verbatim, and Godot
needed `self` renamed because it is a keyword there (`for self in` is a parse
error, found by running `--check-only`, not by reading).

### 2.3 Exit test for this phase

The existing example game, rewritten in v3, must produce the same playable result
on Bevy and HTML — walk, jump, land, eat the coin — and `cargo fmt --check`,
`clippy -D warnings` and the full test suite must stay green. Until then, §2 is not
finished, no matter how good the parser is.

**Met.** `games/first-game` is written in v3 and every target is generated:

| Target | How it was checked |
|---|---|
| Bevy | `cargo build -p first-game` — the generated `main.rs` compiles |
| HTML | `node tools/play-html.mjs` — headless, holds right, jumps, eats two coins |
| LÖVE | `lua tools/play-love.lua` — same, one coin in the distance reached |
| Godot | `godot --headless --check-only`, then 300 frames with no error |
| JSON | parsed back, and every bracket balanced in a test |

What is *not* claimed: Godot's behaviour was checked by "runs clean", not by
watching the player — that gap is still a gap. The desktop window is no longer
one: `kiwi editor --window` was opened on this machine, screenshotted, and its
canvas read back pixel by pixel (`KIWI_PROBE=1` → `canvas star 1032x695
painted=43941`), which is what found the black Play panel and the text running
under the port circle.

### 2.4 The rejected v2 plan, for the record

> Indented blocks (2 spaces), `space 3d`, `group` / `place` prefabs, `track` for
> animation, multilingual keywords extended with `camera` / `sky` / `light`.

It lost on tooling, not on taste: formatters, diffs and merge tools never fully
agree about indentation, and one stray tab becomes a syntax error nobody can see.
It also kept the invented vocabulary alive, which kept the translator alive, which
kept the keyword table alive. v3 deletes all three at once.

---

## 3. Runtime: what has to exist under the language

### 3.1 Crate layout

`kiwi-core` is one file-per-concept today and would become a swamp. Split it:

```text
crates/kiwi-core        Kiwi builder facade + prelude (public API only)
crates/kiwi-scene        the runtime scene graph: things, transforms, parents
crates/kiwi-2d           2D parts: square, sprite, moves, falls, edible
crates/kiwi-3d           3D parts: mesh, material, collider, camera3d, light, sky
crates/kiwi-assets       asset roots, texture loading, glTF loading, hot reload
crates/kiwi-anim         clips, tracks, state switching, easing
crates/kiwi-audio        sound/music, 3D attenuation
crates/kiwi-script       compiler (unchanged shape, new grammar)
crates/kiwi-cat          .KiwiCat (unchanged)
crates/kiwi-cli          the single binary: build/run/export/editor
```

Rule I want to keep: **the public surface stays `Kiwi::new(..).thing(..).rule(..).run()`**.
Splitting crates must not become "now you import eight things".

### 3.2 The 3D parts, mapped to Bevy 0.20 (verified in the cached sources)

| Kiwi | Bevy 0.20 |
|---|---|
| `camera` | `Camera3d`, `Transform`, `PerspectiveProjection` |
| `sky "x.hdr"` | `Skybox { image, brightness, rotation }` (in `bevy_light`) + `EnvironmentMapLight` for IBL |
| `light "sun"` | `DirectionalLight { illuminance, shadow_maps_enabled, color }` |
| `light "lamp"` | `PointLight`, `SpotLight` |
| `model "x.glb"` | `WorldAssetRoot(asset_server.load(GltfAssetLabel::Scene(0).from_asset(path)))` |
| `texture` | `StandardMaterial { base_color_texture, normal_map_texture, .. }` |
| `animate "clip"` | `AnimationPlayer` + `AnimationTransitions` |

Those five lines are the entire difference between "rectangles" and "a scene".
The required feature list, verified by compiling it:

```toml
features = [
  "bevy_pbr", "bevy_light", "bevy_camera", "bevy_gltf", "bevy_animation",
  "bevy_scene", "bevy_audio", "png", "hdr", "vorbis",
  "tonemapping_luts", "zstd_rust",   # zstd_rust is not optional: glTF needs it
]
```

### 3.3 Asset pipeline

Start boring: read `assets/` next to the scripts, load glTF and PNG at runtime
with Bevy's loaders, keep the paths in `.KiwiCat` so a packed project still opens
its models. Cooking/compressing assets (KTX2, meshopt) is a later optimisation,
not a prerequisite.

Two decisions to make:

- **Binary in `.KiwiCat`**: assets are already `Vec<u8>` entries, so this works
  today; the runtime just needs to load from memory rather than a folder. Bevy
  supports registering an asset source, so `.KiwiCat` can be mounted as a real
  asset root. That is the clean version, and it is also what makes "one file"
  actually true.
- **Hot reload**: `AssetServer` already watches folders. The editor should build
  on that instead of a custom watcher.

### 3.4 Physics

Done, and not in the shape this section predicted. Instead of one module with
`box`/`sphere`/`capsule` shapes, the engine got a box solver: position-based
dynamics in 1/240 s sub-steps, inverse masses, friction and torque
(`crates/kiwi-core/src/physics.rs`), and the same arithmetic in all four
runnable targets — because "it plays the same everywhere" is worth more than
delegating one target's maths to a host engine.

Still absent, and deliberately: shapes other than a box, and joints. The DSL has
no word for either, and inventing syntax before somebody needs it is how three
sessions get wasted.

---

## 4. Backends: be honest per target

Not every exit can carry 3D. Pretending otherwise produces exports that look
fine and do nothing.

| Target | 2D | 3D | Notes |
|---|---|---|---|
| `bevy` | ✅ | ✅ | reference implementation |
| `godot` | ✅ | ✅ | `Node3D`, `MeshInstance3D`, `DirectionalLight3D`; own solver in sub-steps, with sound |
| `html` | ✅ | ⚠️ | WebGL2 by hand (no three.js dependency) — meshes + lights, no glTF import at first |
| `love` | ✅ | ❌ | LÖVE has no 3D; refuse 3D builds with a clear error. Own solver, with sound (mono) |
| `json` | ✅ | ✅ | the tree is the tree |

**Policy**: a target declares its capabilities; building a 3D scene for `love`
fails with "LÖVE cannot render 3D; use bevy/godot/html" at the file:line that
introduced the 3D thing. Silent downgrades are worse than refusals.

---

## 5. "Make the compiler one entity"

Reading this as: one binary you double-click, with a VSCode-shaped UI, not a page
served from a checkout.

Today: `kiwi` is already one binary, but it serves `design/editor.html` **from
disk** and opens your browser. Move the repo away and the editor is gone.

### Options, with the real cost

| Option | What it gives | Cost | Offline today |
|---|---|---|---|
| **A. Embed the page** (`include_str!`) + in-process server | single binary, no repo needed, browser window | small | ✅ |
| **B. A + native window** via `wry`/`tao` (WebView2/WKWebView/WebKitGTK) | a real app window, no browser chrome | medium, per-OS | ✅ **done** — `kiwi editor --window` |
| **C. Native window via `objc2` + WKWebView** (macOS only) | real window on this machine | medium, macOS-only | ✅ (objc2 cached) |
| **D. Rebuild the UI in Bevy UI** | one process, one renderer | very large; Bevy has no text editor widget | ✅ but not sane |
| **E. `eframe`/`egui` rewrite** | native, cross-platform | large rewrite + egui not cached | ❌ |

**Taken**: B, as the thin version — `wry` + `tao` behind `--window`, fifty lines,
sharing the browser mode's accept loop. Not Tauri: Tauri is this plus a build
script, a frontend build step, a capabilities file and a bundler, and this project
has nothing to put in any of them. D and E are still traps: writing a text editor
is a project, and the page already has the UI people liked.

What the window cost, measured rather than guessed: `cargo build --features
desktop` pulls the WebView crates (the crates *were* cached here, contrary to the
column above), the feature is off by default because Linux needs libwebkit2gtk,
and the macOS CI job now builds it so it cannot rot. What it bought: a Dock icon,
⌘W, no address bar, and port 0 — a second editor is no longer a bind error.

Also in A, for free:

- `kiwi editor --no-open` for headless/remote.
- `kiwi open Game.KiwiCat` → unpack to a temp dir, edit, repack on save. The
  single-file project becomes the thing you open, not the folder.

### UI spec (VSCode-shaped, 18px, green)

Keep what exists, then add the four things that make an editor feel real:

1. **Command palette** (`Ctrl/Cmd+Shift+P`) — every verb is a command.
2. **Quick open** (`Ctrl/Cmd+P`) — fuzzy file jump.
3. **Scene viewport** — a real 3D view in the editor (the Play view today is a
   compiled HTML iframe; for 3D the editor needs its own camera, or it needs to
   talk to a running game process).
4. **Inspector** — select a thing in the tree, edit numbers, write back to text.

The viewport is the honest hard part: either (a) the editor embeds a second
renderer, or (b) `kiwi run` opens the game window *and* a debug port the editor
talks to, so the editor manipulates the live scene. (b) is less code and gives
live editing; (a) is what people expect. I lean (b) first.

---

## 6. Research spikes before I promise anything

Each of these ends in a file in `docs/spikes/` with the result, or it does not
count as done.

1. **glTF in a single file** — can `.KiwiCat` be mounted as an `AssetSource` so
   `model "x.glb"` loads from inside the archive, not from disk?
2. **CJK font** — `Font::try_from_bytes` at runtime for Bevy text, so `say "你好"`
   stops drawing boxes. Which font, what licence, how big.
3. **Headless 3D testing** — can I render one frame offscreen and compare pixels,
   so "the skybox works" is a test and not a claim?
4. **WebGL2 without dependencies** — how much of the 3D subset is realistic in
   the HTML target before it becomes a different engine. (Partly answered: the
   Bevy side is fine, the question is only about the web runtime.)
5. **BSD truth** — what actually breaks on FreeBSD/NetBSD: `wgpu`, `winit`, or
   just the link step. Needs a machine or a CI runner, not a guess.
6. **Editor viewport** — cost of a debug socket in the running game vs embedding
   a renderer in the editor.
7. **Animation retargeting** — glTF clips are bound to skeleton node names; what
   happens when two models differ. Decide the subset we support.

---

## 7. Phases, each with an exit test

Ordered so that every phase leaves something demonstrable, and so the language
change happens before five backends have to be rewritten twice.

**P0 — Language v3 lands end to end**
Lexer and parser are already in (`crates/kiwi-script/src/v3`, 30 tests). What is
left: point the five backends at the new tree, add name resolution, rewrite the
example game, delete the v1 parser and its keyword table.
Exit: `kiwi build first-game --target bevy` and `--target html` both play from the
v3 sources (walk, jump, land, eat), and the v1 parser is gone from the tree.

**P1 — 3D core in Bevy**
camera, lights, skybox, model, material, hierarchy, 3D collision, shadows.
Exit: a `harbour.kiwi` scene renders a glTF model on a lit plane under a skybox,
verified by a headless frame capture + a screenshot in the README.

**P2 — Assets and animation**
`assets/` loading, `.KiwiCat` as an asset source, animation clips + `track`.
Exit: a packed `.KiwiCat` with a model, a texture and a clip runs from one file,
and the walk animation plays.

**P3 — Editor becomes an entity**
Embedded page, `kiwi open Game.KiwiCat`, command palette, quick open, inspector,
live scene via debug socket.
Exit: one binary, no repo, opens a project file, edits a value, sees it in the
running game.

**P4 — The boring things that make it shippable**
Audio, save/load, gamepad, pause, error overlay in the game window, installers
(`.app`/`.exe`/AppImage) on top of `export --os`.
Exit: a jam-sized game (menu → play → die → restart) built without touching Rust.

Each phase is roughly 2–4 working sessions of this kind. P2 and P3 are the ones
most likely to overrun.

---

## 8. What I will not do, and why

- **Not a general-purpose engine.** No terrain, no navmesh, no networking, no
  physics joints until the DSL can express them.
- **No silent feature downgrade per backend.** Unsupported = error with a location.
- **No second UI stack.** If Bevy UI cannot host the editor, the editor stays a
  page (option B/C), not a hand-written widget toolkit.
- **No "just port Godot".** The value here is the language, not another renderer.
- **No claiming BSD works because it compiles.** Separate claim, separate proof.

---

## 9. Decisions I need from you

1. **Editor window**: keep the browser (A), or spend a phase on a real window
   (B/C)? B needs network for `wry`; C is macOS-only but works offline today.
2. **HTML target and 3D**: hand-written WebGL (slow, honest, dependency-free), or
   skip 3D on the web and say so?
3. **Which 3D first**: third-person box demo (camera follows, one model, ground)
   or a fixed-camera diorama? The first exercises gameplay, the second exercises
   rendering.
4. **The `.KiwiCat` as the project**: should "open a project" always mean opening
   the single file, with the folder as an implementation detail?
