# Kiwi

**A game engine whose language is a slice of Rust, a compiler with five exits,
and a project format you can hand someone.**

This project is licensed under the Reciprocal Source License (RSL) v1.0.

RSL is a source-available license. It is **NOT** an OSI-approved open source
license, because it conditions the rights granted on compliance with its
AI/ingestion and file-level disclosure requirements.

Full terms: see the [LICENSE](LICENSE) file.

Kiwi is three things that fit together:

1. **A language that is Rust.** Not Rust-like — a subset of Rust. Braces, no
   significant indentation, `fn`/`let`/`if`/`struct`/`const`, and Bevy's own names
   passed straight through. Everything you know about Rust is true here, so there
   is nothing new to learn and no keyword table to maintain.
2. **A compiler.** The same tree goes to Bevy Rust, one playable HTML file, a
   Godot 4 project, a LÖVE project, or JSON for your own tools. It resolves names
   across files, so `p.speeed` is an error with `did you mean speed?`, not a
   silent zero at run time.
3. **A project format.** `.KiwiCat` holds a whole game — scripts, assets, name —
   in one file. And `kiwi export --os …` turns it into an executable.

It has a real solver, real light and real sound: a multi-body position-based
solver (crates stack, get pushed, and friction stops them), per-face lighting
with a highlight and distance haze in the browser, cascaded shadows and MSAA
natively, and three synthesised sounds placed by distance and stereo position,
muffled by walls and bent round their edges, in a room — with every landing in
the level audible, not just yours, so a crate falling behind a wall is the sound
that tells you the wall is there. Walls are made of wood, stone, glass or metal,
and the material changes both what you hear and how a crate slides on it, because
a material that only changed the sound would be a texture with opinions. All with no new keywords and no asset files. The acoustics are one model in one file
(`crates/kiwi-core/src/acoustics.rs`) and the same model in all four runnable
targets, because a browser build that hears a different room is a different
game.

It also goes 3D, in the same language: `Cube { w, h, d }` instead of `Square`,
`at (x, y, z)` instead of `at (x, y)`, and `zspeed` for walking through depth.
The camera follows the player, `near` measures all three axes, and the native
build puts a perspective camera in front of the boxes.

```rust
#![scene(name = "First Level", window = (960, 540), background = "#F2F5FB")]
use kiwi::prelude::*;

#[part]
struct Player {
    pos: Vec2,
    speed: f32,
    fall: f32,
    body: Square,
    player: bool,
}

#[part]
struct Coin {
    pos: Vec2,
    body: Square,
    edible: bool,
}

spawn Player at (120.0, 120.0) {
    speed: 220.0,
    fall: 900.0,
    body: Square { w: 32.0, h: 32.0, color: "#17A34A" },
    player: true,
};

spawn Coin at (400.0, 200.0) {
    body: Square { w: 16.0, h: 16.0, color: "#FFD34D" },
    edible: true,
};

#[rule("Jump")]
fn jump(keys: Res<Keys>, mut q: Query<(&mut Speed, &mut Pos)>) {
    for (mut speed, mut pos) in &mut q {
        if keys.pressed(Space) && pos.grounded() {
            speed.1 = -560.0;
        }
    }
}

#[rule("Eat coin")]
fn eat(mut coins: Query<(&mut Alive, &Pos)>, player: Query<&Pos, With<Player>>) {
    for (mut alive, coin) in &mut coins {
        for p in &player {
            if near(coin.0, p.0, 24.0) {
                alive.0 = false;
            }
        }
    }
}
```

That is a real Rust file. `rustc` would parse it; Kiwi only narrows what it
accepts and gives it a scene to live in.

---

## Why a subset, and not a new language

The first version of Kiwi invented words — `thing`, `rule`, `when … -> …` — and
translated Bevy into them. It read nicely and it was the wrong trade: every
invented word is a word the highlighter, the formatter, the docs, the completion
list and the user each have to learn separately, and it turned the compiler into a
translator.

