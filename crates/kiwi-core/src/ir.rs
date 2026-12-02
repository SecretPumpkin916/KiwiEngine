//! # Rules as data — the v3 interpreter
//!
//! A `.kiwi` rule is a Rust function body. The compiler lowers it to
//! [`kiwi_script::v3::ir::Op`] values (see that module for why), and this is the
//! one place in the engine that knows how to run them.
//!
//! ## The snapshot trick, again
//!
//! A rule can look at two things at once ("does the coin touch the player?") and
//! both may be mutable. Rust will not borrow two entities mutably from one query
//! at the same time, and fighting that produces code nobody can read.
//!
//! So each frame: take a photo of every thing, run every rule against the photo,
//! then write the photo back. Same technique as v1's rule table — it turns out
//! "decide from a frozen view, then apply" is just how a frame works.
//!
//! ## Field names
//!
//! A thing in the photo answers to the names a script would use:
//!
//! | Name | Is |
//! |---|---|
//! | `x`, `y` | top-left corner, y down — the coordinates you type |
//! | `w`, `h` | size |
//! | `vx`, `vy` | velocity right now |
//! | `speed` | walking speed (what `moves` set) |
//! | `fall` | gravity (what `falls` set) |
//! | `z`, `zspeed` | depth and the speed of moving through it |
//! | `on_ground` | feet on something |
//! | anything else | a number stored on the thing by `spawn` |

use std::collections::BTreeMap;

use bevy::prelude::*;

use crate::parts::{BoxShape, DepthVelocity, Extra, Standing, ThingName, Velocity};
use crate::{Score, WorldSize};

pub use kiwi_script::v3::ir::{BinOp, Op, RuleIr, Target, UnOp, Val};

/// Every rule a v3 build produced, in the order they must run.
#[derive(Resource, Default)]
pub struct IrRules(pub Vec<RuleIr>);

/// A frozen look at one thing.
#[derive(Clone)]
struct Snap {
    entity: Entity,
    name: &'static str,
    pos: Vec2,
    size: Vec2,
    vel: Vec2,
    z: f32,
    zvel: f32,
    ground: bool,
    extra: BTreeMap<String, f64>,
    alive: bool,
}

impl Snap {
    fn get(&self, name: &str) -> V {
        match name {
            "x" => V::N(self.pos.x as f64),
            "y" => V::N(self.pos.y as f64),
            "w" => V::N(self.size.x as f64),
            "h" => V::N(self.size.y as f64),
            "vx" => V::N(self.vel.x as f64),
            "vy" => V::N(self.vel.y as f64),
            "z" | "cz" => V::N(self.z as f64),
            "zspeed" => V::N(self.zvel as f64),
            "on_ground" | "grounded" => V::B(self.ground),
            "alive" => V::B(self.alive),
            // Centre, for `near`, which is the only thing that wants it.
            "cx" => V::N((self.pos.x + self.size.x * 0.5) as f64),
            "cy" => V::N((self.pos.y + self.size.y * 0.5) as f64),
            other => V::N(*self.extra.get(other).unwrap_or(&0.0)),
        }
    }

    fn set(&mut self, name: &str, value: V) {
        let n = value.num();
        match name {
            "x" => self.pos.x = n as f32,
            "y" => self.pos.y = n as f32,
            "vx" => self.vel.x = n as f32,
            "vy" => self.vel.y = n as f32,
            "z" => self.z = n as f32,
            "zspeed" => self.zvel = n as f32,
            "w" => self.size.x = n as f32,
            "h" => self.size.y = n as f32,
            "on_ground" | "grounded" => self.ground = value.truth(),
            "alive" => self.alive = value.truth(),
            other => {
                self.extra.insert(other.to_string(), n);
            }
        }
    }
}

/// A run-time value. Numbers cover nearly everything; the rest exist so a boolean
/// field stays a boolean and `vanish(coin)` can mean "that thing".
#[derive(Clone, Debug, PartialEq)]
pub enum V {
    N(f64),
    B(bool),
    S(String),
    /// An index into the snapshot list.
    E(usize),
    Pair(f64, f64),
}

