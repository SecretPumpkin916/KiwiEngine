# Changelog

All notable changes to this project. Format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions follow
[SemVer](https://semver.org/).

## [Unreleased]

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
