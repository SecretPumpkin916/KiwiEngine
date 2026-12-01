# Changelog

All notable changes to this project. Format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions follow
[SemVer](https://semver.org/).

## [Unreleased]

### Changed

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