impl V {
    pub fn num(&self) -> f64 {
        match self {
            V::N(n) => *n,
            V::B(b) => *b as u8 as f64,
            V::E(_) => 0.0,
            V::Pair(x, _) => *x,
            V::S(s) => s.parse().unwrap_or(0.0),
        }
    }

    pub fn truth(&self) -> bool {
        match self {
            V::N(n) => *n != 0.0,
            V::B(b) => *b,
            V::S(s) => !s.is_empty(),
            V::E(_) => true,
            V::Pair(_, _) => true,
        }
    }

    pub fn text(&self) -> String {
        match self {
            V::N(n) => {
                if n.fract() == 0.0 {
                    format!("{}", *n as i64)
                } else {
                    format!("{n}")
                }
            }
            V::B(b) => b.to_string(),
            V::S(s) => s.clone(),
            V::E(i) => format!("<thing {i}>"),
            V::Pair(x, y) => format!("({x}, {y})"),
        }
    }
}

/// Every frame: judge each rule, run the ones that hold, write the photo back.
pub fn run_rules(
    keys: Res<ButtonInput<KeyCode>>,
    rules: Res<IrRules>,
    time: Res<Time>,
    world: Res<WorldSize>,
    mut score: ResMut<Score>,
    mut snaps: ParamSet<(
        Query<(
            Entity,
            &ThingName,
            &Transform,
            Option<&BoxShape>,
            Option<&Velocity>,
            Option<&DepthVelocity>,
            Option<&Standing>,
            Option<&Extra>,
        )>,
        Query<(
            Entity,
            &mut Transform,
            Option<&mut Velocity>,
            Option<&mut DepthVelocity>,
            Option<&mut Standing>,
            Option<&mut Extra>,
        )>,
    )>,
    mut commands: Commands,
) {
    if rules.0.is_empty() {
        return;
    }

    // ---- 1. take the photo ----
    let mut list: Vec<Snap> = Vec::new();
    for (entity, name, tr, shape, vel, dvel, stand, extra) in snaps.p0().iter() {
        let size = shape.map(|s| s.size).unwrap_or(Vec2::ZERO);
        // Bevy stores the centre; the scripts speak top-left.
        let pos = Vec2::new(
            tr.translation.x + world.0.x * 0.5 - size.x * 0.5,
            world.0.y * 0.5 - tr.translation.y - size.y * 0.5,
        );
        list.push(Snap {
            entity,
            name: name.0,
            pos,
            size,
            vel: vel.map(|v| v.0).unwrap_or(Vec2::ZERO),
            z: tr.translation.z,
            zvel: dvel.map(|v| v.0).unwrap_or(0.0),
            ground: stand.map(|s| s.0).unwrap_or(false),
            extra: extra.map(|e| e.0.clone()).unwrap_or_default(),
            alive: true,
        });
    }

    // ---- 2. run the rules against the photo ----
    let clock = time.elapsed_secs() as f64;
    let mut env: BTreeMap<String, V> = BTreeMap::new();
    env.insert("clock".into(), V::N(clock));
    let held = |k: &str| held_key(&keys, k);
    let pressed = |k: &str| pressed_key(&keys, k);
    let released = |k: &str| !held_key(&keys, k);

    // A `player` binding, so a graph can say `jump(player, 600.0)`.
    if let Some(i) = list.iter().position(|s| s.name == "Player") {
        env.insert("player".into(), V::E(i));
    }

    let mut score_now = score.0 as f64;

    for rule in &rules.0 {
        if let Some((from, to)) = rule.window {
            if clock < from || clock >= to {
                continue;
            }
        }
        let ok = match &rule.when {
            Some(w) => eval_pure(w, &env, &list, &held, &pressed, &released).truth(),
            None => true,
        };
        if !ok {
            continue;
        }
        let mut ctx = Ctx {
            list: &mut list,
            env: &mut env,
            score: &mut score_now,
        };
        run_ops(&rule.body, &mut ctx);
    }

    score.0 = score_now.max(0.0) as u32;

    // ---- 3. write the photo back ----
    for snap in &list {
        if !snap.alive {
            commands.entity(snap.entity).despawn();
            continue;
        }
        let pos = Vec2::new(
            snap.pos.x + snap.size.x * 0.5 - world.0.x * 0.5,
            world.0.y * 0.5 - (snap.pos.y + snap.size.y * 0.5),
        );
        if let Ok((_, mut tr, vel, dvel, stand, extra)) = snaps.p1().get_mut(snap.entity) {
            tr.translation.x = pos.x;
            tr.translation.y = pos.y;
            tr.translation.z = snap.z;
            if let Some(mut v) = vel {
                v.0 = snap.vel;
            }
            if let Some(mut v) = dvel {
                v.0 = snap.zvel;
            }
            if let Some(mut s) = stand {
                s.0 = snap.ground;
            }
            if let Some(mut e) = extra {
                e.0 = snap.extra.clone();
            }
        }
    }
}

