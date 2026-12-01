# Kiwi

**A small game engine that speaks plainly — and a compiler that does not stop at it.**

Kiwi is two things that happen to fit together:

1. **A language.** Three file formats that describe a 2D game in words a person
   already knows: things, parts, rules. Written in Rust, parsed by a real
   lexer + parser, with diagnostics that point at a line, a column and a length.
2. **An engine, and more.** The same tree compiles to Bevy Rust, to a single
   playable HTML file, or to JSON for your own tools. The language is not a
   wrapper around an engine; the engine is one of its backends.

```text
scene "First Level"
  window 960 x 540
  background #F2F5FB

  thing Player at (120, 120)
    moves 220
    falls 900
    square 32 x 32 #17A34A
    player

rule "Jump"
  when press space and Player.grounded -> Player.jump 560

rule "Eat coin"
  when Player.hits Coin -> Coin.vanish, score += 1, say "+1"
```

No `Query`, no `Res`, no `Entity`, no `Bundle`.

---

## Why

Bevy is not hard because it is badly designed. It is hard because its vocabulary
is written for people who think in compilers:

| Bevy | Kiwi | What it actually means |
|---|---|---|
| `Entity` | **Thing** | an object in the world: player, ground, coin |
| `Component` | **Part** | what it *has* decides what it *does* |
| `System` | **Rule** | when this happens, do that — every frame |
| `Query` | **Filter** | say who you want; the engine iterates |
| `Resource` | **Setting** | global values: score, time |
| `Schedule` | **Order** | rules run in the order you wrote them |
| `Bundle` | **Part group** | fit several parts at once |
| `World` | **Scene** | every thing + every setting |
| `Commands` | **To-do** | "do it after this frame" |

Kiwi keeps all of Bevy's power and changes none of its internals. Outgrow the
plain words and write raw Rust inside the same file; `rust { ... }` is copied
into the generated code verbatim.

## Install

