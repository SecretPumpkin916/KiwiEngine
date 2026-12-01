//! # Script rules — the heart of a `.kiwi` game
//!
//! Rules are **data**, not generated Rust code:
//!
//! 1. `.kiwi` — text a human types
//! 2. `.kiwiwarp` — nodes a human connects
//! 3. `.kiwistar` — clips a human places on a timeline
//!
//! All three fill the same table: **when this, do that**.
//!
//! ```text
//! when hold left   ->  Player.speed = -200
//! ~~~~~ when ~~~~~     ~~~~~~ do ~~~~~~
//! ```
//!
//! Identifiers are English on purpose: this crate is the engine, and engines
//! are read by everyone. Chinese lives in comments and in the script lexicon.

use std::collections::HashMap;

use bevy::prelude::*;

use crate::parts::*;
use crate::{Score, WorldSize};

// ============================================================
// When — the premise of a rule
// ============================================================

/// The keys a rule can talk about. Deliberately few — add more when needed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Left,
    Right,
    Up,
    Down,
    Space,
    Enter,
}

impl Key {
    fn code(self) -> KeyCode {
        match self {
            Key::Left => KeyCode::ArrowLeft,
            Key::Right => KeyCode::ArrowRight,
            Key::Up => KeyCode::ArrowUp,
            Key::Down => KeyCode::ArrowDown,
            Key::Space => KeyCode::Space,
            Key::Enter => KeyCode::Enter,
        }
    }
}

