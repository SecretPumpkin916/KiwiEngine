# Contributing to Kiwi

Thanks for taking a look. Kiwi is small on purpose; the bar for adding
something is "does this make the engine easier to explain?"

## Ground rules

1. **English is the canonical language.** Code, comments, commit messages, docs,
   identifiers, error messages: English. Other languages live in the vocabulary
   table as aliases, never in the parser.
2. **No keyword may be hardcoded.** If you find yourself writing
   `if word == "scene"`, stop: add an entry to `VOCAB` and compare canonical
   keys instead.
3. **Rules are data, not code.** The three formats all fill a `RuleRow` table and
   the engine interprets it. Do not make one format generate code the others
   cannot produce.
4. **Plain words win over correct words.** If a name needs a paragraph of
   explanation, it is the wrong name.

## Before you send a patch

```bash
cargo test --workspace                       # includes the cross-language equivalence test
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
(cd tools/kiwiwatch && go vet ./... && go build -o /dev/null .)

cargo run -q -p kiwi-cli -- check first-game          # no diagnostics expected
cargo run -q -p kiwi-cli -- build first-game -t bevy  # generated Rust must compile
cargo check -p first-game
cargo run -q -p kiwi-cli -- build first-game -t html  # generated page
```

CI runs exactly this. A patch that fails any line is not ready.

## Adding a language

One line in `VOCAB` (`crates/kiwi-script/src/vocab.rs`):

```rust
("scene", &["scene", "场景", "シーン", "escena", "szene", "scène", "tu-szene"]),
```

Then add a test case. Note the constraint the test suite enforces: **one alias
maps to exactly one canonical key**. If you add a word that already exists for a
different key, `every_language_round_trips_through_the_vocabulary` fails — that is
intentional, because otherwise the last writer silently wins.

## Adding a part, a condition or an action

Six places, in this order:

1. `crates/kiwi-core/src/parts.rs` — the part itself and its built-in behaviour
2. `crates/kiwi-core/src/dsl.rs` — how the Rust interpreter evaluates it
3. `crates/kiwi-script/src/ast.rs` — the `When` / `Do` / part variant
4. `crates/kiwi-script/src/parser.rs` — the branch that parses it, with a
   `Diagnostic` for every way the line can be wrong
5. every backend — `gen/bevy.rs`, `gen/json.rs`, and `gen/html.rs` (which needs a
   `case` in the runtime's `test()` or `run()` as well)
6. `VOCAB` — at least the English spelling, plus any translations you are sure of

Forgetting a backend compiles and then silently emits nothing, or emits a tag the
HTML runtime ignores. Add a test that compiles the new construct for all three
targets; the existing tests show the shape.

## Style

- Diagnostics are data, never `panic!`. A bad script is a user mistake, not a bug.
- Report every error you can, not the first one.
- Never parse twice. If the tree needs a value, put it in the tree.
- The editor has no shadow state: every view edits the text, and the text is what
  gets saved.

## Scripts versus Rust

`games/*/src/main.rs` is generated. Never edit it; it is in `.gitignore` for a
reason. Source of truth is `games/*/scripts/*`.

## Commits

Present tense, imperative, one idea per commit. Example:

```
Add When::Idle so `when release ->` means "nothing held"
```

## Reporting bugs

Include the script that triggers it, the exact `kiwi build` output, and
`rustc --version`. A minimal `.kiwi` file is worth more than a description.

## License

Contributions are accepted under the Reciprocal Source License (RSL) v1.0, same
as the project. Because RSL is a licensor-side license with a commercial track
(Section 5.2), sending a patch also means the Copyright Holder may license your
contribution under those same terms, including under a separate commercial
license. If that is not acceptable to you, say so in the pull request before we
merge it.