So the language now gives things up instead of renaming them.

| Removed | Because | Write this instead |
|---|---|---|
| lifetimes `'a` | the first wall every beginner hits | nothing — system params elide them |
| `trait`, `impl Trait`, `dyn`, `impl` blocks | a game does not need them to ship | `#[part]` + plain functions |
| generic declarations, `macro_rules!` | a type theory and a macro system are languages inside the language | attributes |
| `unsafe`, `async`/`await`, `mod` | nothing to escape, nothing to await, one file | — |

| Kept | Because |
|---|---|
| `struct`, `enum`, `const`, `fn`, `let`, `if`, `match`, `for`, `while` | these are how you say anything at all |
| `Query<&mut Transform>`, `Res<Time>`, `Commands` | Bevy is the default target, not a translation of it |
| `#[part]`, `#[rule("Steer")]`, `#![scene(…)]` | how Kiwi says what Rust needs a macro for |
| `spawn Player at (…) { … };` | the one piece of sugar: placing a thing is the most common line in a game |
| `println!`, `vec!`, method chains, closures, `?` | so you can write ordinary Rust, not only engine code |

Full spec: [`docs/LANG.md`](docs/LANG.md).

> **Status.** The language, the lowering, and all five backends. The example game
> in `games/first-game` is written in v3 and every target is generated from it:
> the Bevy output compiles, the HTML output is played headlessly in a test, the
> LÖVE output is run with a Lua stub, and the Godot output passes its own parse
> check, and both are driven through a real push and landing before they are
> believed (`tools/test-godot.mjs`, `tools/test-love.lua`). `docs/PLAN.md` §2.3 lists exactly what
> was checked and what was not.

## Install