/// A condition.
#[derive(Clone, Debug)]
pub enum When {
    /// Always true (runs every frame).
    Always,
    /// Key is held down.
    Hold(Key),
    /// Key is not held down.
    Release(Key),
    /// Key was pressed this frame only (no repeat while held).
    Press(Key),
    /// No direction key is held -- "when I let go".
    Idle,
    /// Something is standing on ground.
    Grounded(&'static str),
    /// Two things overlap.
    Hits(&'static str, &'static str),
    /// Something fell out of the world.
    Offscreen(&'static str),
    /// Time is inside `[from, to)` — this is how KiwiStar puts clips on a timeline.
    InTime(f32, f32),
    /// Both conditions hold.
    And(Box<When>, Box<When>),
    /// Either condition holds.
    Or(Box<When>, Box<When>),
}

// ============================================================
// Do — the consequence
// ============================================================

/// One thing a rule can do.
#[derive(Clone, Debug)]
pub enum Do {
    /// Set horizontal speed.
    SetSpeed(&'static str, f32),
    /// Give an upward velocity (a jump).
    Jump(&'static str, f32),
    /// Remove it from the world.
    Vanish(&'static str),
    /// Add to the score.
    AddScore(u32),
    /// Print a line to the console.
    Say(&'static str),
    /// Put it back at a top-left coordinate, velocity zeroed.
    Respawn(&'static str, f32, f32),
}

// ============================================================
// A rule, a table
// ============================================================

/// When `when` holds, run `run` in order.
#[derive(Clone, Debug)]
pub struct RuleRow {
    pub name: &'static str,
    pub when: When,
    pub run: Vec<Do>,
}

impl RuleRow {
    pub fn new(name: &'static str, when: When, run: Vec<Do>) -> Self {
        Self { name, when, run }
    }
}

/// Every rule in the game. Inserted as a resource.
#[derive(Resource, Default)]
pub struct RuleSet(pub Vec<RuleRow>);

// ============================================================
// Run
// ============================================================

/// A frozen look at one thing for this frame.
///
/// Why snapshot: "player hits coin" needs two positions at once, but we can
/// only borrow one thing mutably at a time. So take a photo first, then edit.
struct Snapshot {
    entity: Entity,
    pos: Vec2,
    size: Vec2,
    ground: bool,
}

/// Every frame: check every rule, run the ones that hold.
pub fn run_rules(
    keys: Res<ButtonInput<KeyCode>>,
    rules: Res<RuleSet>,
    world: Res<WorldSize>,
    time: Res<Time>,
    mut score: ResMut<Score>,
    mut last_score: Local<u32>,
    mut set: ParamSet<(
        Query<(Entity, &ThingName, &Transform, &BoxShape, Option<&Standing>)>,
        Query<(&ThingName, &mut Transform, Option<&mut Velocity>)>,
    )>,
    mut commands: Commands,
) {
    if rules.0.is_empty() {
        return;
    }

    // ---- 1. take the photo ----
    let mut cast: HashMap<&'static str, Snapshot> = HashMap::new();
    {
        let q = set.p0();
        for (e, name, t, shape, standing) in q.iter() {
            cast.insert(
                name.0,
                Snapshot {
                    entity: e,
                    pos: t.translation.truncate(),
                    size: shape.size,
                    ground: standing.map(|s| s.0).unwrap_or(false),
                },
            );
        }
    }

    // ---- 2. judge each rule, run what holds ----
    let now = time.elapsed_secs();
    for rule in &rules.0 {
        if !holds(&rule.when, &keys, &cast, &world, now) {
            continue;
        }

        for act in &rule.run {
            match act {
                Do::SetSpeed(name, v) => {
                    if let Some(e) = id(&cast, name) {
                        if let Ok((_, _, Some(mut vel))) = set.p1().get_mut(e) {
                            vel.0.x = *v;
                        }
                    }
                }
                Do::Jump(name, v) => {
                    if let Some(e) = id(&cast, name) {
                        if let Ok((_, _, Some(mut vel))) = set.p1().get_mut(e) {
                            vel.0.y = *v;
                        }
                    }
                }
                Do::Vanish(name) => {
                    if let Some(s) = cast.get(name) {
                        commands.entity(s.entity).despawn();
                    }
                }
                Do::AddScore(n) => {
                    **score += *n;
                }
                Do::Say(line) => {
                    info!("{}", line);
                }
                Do::Respawn(name, x, y) => {
                    let Some(s) = cast.get(name) else { continue };
                    let (e, size) = (s.entity, s.size);
                    let pos = from_top_left(*x, *y, size, world.0);
                    if let Ok((_, mut tr, vel)) = set.p1().get_mut(e) {
                        tr.translation.x = pos.x;
                        tr.translation.y = pos.y;
                        if let Some(mut v) = vel {
                            v.0 = Vec2::ZERO;
                        }
                    }
                }
            }
        }
    }

    // ---- 3. announce a score change ----
    if score.0 != *last_score {
        *last_score = score.0;
        info!("score -> {}", score.0);
    }
}

fn id(cast: &HashMap<&'static str, Snapshot>, name: &str) -> Option<Entity> {
    cast.get(name).map(|s| s.entity)
}

/// Top-left coordinates -> screen-centred coordinates (the ones Bevy wants).
pub fn from_top_left(x: f32, y: f32, size: Vec2, world: Vec2) -> Vec2 {
    Vec2::new(
        x + size.x * 0.5 - world.x * 0.5,
        world.y * 0.5 - (y + size.y * 0.5),
    )
}

fn holds(
    when: &When,
    keys: &ButtonInput<KeyCode>,
    cast: &HashMap<&'static str, Snapshot>,
    world: &WorldSize,
    now: f32,
) -> bool {
    match when {
        When::Always => true,
        When::Hold(k) => keys.pressed(k.code()),
        When::Release(k) => !keys.pressed(k.code()),
        When::Press(k) => keys.just_pressed(k.code()),
        When::Idle => {
            !(keys.pressed(KeyCode::ArrowLeft)
                || keys.pressed(KeyCode::ArrowRight)
                || keys.pressed(KeyCode::KeyA)
                || keys.pressed(KeyCode::KeyD))
        }
        When::Grounded(name) => cast.get(name).map(|s| s.ground).unwrap_or(false),
        When::Hits(a, b) => match (cast.get(a), cast.get(b)) {
            (Some(x), Some(y)) => overlapping(x, y),
            _ => false,
        },
        When::Offscreen(name) => cast
            .get(name)
            .map(|s| s.pos.y < -world.0.y * 0.5 - 60.0)
            .unwrap_or(false),
        When::InTime(from, to) => now >= *from && now < *to,
        When::And(a, b) => holds(a, keys, cast, world, now) && holds(b, keys, cast, world, now),
        When::Or(a, b) => holds(a, keys, cast, world, now) || holds(b, keys, cast, world, now),
    }
}

fn overlapping(a: &Snapshot, b: &Snapshot) -> bool {
    (a.pos.x - b.pos.x).abs() < (a.size.x + b.size.x) * 0.5
        && (a.pos.y - b.pos.y).abs() < (a.size.y + b.size.y) * 0.5
}