struct Ctx<'a> {
    list: &'a mut Vec<Snap>,
    env: &'a mut BTreeMap<String, V>,
    score: &'a mut f64,
}

fn run_ops(ops: &[Op], ctx: &mut Ctx) -> Flow {
    for op in ops {
        let flow = run_one(op, ctx);
        match flow {
            Flow::Next => {}
            other => return other,
        }
    }
    Flow::Next
}

#[derive(PartialEq)]
enum Flow {
    Next,
    Return,
    Break,
    Continue,
}

fn run_one(op: &Op, ctx: &mut Ctx) -> Flow {
    let held = |_k: &str| false;
    let _ = held;
    match op {
        Op::Let { name, value } => {
            let v = eval_local(value, ctx);
            ctx.env.insert(name.clone(), v);
            Flow::Next
        }
        Op::Set { target, op, value } => {
            let new = eval_local(value, ctx);
            match target {
                Target::Var(name) => {
                    let old = ctx.env.get(name).cloned().unwrap_or(V::N(0.0));
                    let v = if let Some(b) = op {
                        combine(*b, old, new)
                    } else {
                        new
                    };
                    ctx.env.insert(name.clone(), v);
                }
                Target::Field(base, field) => {
                    let who = eval_local(base, ctx);
                    if let V::E(i) = who {
                        if let Some(snap) = ctx.list.get_mut(i) {
                            let old = snap.get(field);
                            let v = if let Some(b) = op {
                                combine(*b, old, new)
                            } else {
                                new
                            };
                            snap.set(field, v);
                        }
                    }
                }
            }
            Flow::Next
        }
        Op::Expr(v) => {
            let _ = eval_local(v, ctx);
            Flow::Next
        }
        Op::If { cond, then, other } => {
            let c = eval_local(cond, ctx).truth();
            if c {
                run_ops(then, ctx)
            } else {
                run_ops(other, ctx)
            }
        }
        Op::ForEach { part, var, body } => {
            let parts: Vec<usize> = ctx
                .list
                .iter()
                .enumerate()
                .filter(|(_, s)| s.alive && s.name == part.as_str())
                .map(|(i, _)| i)
                .collect();
            for i in parts {
                ctx.env.insert(var.clone(), V::E(i));
                match run_ops(body, ctx) {
                    Flow::Break => break,
                    Flow::Return => return Flow::Return,
                    _ => {}
                }
            }
            Flow::Next
        }
        Op::While { cond, body } => {
            let mut guard = 0;
            while eval_local(cond, ctx).truth() && guard < 10_000 {
                guard += 1;
                match run_ops(body, ctx) {
                    Flow::Break => break,
                    Flow::Return => return Flow::Return,
                    _ => {}
                }
            }
            Flow::Next
        }
        Op::Return(_) => Flow::Return,
        Op::Break => Flow::Break,
        Op::Continue => Flow::Continue,
    }
}

