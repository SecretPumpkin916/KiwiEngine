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
| editor with real backend (read/write/build/drag) | editor is a page in a browser, not a window |
| multilingual keywords, one canonical tree | no skybox, no fog, no shadows, no post-processing |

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

## 2. The surgery: the language cannot stay flat

This is the part I would attack first, because everything else inherits it.

Today a `.kiwi` file is a **flat list of lines**. `thing` starts a block, and the
block ends when the next `thing` starts. There is no nesting, no lists, no way to
say "this mesh has this material which has this texture" except by inventing a
naming convention.

3D is a tree, and animation is a timeline with curves. A flat line format can
describe neither without becoming a pile of `player_head_material_texture` names.

### What I want to add

**Indented blocks** (2 spaces, like the current style — the language already
looks like this, it just does not mean it):

```text
scene "Harbour"
  space 3d
  window 1280 x 720
  background #0F1419

  sky "textures/dusk_sky.hdr" brightness 1.2

  camera at (0, 2, -6) look at (0, 1, 0) fov 55

  light "sun" direction (-0.4, -1, -0.3) colour #FFF3D6 strength 3.0 shadow on

  thing Player at (0, 0, 0)
    model "models/player.glb" scale 0.8
    animate "idle" loop
    collide capsule 0.4 1.6
    falls 9.8
    player

  thing Island at (0, -1, 0)
    model "models/island.glb"
    collide box 20 1 20
    static
```

**Reusable groups / prefabs** — a named block you can place more than once:

```text
group "Coin"
  thing body
    model "models/coin.glb"
    spins 1.4
    collide sphere 0.3
    edible

place "Coin" at (2, 1, 3)
place "Coin" at (4, 1, 6)
```

**Animation as data**, so both a text person and a timeline person can edit it:

```text
track "Player"
  at 0.0 play "idle" loop
  at 2.4 play "jump" once
  at 3.1 play "run" loop
```

**2D keeps working.** `space 2d` is the default; the existing example game must
compile to byte-identical output after the change. That is the regression test
for this whole phase.

### What this costs

The parser becomes a real indentation-aware parser (stack of open blocks),
`Thing` gains children and an asset list, and every backend has to grow matching
concepts. That is the single largest change in this plan, and it touches
everything. I would rather do it once, properly, than bolt 3D onto a flat list.

### Compatibility promise

| Syntax | Fate |
|---|---|
| flat `thing` blocks, current rules | kept verbatim, still the default |
| `when … -> …` one-liners | kept |
| multilingual keywords | kept, and extended with the new words (`camera`, `sky`, …) |
| `rust { … }` escape hatch | kept, and becomes the documented way to do anything I did not plan for |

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

2D AABB is a special case of 3D AABB, so: one collision module, shapes
(`box`, `sphere`, `capsule`), gravity, and `hits` resolved by shape overlap.
No solver, no stacking, no joints — the DSL has no way to ask for them yet, and
pretending otherwise is how I would waste three sessions.

---

## 4. Backends: be honest per target

Not every exit can carry 3D. Pretending otherwise produces exports that look
fine and do nothing.

| Target | 2D | 3D | Notes |
|---|---|---|---|
| `bevy` | ✅ | ✅ | reference implementation |
| `godot` | ✅ | ✅ | `Node3D`, `MeshInstance3D`, `DirectionalLight3D`, `WorldEnvironment` |
| `html` | ✅ | ⚠️ | WebGL2 by hand (no three.js dependency) — meshes + lights, no glTF import at first |
| `love` | ✅ | ❌ | LÖVE has no 3D; refuse 3D builds with a clear error instead of emitting garbage |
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
| **B. A + native window** via `wry`/`tao` (WebView2/WKWebView/WebKitGTK) | a real app window, no browser chrome | medium, per-OS | ❌ crates not cached |
| **C. Native window via `objc2` + WKWebView** (macOS only) | real window on this machine | medium, macOS-only | ✅ (objc2 cached) |
| **D. Rebuild the UI in Bevy UI** | one process, one renderer | very large; Bevy has no text editor widget | ✅ but not sane |
| **E. `eframe`/`egui` rewrite** | native, cross-platform | large rewrite + egui not cached | ❌ |

**Recommendation**: A now, thin B later behind a `--window` flag (or C on macOS
first if the user wants a window this week). D and E are traps: writing a text
editor is a project, and the page already has the UI people liked.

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

**P0 — Language v2 (blocks + 3D vocabulary)**
Parser grows indented blocks, `group`/`place`, `space 3d`, and the 3D nouns.
Exit: the existing 2D example compiles to byte-identical output (regression),
and `check` reports unknown 3D words with positions.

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