Requires Rust 1.97.1+ — that is Bevy 0.20's own minimum, not our choice.
Install via [rustup](https://rustup.rs).

```bash
git clone <this-repo> kiwi
cd kiwi
cargo install --path crates/kiwi-cli     # puts `kiwi` on your PATH
```

## Quickstart

```bash
kiwi new hello          # scaffold games/hello with two script files
kiwi run hello          # compile to Bevy Rust, then launch the window
```

`A`/`D` or the arrow keys to walk, `space` to jump, `R` to restart.

### Verbs

```text
kiwi new   <name> [--lang en|zh]      create a game under games/
kiwi build [name] [--target T]        compile to bevy | html | json | godot | love
kiwi check [name]                     compile, print diagnostics, write nothing
kiwi pack  [name] [-o FILE]           the whole project as one .KiwiCat
kiwi unpack FILE [-d DIR]             a .KiwiCat back into scripts
kiwi export [name] --to T             another engine's project format
kiwi export [name] --os OS            standalone crate + native executable
kiwi run   [name]                     compile, then run
kiwi list                             list games
kiwi editor                           serve the editor and its API
kiwi editor --window                  the same page in a real window
kiwi doctor                           check the environment
```

## Where the tree can go

The tree is the product; the targets are exits. Every backend interprets the
same rule table, so a rule means the same thing wherever it lands.

| Target | Output | For |
|---|---|---|
| `bevy` (default) | `games/<g>/src/main.rs` | the native engine: Bevy 0.20 |
| `html` | `games/<g>/dist/game.html` | one file, opens in any browser |
| `godot` | `games/<g>/dist/godot/` | open the folder in Godot 4, press F5 |
| `love` | `games/<g>/dist/love/` | `love games/<g>/dist/love` |
| `json` | `games/<g>/dist/game.json` | editors, linters, your own generators |

```bash
kiwi build first-game --target godot
```

The Godot export writes `project.godot`, `main.tscn` and one `main.gd` that
interprets the rules; the LÖVE export writes `conf.lua` and `main.lua`. Neither
delegates to the host engine's physics: both run the same PBD solver as the
native and browser builds, in 1/240 s sub-steps, with inverse masses — so a
crate is pushed by the player, a wall is not, and a stack settles.

Both are *driven*, not just loaded, before they are believed:
`tools/test-godot.mjs` builds a stage, holds `d` for a second and a half through
the generated `_debug_frame` seam, and asserts the crate moved 180 px, the wall
did not, and the crate is resting on the floor; `tools/test-love.lua` does the
same to the LÖVE build against a stubbed `love` table, and also counts the audio
buffers baked and the voices played.

## Shipping

### One file: `.KiwiCat`

```bash
kiwi pack first-game                 # -> games/first-game/dist/first-game.KiwiCat
kiwi unpack first-game.KiwiCat -d ~/elsewhere/first-game
```

It is a real container, not a renamed zip:

```text
offset 0    b"KIWICAT1"
offset 8    u32 version
offset 12   u32 index_len
offset 16   u32 entry_count
offset 20   u32 reserved
offset 24   index (JSON): { path, offset, size, stored, packed, crc32 }
offset 24+index_len   payload: each entry deflate-compressed on its own
```

The index is in front so a reader can list a project without unpacking it; every
entry carries its own CRC so a damaged file is *named* instead of failing the
whole archive; paths are normalised and traversal is dropped. `kiwi-cat` is a
small crate with tests for all of that, so other tools can read the format
without going through the CLI.

### An executable

```bash
kiwi export first-game --os native     # this machine
kiwi export first-game --os windows    # or linux, macos, freebsd, netbsd, openbsd
```

This generates `games/first-game/dist/first-game-<os>/`: a complete Rust crate
with the engine source copied in, so it builds on a machine that has never heard
of this repository. `native` then builds it and leaves the binary in the folder.

For another operating system the folder is still generated, and the build runs
with `--target <triple>`:

| `--os` | triple |
|---|---|
| `macos` | `aarch64-apple-darwin` |
| `linux` | `x86_64-unknown-linux-gnu` |
| `windows` | `x86_64-pc-windows-gnu` |
| `freebsd` | `x86_64-unknown-freebsd` |
| `netbsd` | `x86_64-unknown-netbsd` |
| `openbsd` | `x86_64-unknown-openbsd` |

If the target's std is not installed, Kiwi says exactly what to run
(`rustup target add …`) and still leaves a working project behind.

**What I can and cannot promise about the BSDs.** The Rust side of the story is
fine: `x86_64-unknown-freebsd` and `x86_64-unknown-netbsd` are official targets,
and Kiwi generates and attempts the build. Whether the *engine* renders there is
Bevy's business, not ours — `wgpu` + `winit` mean FreeBSD (Vulkan or GLES through
X11/Wayland) usually works and NetBSD usually does not. The compiler, the check
pass, `.KiwiCat`, and the HTML/Godot/LÖVE exports are platform-neutral. I verified
the native executable on macOS; I could not verify the BSD binaries here because
that needs a cross toolchain this machine does not have.

### The editor, as an app

```bash
kiwi bundle                # -> dist/Kiwi.app, release, signed, 2.5 MB
kiwi bundle --debug        # the same, unoptimised, if you are iterating
```

A bundle rather than a binary, because Finder has no idea what to do with a bare
executable. The app carries the editor *inside* it — `Contents/MacOS/kiwi-bin` —
so `cargo clean` does not break it, resolves its own directory in the launcher,
so it can be moved to `/Applications`, and records which project it opens in
`Contents/Resources/project` rather than in a line of shell, so that path can be
changed without a rebuild (`KIWI_PROJECT=/path/to/other kiwi.app`). It is
ad-hoc signed: unsigned bundles whose contents changed after linking are the
ones Gatekeeper calls "damaged".

It carries the editor, not your games. An editor edits the project it was
pointed at, and that project is a directory of `.kiwi` files.

## How the compiler is built

```text
source  ->  lexer  ->  parser  ->  File (AST)  ->  backend  ->  files
             |          |
             +----------+--> Vec<Diagnostic>  (file, line, col, len, hint)
```