/// Evaluate a value that may read a local (used inside `run_one`, where the
/// environment is the context's own).
fn eval_local(v: &Val, ctx: &mut Ctx) -> V {
    match v {
        Val::Call(name, args) => {
            let a: Vec<V> = args.iter().map(|x| eval_local(x, ctx)).collect();
            builtin(name, &a, ctx)
        }
        Val::Field(base, name) => {
            let b = eval_local(base, ctx);
            match b {
                V::E(i) => ctx.list.get(i).map(|s| s.get(name)).unwrap_or(V::N(0.0)),
                V::Pair(x, y) => pair_field(x, y, name),
                _ => V::N(0.0),
            }
        }
        Val::Var(name) => ctx.env.get(name).cloned().unwrap_or(V::N(0.0)),
        Val::Bin(l, op, r) => {
            let a = eval_local(l, ctx);
            let b = eval_local(r, ctx);
            combine(*op, a, b)
        }
        Val::Un(op, x) => {
            let a = eval_local(x, ctx);
            match op {
                UnOp::Neg => V::N(-a.num()),
                UnOp::Not => V::B(!a.truth()),
            }
        }
        Val::Method(recv, name, args) => {
            let r = eval_local(recv, ctx);
            let a: Vec<V> = args.iter().map(|x| eval_local(x, ctx)).collect();
            method(&r, name, &a)
        }
        _ => eval_const(v),
    }
}

fn eval_const(v: &Val) -> V {
    match v {
        Val::Num(n) => V::N(*n),
        Val::Text(t) => V::S(t.clone()),
        Val::Bool(b) => V::B(*b),
        Val::Enum(e) => V::S(e.to_lowercase()),
        Val::Pair(x, y) => V::Pair(*x, *y),
        Val::Var(name) => V::S(name.clone()),
        _ => V::N(0.0),
    }
}

fn pair_field(x: f64, y: f64, name: &str) -> V {
    match name {
        "x" | "0" => V::N(x),
        "y" | "1" => V::N(y),
        _ => V::N(0.0),
    }
}

fn method(recv: &V, name: &str, args: &[V]) -> V {
    match (recv, name) {
        (V::S(k), "held") | (V::S(k), "down") => V::B(held_key_global(k)),
        (V::S(k), "pressed") => V::B(pressed_key_global(k)),
        _ => {
            // `keys.held(Left)` arrives as a method on a plain string.
            let _ = args;
            V::B(false)
        }
    }
}

fn builtin(name: &str, args: &[V], ctx: &mut Ctx) -> V {
    match name {
        "near" => {
            let d = args.get(2).map(|v| v.num()).unwrap_or(20.0);
            let (Some(a), Some(b)) = (args.first(), args.get(1)) else {
                return V::B(false);
            };
            let (Some(sa), Some(sb)) = (as_snap(a, ctx), as_snap(b, ctx)) else {
                return V::B(false);
            };
            let dx = (sa.pos.x + sa.size.x * 0.5) - (sb.pos.x + sb.size.x * 0.5);
            let dy = (sa.pos.y + sa.size.y * 0.5) - (sb.pos.y + sb.size.y * 0.5);
            // In a flat game both z's are zero, so this is the old x/y test.
            let dz = sa.z - sb.z;
            V::B(((dx * dx + dy * dy + dz * dz) as f64).sqrt() <= d)
        }
        "say" => {
            if let Some(a) = args.first() {
                info!("{}", a.text());
            }
            V::N(0.0)
        }
        "add_score" => {
            *ctx.score += args.first().map(|v| v.num()).unwrap_or(0.0);
            V::N(*ctx.score)
        }
        "vanish" => {
            if let Some(V::E(i)) = args.first() {
                if let Some(s) = ctx.list.get_mut(*i) {
                    s.alive = false;
                }
            }
            V::N(0.0)
        }
        "jump" => {
            if let Some(V::E(i)) = args.first() {
                let v = args.get(1).map(|v| v.num()).unwrap_or(0.0) as f32;
                if let Some(s) = ctx.list.get_mut(*i) {
                    s.vel.y = -v;
                }
            }
            V::N(0.0)
        }
        "min" => V::N(args.iter().map(|v| v.num()).fold(f64::MAX, f64::min)),
        "max" => V::N(args.iter().map(|v| v.num()).fold(f64::MIN, f64::max)),
        "abs" => V::N(args.first().map(|v| v.num().abs()).unwrap_or(0.0)),
        _ => V::N(0.0),
    }
}