Requires Rust 1.97.1+ — that is Bevy 0.20's own minimum, not our choice.
Install via [rustup](https://rustup.rs).

```bash
git clone <this-repo> kiwi
cd kiwi
cargo build --release
```

The `kiwi` binary lives in `crates/kiwi-cli`:

```bash
cargo install --path crates/kiwi-cli
# or, without installing:
cargo run -q -p kiwi-cli -- <verb>
```

## Quickstart

```bash
kiwi new hello          # scaffold games/hello with two script files
kiwi run hello          # compile to Bevy Rust, then launch the window
```

`A`/`D` or the arrow keys to walk, `space` to jump, `R` to restart.

### The seven verbs

```text
kiwi new   <name> [--lang en|zh]      create a game under games/
kiwi build [name] [--target T]        compile to bevy | html | json
kiwi check [name]                     compile, print diagnostics, write nothing
kiwi run   [name]                     compile, then run
kiwi list                             list games
kiwi editor                           serve the editor and its API
kiwi doctor                           check the environment
```

No `clap`, no argument-parsing framework: a CLI with seven verbs should not take
twenty seconds to build. `serde_json` is the only dependency, and only because
the editor speaks JSON.

## Targets

The tree is the product; the targets are exits.

| Target | Output | For |
|---|---|---|
| `bevy` (default) | `games/<g>/src/main.rs` | the native engine: Bevy 0.20 |
| `html` | `games/<g>/dist/game.html` | one file, no toolchain, opens in any browser |
| `json` | `games/<g>/dist/game.json` | editors, linters, your own code generators |

```bash
kiwi build first-game --target html   # then double-click dist/game.html
kiwi build first-game -t json         # the syntax tree, documented in gen/json.rs
```

The HTML backend is not a screenshot of the game; it is a small interpreter for
the same rule table the Rust engine uses. Same conditions, same actions, same
semantics — 1/120s fixed step, `AABB` collisions, key state, time windows.

## How the compiler is built

```text
source  ->  lexer  ->  parser  ->  Project (AST)  ->  backend  ->  text
             |          |
             +----------+--> Vec<Diagnostic>  (file, line, col, len, hint)
```

- `lexer.rs` — one line into tokens that remember their column. `#F2F5FB` is a
  colour, `//` is a comment, `→` and `->` are the same token.
- `parser.rs` — tokens into `Project`. **Collects every error instead of stopping
  at the first**, because a compiler that reports one problem per build wastes
  your afternoon.
- `diag.rs` — diagnostics are data, with an edit-distance "did you mean" that
  only speaks up when something is actually close.
- `check()` in `lib.rs` — the whole-project pass: rules naming things that do not
  exist, graphs with no gate, timelines pointing at missing graphs, segments
  running past the axis.
- `gen/bevy.rs`, `gen/html.rs`, `gen/json.rs` — three exits, one tree.

`kiwi-script` has **zero dependencies**. The parser is hand-written and the JSON
is emitted by hand, because a language tool you can read in one sitting is worth
more than a grammar you cannot debug.

## Three ways to say the same thing

Every format compiles to the same `Rule` list. That is why they mix freely.

### `.kiwi` — the text script

```text
scene "Level 1"
  thing Player at (100, 100)
    moves 200
    falls 900
    square 32 x 32 #5B7CFA
    player

rule "Steer"
  when hold left  -> Player.speed = -200
  when hold right -> Player.speed = 200
  when release    -> Player.speed = 0
```

### `.kiwiwarp` — the node graph

One line per wire you would drag. Positions after `@` are for the canvas; the
compiler ignores them, the editor owns them.

```text
warp "Jumping"
  node gate when press space @ 120 80
  node lift do Player.jump 520 @ 380 80
  link gate -> lift
```

### `.kiwistar` — the timeline

A flow chart over a time axis. Each segment becomes "in this time window **and**
the graph's own condition", so segments are real constraints, not decoration.

```text
star "Level 1"
  axis 0 12
  segment 0 4 use "Jumping"
  segment 4 9 use "Steer"
```

## Localization: English is canonical

The parser never compares raw words. Every token goes through a vocabulary table
that maps any language's spelling onto one canonical English key:

```text
"场景"  ─┐
"szene" ─┼─>  "scene"
"scene" ─┘
```

A Chinese studio writes `场景 / 东西 / 规则`, an English studio writes
`scene / thing / rule`, and **both compile to byte-identical output** — there is
a test that asserts exactly that. Adding a language means adding a string to
`VOCAB`; the parser does not change.

Shipped: English, 简体中文, 日本語, Español, Deutsch, Français.

`kiwi new <name> --lang zh` scaffolds a Chinese script. Everything else —
generated code, logs, errors, CLI output, the editor — is English.

## The editor

```bash
kiwi editor      # http://127.0.0.1:4270
```

A real front end talking to a real back end, because a page cannot write to disk
and an editor that cannot save is a drawing.

| Endpoint | Does |
|---|---|
| `GET /api/tree` | every game and the scripts inside it |
| `GET /api/file?path=…` | read one file |
| `PUT /api/file` | write one file |
| `POST /api/build` | compile, return `{ok, code, diagnostics[]}` |
| `POST /api/new` | scaffold a game |
| `GET /api/health` | server version and root |

Four views, all 18px radii, VSCode-shaped:

- **Script** — highlighted text, gutter markers on lines with diagnostics, click
  a problem in the panel to jump to the exact column.
- **KiwiWarp** — the graph, drawn from the file. Drag a node, the `@ x y` in the
  `.kiwiwarp` file changes, Save writes it. The file is the graph; there is no
  shadow state to drift.
- **KiwiStar** — segments on a ruler. Drag to move, drag the right edge to
  stretch; times are written back into the `.kiwistar` file.
- **Play** — pick `HTML`, press Build, and the compiled page runs in an iframe.

Paths are resolved and must stay inside the project; `../../etc/passwd` gets a
403, and there are tests for it.

## Project layout

```text
crates/kiwi-core      the engine: Bevy, renamed                (Rust)
crates/kiwi-script    lexer, parser, diagnostics, 3 backends   (Rust, zero deps)
crates/kiwi-cli       the `kiwi` command + the editor server   (Rust)
games/first-game      example game, scripts only
tools/kiwiwatch       file watcher that restarts your game     (Go)
design/editor.html    the editor page (driven by the API)
```

Why one Go tool in a Rust project: `kiwiwatch` sits still for hours watching the
filesystem and must survive restarts of the game it supervises — an independent,
long-lived, single-purpose process. Go gives that for 2.9 MB with no dependency
graph. Everything else is Rust.

## Roadmap

- [ ] **Chinese glyphs on screen** — Bevy's default font has no CJK coverage, so
      `say "你好"` logs fine but draws boxes. Needs a bundled font.
- [ ] `when` blocks with several lines, and `else`
- [ ] Sprite sheets and animation parts
- [ ] Language server (`kiwi check --json` already gives the data; it needs the
      protocol on top)
- [ ] A project manifest instead of editing the workspace `members` list

## Contributing

Read [CONTRIBUTING.md](CONTRIBUTING.md). Short version: `cargo test --workspace`,
`cargo fmt --all --check`, `cargo clippy -- -D warnings`, never hardcode a
keyword in the parser, and keep the plain vocabulary.

## License

MIT. See [LICENSE](LICENSE).