- `v3/lex.rs` — the **whole file** into tokens, because v3 is not line-oriented.
  Rust's token grammar exactly: `//` and nesting `/* */`, string escapes, char
  literals, `1_000` / `0xFF` / `3.5f32`, `::` `->` `..=` and the rest by longest
  match, Unicode identifiers so `玩家` is a legal name.
- `v3/parse.rs` — tokens into `File`. Recursive descent for items and statements,
  Pratt for expressions, so precedence is a table and not a pile of `if`s.
  **Collects every error instead of stopping at the first**, and every recovery
  point is chosen so one bad statement does not eat the next two.
- `v3/syntax.rs` — the tree, and `Expr::render`, which puts an expression back into
  source form. That is not decoration: the graph editor writes node bodies back to
  the file with it, and a test asserts `parse → render → parse` is stable.
- `diag.rs` — diagnostics are data, with an edit-distance "did you mean" that only
  speaks up when something is actually close (`fnn` → `fn`).
- `gen/*.rs` — five exits, one tree. A backend returns files, not a string,
  because "export to Godot" is a project.

`kiwi-script` has **zero dependencies**. The parser is hand-written and the JSON
is emitted by hand, because a language tool you can read in one sitting is worth
more than a grammar you cannot debug.

## Three files, one grammar

`.kiwi` holds the game. The other two add one item each and reuse the same
expressions — there is no second parser to keep in sync.

### `.kiwiwarp` — the node graph

One line per wire you would drag. The body is a real expression, so the editor can
complete it and the compiler can check it later. `@ (x, y)` is canvas position: the
compiler ignores it, the editor owns it.

```rust
graph "Hop" for Player {
    node gate when keys.pressed(Space) && self.on_ground @ (120.0, 80.0);
    node lift do { self.vy = -600.0; } @ (380.0, 80.0);
    link gate -> lift;
}
```

`for Player` is the loop the nodes run in, and `self` is the player — the same
thing `for p in &mut q` says in a function, said once for the graph. A `do` node
may hold a block, so a jump is one node and not three. The gate is tested *inside*
the loop, because `self.on_ground` is a question about one player.

### `.kiwistar` — the timeline

Timestamps are Rust ranges, so a span reads like a slice.

```rust
timeline "Level 1" {
    axis 0.0 .. 12.0;
    span 0.0 .. 12.0 { warp "Hop"; }
}
```

Each span becomes "in this time window **and** the graph's own condition", so spans
are real constraints, not decoration. A graph a timeline plays is *only* the timed
rule — it is not also a standing rule, because that would run its body twice a
frame and nothing in the file would explain why.

## The editor

```bash
kiwi editor              # http://127.0.0.1:4270, in your browser
kiwi editor --window     # the same page in a real window
```

A real front end talking to a real back end, because a page cannot write to disk
and an editor that cannot save is a drawing.

`--window` is a feature, because it links a system WebView and on Linux that
means libwebkit2gtk:

```bash
cargo build -p kiwi-cli --features desktop
kiwi editor --window
```

It is not Tauri. Tauri is `wry` — the WebView it uses — plus a build script, a
frontend build step, a capabilities file, an IPC allow-list and a bundler, for a
page that is already one HTML file and a server that already exists. `wry` plus
`tao` is fifty lines in `crates/kiwi-cli/src/window.rs`, they share the same
`accept` loop as browser mode, and the port is asked from the OS (`:0`) so a
second editor is not "address already in use". The window buys a Dock icon, ⌘W,
no address bar, and no tab you can close by accident. What it does not buy: a
native toolkit. The editor is 1,500 lines of canvas and textarea JavaScript that
works; rewriting it in egui or gpui would be a month and every widget would start
from zero.

Two environment variables exist for the same reason — looking at it:

| Variable | Does |
|---|---|
| `KIWI_START_VIEW=warp\|star\|preview` | open that view, on a file that can show it |
| `KIWI_ALL_SPACES=1` | keep the window on every Space (screen recording) |
| `KIWI_PROBE=1` | the page reports nodes, views, and canvas pixels to the terminal |

| Endpoint | Does |
|---|---|
| `GET /api/tree` | every game and the scripts inside it |
| `GET /api/file?path=…` | read one file |
| `PUT /api/file` | write one file |
| `POST /api/build` | compile, return `{ok, files[], code, diagnostics[]}` |
| `POST /api/pack` | write `dist/<game>.KiwiCat` |
| `POST /api/new` | scaffold a game |
| `POST /api/structure` | graphs and timelines in one file, as the parser sees them |
| `GET /api/health` | server version and root |

Four views, all 18px radii, VSCode-shaped: **Script** (highlighted, gutter
markers, clickable problems that jump to the column), **KiwiWarp**, **KiwiStar**,
**Play** (the HTML build runs in an iframe). Pick any of the five targets in the
title bar; **Pack** writes a `.KiwiCat`. A view is addressable — `#star` opens
the timeline on the first `.kiwistar` in the project — so a link can point at the
thing you are asking about.

The two canvases do not parse anything. They ask the server for
`POST /api/structure` — which is the real parser — and draw that, so a node the
compiler rejects is a node the canvas paints red, on the line it came from. Drag a
node and the `@ (x, y)` changes; drag its right-hand dot onto another node and a
`link` line appears; double-click and the code opens at that line. On the timeline
a drag moves or stretches a span, a drag on the empty lane makes one, and a
double-click picks which graph it plays. Every gesture edits text, which is the
only state there is, so nothing can drift out of sync with the file.

Paths are resolved and must stay inside the project; `../../etc/passwd` gets a
403, and there are tests for it.

## Project layout

```text
crates/kiwi-core      the engine: a thin layer over Bevy          (Rust)
crates/kiwi-script    lexer, parser, diagnostics, 5 backends      (Rust, zero deps)
crates/kiwi-cat       the .KiwiCat container                      (Rust)
crates/kiwi-cli       the `kiwi` command, export, editor server   (Rust)
games/first-game      example game, scripts only
tools/kiwiwatch       file watcher that restarts your game        (Go)
tools/test-editor.mjs exercises the canvas code without a browser  (Node)
design/editor.html    the editor page (driven by the API)
```

## What comes next

`docs/PLAN.md` is the engineering plan for 0.2: 3D, model import, animation, the
editor becoming a real application, and the checklist I am measuring against.
It is written as a plan, with the parts I have already verified marked as
verified and the parts that are still guesses marked as guesses.

## Roadmap

- [x] **Backends read the v3 tree** — five of them, each verified by running it
- [ ] **Chinese glyphs on screen** — Bevy's default font has no CJK coverage, so
      `say("你好")` logs fine but draws boxes. Needs a bundled font.
- [ ] **Name resolution** — a typo in a rule body is still a silent zero
- [ ] **3D**: camera, lights, skybox, glTF import, animation
- [ ] Sprite sheets and animation parts
- [ ] A language server (`kiwi check` already produces the diagnostics)
- [ ] Verify the BSD binaries in CI instead of only generating them

## Contributing

Read [CONTRIBUTING.md](CONTRIBUTING.md). Short version: `cargo test --workspace`,
`cargo fmt --all --check`, `cargo clippy -- -D warnings`, never hardcode a
keyword in the parser, and keep the plain vocabulary.

## License

[Reciprocal Source License (RSL) v1.0](LICENSE), © 2026 SecretPumpkin.

Source-available, not OSI open source. You may run, modify, redistribute and use
it commercially; in exchange you keep the notices, publish the files you changed
(Section 3, file-level), and either meet the open terms of Section 4 or keep your
model out of it. Closed-source distribution, closed-source SaaS, and training on
the code without the Section 4 conditions all need a separate written license:
secretpumpkin@keemail.me.