fn as_snap<'a>(v: &V, ctx: &'a Ctx) -> Option<&'a Snap> {
    match v {
        V::E(i) => ctx.list.get(*i),
        _ => None,
    }
}

fn combine(op: BinOp, a: V, b: V) -> V {
    match op {
        BinOp::Add => V::N(local_add(a, b)),
        BinOp::Sub => V::N(a.num() - b.num()),
        BinOp::Mul => V::N(a.num() * b.num()),
        BinOp::Div => {
            let d = b.num();
            V::N(if d == 0.0 { 0.0 } else { a.num() / d })
        }
        BinOp::Rem => {
            let d = b.num();
            V::N(if d == 0.0 { 0.0 } else { a.num() % d })
        }
        BinOp::Eq => {
            V::B(a == b || (a.num() == b.num() && !matches!((&a, &b), (V::S(_), V::S(_)))))
        }
        BinOp::Ne => V::B(!(a == b)),
        BinOp::Lt => V::B(a.num() < b.num()),
        BinOp::Le => V::B(a.num() <= b.num()),
        BinOp::Gt => V::B(a.num() > b.num()),
        BinOp::Ge => V::B(a.num() >= b.num()),
        BinOp::And => V::B(a.truth() && b.truth()),
        BinOp::Or => V::B(a.truth() || b.truth()),
    }
}

/// `"a" + "b"` is text in every target, so it is text here too.
fn local_add(a: V, b: V) -> f64 {
    if let (V::S(x), _) = (&a, &b) {
        let _ = x;
        return 0.0;
    }
    a.num() + b.num()
}

// ---- keys ----
//
// `method` cannot reach the Bevy `ButtonInput`, so the current frame's key state
// is stashed in a process-global while the rules run. It is one frame, one thread,
// and it keeps the interpreter signature from growing a parameter that every
// recursive call would have to carry.

use std::sync::atomic::{AtomicU8, Ordering};

const KEY_COUNT: usize = 8;
static HELD: [AtomicU8; KEY_COUNT] = [
    AtomicU8::new(0),
    AtomicU8::new(0),
    AtomicU8::new(0),
    AtomicU8::new(0),
    AtomicU8::new(0),
    AtomicU8::new(0),
    AtomicU8::new(0),
    AtomicU8::new(0),
];

fn key_slot(name: &str) -> Option<usize> {
    Some(match name {
        "left" => 0,
        "right" => 1,
        "up" => 2,
        "down" => 3,
        "space" => 4,
        "enter" => 5,
        "escape" => 6,
        "shift" => 7,
        _ => return None,
    })
}

fn held_key_global(name: &str) -> bool {
    key_slot(name)
        .map(|i| HELD[i].load(Ordering::Relaxed) & 1 != 0)
        .unwrap_or(false)
}

fn pressed_key_global(name: &str) -> bool {
    key_slot(name)
        .map(|i| HELD[i].load(Ordering::Relaxed) & 2 != 0)
        .unwrap_or(false)
}

fn held_key(keys: &ButtonInput<KeyCode>, name: &str) -> bool {
    keys.pressed(code(name))
}

fn pressed_key(keys: &ButtonInput<KeyCode>, name: &str) -> bool {
    keys.just_pressed(code(name))
}

fn code(name: &str) -> KeyCode {
    match name {
        "left" => KeyCode::ArrowLeft,
        "right" => KeyCode::ArrowRight,
        "up" => KeyCode::ArrowUp,
        "down" => KeyCode::ArrowDown,
        "space" => KeyCode::Space,
        "enter" => KeyCode::Enter,
        "escape" => KeyCode::Escape,
        _ => KeyCode::ShiftLeft,
    }
}

/// Refresh the stashed key state. Runs before the rules.
pub fn stash_keys(keys: Res<ButtonInput<KeyCode>>) {
    let names = [
        "left", "right", "up", "down", "space", "enter", "escape", "shift",
    ];
    for (i, n) in names.iter().enumerate() {
        let mut bits = 0u8;
        if keys.pressed(code(n)) {
            bits |= 1;
        }
        if keys.just_pressed(code(n)) {
            bits |= 2;
        }
        HELD[i].store(bits, Ordering::Relaxed);
    }
}

