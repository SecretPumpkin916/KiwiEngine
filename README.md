# Kiwi

**A small game engine that speaks plainly.**

Kiwi is a thin layer over [Bevy](https://bevyengine.org) that replaces the
engine's vocabulary with words people already use. Same engine underneath, same
performance, same ECS — different names, and a script format you can read out
loud.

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

That is a playable game. No `Query`, no `Res`, no `Entity`, no `Bundle`.

---

## Why

Bevy is not hard because it is badly designed. It is hard because its
vocabulary is written for people who think in compilers:

| Bevy | Kiwi | What it actually means |
|---|---|---|
| `Entity` | **Thing** | an object in the world: player, ground, coin |
| `Component` | **Part** | what it *has* decides what it *does* |
| `System` | **Rule** | when this happens, do that — every frame |
| `Query` | **Filter** | say who you want; the engine iterates |
| `Resource` | **Setting** | global values: score, time |
| `Schedule` | **Order** | rules run in the order you wrote them |
| `Event` | **Message** | things talking to each other |
| `Bundle` | **Part group** | fit several parts at once |
| `Plugin` | **Module** | a whole bag of features |
| `World` | **Scene** | every thing + every setting |
| `Commands` | **To-do** | "do it after this frame" |

Kiwi keeps all of Bevy's power and changes none of its internals. If you
outgrow the plain words, drop into raw Rust inside the same file — `rust { ... }`
is copied into the generated code verbatim.

## Install

Requires Rust 1.97.1+ — that is Bevy 0.20's own minimum, not our choice.
Install via [rustup](https://rustup.rs).

```bash
git clone <this-repo> kiwi
cd kiwi
cargo build --release
```

The `kiwi` command lives in `crates/kiwi-cli`. Either `cargo install --path crates/kiwi-cli`
or use it through cargo:

```bash
cargo run -q -p kiwi-cli -- <verb>
```

## Quickstart

```bash
kiwi new hello          # scaffold games/hello with two script files
kiwi run hello          # compile the scripts, then launch the window
```

`left` / `right` or `A` / `D` to walk, `space` to jump. Eat the spinning
squares.

### The six verbs

```text
kiwi new   <name> [--lang en|zh]   create a game under games/
kiwi build [name]                  compile .kiwi / .kiwiwarp / .kiwistar to Rust
kiwi run   [name]                  compile, then run
kiwi list                          list games
kiwi editor                        open the editor in a browser
kiwi doctor                        check the environment
```

There is no `clap` and there are no dependencies — a CLI with six arguments
should not take twenty seconds to build.

## Three ways to say the same thing

Every format compiles to the same `RuleRow` table, and the engine has exactly
one interpreter for that table. This is the core design decision: rules are
**data**, not generated code. That is why the three formats can be mixed freely
inside one game.

### `.kiwi` — the text script

For people who like typing. Scene on top, rules below.

```text
scene "Level 1"
  window 960 x 540
  background #F2F5FB

  thing Player at (100, 100)
    moves 200
    falls 900
    square 32 x 32 #5B7CFA
    player

  thing Ground at (0, 460)
    square 960 x 40 #D8DEF0
    static

rule "Steer"
  when hold left  -> Player.speed = -200
  when hold right -> Player.speed = 200
  when release    -> Player.speed = 0
```

### `.kiwiwarp` — the node graph

For people who like wiring things up. One line per wire you would drag.

```text
warp "Jumping"
  node gate when press space @ 120 80
  node lift do Player.jump 520 @ 380 80
  link gate -> lift
```

### `.kiwistar` — the timeline

A flow chart laid over a time axis. Each segment becomes "in this time window
**and** the graph's own condition", so segments are real constraints, not
decoration.

```text
star "Level 1"
  axis 0 12
  segment 0 4 use "Jumping"
  segment 4 9 use "Steer"
```

## Localization: English is canonical

The parser never compares raw words. Every token goes through a vocabulary
table that maps any language's spelling onto one canonical English key:

```text
"场景"  ─┐
"szene" ─┼─>  "scene"
"scene" ─┘
```

So a Chinese studio can write `场景 / 东西 / 规则` and an English studio can
write `scene / thing / rule`, and **both produce byte-identical Rust**. Adding a
language means adding a string to `VOCAB` in `crates/kiwi-script/src/lib.rs`;
the parser does not change.

Shipped today: English, 简体中文, 日本語, Español, Deutsch, Français (keywords only;
the vocabulary is a table, and a table grows by one row at a time).

`kiwi new <name> --lang zh` scaffolds a Chinese script. Everything else —
generated code, logs, errors, CLI output, the editor — is English.

## The editor

```bash
kiwi editor
```

Serves `design/editor.html` on `127.0.0.1:4270` from a small Rust HTTP server,
VSCode-shaped: activity bar, explorer, tabs, inspector, status bar. Every corner
is an 18px radius. Four views:

- **Script** — the `.kiwi` text, highlighted, with colour swatches
- **KiwiWarp** — a real node canvas; drag a node and the wire follows
- **KiwiStar** — flow chart, timeline ruler, draggable segments, a playhead
- **Concepts** — Bevy's word beside Kiwi's

The preview in the corner is a playable mini-game: `A`/`D` to move, `space` to
jump, and it only jumps during the first timeline segment.

The editor is currently a viewer, not an editor that writes back to disk. See
[Roadmap](#roadmap).

## Project layout

```text
crates/kiwi-core      the engine: Bevy, renamed              (Rust)
crates/kiwi-script    .kiwi/.kiwiwarp/.kiwistar -> Rust       (Rust, zero deps)
crates/kiwi-cli       the `kiwi` command                      (Rust, zero deps)
games/first-game      example game, scripts only
tools/kiwiwatch       file watcher that restarts your game    (Go)
design/editor.html    the editor
```

Why one Go tool in a Rust project: `kiwiwatch` sits still for hours watching the
filesystem and must survive restarts of the game it supervises — an independent,
long-lived, single-purpose process. Go gives that for 2.9 MB with no
`node_modules` and no cargo dependency graph. Everything else is Rust.

## Roadmap

- [ ] **Editor write-back** — save dragged nodes to `.kiwiwarp` (needs a POST
      endpoint on the local server). This is the biggest gap: right now the node
      canvas is a demo.
- [ ] **Chinese glyphs** — Bevy's default font has no CJK coverage, so `say "你好"`
      prints to the console but renders as boxes on screen. Needs a bundled font.
- [ ] `when` blocks with multiple lines and `else`
- [ ] Sprite sheets and animations
- [ ] A real project manifest instead of the workspace `members` list

## Contributing

Read [CONTRIBUTING.md](CONTRIBUTING.md). Short version: `cargo test --workspace`,
`cargo fmt`, keep the plain vocabulary, and never hardcode a keyword in the
parser.

## License

MIT. See [LICENSE](LICENSE).
