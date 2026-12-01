# The Kiwi Language, v3

> **A `.kiwi` file is a Rust file.** Not "Rust-like", not "inspired by". A subset
> of Rust, using Rust's tokens, Rust's blocks, Rust's expressions — so what you
> already know about Rust is true here, and the Bevy backend can hand your code to
> `rustc` without translating it.

Status: **lexer + parser landed** (`crates/kiwi-script/src/v3`, 30 tests).
Backends still consume the v1 tree; §9 lists what is left.

---

## 1. Three rules

These are not style preferences. Each one is enforced by the parser or by a test.

### 1.1 Braces, never indentation

```rust
fn steer(keys: Res<Keys>) {
    if keys.held(Left) {
        go(-1.0);
    } else {
        go(0.0);
    }
}
```

There is no significant whitespace. The same file with every newline removed parses
to the same tree — `v3::tests::indentation_means_nothing` asserts exactly that.

Why: a text editor, a diff viewer, a merge tool and a formatter all have to agree
about indentation for an indentation-sensitive language to work, and they never
quite do. Braces make the tree explicit, so tooling is just a token stream away.

### 1.2 One grammar, three files

| Extension | Adds | Still uses |
|---|---|---|
| `.kiwi` | `struct`, `const`, `fn`, `enum`, `use` | — |
| `.kiwiwarp` | `graph { node … link … }` | the same expressions |
| `.kiwistar` | `timeline { axis … span … }` | the same expressions |

A graph node body is a real expression (`press(Space)`, `Player.jump(520.0)`), not
a string that some other parser has to re-read. Three formats, one parser, one set
of diagnostics.

### 1.3 What is removed, is removed out loud

Every cut feature produces a message that says *what to write instead*. "Syntax
error" is not a lesson.

```text
error: `'a` is a lifetime, and Kiwi has no lifetimes
  hint: drop it: `fn tick(time: Res<Time>)`, not `fn tick<'a>(...)`
```

---

## 2. What is exactly Rust

Everything below is Rust's own grammar, unchanged:

- **Comments** `// …`, `/* … */`, and `/* /* nested */ */`.
- **Literals** `42`, `1_000`, `0xFF`, `3.5f32`, `"text\n"`, `'c'`, `true`.
- **Identifiers**, including Unicode: `玩家` is a legal variable name (Rust allows it).
- **Operators** with Rust's precedence: `|| && == != < > <= >= .. ..= + - * / % as`,
  and the unary `- ! & &mut * ?`.
- **Statements** `let` (with `mut` and with a type), `if` / `else if` / `else`,
  `while`, `for … in`, `loop`, `match`, `return`, `break`, `continue`.
- **Expressions** paths, calls, method chains, field access, tuple index (`.0`),
  indexing, tuples, arrays, struct literals with `..base`, closures `|x| …`,
  ranges, `?`, and macro calls `println!(…)` / `vec![…]`.
- **Items** `use`, `struct`, `enum`, `const`, `fn`.
- **Attributes** `#[…]` on an item, `#![…]` on the file.

If you can write it in Rust and it is on this list, you can paste it into a `.kiwi`
file and it means the same thing.

---

## 3. What was cut, and what to write instead

| Removed | Why | Write this |
|---|---|---|
| lifetimes `'a` | the first wall every beginner hits | nothing — system params elide them (`Query<&mut Transform>`) |
| generic declarations `<T>` | needs a type theory we do not have | concrete types; `Vec<f32>` as a *use* is fine |
| `trait` / `impl Trait` / `dyn` | same | `#[part]` + plain functions |
| `impl` blocks | methods are not needed to ship a game | free functions |
| `macro_rules!` | a macro system is a language inside the language | attributes (§4) |
| `unsafe`, `async`, `await` | no borrow checker to escape from, no runtime to await | — |
| `mod`, `super::`, `crate::` | one file model; the project is the unit | `use kiwi::prelude::*` |
| statement `x = 1` as an expression | it is `()` in Rust, so it buys nothing | assign in its own statement |

Everything else stays.

---

## 4. Attributes — how Kiwi says what Rust needs a macro for

Three attributes, and only three. They are the whole "engine" surface of the
language.

### `#![scene(…)]` — the file is a level

```rust
#![scene(name = "Level 1", window = (960, 540), background = "#F2F5FB")]
```

File-level, because "which level is this" is a property of the file. Rust spells
file attributes `#![…]` and item attributes `#[…]`, so we inherit the distinction
instead of inventing one.

### `#[part]` — this struct is a component

```rust
#[part]
struct Player {
    pos: Vec2,
    speed: f32,
    body: Square,
    player: bool,
}
```

Becomes `#[derive(Component)]` on the way to Bevy. A struct without `#[part]` is
plain data — it only describes something, it is never attached to an entity.

### `#[rule("Steer")]` — this function runs every frame

```rust
#[rule("Steer")]
fn steer(keys: Res<Keys>, mut q: Query<&mut Speed>) {
    for mut s in &mut q {
        if keys.held(Left) {
            s.0 = -220.0;
        } else if keys.held(Right) {
            s.0 = 220.0;
        } else {
            s.0 = 0.0;
        }
    }
}
```