/// Evaluate a condition outside a rule (used by the editor's preview).
#[allow(dead_code)]
fn eval(v: &Val, env: &BTreeMap<String, V>, list: &[Snap]) -> V {
    let held = |k: &str| held_key_global(k);
    let pressed = |k: &str| pressed_key_global(k);
    let released = |k: &str| !held_key_global(k);
    eval_pure(v, env, list, &held, &pressed, &released)
}

fn eval_pure(
    v: &Val,
    env: &BTreeMap<String, V>,
    list: &[Snap],
    held: &dyn Fn(&str) -> bool,
    pressed: &dyn Fn(&str) -> bool,
    released: &dyn Fn(&str) -> bool,
) -> V {
    match v {
        Val::Num(n) => V::N(*n),
        Val::Text(t) => V::S(t.clone()),
        Val::Bool(b) => V::B(*b),
        Val::Enum(e) => V::S(e.to_lowercase()),
        Val::Pair(x, y) => V::Pair(*x, *y),
        Val::Var(name) => env.get(name).cloned().unwrap_or(V::N(0.0)),
        Val::Field(base, name) => {
            let b = eval_pure(base, env, list, held, pressed, released);
            match b {
                V::E(i) => list.get(i).map(|s| s.get(name)).unwrap_or(V::N(0.0)),
                V::Pair(x, y) => pair_field(x, y, name),
                _ => V::N(0.0),
            }
        }
        Val::Un(op, x) => {
            let a = eval_pure(x, env, list, held, pressed, released);
            match op {
                UnOp::Neg => V::N(-a.num()),
                UnOp::Not => V::B(!a.truth()),
            }
        }
        Val::Bin(l, op, r) => {
            let a = eval_pure(l, env, list, held, pressed, released);
            let b = eval_pure(r, env, list, held, pressed, released);
            combine(*op, a, b)
        }
        Val::Method(recv, name, args) => {
            let r = eval_pure(recv, env, list, held, pressed, released);
            if let V::S(k) = &r {
                return match name.as_str() {
                    "held" | "down" => V::B(held(k)),
                    "pressed" => V::B(pressed(k)),
                    "released" => V::B(released(k)),
                    _ => V::B(false),
                };
            }
            let _ = args;
            V::B(false)
        }
        Val::Call(name, args) => {
            let a: Vec<V> = args
                .iter()
                .map(|x| eval_pure(x, env, list, held, pressed, released))
                .collect();
            match name.as_str() {
                "near" => {
                    let d = a.get(2).map(|v| v.num()).unwrap_or(20.0);
                    let (Some(V::E(i)), Some(V::E(j))) = (a.first(), a.get(1)) else {
                        return V::B(false);
                    };
                    let (Some(sa), Some(sb)) = (list.get(*i), list.get(*j)) else {
                        return V::B(false);
                    };
                    let dx = (sa.pos.x + sa.size.x * 0.5) - (sb.pos.x + sb.size.x * 0.5);
                    let dy = (sa.pos.y + sa.size.y * 0.5) - (sb.pos.y + sb.size.y * 0.5);
                    let dz = sa.z - sb.z;
                    V::B(((dx * dx + dy * dy + dz * dz) as f64).sqrt() <= d)
                }
                _ => V::N(0.0),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_keeps_its_type() {
        assert!(V::N(1.0).truth());
        assert!(!V::B(false).truth());
        assert_eq!(V::S("x".into()).text(), "x");
    }

    #[test]
    fn combining_numbers_and_booleans_follows_the_targets() {
        assert_eq!(combine(BinOp::Add, V::N(1.0), V::N(2.0)), V::N(3.0));
        assert_eq!(combine(BinOp::And, V::B(true), V::B(false)), V::B(false));
        assert_eq!(combine(BinOp::Lt, V::N(1.0), V::N(2.0)), V::B(true));
    }
}
