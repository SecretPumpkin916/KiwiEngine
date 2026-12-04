# The Kiwi Language, v3

> **A `.kiwi` file is a Rust file.** Not "Rust-like", not "inspired by". A subset
> of Rust, using Rust's tokens, Rust's blocks, Rust's expressions — so what you
> already know about Rust is true here, and the Bevy backend can hand your code to
> `rustc` without translating it.

Status: **all five backends read v3** (`crates/kiwi-script`, 80 tests). The language
is parsed, lowered to runtime operations, and emitted as Bevy Rust, one playable
HTML file, a Godot 4 project, a LÖVE project, or JSON.
All five backends consume the v3 tree; §9 lists what is left.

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

## 4. Attributes, and one word of sugar

Three attributes plus one keyword. That is the entire surface Kiwi adds to Rust —
everything else is a subset, not an addition.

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

### `spawn` — the one piece of sugar

Everything else in v3 is Rust as it comes. `spawn` is the single exception, and it
exists because placing a thing in the world is the most common line in a game and
the plain-Rust spelling is four lines.

```rust
spawn Player at (100.0, 100.0) {
    speed: 220.0,
    fall: 900.0,
    player: true,
};
```

It expands to what you would have written anyway:

```rust
const PLAYER: Player = Player {
    pos: (100.0, 100.0),
    speed: 220.0,
    fall: 900.0,
    player: true,
};
```

Two rules keep it from becoming a place typos hide:

- **It is checked.** `spawn Player { speeed: 1.0 }` fails exactly like
  `Player { speeed: 1.0 }` would, with the same "did you mean `speed`?".
- **It is only checking what it can see.** If the struct is not in this file, the
  spawn is accepted without complaint — a wrong guess is worse than a missed
  warning. Cross-file checking now happens in the name-resolution pass (§9):
  a part declared in another file is still a known part.

`at (x, y)` is the `pos` field and nothing else. A struct without `pos` cannot be
spawned `at` anything, and that is reported rather than silently ignored. No
braces means "one, exactly as the struct says": `spawn Coin at (2.0, 1.0);`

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

spawn Player at (100.0, 100.0) {
    speed: 220.0,
    fall: 900.0,
    body: Square { w: 24.0, h: 24.0, color: "#17A34A" },
    player: true,
};