Becomes `app.add_systems(Update, steer)`. The string is the name the editor shows;
without it the function name is used.

---

## 5. A whole level

```rust
#![scene(name = "Level 1", window = (960, 540), background = "#F2F5FB")]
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

const PLAYER: Player = Player {
    pos: (100.0, 100.0),
    speed: 220.0,
    fall: 900.0,
    body: Square { w: 24.0, h: 24.0, color: "#17A34A" },
    player: true,
};

const COIN: Coin = Coin {
    pos: (200.0, 100.0),
    body: Square { w: 16.0, h: 16.0, color: "#FFD34D" },
    edible: true,
};

#[rule("Steer")]
fn steer(keys: Res<Keys>, mut q: Query<&mut Speed>) {
    for mut s in &mut q {
        if keys.held(Left) {
            s.0 = -220.0;
        } else if keys.held(Right) {
            s.0 = 220.0;
        }
    }
}

#[rule("Eat")]
fn eat(mut coins: Query<(&mut Alive, &Pos)>, player: Query<&Pos, With<Player>>) {
    for (mut alive, coin) in &mut coins {
        for p in &player {
            if near(coin.0, p.0, 20.0) {
                alive.0 = false;
                say("pop!");
            }
        }
    }
}
```

Note what is *not* here: no `thing`, no `when … -> …`, no indentation, no keyword
in another language. A `const` with a struct literal is how you place something in
the world, because that is how Rust places a value in the world.

---

## 6. `.kiwiwarp` — graphs

```rust
graph "Jumping" {
    node gate when press(Space) @ (120.0, 80.0);
    node lift do Player.jump(520.0) @ (380.0, 80.0);
    link gate -> lift;
}
```

- `node <id> when <expr>` is a gate; `node <id> do <expr>` is a lever.
- `@ (x, y)` is canvas position. Only the editor reads it; the compiler ignores it.
- `link a -> b;` joins two nodes by id. `->` is Rust's arrow, so it reads the way
  it looks.
- The body is an expression, so the editor gets completion and the compiler can
  type-check it later.

Semantics are unchanged from v1: the first `when` node is the trigger, and every
`do` node reachable from it becomes an action.

---

## 7. `.kiwistar` — timelines

```rust
timeline "Level 1" {
    axis 0.0 .. 12.0;
    span 0.0 .. 4.0 { warp "Jumping"; }
    span 6.0 .. 9.0 { warp "Jumping"; }
}
```

`0.0 .. 4.0` is a Rust range expression, so a span reads like a slice, not like
`segment 0 4 use "X"`. A span plays a graph for that slice of time; the compiler
wraps the graph's rule in an "and we are between these seconds" condition.

---

## 8. Migration from v1

The old syntax is not coming back, and keeping both would mean two of everything.

| v1 | v3 |
|---|---|
| `scene "X"` / `window 960 x 540` | `#![scene(name = "X", window = (960, 540))]` |
| `thing Player at (100, 100)` | `const PLAYER: Player = Player { pos: (100.0, 100.0), … };` |
| `square 24 x 24 #17A34A` | `body: Square { w: 24.0, h: 24.0, color: "#17A34A" }` |
| `player` / `edible` / `static` | a `bool` field: `player: true` |
| `rule "Steer"` + `when hold left -> …` | `#[rule("Steer")] fn steer(…) { if keys.held(Left) { … } }` |
| `warp "X"` / `node g when … @ 1 2` | `graph "X" { node g when … @ (1.0, 2.0); }` |
| `star "X"` / `segment 0 4 use "Y"` | `timeline "X" { span 0.0 .. 4.0 { warp "Y"; } }` |
| `rust { … }` escape hatch | gone — there is nothing to escape *to* |
| multilingual keywords | gone — Rust keywords only |

That last row is the real cost, and it is worth paying. The keyword table existed
because v1 invented words. v3 borrows words that are already in every Rust book,
every syntax highlighter, every editor theme, and every search result.

---

## 9. What the parser guarantees, and what is left

Guaranteed today, each with a test:

- a whole level parses with zero diagnostics;
- `Query<(&mut Pos, &mut Speed)>` survives its own commas;
- `else if` chains into one statement;
- whitespace changes do not change the tree;
- `parse → render → parse` is stable, which is what the editor's write-back needs;
- one bad statement does not eat the next two;
- a missing `}` is reported once, at the end, not once per unclosed brace;
- a typo gets a suggestion (`fnn` → `fn`).

Not done yet, in the order I would do it:

1. **Gen backends read v3.** They still consume the v1 `Project` tree. This is the
   gate for everything else.
2. **Rust emit.** Items are emitted from the tree, not the source text, so
   `#[part]` → `#[derive(Component)]` and `#[rule]` → `add_systems` are real
   transformations and the output is formatted consistently.
3. **Name resolution.** `Query<&mut Speed>` needs `Speed` to exist, `Player.jump`
   needs `jump` on `Player`. This is the first place a diagnostic can say
   "there is no field `speeed` on `Player`".
4. **JS emit** for the browser target: the same tree, walked into JavaScript.
   3D in the browser is a separate question (§PLAN 5).
5. **`impl` blocks.** Cheap to add, and it would let people bring their own
   methods. Not needed to ship.