spawn Coin at (200.0, 100.0) {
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
in another language. `spawn` is the only word v3 adds, and it is one line of sugar
over a `const` you could have written yourself.

---

### 5.1 Depth, when you want it

A Kiwi game is flat until a thing has a thickness. Two changes make it 3D, and
both are in the vocabulary you already have:

```rust
#[part]
struct Crate { pos: Vec2, body: Cube, edible: bool }

spawn Crate at (320.0, 300.0, 200.0) {
    body: Cube { w: 40.0, h: 40.0, d: 40.0, color: "#FFC53D" },
    edible: true,
};
```

- **`at` takes a third number.** Positive `z` is nearer the viewer. Leaving it
  out means `0.0`, which is exactly where the flat world already was, so no
  existing file has to change.
- **`Cube { w, h, d }`** is `Square` with a thickness. One `Cube` anywhere in the
  scene is what makes the scene 3D — there is no `mode = "3d"` to forget.

**What changes in rules: `z`, `zspeed`, and distance.** A script can read and
write `z` directly, or give a thing `zspeed` and let the engine walk it through
depth each frame — `speed` for x, `zspeed` for z. `keys.held(Up)` and
`keys.held(Down)` are the natural source. `near` now measures x, y **and z**,
so a crate far behind you is not collected through your back; in a flat game
both z's are zero, so the old two-axis answer is unchanged. The camera follows
the player in x and z, which is what makes walking into the scene feel like
walking rather than shrinking. A `spins` box turns around y (a flat square
still turns on the screen), the world is bounded in depth by the deepest box,
and landing checks the footprint in x/z — standing on a slab only works while
you are actually over it.

**Who can actually draw it:**

| target | what you get |
|---|---|
| `bevy` | real boxes, a perspective camera, one key light and a sky |
| `html` | the same camera maths on canvas: eight corners, five filled faces |
| `json` | `"is3d": true`, and a `z` on every thing |
| `godot` | a Node3D scene: BoxMesh, Camera3D that follows, a directional light |
| `love` | the same eight corners projected in Lua, plus a warning: no GPU 3D, no depth testing |

The camera is the part worth knowing: it is placed exactly far enough that one
pixel at `z = 0` is one pixel on screen (`2·d·tan(fov/2) = height`). That is why
a 3D level can keep using the coordinates of a flat one, and only `z` is new.

### 5.2 Physics, light, sound

Three things a game needs that a language cannot express, because they are
things the *engine* does every frame. None of them adds a keyword.

#### Physics

Bevy ships no physics engine. The usual answer is a crate — but a crate brings
`RigidBody`, `Collider`, `Restitution`, `Sleeping`, and a unit system, and those
words would land in a language whose whole promise is six. So Kiwi has a solver
for the one shape it draws: an axis-aligned box.

It is **position-based dynamics**, which is what most small engines use:

```text
  integrate velocities and positions
  repeat 4x: for every overlapping pair, separate and stop the approach
```

- **Boxes have an orientation.** The separating axis is found by SAT over the
  four edge normals in the horizontal plane plus the vertical one. A 16 px
  square turned 45° reaches `8√2 = 11.3 px` along x, and the solver agrees with
  the picture — an axis-aligned box would have let you walk through the corner.
  An impulse away from the centre has a lever arm, so a crate hit near one end
  turns; `I = m(w² + d²)/12` is the moment of inertia about the vertical axis.
- **Sub-stepping is inside the solver**, at most `1/240` s at a time. A 100 ms
  frame at 3000 px/s moves 300 px; a 32 px floor is not a floor then, it is a
  rumour.
- **Iteration is what holds a stack.** One pass fixes one contact; four let the
  correction travel from the top crate down to the floor.
- **Masses are inverse masses.** A floor is `inv_mass = 0` — "infinitely heavy",
  so it never moves and anything hitting it loses its speed. The player is 100,
  a crate is 20, so walking into a crate pushes it instead of stopping dead.
  `mass: 6.0` in a spawn block overrides the default, through the same `Extra`
  map as every custom field.
- **Friction** bleeds horizontal speed while something is standing, but only for
  bodies no rule drives. The player's speed is written every frame by a rule;
  friction there would be an argument it always loses.
- **A terminal velocity of 1400 px/s.** Gravity keeps accelerating; a box at
  10 000 px/s has left the world.
- **`bounce: 0.6`** in a spawn block is a rubber ball; the default is a thud.

Only things that are *meant* to turn carry an angular velocity: a decoration
with `spins` is turned by the visual system, and a solid box with `spins` is
turned by the solver, so a collision can change its spin. Two systems writing
one rotation is a bug that only shows up on a slow frame.

#### A thing that walks

`walks: 90` makes a body go somewhere by itself. There is no path-finding in it
and no controller: it asks the solver for 90 px/s every frame, and when the
solver refuses — a wall, the edge of the world, a crate too heavy to shift — it
turns round. That is the whole of it, and it is deliberately not a rule: a rule
would have to know what a collision is, and the solver already does.

```rust
#[part]
struct Walker {
    pos: Vec2,
    fall: f32,
    mass: f32,
    body: Cube,
    walks: f32,
}

spawn Walker at (290.0, 388.0) {
    fall: 900.0,
    mass: 5.0,
    body: Cube { w: 36.0, h: 52.0, d: 36.0, color: "#FF7A7A" },
    walks: 90.0,
};
```

It is also the first thing in this engine that makes a noise without being told
to. It walks on the floor, so the floor decides the note of its footsteps, the
distance decides how loud they are, the walls decide what is left of them, and
the pan decides which ear — which is the entire engine in one sentence, and it
took a thing with feet to hear it.

A body is anything with `ground`, `fall`, or `player`. A coin has none of the
three, so you walk through it; a crate has `fall`, so it falls, stacks and can
be shoved *and* still be eaten.

#### A body on a rope

`hangs: 130` ties a body to a hook and gives the rope a length. `sway: -70` says
how far to the side the hook is; the hook is always exactly `hangs` away, so a
level can hang something already out of its arc and it swings from the first
frame instead of being stretched taut by the first step.

```rust
#[part]
struct Bag {
    pos: Vec2,
    fall: f32,
    mass: f32,
    body: Cube,
    hangs: f32,
    sway: f32,
}

spawn Bag at (430.0, 320.0, -140.0) {
    fall: 900.0,
    mass: 6.0,
    body: Cube { w: 56.0, h: 56.0, d: 56.0, color: "#C46BFF" },
    hangs: 130.0,
    sway: -70.0,
};
```

A rope is not a rod, and that is the whole of the implementation: the position
is projected back onto the circle only when the body is **further** than the
rope, so a body closer than its length is free to fall. The velocity is split —
the part along the rope is removed, the part around it survives — and that
surviving part is the swing. It is corrected with the contacts, once per
iteration, but the velocity is only touched once per sub-step: doing it every
iteration takes a little of the swing away each time, and a hung crate that dies
in one period is a crate hanging in treacle.

Nothing else is new. A rope is a constraint, not an object: there is no rope
mesh, no hook, and no second body. `fall` is still what makes it heavy, `mass`
is still what makes it hard to shove, and the surface under it still decides
what a landing sounds like. The hook does not follow the box — that is the whole
difference between hanging and being dragged.

#### A rope between two bodies

`tie: 40` ties a body to **the thing spawned before it**, with 40 px of rope
between their centres. That is the whole of a joint in this language: a number
and an order. A chain is a row of boxes where the first one hangs and the rest
hold it:

```rust
spawn Link at (600.0, 150.0, -320.0) {
    fall: 900.0,
    mass: 3.0,
    body: Cube { w: 34.0, h: 34.0, d: 34.0, color: "#7FD1AE" },
    hangs: 100.0,   // tied to the world
    sway: -60.0,
};

spawn Link at (600.0, 190.0, -320.0) {
    fall: 900.0,
    mass: 3.0,
    body: Cube { w: 34.0, h: 34.0, d: 34.0, color: "#6BC49C" },
    tie: 40.0,      // tied to the link above
};
```

The solver rule is the same one as a rope to a hook, with one difference:
**mass**. A hook cannot move, so a rope to it moves one body. Another body has
to be pushed back by as much as it pushed, so each end of a tie moves by the
other's share of the inverse mass — exactly the weighting the contacts use.
Without that a chain of equal links would hang from its top link like beads
glued to a wall.

`tie:` is a rope, so it holds things apart and never pushes them together: two
boxes dropped on top of each other with 55 px of rope between them fall as two
boxes until the rope goes taut. The tie is resolved once per frame by entity, so
the order the solver happens to gather bodies in does not matter.

#### A rod, a spring, a weld, and a hinge

The same line takes four other words:

| | pulls | pushes | stretches under load | fixes the angle |
|---|---|---|---|---|
| `tie: 40` | yes | no | no | no |
| `rod: 40` | yes | yes | no | no |
| `spring: 40` | yes | yes | yes | no |
| `weld: 40` | yes | yes | no | **yes** |
| `hinge: 40` | yes | yes | no | **within a range** |

A **rod** is the rope with the "only stretch" test removed, so a row of rods is
a structure rather than a chain — two bodies 30 px apart with 40 px of rod are
pushed apart to 40, while a rope has nothing to say about them at all.

A **spring** cannot be built that way. The rope and the rod are *positional*:
they move a body onto a circle and take away the speed that was stretching it,
so they are inextensible by construction and do not care how many passes they
get. How far a spring gives, on the other hand, depends on how long the force
has had to act — so it is integrated with the step, like gravity:

```text
pull = k · (length − rest) + c · (relative speed along the join)
```

with `k = 240` and `c = 28`, which makes a crate of mass 3 sag about 11 px under
the engine's own gravity and bob two or three times before it settles. Doing it
this way is also what makes the same numbers mean the same thing in all four
targets: they run different numbers of passes per frame, and a stiffness
expressed as "a fraction of the error per pass" would have meant four different
springs.

A **weld** fixes the third thing a joint can fix: not just how far apart two
centres are, but where one sits in the other's own frame and which way they
face. Two boards 100 px apart, one turning on a rope and one with no spin of
its own, come round as a single piece instead of folding behind each other.
The joint remembers three numbers from the frame it was made — the distance,
the bearing in the first body's coordinates, and the difference between their
yaw — and holds all three with the same inverse-mass weighting the contacts
use; the spins are weighted by inverse *inertia*, because a box that cannot
turn must not be swung round by a lighter one that can. The frame is measured
once. Recomputing it every frame makes the weld chase its own error and the two
halves drift apart forever.

A **hinge** keeps the weld's distance and bearing, but not its yaw. The leaf
may turn around the pivot until it reaches `limit:` degrees from the pose it
was built in; the default is 90, and the range is symmetric, so `limit: 35`
means −35° through +35°. `limit: 0` is a weld without the spin alignment. The
stop removes only angular speed pushing through it, weighted by inverse
inertia, and runs after contacts as well: a door resting against its frame
cannot finish a frame a few degrees through the limit. Its radial speed still
has to match the frame's sweep, but tangential speed is left alone — locking
the whole velocity would turn the hinge back into a weld.

```text
spawn Post  at (480, 180) { body: Cube { w: 40, h: 200, d: 40 }, ground: true }
spawn Gate at (580, 180) { body: Cube { w: 18, h: 100, d: 80 }, hinge: 100, limit: 35 }
```

Godot and LÖVE carry no angular velocity, so there a weld keeps the two
centres' relative place and copies the yaw across, while a hinge clamps the
yaw field to its range: the same sentence with less physics. What is still
missing is any angle constraint between more than two bodies.

#### Light

The native build uses `bevy_pbr` as it is meant to be used: one directional
light with three shadow cascades (sharp up close, coarse far away), 4x MSAA,
a filmic tonemapper, and a roughness per material (a floor is rough, a crate
catches a highlight).

The browser has no GPU pipeline, so it computes light itself, per face:

```text
colour = albedo · (hemisphere ambient + 0.68 · max(0, N·L))
       + highlight · (N·H)^28
       then mixed toward the background by distance
```

- `N` is the face's own normal, rotated with the box — which is why five faces
  of a turning cube are five different shades.
- The hemisphere ambient term is `0.28 + 0.14·N.y`: a face pointing up catches
  more sky. It is the cheapest honest approximation of an environment.
- The highlight is Blinn-Phong against the halfway vector of the key light and
  the eye.
- Distance haze washes far geometry toward the background colour. Air is a
  thing that exists.

Both builds are lit from the same direction (`(0.4, 0.9, 1.2)`), so a screenshot
of one predicts the other.

#### Sound

There are no audio files. Three waveforms are generated as PCM at startup and
handed to the audio backend as bytes — a jump sweeps 420→660 Hz upward, a
landing sweeps 150→90 Hz downward, a coin is two bright tones a fifth apart.

- **Attenuation** is inverse square from a 260 px reference:
  `1 / (1 + (d/260)²)`. The `1 +` is what keeps a coin at your feet from
  clipping the mixer.
- **Occlusion** is a path, not a count. For every solid box the segment from
  the ear to the sound is measured: the length inside the box, against a 48 px
  scale, is how much of the path was wood. Thickness matters (`t / (t + 48)`),
  not the number of walls, so crossing a doorframe edge-on for 20 px is not the
  same event as going through a wall for 300 px. Two walls compose the way
  transmission always does, `1 − Π(1 − sᵢ)`.
- **Diffraction** is the way round. The shortest path that touches the
  obstacle's nearest corner — minus the straight one — is the detour δ, and the
  part of the sound that gets round is `1 / (1 + (δ/220)²)`. A crate has a
  detour of about 5 px and is transparent to sound; a room-sized wall has one of
  400 px and is not. This is the shape of the Fresnel insertion loss
  (`10·log₁₀(3 + 20N)`) without pretending a world measured in pixels has a
  wavelength.
- **Timbre** follows occlusion, not the other way round: the duller the path,
  the more of the top is gone. The native build has no filter in `rodio`, so it
  bakes each sound twice — bright, and through a 12 dB/oct low-pass at 700 Hz —
  and crossfades. The browser sets a `BiquadFilter` cutoff from 20 kHz down to
  500 Hz; Godot and LÖVE do the same two-buffer crossfade as the native build.
- **Reflections, with a direction.** The reverb tail is diffuse; the *first*
  echoes are not, and they are most of what tells you a room is a room. They are
  computed by the image-source method at first order: mirror the source across a
  wall's near face, and the line from the ear to the mirror is the path the sound
  took. The bounce point is where that line crosses the wall, and the delay is
  `(path − direct) / 2400` — 2400 px/s, not the real speed of sound, because at
  this scale a physical echo arrives 20 ms late and is heard as a filter rather
  than as a wall. Each target plays them as *separate later voices at the bounce
  points*, panned from there, so a wall on the left answers on the left.
  One per surface, up to three, loudest first: a corridor answers from both
  walls and a corner answers twice, which is a different room from one echo. A
  box never reflects off itself, and glass reflects less than stone and takes
  less of the top, because those are the material's numbers.
- **A corner answers again, up to three surfaces.** The first reflections take
  the first three voices; whatever the budget has left goes to paths that bounced
  *twice*, and only then to paths that bounced three times. All three orders use
  one image-source rule: list the surfaces in travel order, mirror the source
  across them in reverse, then walk the unfolded line from the ear back to the
  source. Every crossing must land on the face that produced it, and every
  segment must clear the surfaces that did not take part. Picking each bounce
  independently gives paths that miss; validating them as one unfolded path does
  not. Only the five surfaces nearest the sound are enumerated for a second
  bounce, and four for a third, without revisiting one surface on a path:
  permutations grow factorially, and far walls only ever land in the tail. A longer bounce is quieter and duller by construction — it
  was absorbed at every surface and travelled further. It is a detail of the early
  field, not another sound. Reflecting surfaces are drawn from the same geometry:
  take a wall away and the answer it was part of goes with it.
- The whole model lives in one place — `crates/kiwi-core/src/acoustics.rs` — and
  is reimplemented term for term in the other three targets, because a browser
  build that hears a different room is a different game.
- **The tail is made of the six surfaces, not of the room's size.** `Room` says
  how long the tail is; it cannot say what it is *made of* — a stone room and a
  glass room of the same dimensions have their walls in the same places. So the
  tail gets two more numbers from one ray in each direction: `send` (how much
  comes back) and `dull` (how dark), both from the *materials* of the nearest
  surface, weighted by how near it is. Six, not four: the floor you are standing
  on and the ceiling above are part of the room, so a glass ceiling over a stone
  floor is a different room from a stone ceiling over the same floor. The
  horizontal rays keep the height test (the floor runs the length of the level
  and would end every one of them 20 px away); the vertical ones are *for* the
  floor and the ceiling and so must be allowed to leave the ear's own band.
  Glass gives the tail back and keeps its top; stone swallows most of it and
  returns what is left low; a field has almost nothing to give it back. The two low-passes compose rather than add —
  `1 − (1 − path)·(1 − room)` — because a sound behind a wall in a stone room is
  duller than either alone. In the native, Godot and LÖVE builds this picks the
  existing bright/dull wet pair; in the browser the wet path gets its own
  `BiquadFilter` and a per-voice send gain, so the direct sound stays open while
  the room it happened in does not.
- **Reverb, in four rooms.** A room is baked into the buffer rather than added
  by the mixer, because `rodio` has no effect chain and the other targets have no
  mixer at all. All four runnable targets apply a Schroeder network — four comb
  filters and two all-passes, Freeverb's delays, scaled to the target's sample
  rate — at four sizes, and the browser convolves with decaying noise at the same
  four lengths.
  Which one plays is decided when the sound happens, from **shape** and not only
  from distance: `room_of` casts four horizontal rays from the ear (in the plane
  you stand in, against boxes at your height, because a floor twenty pixels under
  your feet is not a wall) and looks at both ways down both axes. Walled in on
  every side is a closet; walled in across one axis and open along the other is a
  corridor, with a longer tail than a room even though its wall is nearer, because
  it has somewhere to run; one long sightline and no enclosure is the open. A
  single nearest-wall number cannot tell a cupboard from a corridor, which is why
  it took four rays to get this right.
- **Panning** puts a sound to the left in the left ear: Bevy's `SpatialListener`
  follows the player each frame (it used to sit at the world origin, which is
  only right for a level that fits one screen), the browser's `StereoPannerNode`
  takes the sound's x on screen, and LÖVE's `Source:setPosition` places the
  source 100 px in front and offset sideways — and LÖVE's own distance attenuation switched
  off, because two attenuation models in series is one sound that vanishes at
  the wrong distance.
- **Events** are jumps, landings, knocks and coins. A landing is not an input
  event but a fact the solver discovers: `solve_world` returns the thuds of the
  frame — position, approach speed and the normal of the surface — and the
  audio system plays them. Every body that lands is audible, not just the
  player, which is what makes occlusion worth having: a crate falling behind a
  wall is the one sound that proves the wall is there. A landing is louder the
  harder the fall (`0.25 + 0.75·v/900`).
- **A hit that is not a landing.** The solver used to keep only the vertical
  contacts, so a crate shoved into a wall, a swinging bag clipping a post and a
  door struck side-on all happened in silence — the world only answered from
  below. Now any arrival past 120 px/s is a `Thud`, and its normal says which
  kind: `|nᵧ| > 0.5` is a landing, anything else is a **knock**. A knock is not
  a quieter landing — it touches an edge rather than a broad face, so it is its
  own waveform (`Material::knock`: wood 320→170 Hz over 55 ms, stone 240→130,
  glass 2100→1600, metal 1100→980) and it breaks glass from the side as readily
  as from above, because `gives_way` was never about direction. A knock that
  repeats is a scrape: a rule that holds a body against a wall rewrites its
  speed every frame, so the listener keeps one clock per body and lets it speak
  every 120 ms rather than every frame.
- **What it landed on is the sound.** `Thud` carries the material of the surface,
  not of the thing that fell, and there are four synthesised landings: wood
  knocks (150→90 Hz, 140 ms), stone knocks lower and deader (105→58, 110 ms),
  glass ticks (1400→1050, 80 ms), metal rings (620→540, 300 ms). These are
  different waveforms, not one waveform at four volumes — no pitch shift turns a
  knock into a ring. The numbers live in `Material::impact` and are repeated in
  the browser, Godot and LÖVE, so a steel plate answers with the same note in
  every target.
- **Footsteps, which are a distance and not an event.** The player used to move
  in silence: nothing landed, nothing was pressed, so nothing was heard. A step
  is now owed by *distance walked* (110 px, about two body widths) on a surface
  that is under the feet — and by **anything with feet**, not just the player, so
  a thing that walks by itself can be heard coming, placed left or right, and
  muffled by the wall between you — so walking into a wall takes no steps, walking off a
  ledge takes none, and standing still is silent even though a timer would keep
  ticking. The surface decides the note: `Material::step` is four more waveforms,
  higher and shorter than `impact` because the thing that lands is a foot, and
  the two feet alternate a 5 % pitch so a run is not a metronome. The count is a
  counter rather than a random number, so all four targets step in the same
  order. A step gets **no early reflections**: at four a second the whole early
  field would be footsteps, and a reflection off the wall behind you is not what
  a footstep is for. The surface is found differently in each target — the native
  build probes downwards with `acoustics::standing_on`, the generated ones read
  the body they are already standing on — and both answer the same question.
- **A budget, not a queue.** A collapsing shelf is eight boxes at once, and
  eight thuds is a click. Each frame keeps the four loudest landings and drops
  anything below 0.01 gain — "loudest" measured the way the mixer will hear it,
  so a box behind a wall cannot crowd out one beside you. The same four, in all
  four targets.

- **Doppler**, exaggerated on purpose. A landing shortens as you fall toward it
  and a jump leans flat as you leave the floor. The real speed of sound is
  ~89 000 px/s at this scale, where a 900 px/s fall shifts the pitch by one
  percent — inaudible. The engine uses 2 400, and says so.

Still absent, and not claimed: more than three bounces, a surface that **bends
or crumples** rather than denting as a whole face, and any **shape but a box**:
every body in every target is an oriented cuboid. Diffraction is approximated by
the corner detour, which is the right *shape* and not the right physics.

#### Materials

A box has no material, but a wall and a crate are not the same obstacle to a
sound, and a level where everything is wood is a level that reads as geometry.
Four materials, chosen by plain fields — no new syntax, the same way `mass:` and
`spins:` work:

```rust
#[part]
struct Wall {
    pos: Vec2,
    body: Cube,
    ground: bool,
    stone: bool,      // declare it, then set it
}

spawn Wall at (520.0, 400.0) {
    body: Cube { w: 40.0, h: 240.0, d: 60.0, color: "#8899AA" },
    ground: true,
    stone: true,
};
```

| field | what it is | blocks | takes the top | friction | bounce |
|---|---|---|---|---|---|
| *(none)* | wood — the default, because a crate is wood | 1.0× | 1.0× | 1.0× | 0.12 |
| `stone: true` | stone | 1.6× | 1.05× | 1.7× | 0.03 |
| `glass: true` | glass | 0.35× | 0.3× | 0.3× | 0.25 |
| `metal: true` | metal | 2.2× | 1.2× | 0.6× | 0.55 |

The first two columns are not the same number, and that is the point: glass
blocks some sound and almost none of the treble, which is the difference between
hearing something through a window and not hearing it through a door. Metal beats
stone beats glass beats wood if a box claims two, because a box claiming two
materials is a mistake and something has to win.

A fifth number, `toughness`, is not in that table because it is not a
property of the wall you are looking at — it is the speed at which the surface
stops being there. See **A surface that gives way**.

The last two columns are the same idea applied to the solver, because a material
that only changed how a wall *sounds* would be a texture with opinions. A crate
shoved across stone scrubs to a halt in about a third of the distance it needs on
glass, and a crate dropped on a steel plate comes back up while the same crate on
stone does not come back at all. Both are defaults: `bounce:` and `drag:` on the
thing still win, and a player is not made of anything, so it lands instead of
bouncing. The four numbers live in `crates/kiwi-core/src/material.rs` and are
repeated, number for number, in all four runnable targets.

#### A surface that gives way

A box is not necessarily permanent. Add `breaks: true` to it and it stops being
there when something lands on it hard enough — for that material's idea of hard
enough:

| | glass | wood | stone | metal |
|---|---|---|---|---|
| impact that breaks it | 320 px/s | 760 | 1300 | 1900 |

The impact is the *approach speed* the solver already measures, not a force, so
a heavy crate and a light one break the same window at the same speed. 320 px/s
is a crate dropped from about waist height, which is what makes a pane of glass
a promise rather than a wall; stone takes a real fall and steel takes a cliff.

```rust
#[part]
struct Pane {
    pos: Vec2,
    body: Cube,
    ground: bool,
    glass: bool,
    breaks: bool,
}

spawn Pane at (700.0, 386.0) {
    body: Cube { w: 150.0, h: 16.0, d: 150.0, color: "#8FE3E8" },
    ground: true,
    glass: true,
    breaks: true,
};
```

Breaking is the only thing in the engine that makes a *hole*, and it makes it by
removing the box: occlusion, diffraction, early reflections and the room's own
colour are computed from the boxes that are still there, so the sound of the
room changes the moment the glass does, with no separate "hole" model. The
surface that broke does not block the sound of it breaking.

It is deliberately one hit, not a health bar: a number would need per-box state
in four targets and would buy a mechanic (`hit it three times`) that no level
here uses. `breaks:` is a plain field like `stone:`, so a level can say it
without the language growing a word for it.

#### A surface that gives way, but stays

`soft:` is a compliance, not a material. A box made of wood stays a wooden box;
a surface with `soft: 1.0` also caves in when something hits it:

```text
spawn Cushion at (120, 420, -680) {
    body: Cube { w: 160, h: 40, d: 160, color: "#8AC4A0" },
    ground: true,
    soft: 1.0,
};
spawn Dropper at (170, 100, -680) {
    fall: 900.0, mass: 8.0,
    body: Cube { w: 36, h: 36, d: 36, color: "#E9C46A" },
};
```

A 900 px/s landing pushes the struck face in by `min(0.45, impact·soft/2600)`
of its half extent. The face that took the hit is the one that dents — the
world normal is turned back into the box's own frame first, so a crate that
lands cannot dent its sides and a crate shoved side-on cannot dent its top.
The dented extent is what the solver collides with **and** what is drawn; there
is no invisible rigid box behind a visibly squashed one.

Part of the dent springs back with a `exp(-2.6·dt)` decay, and part is a
permanent set: half the compression stays. The box settles into a shallow bowl
it remembers. A soft surface also gives back less speed — restitution is
scaled by `1 − 0.6·soft` — because a crate that bounced off a cushion exactly
as it bounced off stone would make the dent a lie.

The sound changes with the shape. A giving surface has one dull whump
(96→46 Hz over 170 ms) rather than four material knocks: a cushion swallows the
click whatever it is made of. The room, the echoes and the distance still
apply, and the extra dullness is applied before they do.

Godot and LÖVE are axis-aligned: their dent comes from the landing contact or
from a blocked lateral shift, and their boxes shrink uniformly on that axis.
The permanent set, the recovery curve and the dull voice are the same numbers
in all five targets. This is deformation of a *face*, not bending: the box
stays a box, and a corner cannot be dented without its whole face.

**Where the five targets stand:**

| | physics | light | sound |
|---|---|---|---|
| `bevy` | multi-body PBD, OBB, torque: stacks, pushes, tips | PBR, cascaded shadows, MSAA | synthesised, spatial, occluded, diffracted, Doppler, in a room |
| `html` | multi-body PBD, OBB, torque: stacks, pushes, tips | per-face normals, highlight, haze | synthesised, panned, occluded, reverb, Doppler |
| `godot` | PBD in 1/240 s sub-steps, momentum exchange, stacking | PBR + `DirectionalLight3D` | synthesised, occluded, diffracted, Doppler, in a room |
| `love` | PBD in 1/240 s sub-steps, momentum exchange, stacking | projected faces, no depth test | synthesised, occluded, diffracted, panned, in a room |
| `json` | — | — | — |

## 6. `.kiwiwarp` — graphs

```rust
graph "Hop" for Player {
    node gate when keys.pressed(Space) && self.on_ground @ (120.0, 80.0);
    node lift do { self.vy = -600.0; } @ (380.0, 80.0);
    link gate -> lift;
}
```

- `node <id> when <expr>` is a gate; `node <id> do <expr>` is a lever.
- A `do` node may hold a block instead of one expression, because "what happens"
  is usually more than one statement. A `when` node may not: a block is not true
  or false.
- `@ (x, y)` is canvas position. Only the editor reads it; the compiler ignores it.
- `link a -> b;` joins two nodes by id. `->` is Rust's arrow, so it reads the way
  it looks.
- `for <Part>` is the part the graph acts on, and `self` is that thing. This is the
  same sentence `for p in &mut q` is in a function, said once for the whole graph.

### 6.1 What a graph means

A graph compiles to exactly one rule:

```
gate → if (gate) { every do node reachable through links }
```

With `for Player`, the gate moves *inside* the loop:

```
for self in &mut Player { if (gate) { … } }
```

That placement is the whole reason `for` exists. `self.on_ground` is a question
about one player; asking it once for the world would answer a different question,
and the answer would be "no" for a level with two players.

`self` in a graph with no `for` is an error rather than a silent nothing.

### 6.2 A graph a timeline plays is not also a rule

If any span names a graph, that graph's *only* rule is the timed one. Emitting
both would run the body twice a frame — `add_score(1)` twice, a jump applied
twice — and nothing in the file would explain why. The editor shows this: the
graph appears on the canvas, and its rule appears in the timeline, once.

---

## 7. `.kiwistar` — timelines

```rust
timeline "Level 1" {
    axis 0.0 .. 12.0;
    span 0.0 .. 4.0 { warp "Hop"; }
    span 6.0 .. 9.0 { warp "Hop"; }
}
```

`0.0 .. 4.0` is a Rust range expression, so a span reads like a slice, not like
`segment 0 4 use "X"`. A span plays a graph for that slice of time: the graph's
rule gets "and we are between these seconds" added to its condition, and the
runtime also skips the rule outside the window.

Two things are checked, because both are the kind of mistake you cannot see:

- a span that names a graph that does not exist is an error, and the message lists
  the graphs the project does have;
- a span that ends after the axis is a warning with both numbers in it — the tail
  is never played, and that is the sort of thing you find out by playing.

The axis is the level's clock. `kiwi` does not restart it; a game that wants
"second act" behaviour builds it out of spans.

---

## 8. Migration from v1

The old syntax is not coming back, and keeping both would mean two of everything.

| v1 | v3 |
|---|---|
| `scene "X"` / `window 960 x 540` | `#![scene(name = "X", window = (960, 540))]` |
| `thing Player at (100, 100)` | `spawn Player at (100.0, 100.0) { … };` |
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
- a typo gets a suggestion (`fnn` → `fn`);
- a `spawn` is checked against its struct, and `at` needs a `pos` field to land in;
- one broken signature is one error, not one per token — the item is dropped whole
  and the declaration after it still parses;
- `<T>` and `<'a>` are refused with the corrected line already written in the hint;
- `graph "X" for Part` is checked against the parts that exist, with a suggestion;
- `self` in a graph without `for` is an error, not a rule that quietly does nothing;
- a graph a timeline plays produces one rule, never two;
- a span past the end of its axis warns with both numbers in it;
- `Query<&mut Playr>` is an error naming the typo (and suggesting `Player`);
- `p.speeed = 1.0` is an error with `did you mean speed?` — a typo in a rule no
  longer becomes a silent zero at run time;
- `keys.heald(…)` and `nera(…)` are errors with did-you-mean, not dead calls.

### 9.1 What a rule body may contain

The five backends share one lowering (`v3::ir`), so a rule body has a shape that
all of them can run. Outside that shape you get a diagnostic with a line number —
never output that silently does nothing.

| In a rule | Works everywhere | Because |
|---|---|---|
| `let`, assignment, `+=` | yes | every language has them |
| `if` / `else if` / `else` | yes | — |
| `while`, `break`, `continue` | yes | — |
| `for p in &mut q` | yes | it is the one loop a query needs |
| `p.field`, `p.x`, `p.on_ground` | yes | a field on a thing, read or written |
| `keys.held(Left)`, `.pressed`, `.released` | yes | three functions with the same names |
| `near(a, b, 20.0)`, `say`, `add_score`, `vanish`, `jump` | yes | runtime functions, one per target |
| arithmetic and comparison, `&&`, `or`, `!` | yes | `\|\|` is spelled per target |
| `match`, closures, macros, `?`, arrays, ranges | **no** | Rust only; each is refused with its line |

That table is the honest boundary of "five targets". It is not "any Rust runs
everywhere" — it is "the part of Rust a game rule needs runs everywhere", and the
compiler says so at the point where you cross the line.

Not done yet:

1. **`impl` blocks.** The parser keeps methods on a type; lowering does not.
2. **Type-checking expressions that are not things.** A `Vec3` in a rule is
   passed through to the target; only parts, fields, calls and key methods are
   resolved here.
3. **Rigid-body physics.** `spins` turns a box around y, the depth is bounded,
   landing checks the x/z footprint, and a `ground` cube is a platform you can
   jump onto. What is missing is stacking, dynamic bodies, and jumping off a
   moving box. LÖVE has no GPU 3D at all: its boxes are projected in Lua and
   carry a warning saying exactly that.
