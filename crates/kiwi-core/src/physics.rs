//! # Physics
//!
//! Bevy ships no physics. The usual answer is a physics crate — but a physics
//! crate arrives with `RigidBody`, `Collider`, `Restitution`, `Sleeping`,
//! `AngularVelocity`, and a fixed set of units. Kiwi's whole promise is six
//! words, so those cannot leak into the language a person writes.
//!
//! So this is a small solver for the only shape a Kiwi game has: an
//! axis-aligned box. It is not a general rigid-body engine and does not pretend
//! to be one. But what it does, it does exactly, and all of it is pure
//! functions that can be tested without a window.
//!
//! ## The method
//!
//! Position-based dynamics, which is what most small engines actually use:
//!
//! 1. integrate velocities (gravity, terminal speed) and positions;
//! 2. iterate: for every overlapping pair, separate them and remove the
//!    approaching part of their relative velocity.
//!
//! Separating *after* moving and repeating a few times is what makes a stack of
//! boxes settle instead of jittering apart: one pass fixes one contact, four
//! passes let the correction travel down the stack.
//!
//! Two decisions matter more than the maths:
//!
//! * **Masses are inverse masses.** A floor has `inv_mass = 0`, which is a
//!   compact way of saying "infinitely heavy": it never moves, and a box that
//!   hits it loses all of its speed in that direction. The player is heavy (100)
//!   and a crate is light (20), so walking into a crate pushes it instead of
//!   stopping dead.
//! * **Sub-stepping is inside the solver.** A 100 ms frame at 3000 px/s moves
//!   300 px; a 32 px floor is not a floor then, it is a rumour. No caller can
//!   forget the sub-stepping because no caller does it.

use bevy::math::EulerRot;
use bevy::prelude::*;

use crate::material::Material;
use crate::parts::{
    AngularVelocity, BoxDepth, BoxShape, DepthVelocity, Extra, Falling, Ground, Player, Rope, Soft,
    Standing, Tied, Velocity,
};
use crate::{WorldDepth, WorldSize};

/// Nothing falls faster than this (px/s).
pub const MAX_FALL: f32 = 1400.0;

/// The longest slice of time integrated in one go (s). 240 Hz — fast enough
/// that a 3000 px/s fall moves 12 px per step and cannot skip a 32 px floor.
pub const MAX_STEP: f32 = 1.0 / 240.0;

/// Never integrate a frame longer than this, even if the machine stalled.
pub const MAX_FRAME: f32 = 0.1;

/// How many times the contact pass repeats per sub-step. One pass fixes one
/// contact; a stack of three boxes needs a few for the correction to reach the
/// bottom one.
pub const ITERATIONS: usize = 4;

/// How much of a penetration is corrected per pass. Below 1 so that four
/// passes over the same pair converge instead of overshooting into a bounce.
const RELAX: f32 = 0.8;

/// How close counts as touching. Two boxes resting on each other are exactly
/// touching, and `>` versus `>=` here is the difference between a stable stack
/// and a stack that vibrates.
const CONTACT_EPS: f32 = 0.02;

/// Kinetic friction at a contact, as a fraction of horizontal speed lost per
/// second of resting. Without it a pushed crate slides forever.
const FRICTION: f32 = 6.0;

/// The yaw of a rotation, with pitch and roll discarded: this engine's boxes
/// turn about the vertical axis and nothing else.
fn yaw_of(q: Quat) -> f32 {
    let (_, y, _) = q.to_euler(EulerRot::YXZ);
    y
}

/// A box in the world, as the solver sees it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    pub c: [f32; 3],
    pub h: [f32; 3],
}

impl Aabb {
    pub fn new(c: Vec3, h: Vec3) -> Self {
        Self {
            c: [c.x, c.y, c.z],
            h: [h.x, h.y, h.z],
        }
    }

    /// Does the segment from `a` to `b` pass through this box? Used by the
    /// sound code to ask whether a wall stands between you and a noise.
    pub fn blocks(&self, a: [f32; 3], b: [f32; 3]) -> bool {
        self.crossing(a, b).is_some()
    }

    /// The span of the segment `a`→`b` that lies inside this box, as two
    /// parameters in 0..1. `None` if it never goes in.
    ///
    /// Slab method: for each axis, work out the interval of `t` where the point
    /// is inside the box, then intersect those intervals. An empty
    /// intersection means the segment missed.
    ///
    /// The *width* of the span is what the sound code wants: a wall you cross
    /// for 20 px of path is a wall you barely went through, however tall it is.
    pub fn crossing(&self, a: [f32; 3], b: [f32; 3]) -> Option<(f32, f32)> {
        let mut t0 = 0.0f32;
        let mut t1 = 1.0f32;
        for i in 0..3 {
            let dir = b[i] - a[i];
            let lo = self.c[i] - self.h[i];
            let hi = self.c[i] + self.h[i];
            if dir.abs() < 1e-6 {
                if a[i] < lo || a[i] > hi {
                    return None;
                }
                continue;
            }
            let mut ta = (lo - a[i]) / dir;
            let mut tb = (hi - a[i]) / dir;
            if ta > tb {
                std::mem::swap(&mut ta, &mut tb);
            }
            t0 = t0.max(ta);
            t1 = t1.min(tb);
            if t0 > t1 {
                return None;
            }
        }
        Some((t0, t1))
    }

    /// The eight corners, in world space. Diffraction goes round an edge, and
    /// an edge is where two corners are; taking the nearest corner is the
    /// cheapest honest approximation of the cheapest way past.
    pub fn corners(&self) -> [[f32; 3]; 8] {
        let mut out = [[0.0f32; 3]; 8];
        for (i, corner) in out.iter_mut().enumerate() {
            for axis in 0..3 {
                let sign = if (i >> axis) & 1 == 0 { -1.0 } else { 1.0 };
                corner[axis] = self.c[axis] + sign * self.h[axis];
            }
        }
        out
    }
}

/// The material a thing is made of, read from the plain fields a script sets:
/// `stone: true`, `glass: true`, `metal: true`, and wood if it says nothing.
pub fn material_of(extra: Option<&Extra>) -> Material {
    let flag = |name: &str| {
        extra
            .and_then(|e| e.0.get(name).copied())
            .is_some_and(|v| v > 0.5)
    };
    Material::of(flag("stone"), flag("glass"), flag("metal"))
}

/// Something hit something hard enough to be heard.
///
/// A hit is not an input event and not a rule: it is a fact the solver
/// discovers, which is why it comes out of the solver. `impact` is the approach
/// speed in px/s, so the volume of a thud is the speed of the arrival and not a
/// constant someone picked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Thud {
    /// Where it happened: the centre of the box that hit something.
    pub at: [f32; 3],
    /// How fast it was going when it stopped, px/s.
    pub impact: f32,
    /// What it hit. A crate hitting stone and the same crate hitting a steel
    /// plate are different events, and the difference is here rather than in
    /// the material of the thing that arrived.
    pub material: Material,
    /// Where the thing it hit is centred. The solver has no entities, so
    /// this is how "which box did it hit" survives into a system that does: a
    /// wall that can break is found by its centre, not by an index that the
    /// snapshot order might have changed.
    pub on: [f32; 3],
    /// Which way the surface faced. A vertical normal is a landing; a sideways
    /// one is a knock into a wall. Both are the same physical event — a body
    /// arriving too fast to be stopped quietly — but they are not the same
    /// sound, and glass gives way from the side as readily as from above.
    pub normal: [f32; 3],
    /// Which body in the solver's slice did the hitting. A rule that pins a
    /// body against a wall rewrites its speed every frame, and without one
    /// clock per body the wall would answer sixty times a second.
    pub who: usize,
    /// How much the surface that got hit gives. Zero for a rigid wall; the
    /// audio system uses it to answer with a dull give instead of the hard
    /// material knock, the same way `material` chooses between wood and glass.
    pub soft: f32,
}

impl Thud {
    /// A hit that is not a landing. SAT's axes are the box edges and the
    /// upright, so a normal is either horizontal or vertical: one component
    /// is enough to tell them apart.
    pub fn is_knock(self) -> bool {
        self.normal[1].abs() < 0.5
    }
}

/// The thuds produced this frame, waiting to be heard.
///
/// A resource rather than an event because the solver is a pure function in a
/// system; this is the one-line seam between "what happened" and "what it
/// sounded like".
#[derive(Resource, Default)]
pub struct Thuds(pub Vec<Thud>);

/// Below this, a contact is a box settling, not a box landing (px/s). Gravity
/// alone gives a resting body 3.75 px/s per sub-step, which must stay silent.
pub const THUD_MIN: f32 = 120.0;

/// A joint to another body: `len` px of rope, or of rod.
///
/// The two differ in one word. A rope holds things *apart* and lets them come
/// together; a rod holds them apart **and** pushes them back, so a row of rods
/// is a structure rather than a chain. Both are the same solver step with a
/// different test, which is why they are one type with a flag.
#[derive(Clone, Copy, Debug)]
pub struct Tie {
    /// Index into the slice the solver was handed.
    pub to: usize,
    pub len: f32,
    pub kind: TieKind,
    /// A weld's frame: where `b` sat in `a`'s own coordinates when they were
    /// joined (an angle in the xz plane), and how far their yaw differed. A
    /// rope and a rod only care how far apart two centres are; a weld has to
    /// remember which way they were pointing at the moment it was made.
    /// Zero for the other joints.
    pub bearing: f32,
    pub rel: f32,
    /// A hinge's maximum turn either way from its built pose, in radians.
    /// Zero for the other joints.
    pub limit: f32,
}

/// What is between two bodies.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TieKind {
    /// Holds them apart, lets them come together.
    Rope,
    /// Holds them apart and pushes them back.
    Rod,
    /// A force, not a correction: stretches under load and comes back.
    Spring,
    /// One rigid thing: the distance, the direction between the centres and
    /// the difference between their yaw are all fixed, so a pair of boxes
    /// made with `weld:` turns as one piece instead of folding like a chain.
    Weld,
    /// A door on a pivot: the radius and bearing are fixed, but the leaf may
    /// turn within `limit` radians of the pose it was built in.
    Hinge,
}

/// How hard a spring pulls, per px of stretch, in px/s² per unit of mass. A
/// crate of mass 3 sags 11 px under the engine's own gravity of 900 — a visible
/// bob, and not a floppy rope.
pub const SPRING_STIFFNESS: f32 = 240.0;

/// How fast a spring's bounce dies, in 1/s. Just under critical for a crate of
/// a few units: it swings two or three times and settles, which is a spring
/// rather than a bell.
pub const SPRING_DAMPING: f32 = 28.0;

/// One thing the solver moves.
#[derive(Clone, Copy, Debug)]
pub struct Body {
    /// Centre, in world space.
    pub p: [f32; 3],
    /// Half the box's size.
    pub half: [f32; 3],
    pub v: [f32; 3],
    /// `0.0` means "cannot be moved" — a floor, a wall, an infinite mass.
    pub inv_mass: f32,
    pub gravity: f32,
    /// Fraction of the approach speed returned on impact.
    pub bounce: f32,
    /// What it is made of. Sound uses it through the `Thud` it lands with;
    /// physics uses it as the default friction and restitution.
    pub material: Material,
    /// How fast horizontal speed bleeds away while standing. Zero for anything
    /// a rule drives (the player, a conveyor), because a rule sets that speed
    /// again next frame and friction would be a fight it always loses.
    pub drag: f32,
    /// Yaw around the vertical axis, radians. The box is a box, not a
    /// rectangle: a tilted crate is wider than an upright one, and a solver
    /// that pretended otherwise would let you walk through its corner.
    pub angle: f32,
    /// Yaw speed, rad/s. A collision away from the centre changes this.
    pub omega: f32,
    /// Moment of inertia about the vertical axis. Zero means "never turns".
    pub inertia: f32,
    /// Cached cos/sin of `angle`. Every pair and every axis needs them; calling
    /// `cos` there is 1 300 trig calls a frame for seven boxes.
    pub cos: f32,
    pub sin: f32,
    pub grounded: bool,
    /// The point this body is tied to, if any. A rope, not a rod: it holds a
    /// body *in*, and never pushes it away.
    pub hook: Option<[f32; 3]>,
    /// How much rope there is, in px. Only meaningful with a hook.
    pub rope: f32,
    /// Tied to another body: which one (an index into the same slice), how much
    /// rope, and whether that rope is a rod. A chain is a row of these, each
    /// tied to the one above.
    pub tie: Option<Tie>,
    /// How much this surface gives under a hit. Zero is the rigid box every
    /// target used to have; above zero the face dents inward by `give`
    /// pixels per px/s of impact, springs most of the way back, and keeps a
    /// permanent set. It is a property of a *surface*, so the floor can be
    /// soft while the crate falling onto it is not.
    pub give: f32,
    /// Current compression of each local face, as a fraction of its half
    /// extent. What the solver actually collides with is `half[i] * (1-dent[i])`.
    pub dent: [f32; 3],
    /// The part of `dent` that never comes back. A soft surface remembers
    /// being hit; a landing on it leaves a shallow, permanent bowl.
    pub set: [f32; 3],
}

impl Body {
    pub fn moving(&self) -> bool {
        self.inv_mass > 0.0
    }

    /// The face the solver must actually use: the box's own half extent with
    /// the current dent taken out. Keeping this in one place matters — a
    /// collision that used the undented box while the drawing used the dented
    /// one would let things fall into a surface that looked solid.
    pub fn h(&self, axis: usize) -> f32 {
        self.half[axis] * (1.0 - self.dent[axis])
    }

    /// Set the yaw and refresh the cached trig in one step, so the two cannot
    /// drift apart.
    pub fn turn_to(&mut self, angle: f32) {
        self.angle = angle;
        self.cos = angle.cos();
        self.sin = angle.sin();
    }
}

impl Default for Body {
    fn default() -> Self {
        Self {
            p: [0.0; 3],
            half: [0.0; 3],
            v: [0.0; 3],
            inv_mass: 0.0,
            gravity: 0.0,
            bounce: 0.0,
            drag: 0.0,
            angle: 0.0,
            cos: 1.0,
            sin: 0.0,
            omega: 0.0,
            inertia: 0.0,
            grounded: false,
            material: Material::Wood,
            hook: None,
            rope: 0.0,
            tie: None,
            give: 0.0,
            dent: [0.0; 3],
            set: [0.0; 3],
        }
    }
}

/// Hold a body inside its rope's reach.
///
/// A rope is not a rod: it stops a body going *away* from the hook and does
/// nothing when the body is closer than its length, which is what makes a hung
/// crate swing instead of orbiting. The velocity is projected rather than
/// zeroed, so the part of the movement along the arc survives — that is the
/// swing — while the part that stretches the rope is removed, because a rope
/// that let it through would pump energy in every frame.
///
/// The position correction runs with the contacts, once per iteration, so a
/// stack leaning on a hung crate converges against both. The velocity is only
/// touched once per sub-step: doing it every iteration takes a little of the
/// swing away each time, and a hung crate that dies in one period is a crate
/// hanging in treacle.
fn tether(body: &mut Body, brakes: bool) {
    let Some(hook) = body.hook else {
        return;
    };
    let d = [
        body.p[0] - hook[0],
        body.p[1] - hook[1],
        body.p[2] - hook[2],
    ];
    let dist = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if dist <= 1e-4 {
        return;
    }
    // A rope is taut only when it is out of slack, and only a taut rope has an
    // opinion about which way you are going.
    let taut = dist >= body.rope - 0.01;
    if dist > body.rope {
        let k = body.rope / dist;
        for i in 0..3 {
            body.p[i] = hook[i] + d[i] * k;
        }
    }
    if !brakes || !taut {
        return;
    }
    // Outward is the only direction a rope objects to. What is left is the
    // movement along the arc, and that is the swing.
    let n = [d[0] / dist, d[1] / dist, d[2] / dist];
    let out = body.v[0] * n[0] + body.v[1] * n[1] + body.v[2] * n[2];
    if out > 0.0 {
        for i in 0..3 {
            body.v[i] -= n[i] * out;
        }
    }
}

/// A rope between two bodies, which is the same rule as `tether` with a hook
/// that can move.
///
/// The difference is mass: a hook is the world and does not move, so a rope to
/// it moves one body. Another body has to be pushed back by as much as it
/// pushed, or a chain of equal weights would hang from its own top link like a
/// string of beads glued to a wall. Each end moves by the other's inverse mass,
/// which is the same weighting the contacts use.
fn tie(a: &mut Body, b: &mut Body, len: f32, rigid: bool, brakes: bool) {
    let weight = a.inv_mass + b.inv_mass;
    if weight <= 0.0 {
        return;
    }
    let d = [b.p[0] - a.p[0], b.p[1] - a.p[1], b.p[2] - a.p[2]];
    let dist = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if dist <= 1e-4 {
        return;
    }
    // A rope only objects to being stretched; a rod objects to being
    // stretched *or* squashed, which is the whole difference between a chain
    // and a truss.
    if !rigid && dist <= len {
        return;
    }
    let n = [d[0] / dist, d[1] / dist, d[2] / dist];
    let over = dist - len;
    let (wa, wb) = (a.inv_mass / weight, b.inv_mass / weight);
    for i in 0..3 {
        a.p[i] += n[i] * over * wa;
        b.p[i] -= n[i] * over * wb;
    }
    if !brakes {
        return;
    }
    // Only the speed that is stretching it: the rest is the swing, and it is
    // the reason a chain is not a stick.
    let rel = (b.v[0] - a.v[0]) * n[0] + (b.v[1] - a.v[1]) * n[1] + (b.v[2] - a.v[2]) * n[2];
    // Outward separates and inward squeezes; a rope only minds the first. A
    // spring minds both, but only takes its share of the speed too — a spring
    // that removed all of it would be a rod with a longer list of steps.
    if rel > 0.0 || (rigid && rel < 0.0) {
        for i in 0..3 {
            a.v[i] += n[i] * rel * wa;
            b.v[i] -= n[i] * rel * wb;
        }
    }
}

/// A spring between two bodies: a force, not a correction.
///
/// The rope and the rod above are positional — they move a body onto a circle
/// and take the speed that was stretching it away, so they are inextensible by
/// construction and do not care how often they are called. A spring cannot work
/// that way: how far it gives depends on how long the force has had to act, so
/// it is integrated with `h` like gravity is. That is also what makes the same
/// numbers mean the same thing in all four targets, which run different numbers
/// of passes per frame.
fn spring(a: &mut Body, b: &mut Body, len: f32, h: f32) {
    if a.inv_mass + b.inv_mass <= 0.0 {
        return;
    }
    let d = [b.p[0] - a.p[0], b.p[1] - a.p[1], b.p[2] - a.p[2]];
    let dist = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if dist <= 1e-4 {
        return;
    }
    let n = [d[0] / dist, d[1] / dist, d[2] / dist];
    // Hooke along the axis, plus damping so the bounce dies.
    let rel = (b.v[0] - a.v[0]) * n[0] + (b.v[1] - a.v[1]) * n[1] + (b.v[2] - a.v[2]) * n[2];
    let pull = SPRING_STIFFNESS * (dist - len) + SPRING_DAMPING * rel;
    for i in 0..3 {
        a.v[i] += n[i] * pull * h * a.inv_mass;
        b.v[i] -= n[i] * pull * h * b.inv_mass;
    }
}

/// Keep the shortest turn between two yaw angles. Yaw accumulates as a body
/// spins, so `b.angle - a.angle` can be several whole turns; without wrapping
/// a weld would try to undo all of them in a single pass.
fn wrap(a: f32) -> f32 {
    let tau = std::f32::consts::TAU;
    let mut a = a % tau;
    if a > std::f32::consts::PI {
        a -= tau;
    }
    if a < -std::f32::consts::PI {
        a += tau;
    }
    a
}

/// Clamp a hinge's relative yaw to the range around its built pose. Contacts
/// can spin a leaf after the joint pass, so this also runs at the end of each
/// sub-step: a stop is a limit, not a suggestion.
fn hinge_stop(a: &mut Body, b: &mut Body, t: Tie, brakes: bool) {
    let ia = if a.inertia > 0.0 {
        1.0 / a.inertia
    } else {
        0.0
    };
    let ib = if b.inertia > 0.0 {
        1.0 / b.inertia
    } else {
        0.0
    };
    let twist = ia + ib;
    if twist <= 0.0 {
        return;
    }
    let turn = wrap(b.angle - a.angle - t.rel);
    let clamped = turn.clamp(-t.limit, t.limit);
    let err = clamped - turn;
    if err.abs() > 1e-6 {
        a.angle -= err * ia / twist;
        b.angle += err * ib / twist;
        a.cos = a.angle.cos();
        a.sin = a.angle.sin();
        b.cos = b.angle.cos();
        b.sin = b.angle.sin();
    }
    if brakes {
        let rel = b.omega - a.omega;
        let upper =
            (err < -1e-6 && rel > 0.0) || (turn >= t.limit - 1e-3 && turn >= 0.0 && rel > 0.0);
        let lower =
            (err > 1e-6 && rel < 0.0) || (turn <= -t.limit + 1e-3 && turn <= 0.0 && rel < 0.0);
        if upper || lower {
            a.omega += rel * ia / twist;
            b.omega -= rel * ib / twist;
        }
    }
}

fn hinge(a: &mut Body, b: &mut Body, t: Tie, brakes: bool) {
    // The pivot is rigid in two dimensions: the leaf stays `len` away and on
    // the built bearing. Only the angle around that pivot is allowed to move.
    let wsum = a.inv_mass + b.inv_mass;
    let face = a.angle + t.bearing;
    let want = [
        a.p[0] + t.len * face.cos(),
        a.p[1],
        a.p[2] + t.len * face.sin(),
    ];
    if wsum > 0.0 {
        for i in 0..3 {
            let err = want[i] - b.p[i];
            a.p[i] -= err * a.inv_mass / wsum;
            b.p[i] += err * b.inv_mass / wsum;
        }
    }
    hinge_stop(a, b, t, brakes);
    if !brakes || wsum <= 0.0 {
        return;
    }
    // The leaf may slide around the pivot, but not slide closer or farther
    // away. Its tangential speed comes from both spins; its radial speed must
    // match the frame's sweep. Holding the whole velocity would make a hinge
    // behave like a weld and resist every attempted swing.
    let rx = b.p[0] - a.p[0];
    let rz = b.p[2] - a.p[2];
    let radial = if rx * rx + rz * rz > 1e-8 {
        let d = (rx * rx + rz * rz).sqrt();
        [rx / d, 0.0, rz / d]
    } else {
        [1.0, 0.0, 0.0]
    };
    let sweep = [a.omega * rz, 0.0, -a.omega * rx];
    let rel = [
        b.v[0] - a.v[0] - sweep[0],
        b.v[1] - a.v[1],
        b.v[2] - a.v[2] - sweep[2],
    ];
    let out = rel[0] * radial[0] + rel[1] * radial[1] + rel[2] * radial[2];
    for i in 0..3 {
        let err = out * radial[i];
        a.v[i] += err * a.inv_mass / wsum;
        b.v[i] -= err * b.inv_mass / wsum;
    }
}

/// A weld: two boxes that move and turn as one piece. It fixes the distance,
/// the bearing in the first body's frame, and their relative yaw, with spins
/// aligned by inverse inertia rather than inverse mass.
fn weld(a: &mut Body, b: &mut Body, t: Tie, brakes: bool) {
    let wsum = a.inv_mass + b.inv_mass;
    let face = a.angle + t.bearing;
    let want = [
        a.p[0] + t.len * face.cos(),
        a.p[1],
        a.p[2] + t.len * face.sin(),
    ];
    if wsum > 0.0 {
        for i in 0..3 {
            let err = want[i] - b.p[i];
            a.p[i] -= err * a.inv_mass / wsum;
            b.p[i] += err * b.inv_mass / wsum;
        }
    }
    // Spins are weighted by inverse *inertia*, not inverse mass: a box that
    // cannot turn must not be swung round by a lighter one that can.
    let ia = if a.inertia > 0.0 {
        1.0 / a.inertia
    } else {
        0.0
    };
    let ib = if b.inertia > 0.0 {
        1.0 / b.inertia
    } else {
        0.0
    };
    let twist = ia + ib;
    if twist > 0.0 {
        let err = wrap(a.angle + t.rel - b.angle);
        a.angle -= err * ia / twist;
        b.angle += err * ib / twist;
        a.cos = a.angle.cos();
        a.sin = a.angle.sin();
        b.cos = b.angle.cos();
        b.sin = b.angle.sin();
    }
    if !brakes {
        return;
    }
    // One say on the speed per sub-step, like a rope's. The joint's end has to
    // move with `a` — including the sweep from `a`'s spin — or the positional
    // correction above fights the same velocity every frame and the pair
    // shivers instead of turning together.
    if twist > 0.0 {
        let spin = b.omega - a.omega;
        a.omega += spin * ia / twist;
        b.omega -= spin * ib / twist;
    }
    if wsum > 0.0 {
        let rx = b.p[0] - a.p[0];
        let rz = b.p[2] - a.p[2];
        let swept = [a.v[0] + a.omega * rz, a.v[1], a.v[2] - a.omega * rx];
        for i in 0..3 {
            let err = swept[i] - b.v[i];
            a.v[i] -= err * a.inv_mass / wsum;
            b.v[i] += err * b.inv_mass / wsum;
        }
    }
}

/// The corner of `b` furthest along `n` — the point that touches first.
///
/// A collision's torque depends on *where* it happened, so an off-centre hit
/// spins a crate and a centred hit does not. Without a contact point there is
/// no lever arm, and no box could ever tip.
fn support(b: &Body, n: [f32; 3]) -> [f32; 3] {
    let (c, s) = (b.cos, b.sin);
    let u = [c, 0.0, -s];
    let v = [s, 0.0, c];
    let du = n[0] * u[0] + n[2] * u[2];
    let dv = n[0] * v[0] + n[2] * v[2];
    let sx = if du >= 0.0 { 1.0 } else { -1.0 };
    let sz = if dv >= 0.0 { 1.0 } else { -1.0 };
    let sy = if n[1] >= 0.0 { 1.0 } else { -1.0 };
    [
        b.p[0] + sx * b.h(0) * u[0] + sz * b.h(2) * v[0],
        b.p[1] + sy * b.h(1),
        b.p[2] + sx * b.h(0) * u[2] + sz * b.h(2) * v[2],
    ]
}

/// How far a box reaches along a direction in the horizontal plane.
fn extent(b: &Body, ax: [f32; 2]) -> f32 {
    b.h(0) * (ax[0] * b.cos - ax[1] * b.sin).abs() + b.h(2) * (ax[0] * b.sin + ax[1] * b.cos).abs()
}

/// Which local face of a body a world-space normal strikes. The dent is per
/// face, so a box hit from above keeps its sides and a box hit side-on keeps
/// its top. Yaw is undone before choosing; a rotated crate must dent the face
/// that was actually struck, not the one that happened to face world x.
fn face_axis(n: [f32; 3], angle: f32) -> usize {
    let lx = n[0] * angle.cos() - n[2] * angle.sin();
    let lz = n[0] * angle.sin() + n[2] * angle.cos();
    if n[1].abs() >= lx.abs() && n[1].abs() >= lz.abs() {
        1
    } else if lx.abs() >= lz.abs() {
        0
    } else {
        2
    }
}

/// The deepest a face may dent, as a fraction of its half extent. Letting a
/// face turn inside out would be a hole, not a dent.
const DENT_MAX: f32 = 0.45;
/// How quickly the elastic part of a dent recovers, per second.
const DENT_HEAL: f32 = 2.6;

/// Dent the face that took the hit. `give` is in px of squash per px/s of
/// approach, so a 900 px/s fall onto a 1.0 surface loses 0.35 of the face —
/// visible without turning the box inside out. Part of it springs back and
/// part stays: `set` is the shallow bowl that is left behind.
fn dent(body: &mut Body, axis: usize, impact: f32) {
    if body.give <= 0.0 {
        return;
    }
    let add = (impact * body.give / 2600.0).min(DENT_MAX);
    body.dent[axis] = (body.dent[axis] + add).min(DENT_MAX);
    body.set[axis] = (body.set[axis] + add * 0.5).min(DENT_MAX * 0.5);
}

/// One contact between two bodies.
///
/// The separating axis is found by SAT over the four edge normals in the
/// horizontal plane plus the vertical axis. That is the whole difference
/// between an axis-aligned box and a box: four directions become eight, and a
/// tilted crate finally occupies the space it is drawn in.
fn resolve(a: &mut Body, b: &mut Body, ia: usize, ib: usize) -> Option<Thud> {
    if !a.moving() && !b.moving() {
        return None;
    }

    let axes = [
        [a.cos, -a.sin],
        [a.sin, a.cos],
        [b.cos, -b.sin],
        [b.sin, b.cos],
    ];

    let mut best = f32::MAX;
    let mut n = [0.0f32; 3];
    for ax in axes {
        let span = extent(a, ax) + extent(b, ax);
        // A degenerate axis (a flat game has no depth) cannot separate them.
        if span <= 0.0 {
            continue;
        }
        let d = (b.p[0] - a.p[0]) * ax[0] + (b.p[2] - a.p[2]) * ax[1];
        let ov = span - d.abs();
        if ov < -CONTACT_EPS {
            return None; // a real gap on this axis: no contact at all
        }
        if ov < best {
            best = ov;
            // The normal points from b toward a.
            let sign = if d >= 0.0 { -1.0 } else { 1.0 };
            n = [ax[0] * sign, 0.0, ax[1] * sign];
        }
    }

    let span_y = a.h(1) + b.h(1);
    if span_y > 0.0 {
        let d = b.p[1] - a.p[1];
        let ov = span_y - d.abs();
        if ov < -CONTACT_EPS {
            return None;
        }
        if ov < best {
            best = ov;
            n = [0.0, if d >= 0.0 { -1.0 } else { 1.0 }, 0.0];
        }
    }

    if best == f32::MAX {
        return None;
    }
    let penetration = best.max(0.0);

    let (wa, wb) = (a.inv_mass, b.inv_mass);
    let wsum = wa + wb;
    if wsum <= 0.0 {
        return None;
    }

    // Separate along the true normal, weighted by inverse mass.
    let corr = penetration * RELAX / wsum;
    for i in 0..3 {
        a.p[i] += n[i] * corr * wa;
        b.p[i] -= n[i] * corr * wb;
    }

    // Stop the approach, and give the lever arm its due.
    let vn = (a.v[0] - b.v[0]) * n[0] + (a.v[1] - b.v[1]) * n[1] + (a.v[2] - b.v[2]) * n[2];
    // A hit is any arrival too fast to be stopped quietly, in *any* direction.
    // It used to be vertical only: a crate shoved into a wall, a swinging bag
    // clipping a post and a door struck side-on all happened in silence. The
    // surface is the body that did not do the hitting — `n` points from b to a,
    // but for a sideways normal there is no "above" to read that from.
    let mut thud = None;
    if vn < 0.0 && -vn > THUD_MIN {
        let (at, who, material, on, soft) = if a.moving() {
            let axis = face_axis(n, b.angle);
            dent(b, axis, -vn);
            (a.p, ia, b.material, b.p, b.give)
        } else {
            let axis = face_axis(n, a.angle);
            dent(a, axis, -vn);
            (b.p, ib, a.material, a.p, a.give)
        };
        thud = Some(Thud {
            at,
            impact: -vn,
            material,
            on,
            normal: n,
            who,
            soft,
        });
    }
    if vn < 0.0 {
        // A soft surface eats most of the return. Without this a crate would
        // bounce off a cushion exactly as it bounced off stone, and the dent
        // would be a lie drawn on top of rigid physics.
        let give = a.give.max(b.give).min(1.0);
        let e = a.bounce.max(b.bounce) * (1.0 - 0.6 * give);
        let j = -(1.0 + e) * vn / wsum;
        for i in 0..3 {
            a.v[i] += j * n[i] * wa;
            b.v[i] -= j * n[i] * wb;
        }

        // Torque: the impulse acts at the contact point, not at the centre.
        // Only the horizontal part of the force turns a box about y.
        let hit = support(a, n);
        let rx = hit[0] - a.p[0];
        let rz = hit[2] - a.p[2];
        let torque = rz * (j * n[0]) - rx * (j * n[2]);
        if a.inertia > 0.0 {
            a.omega += torque / a.inertia;
        }
        if b.inertia > 0.0 {
            b.omega -= torque / b.inertia;
        }
    }

    // Standing is a fact about the vertical axis and about being on top.
    if n[1] > 0.5 {
        a.grounded = true;
    } else if n[1] < -0.5 {
        b.grounded = true;
    }
    thud
}

/// Move every body for `dt`: gravity, integration, then contact resolution.
///
/// Pure: same bodies in, same bodies out, no world, no window.
pub fn solve_world(bodies: &mut [Body], dt: f32) -> Vec<Thud> {
    if bodies.is_empty() {
        return Vec::new();
    }
    // A dent recovers once per *frame*, not once per sub-step: four copies of
    // the same exponential would heal a cushion four times as fast as a
    // collision solver running at a different rate.
    for body in bodies.iter_mut() {
        for i in 0..3 {
            if body.dent[i] > body.set[i] {
                body.dent[i] = body.set[i] + (body.dent[i] - body.set[i]) * (-DENT_HEAL * dt).exp();
            }
        }
    }
    let mut thuds = Vec::new();
    let steps = ((dt / MAX_STEP).ceil() as usize).clamp(1, 256);
    let h = dt / steps as f32;

    for _ in 0..steps {
        for body in bodies.iter_mut() {
            body.cos = body.angle.cos();
            body.sin = body.angle.sin();
            body.grounded = false;
            if !body.moving() {
                continue;
            }
            body.v[1] = (body.v[1] - body.gravity * h).clamp(-MAX_FALL, MAX_FALL);
            for i in 0..3 {
                body.p[i] += body.v[i] * h;
            }
            if body.inertia > 0.0 {
                // A little damping, or a box that lands on its corner keeps
                // spinning from the impact for the rest of the level.
                body.omega = (body.omega * 0.995).clamp(-14.0, 14.0);
                body.angle += body.omega * h;
                body.cos = body.angle.cos();
                body.sin = body.angle.sin();
            }
        }

        // Springs first: they change speed, and the contact passes below want
        // to see the speed they produced.
        for i in 0..bodies.len() {
            if let Some(t) = bodies[i].tie {
                if t.kind == TieKind::Spring && t.to < bodies.len() && t.to != i {
                    let (mut a, mut b) = (bodies[t.to], bodies[i]);
                    spring(&mut a, &mut b, t.len, h);
                    bodies[t.to] = a;
                    bodies[i] = b;
                }
            }
        }

        // Gauss-Seidel: fix each pair in turn, several times over. Later pairs
        // see the corrections of earlier ones, which is what lets a correction
        // travel down a stack.
        for _ in 0..ITERATIONS {
            for body in bodies.iter_mut() {
                if body.moving() {
                    tether(body, false);
                }
            }
            // A tie is a pair, so it is solved by index. Two bodies are copied
            // out, corrected, and put back: `Body` is `Copy`, and the borrow
            // checker is right to insist. Springs are not here: a spring is a
            // force and is integrated once with `h`, not once per pass.
            for i in 0..bodies.len() {
                if let Some(t) = bodies[i].tie {
                    if t.kind != TieKind::Spring && t.to < bodies.len() && t.to != i {
                        let (mut a, mut b) = (bodies[t.to], bodies[i]);
                        if t.kind == TieKind::Weld {
                            weld(&mut a, &mut b, t, false);
                        } else if t.kind == TieKind::Hinge {
                            hinge(&mut a, &mut b, t, false);
                        } else {
                            tie(&mut a, &mut b, t.len, t.kind == TieKind::Rod, false);
                        }
                        bodies[t.to] = a;
                        bodies[i] = b;
                    }
                }
            }
            for i in 0..bodies.len() {
                let (head, tail) = bodies.split_at_mut(i + 1);
                let a = &mut head[i];
                for (j, b) in tail.iter_mut().enumerate() {
                    if let Some(thud) = resolve(a, b, i, i + 1 + j) {
                        thuds.push(thud);
                    }
                }
            }
        }

        // Contacts can spin a leaf after the joint's turn. The stop is the
        // last word on the angle, or a door resting against its frame could
        // finish every frame a few degrees through the limit.
        for i in 0..bodies.len() {
            if let Some(t) = bodies[i].tie {
                if t.kind == TieKind::Hinge && t.to < bodies.len() && t.to != i {
                    let (mut a, mut b) = (bodies[t.to], bodies[i]);
                    hinge_stop(&mut a, &mut b, t, true);
                    bodies[t.to] = a;
                    bodies[i] = b;
                }
            }
        }

        // The rope's say on the speed, once: the part of the movement that was
        // stretching it is gone, the part along the arc is the swing.
        for body in bodies.iter_mut() {
            if body.moving() {
                tether(body, true);
            }
        }
        for i in 0..bodies.len() {
            if let Some(t) = bodies[i].tie {
                // A spring is a force and was integrated with `h`. A weld
                // keeps one say on the speed, like a rope's, but its say is
                // the whole relative pose rather than one axis.
                if t.kind != TieKind::Spring && t.to < bodies.len() && t.to != i {
                    let (mut a, mut b) = (bodies[t.to], bodies[i]);
                    if t.kind == TieKind::Weld {
                        weld(&mut a, &mut b, t, true);
                    } else if t.kind == TieKind::Hinge {
                        hinge(&mut a, &mut b, t, true);
                    } else {
                        tie(&mut a, &mut b, t.len, t.kind == TieKind::Rod, true);
                    }
                    bodies[t.to] = a;
                    bodies[i] = b;
                }
            }
        }

        // Friction, applied where something is standing. Without it a crate
        // pushed once glides across the level forever.
        for body in bodies.iter_mut() {
            if body.moving() && body.grounded && body.drag > 0.0 {
                let damp = (1.0 - body.drag * h).max(0.0);
                body.v[0] *= damp;
                body.v[2] *= damp;
            }
        }
    }
    thuds
}

/// Build the solver's view of the world, then write the answer back.
///
/// Everything with a body takes part: a floor is a body that cannot move, a
/// coin is not a body at all (you walk through it), and the player is a heavy
/// one so it can shove crates around.
pub fn integrate(
    time: Res<Time>,
    world: Res<WorldSize>,
    depth: Res<WorldDepth>,
    mut thuds: ResMut<Thuds>,
    mut q: Query<(
        Entity,
        &mut Transform,
        &mut BoxShape,
        Option<&mut BoxDepth>,
        Option<&mut Velocity>,
        Option<&mut DepthVelocity>,
        Option<&mut Standing>,
        Option<&Falling>,
        Option<&Extra>,
        Option<&Ground>,
        Option<&Player>,
        Option<&mut AngularVelocity>,
        Option<&Rope>,
        Option<&mut Tied>,
        Option<&mut Soft>,
    )>,
) {
    let frame = time.delta_secs().min(MAX_FRAME);

    let mut bodies: Vec<Body> = Vec::new();
    let mut order: Vec<Entity> = Vec::new();
    // Horizontal speed comes from `Velocity`, which the solver deliberately does
    // not know about, so it is read in a second pass.
    let mut speeds: Vec<(f32, f32)> = Vec::new();

    for (
        entity,
        t,
        shape,
        d,
        vel,
        zvel,
        _,
        falling,
        extra,
        ground,
        player,
        omega,
        rope,
        _,
        soft,
        ..,
    ) in q.iter_mut()
    {
        // What takes part is decided by whether something is *solid*, not by
        // whether it is edible: a coin has no body (you walk through it), a
        // crate has one and can also be eaten (you bump it, then it vanishes).
        if ground.is_none() && falling.is_none() && player.is_none() {
            continue;
        }
        let inv_mass = if ground.is_some() {
            0.0
        } else if falling.is_some() || player.is_some() {
            let default = if player.is_some() { 100.0 } else { 20.0 };
            let mass = extra
                .and_then(|e| e.0.get("mass").copied())
                .unwrap_or(default)
                .max(0.05);
            (1.0 / mass) as f32
        } else {
            // A box with no gravity and no player is scenery: solid, immovable.
            0.0
        };

        // What it is made of changes how it moves as well as how it sounds: a
        // crate on stone scrubs to a halt, the same crate on glass keeps going,
        // and a steel plate throws it back. Both numbers are defaults — a
        // script that says `bounce:` or `drag:` still wins.
        let material = material_of(extra);

        // A soft box collides with the box it is *drawn* as, not with the box
        // it was spawned as. Base dimensions live on `Soft`; the shape is
        // rewritten from them after the solve, so one dented number is shared
        // by physics and drawing.
        let size = soft.as_deref().map(|s| s.base).unwrap_or([
            shape.size.x,
            shape.size.y,
            d.as_deref().map(|x| x.0).unwrap_or(0.0),
        ]);
        let dent = soft.as_deref().map(|s| s.dent).unwrap_or([0.0; 3]);
        bodies.push(Body {
            p: [t.translation.x, t.translation.y, t.translation.z],
            half: [
                size[0] * 0.5 * (1.0 - dent[0]),
                size[1] * 0.5 * (1.0 - dent[1]),
                size[2] * 0.5 * (1.0 - dent[2]),
            ],
            v: [0.0, 0.0, zvel.as_ref().map(|z| z.0).unwrap_or(0.0)],
            inv_mass,
            gravity: falling.map(|f| f.gravity).unwrap_or(0.0),
            // A player is not made of anything: it lands, it does not bounce.
            bounce: extra
                .and_then(|e| e.0.get("bounce").copied())
                .map(|b| b as f32)
                .unwrap_or(if player.is_some() {
                    0.0
                } else {
                    material.restitution()
                }),
            // A rule writes the player's speed every frame; friction there
            // would be a losing argument. A crate nobody drives keeps it, and
            // keeps more of it on glass than on stone.
            drag: if player.is_some() {
                0.0
            } else {
                extra
                    .and_then(|e| e.0.get("drag").copied())
                    .map(|d| d as f32)
                    .unwrap_or(FRICTION * material.friction())
            },
            angle: yaw_of(t.rotation),
            cos: 1.0,
            sin: 0.0,
            omega: omega.as_ref().map(|w| w.0).unwrap_or(0.0),
            // A box turns about its centre: I = m(w² + d²)/12 for a rectangle.
            // Only things that are *meant* to turn carry the component, so
            // everything else keeps inertia 0 and stays axis-locked.
            inertia: if omega.is_some() && inv_mass > 0.0 {
                let m = 1.0 / inv_mass;
                let (w, dd) = (shape.size.x, d.as_deref().map(|x| x.0).unwrap_or(0.0));
                m * (w * w + dd * dd) / 12.0
            } else {
                0.0
            },
            grounded: false,
            material,
            // Where it is tied to, in world space, and how much rope there is.
            hook: rope.map(|r| r.pivot.to_array()),
            rope: rope.map(|r| r.len).unwrap_or(0.0),
            // A tie to another *body* needs an index, and the snapshot has not
            // got one yet: it is filled in after the whole world is gathered.
            tie: None,
            give: soft.as_deref().map(|s| s.give).unwrap_or(0.0),
            dent,
            set: soft.as_deref().map(|s| s.set).unwrap_or([0.0; 3]),
        });
        order.push(entity);
        speeds.push((
            vel.as_ref().map(|v| v.0.x).unwrap_or(0.0),
            vel.as_ref().map(|v| v.0.y).unwrap_or(0.0),
        ));
    }

    for (i, (x, y)) in speeds.iter().enumerate() {
        bodies[i].v[0] = *x;
        bodies[i].v[1] = *y;
    }

    // Ties last, because they are the only thing here that names another body:
    // a component holds an `Entity`, and an index is what the solver wants.
    // A weld also fixes its frame the first time it is seen: measuring it
    // again every frame would make the joint chase the error it is correcting.
    for (entity, _, _, _, _, _, _, _, _, _, _, _, _, mut tied, _) in q.iter_mut() {
        let Some(joint) = tied.as_mut() else {
            continue;
        };
        let Some(i) = order.iter().position(|e| *e == entity) else {
            continue;
        };
        let Some(p) = order
            .iter()
            .position(|e| *e == joint.to)
            .filter(|p| *p != i)
        else {
            continue;
        };
        if joint.bearing.is_nan() {
            let (a, b) = (&bodies[p], &bodies[i]);
            joint.bearing = (b.p[2] - a.p[2]).atan2(b.p[0] - a.p[0]) - a.angle;
            joint.rel = b.angle - a.angle;
        }
        bodies[i].tie = Some(Tie {
            to: p,
            len: joint.len,
            kind: joint.kind,
            bearing: joint.bearing,
            rel: joint.rel,
            limit: joint.limit,
        });
    }

    // The solver is pure; what it heard on the way is handed to the audio
    // system rather than played from inside the physics.
    thuds.0.extend(solve_world(&mut bodies, frame));

    let mut i = 0;
    for (
        entity,
        mut t,
        mut shape,
        mut d,
        mut vel,
        mut zvel,
        standing,
        _,
        _,
        _,
        _,
        mut omega,
        _,
        _,
        mut soft,
    ) in q.iter_mut()
    {
        if i >= bodies.len() || order[i] != entity {
            continue;
        }
        let b = &bodies[i];
        i += 1;

        // A dent changes what the box collides with, so it has to change what
        // is drawn too. Both come from the same base dimensions; writing only
        // the component and leaving the shape would be a visible hole.
        if let Some(s) = soft.as_mut() {
            s.give = b.give;
            s.dent = b.dent;
            s.set = b.set;
            shape.size.x = s.base[0] * (1.0 - s.dent[0]);
            shape.size.y = s.base[1] * (1.0 - s.dent[1]);
            if let Some(d) = d.as_mut() {
                d.0 = s.base[2] * (1.0 - s.dent[2]);
            }
            // The mesh/sprite was built at spawn size and is not rebuilt from
            // `BoxShape` every frame; scaling the transform is how the dent
            // becomes visible without touching the renderer.
            t.scale = Vec3::new(1.0 - s.dent[0], 1.0 - s.dent[1], 1.0 - s.dent[2]);
        }

        let mut p = b.p;
        let mut v = b.v;

        // The world's edge, after the contacts, so a rule cannot walk a thing
        // through the boundary with a speed the solver never saw.
        let limit = (world.0.x * 0.5 - shape.size.x * 0.5).max(0.0);
        if p[0] != p[0].clamp(-limit, limit) {
            p[0] = p[0].clamp(-limit, limit);
            v[0] = 0.0;
        }
        if depth.0 > 0.0 {
            let half_d = d.map(|x| x.0 * 0.5).unwrap_or(0.0);
            let limit = (depth.0 * 0.5 - half_d).max(0.0);
            if p[2] != p[2].clamp(-limit, limit) {
                p[2] = p[2].clamp(-limit, limit);
                v[2] = 0.0;
            }
        }

        t.translation = Vec3::new(p[0], p[1], p[2]);
        // A turning box is drawn where the solver says it is. Two systems
        // writing one rotation is a bug that only shows up on a slow frame.
        if b.inertia > 0.0 {
            t.rotation = Quat::from_rotation_y(b.angle);
        }
        if let Some(w) = omega.as_mut() {
            w.0 = b.omega;
        }
        if let Some(vel) = vel.as_mut() {
            vel.0.x = v[0];
            vel.0.y = v[1];
        }
        if let Some(z) = zvel.as_mut() {
            z.0 = v[2];
        }
        // Only the player carries `Standing`; a crate's grounded flag lives in
        // the solver, where friction reads it.
        if let Some(mut st) = standing {
            st.0 = b.grounded;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn floor() -> Body {
        Body {
            half: [480.0, 16.0, 0.0],
            ..Default::default()
        }
    }

    fn cube_at(x: f32, y: f32, mass: f32) -> Body {
        let mut b = box_at(x, y, mass);
        b.half = [8.0, 8.0, 8.0];
        b
    }

    fn box_at(x: f32, y: f32, mass: f32) -> Body {
        Body {
            p: [x, y, 0.0],
            half: [8.0, 8.0, 0.0],
            inv_mass: if mass > 0.0 { 1.0 / mass } else { 0.0 },
            gravity: 900.0,
            ..Default::default()
        }
    }

    /// A crate on a rope: gravity, a hook 120 px above where it starts, and
    /// nothing else in the world.
    fn hung(mass: f32, sideways: f32) -> Body {
        let mut b = box_at(sideways, 0.0, mass);
        b.hook = Some([0.0, 120.0, 0.0]);
        b.rope = 120.0;
        b
    }

    #[test]
    fn a_hung_box_swings_back_to_where_it_was_hung() {
        // Started 80 px to the side, so the rope is over-taut: it has to be
        // pulled in, then swing down through the bottom and back out again.
        // That is the whole difference between a rope and a rod, and it is why
        // the test watches the arc rather than one frame in it — a pendulum is
        // somewhere different every second.
        let mut w = vec![hung(20.0, 80.0)];
        let (mut lowest, mut furthest) = (f32::MAX, 0.0f32);
        let (mut back_out, mut max_stretch) = (f32::MIN, 0.0f32);

        for _ in 0..120 {
            solve_world(&mut w, 1.0 / 60.0);
            let b = w[0];
            let d = (b.p[0] * b.p[0] + (b.p[1] - 120.0) * (b.p[1] - 120.0)).sqrt();
            // The rope either holds or is slack; it never stretches.
            max_stretch = max_stretch.max(d - 120.0);
            lowest = lowest.min(b.p[1]);
            // The far side of the arc is negative x; coming back is a positive
            // x after having been out there.
            furthest = furthest.max(-b.p[0]);
            if furthest > 5.0 {
                back_out = back_out.max(b.p[0]);
            }
        }

        assert!(max_stretch < 0.5, "the rope stretched by {max_stretch} px");
        // The bottom of this arc is the start's own height, 120 px under the
        // hook: reaching it at all means it swung rather than slid.
        assert!(lowest < 2.0, "it never reached the bottom: {lowest}");
        assert!(
            furthest > 30.0,
            "it did not swing out the other side: {furthest}"
        );
        // And it comes back, but not all the way: the rope's own correction
        // eats a little of the swing every pass, so a hung box settles instead
        // of ringing for the rest of the level.
        assert!(back_out > 10.0, "it never came back: {back_out}");
        assert!(
            back_out < 70.0,
            "the swing did not decay at all: {back_out}"
        );
    }

    #[test]
    fn a_rope_pulls_but_never_pushes() {
        // Slack: the hook is 120 px up and the body is only 6 px below it, so
        // there is nothing for a *rope* to do. A rod would shove it away; a rope
        // lets it fall.
        let mut b = box_at(0.0, 114.0, 20.0);
        b.hook = Some([0.0, 120.0, 0.0]);
        b.rope = 120.0;
        let mut w = vec![b];
        for _ in 0..30 {
            solve_world(&mut w, 1.0 / 60.0);
        }
        assert!(
            w[0].p[1] < 60.0,
            "a slack rope held the box up: {:?}",
            w[0].p
        );
    }

    #[test]
    fn a_chain_holds_its_length_and_swings() {
        // An anchor that cannot move, and two links below it. A chain is a row
        // of `tie`s, each holding the one above at arm's length.
        let mut anchor = box_at(0.0, 200.0, 0.0);
        anchor.gravity = 0.0;
        let mut one = box_at(0.0, 160.0, 2.0);
        one.tie = Some(Tie {
            to: 0,
            len: 40.0,
            kind: TieKind::Rope,
            bearing: 0.0,
            rel: 0.0,
            limit: std::f32::consts::FRAC_PI_2,
        });
        let mut two = box_at(30.0, 120.0, 2.0);
        two.tie = Some(Tie {
            to: 1,
            len: 40.0,
            kind: TieKind::Rope,
            bearing: 0.0,
            rel: 0.0,
            limit: std::f32::consts::FRAC_PI_2,
        });

        let mut w = vec![anchor, one, two];
        let (mut stretch, mut came_back) = (0.0f32, f32::MIN);
        for _ in 0..120 {
            solve_world(&mut w, 1.0 / 60.0);
            let d1 = ((w[1].p[0] - w[0].p[0]).powi(2) + (w[1].p[1] - w[0].p[1]).powi(2)).sqrt();
            let d2 = ((w[2].p[0] - w[1].p[0]).powi(2) + (w[2].p[1] - w[1].p[1]).powi(2)).sqrt();
            stretch = stretch.max(d1 - 40.0).max(d2 - 40.0);
            came_back = came_back.max(w[2].p[0]);
        }
        assert!(stretch < 1.0, "a link stretched by {stretch} px");
        // It hangs below the anchor, and both links are still on the chain.
        assert!(w[1].p[1] < 170.0 && w[2].p[1] < 140.0, "{:?}", w[2].p);
        // And the second link swung: it was pulled in to its rope, and the free
        // end travels further than the one tied to the anchor.
        assert!(
            came_back > -40.0,
            "the free end did not swing: {}",
            came_back
        );
    }

    #[test]
    fn a_chain_does_not_snap_taut_like_a_stick() {
        // Two links, one dropped from directly above the other: a rope lets the
        // far end fall until it has no choice, so the gap shrinks first and the
        // pull comes after. A rigid rod would have held it at 55 px from frame
        // one and dragged the top link down with it.
        let mut top = box_at(0.0, 200.0, 2.0);
        top.gravity = 0.0;
        let mut bottom = box_at(0.0, 150.0, 2.0);
        bottom.tie = Some(Tie {
            to: 0,
            len: 55.0,
            kind: TieKind::Rope,
            bearing: 0.0,
            rel: 0.0,
            limit: std::f32::consts::FRAC_PI_2,
        });
        let mut w = vec![top, bottom];
        solve_world(&mut w, 1.0 / 60.0);
        let gap = (w[1].p[1] - w[0].p[1]).abs();
        // Slack: 50 px of gap on a 55 px rope is *let go*, not pushed out to 55.
        assert!(gap > 50.0, "the link did not fall at all: gap {gap}");
        assert!(gap < 55.0, "a slack rope pushed the link away: gap {gap}");
    }

    #[test]
    fn a_rod_pushes_where_a_rope_lets_go() {
        // Two bodies 30 px apart with 40 px of join, floating. A rope has
        // nothing to say — they are too close for it. A rod has plenty: it
        // pushes them apart to 40 and leaves them there.
        let pair = |kind: TieKind| {
            let mut a = box_at(0.0, 0.0, 0.0);
            a.gravity = 0.0;
            let mut b = box_at(30.0, 0.0, 2.0);
            b.gravity = 0.0;
            b.tie = Some(Tie {
                to: 0,
                len: 40.0,
                kind,
                bearing: 0.0,
                rel: 0.0,
                limit: std::f32::consts::FRAC_PI_2,
            });
            vec![a, b]
        };
        let mut rope = pair(TieKind::Rope);
        let mut rod = pair(TieKind::Rod);
        for _ in 0..30 {
            solve_world(&mut rope, 1.0 / 60.0);
            solve_world(&mut rod, 1.0 / 60.0);
        }
        let gap = |w: &[Body]| (w[1].p[0] - w[0].p[0]).abs();
        assert!(
            (gap(&rope) - 30.0).abs() < 1.0,
            "a rope pushed: {}",
            gap(&rope)
        );
        assert!(
            (gap(&rod) - 40.0).abs() < 1.0,
            "a rod did not push: {}",
            gap(&rod)
        );
    }

    #[test]
    fn a_spring_stretches_where_a_rope_would_not() {
        // The same pair twice: a weight under an anchor, 60 px apart, with 60 px
        // of join. One is a rope, one is a spring. The rope holds; the spring
        // sags, swings, and comes back.
        let pair = |kind: TieKind| {
            let mut anchor = box_at(0.0, 200.0, 0.0);
            anchor.gravity = 0.0;
            let mut weight = box_at(0.0, 140.0, 4.0);
            weight.tie = Some(Tie {
                to: 0,
                len: 60.0,
                kind,
                bearing: 0.0,
                rel: 0.0,
                limit: std::f32::consts::FRAC_PI_2,
            });
            vec![anchor, weight]
        };

        let mut rope = pair(TieKind::Rope);
        let mut spring = pair(TieKind::Spring);
        let (mut rope_stretch, mut most, mut least) = (0.0f32, 0.0f32, f32::MAX);
        for _ in 0..180 {
            solve_world(&mut rope, 1.0 / 60.0);
            solve_world(&mut spring, 1.0 / 60.0);
            let d_rope = ((rope[1].p[1] - rope[0].p[1]).powi(2) + rope[1].p[0].powi(2)).sqrt();
            let d_spring =
                ((spring[1].p[1] - spring[0].p[1]).powi(2) + spring[1].p[0].powi(2)).sqrt();
            rope_stretch = rope_stretch.max(d_rope - 60.0);
            most = most.max(d_spring - 60.0);
            least = least.min(d_spring - 60.0);
        }
        assert!(rope_stretch < 0.5, "a rope stretched by {rope_stretch} px");
        assert!(
            most > 10.0,
            "a spring did not sag: {most} px over its length"
        );
        // It bobs: the stretch has to go back down again, or it is just a long
        // rope with a bad attitude.
        assert!(
            most - least > 2.0,
            "a spring did not oscillate: {least}..{most}"
        );
        // And it settles rather than ringing for the rest of the level.
        assert!(
            spring[1].v[1].abs() < 30.0,
            "a spring never settled: v = {:?}",
            spring[1].v
        );
    }

    #[test]
    fn a_hung_box_still_stops_on_the_floor() {
        // A rope is not a force field: a box hung low enough to reach the floor
        // lands on it, and the rope simply goes slack.
        let mut b = hung(20.0, 0.0);
        b.p = [0.0, 60.0, 0.0];
        let mut w = vec![floor(), b];
        solve_world(&mut w, 0.6);
        assert!((w[1].p[1] - 24.0).abs() < 0.5, "{:?}", w[1].p);
        assert!(w[1].grounded);
    }

    #[test]
    fn a_falling_box_stops_on_the_floor() {
        let mut w = vec![floor(), box_at(0.0, 100.0, 20.0)];
        solve_world(&mut w, 0.5);
        // Floor top is 16; half height is 8, so the centre rests at 24.
        assert!((w[1].p[1] - 24.0).abs() < 0.3, "{:?}", w[1].p);
        assert!(w[1].v[1].abs() < 1.0, "still falling: {:?}", w[1].v);
        assert!(w[1].grounded);
    }

    #[test]
    fn a_fast_box_does_not_tunnel_through_a_thin_floor() {
        let mut w = vec![floor(), box_at(0.0, 60.0, 20.0)];
        w[1].v[1] = -3000.0;
        w[1].gravity = 0.0;
        solve_world(&mut w, 1.0 / 60.0);
        assert!(w[1].p[1] > 20.0, "tunnelled to {:?}", w[1].p);
    }

    #[test]
    fn a_wall_stops_sideways_movement_without_lifting() {
        let wall = Body {
            p: [50.0, 0.0, 0.0],
            half: [4.0, 200.0, 0.0],
            ..Default::default()
        };
        let mut b = box_at(0.0, 0.0, 20.0);
        b.gravity = 0.0;
        b.v[0] = 200.0;
        let mut w = vec![wall, b];
        solve_world(&mut w, 0.5);
        // The wall's left face is at 46, so the box's right edge stops there.
        assert!((w[1].p[0] - 38.0).abs() < 1.0, "{:?}", w[1].p);
        assert_eq!(w[1].p[1], 0.0, "a wall must not push the box up");
    }

    #[test]
    fn a_floor_does_not_stop_you_walking_along_it() {
        let mut b = box_at(0.0, 24.0, 20.0);
        b.gravity = 0.0;
        b.v[0] = 120.0;
        let mut w = vec![floor(), b];
        solve_world(&mut w, 0.5);
        assert!(w[1].p[0] > 40.0, "walking was blocked: {:?}", w[1].p);
        assert!((w[1].p[1] - 24.0).abs() < 0.3, "{:?}", w[1].p);
    }

    #[test]
    fn a_crate_on_stone_stops_sooner_than_on_glass() {
        // The same shove, the same mass, different ground. This is the one
        // thing the material table has to get right for physics: friction is a
        // level-design tool, not a texture.
        let travel = |material: Material| {
            // A very wide floor, so the crate scrubs to a stop on it rather
            // than sliding off the end — this test is about friction, not edges.
            let mut wide = floor();
            wide.half[0] = 4_000.0;
            // The box starts resting on it: centre at 24 for a 16 px slab and
            // an 8 px half-height (y is up in the solver). Gravity off, so only
            // drag slows it.
            let mut b = cube_at(0.0, 24.0, 20.0);
            b.gravity = 0.0;
            b.drag = FRICTION * material.friction();
            b.v[0] = 400.0;
            let mut w = vec![wide, b];
            for _ in 0..120 {
                solve_world(&mut w, 1.0 / 60.0);
            }
            w[1].p[0]
        };
        let stone = travel(Material::Stone);
        let wood = travel(Material::Wood);
        let glass = travel(Material::Glass);
        assert!(stone < wood, "stone {stone} vs wood {wood}");
        assert!(wood < glass, "wood {wood} vs glass {glass}");
        // And not by a rounding error: glass lets a crate run most of the level.
        assert!(glass > wood * 1.5, "glass {glass} vs wood {wood}");
    }

    #[test]
    fn a_metal_plate_throws_a_crate_back_higher_than_a_wooden_one() {
        let drop = |bounce: f32| {
            let mut b = cube_at(0.0, 200.0, 20.0);
            b.bounce = bounce;
            let mut w = vec![floor(), b];
            // How high it gets *after* the first contact. y is up in the solver,
            // so the highest point is the largest y.
            let mut touched = false;
            let mut peak = f32::MIN;
            for _ in 0..120 {
                let thuds = solve_world(&mut w, 1.0 / 60.0);
                if !thuds.is_empty() {
                    touched = true;
                }
                if touched {
                    peak = peak.max(w[1].p[1]);
                }
            }
            peak
        };
        let wood = drop(Material::Wood.restitution());
        let metal = drop(Material::Metal.restitution());
        assert!(metal > wood, "metal bounced {metal}, wood {wood}");
        // Stone barely moves: it is the ground, not a trampoline.
        assert!(drop(Material::Stone.restitution()) < wood);
    }

    #[test]
    fn a_material_comes_from_the_fields_a_script_wrote() {
        let extra = |pairs: &[(&str, f64)]| {
            Some(Extra(
                pairs.iter().map(|(k, v)| (k.to_string(), *v)).collect(),
            ))
        };
        assert_eq!(material_of(None), Material::Wood);
        assert_eq!(
            material_of(extra(&[("stone", 1.0)]).as_ref()),
            Material::Stone
        );
        assert_eq!(
            material_of(extra(&[("glass", 1.0)]).as_ref()),
            Material::Glass
        );
        assert_eq!(
            material_of(extra(&[("metal", 1.0)]).as_ref()),
            Material::Metal
        );
        // `stone: false` is not stone.
        assert_eq!(
            material_of(extra(&[("stone", 0.0)]).as_ref()),
            Material::Wood
        );
    }

    #[test]
    fn bounce_returns_part_of_the_speed() {
        let mut b = box_at(0.0, 60.0, 20.0);
        b.gravity = 0.0;
        b.bounce = 0.5;
        b.v[1] = -600.0;
        let mut w = vec![floor(), b];
        solve_world(&mut w, 0.1);
        assert!(w[1].v[1] > 100.0, "did not bounce: {:?}", w[1].v);
    }

    #[test]
    fn a_box_rests_on_another_box() {
        // Two crates dropped one above the other: the top one must end up on
        // the bottom one, not inside it or through the floor.
        let mut w = vec![floor(), box_at(0.0, 60.0, 20.0), box_at(0.0, 20.0, 20.0)];
        solve_world(&mut w, 1.0);
        let lower = w[1].p[1].min(w[2].p[1]);
        let upper = w[1].p[1].max(w[2].p[1]);
        assert!((lower - 24.0).abs() < 1.0, "bottom crate at {lower}");
        assert!((upper - 40.0).abs() < 1.5, "top crate at {upper}");
    }

    #[test]
    fn a_heavy_body_pushes_a_light_one() {
        let mut heavy = box_at(0.0, 24.0, 100.0);
        heavy.gravity = 0.0;
        heavy.v[0] = 200.0;
        let mut light = box_at(60.0, 24.0, 10.0);
        light.gravity = 0.0;
        let mut w = vec![floor(), heavy, light];
        solve_world(&mut w, 0.5);
        assert!(w[2].p[0] > 60.0, "the crate never moved: {:?}", w[2].p);
        assert!(
            w[1].p[0] < w[2].p[0],
            "the pusher went through: {:?} vs {:?}",
            w[1].p,
            w[2].p
        );
    }

    #[test]
    fn a_stack_does_not_vibrate_itself_apart() {
        let mut w = vec![
            floor(),
            box_at(0.0, 30.0, 20.0),
            box_at(0.0, 50.0, 20.0),
            box_at(0.0, 70.0, 20.0),
        ];
        for _ in 0..120 {
            solve_world(&mut w, 1.0 / 60.0);
        }
        for (i, b) in w.iter().enumerate().skip(1) {
            assert!(b.v[1].abs() < 12.0, "body {i} is still buzzing: {:?}", b.v);
        }
        assert!(w[1].p[1] > 20.0 && w[3].p[1] > w[1].p[1]);
    }

    #[test]
    fn a_tilted_box_reaches_further_than_an_upright_one() {
        let mut b = cube_at(0.0, 0.0, 20.0);
        let upright = extent(&b, [1.0, 0.0]);
        b.turn_to(std::f32::consts::FRAC_PI_4);
        let tilted = extent(&b, [1.0, 0.0]);
        assert!((upright - 8.0).abs() < 0.01, "{upright}");
        // A 16 px square turned 45 degrees reaches 8*sqrt(2) along x.
        assert!(
            (tilted - 8.0 * 2.0f32.sqrt()).abs() < 0.01,
            "the corner is not where it is drawn: {tilted}"
        );
    }

    #[test]
    fn a_tilted_box_lands_without_exploding() {
        let mut b = cube_at(0.0, 80.0, 20.0);
        b.turn_to(0.6);
        b.inertia = 20.0 * (16.0 * 16.0 + 16.0 * 16.0) / 12.0;
        let mut w = vec![floor(), b];
        for _ in 0..240 {
            solve_world(&mut w, 1.0 / 60.0);
        }
        assert!(w[1].p[1].is_finite(), "{:?}", w[1].p);
        assert!(w[1].p[1] > 0.0, "fell through: {:?}", w[1].p);
        assert!(w[1].omega.abs() < 20.0, "spin ran away: {}", w[1].omega);
    }

    #[test]
    fn an_off_centre_hit_spins_a_box() {
        // A long plank meeting a post near one end: the contact is far from the
        // centre of mass, so the impulse has a lever arm and the plank turns.
        let post = Body {
            p: [80.0, 0.0, 0.0],
            half: [6.0, 6.0, 6.0],
            ..Default::default()
        };
        let plank = Body {
            p: [0.0, 0.0, 0.0],
            half: [60.0, 8.0, 8.0],
            v: [200.0, 0.0, 0.0],
            inv_mass: 1.0 / 20.0,
            gravity: 0.0,
            // I = m(w² + d²)/12 for a 120x16 plank of 20 kg, so the lever arm
            // has something to turn against.
            inertia: 20.0 * (120.0f32 * 120.0 + 16.0 * 16.0) / 12.0,
            ..Default::default()
        };
        let mut w = vec![plank, post];
        solve_world(&mut w, 0.5);
        assert!(
            w[0].omega.abs() > 0.02,
            "an off-centre hit did not turn it: {}",
            w[0].omega
        );
    }

    #[test]
    fn a_fall_that_stops_is_a_thud_and_a_rest_is_not() {
        let mut w = vec![floor(), cube_at(0.0, 100.0, 20.0)];
        // One step of a real fall: it is in the air, so nothing lands yet.
        let air = solve_world(&mut w, 1.0 / 60.0);
        assert!(
            air.is_empty(),
            "a falling box thudded before it landed: {air:?}"
        );

        // Drop it the rest of the way and step until it is on the floor.
        let mut landed = Vec::new();
        for _ in 0..120 {
            landed.extend(solve_world(&mut w, 1.0 / 60.0));
        }
        assert!(
            !landed.is_empty(),
            "a box fell 20 px onto a floor in silence"
        );
        // The thud is as loud as the fall: ~sqrt(2·900·20) px/s.
        assert!(
            landed[0].impact > 120.0 && landed[0].impact < 400.0,
            "impact = {}",
            landed[0].impact
        );
        assert!((landed[0].at[1] - w[1].p[1]).abs() < 40.0);

        // And then it rests: gravity alone must stay under the threshold,
        // or a settled level would hum.
        for _ in 0..60 {
            let quiet = solve_world(&mut w, 1.0 / 60.0);
            assert!(quiet.is_empty(), "a resting box kept thudding: {quiet:?}");
        }
    }

    #[test]
    fn a_thud_remembers_what_it_landed_on() {
        // A steel box landing on stone: the *surface* is what is heard, not the
        // thing that fell.
        let mut stone = floor();
        stone.material = Material::Stone;
        let mut b = cube_at(0.0, 100.0, 20.0);
        b.material = Material::Metal;
        let mut w = vec![stone, b];
        let mut heard = Vec::new();
        for _ in 0..120 {
            heard.extend(solve_world(&mut w, 1.0 / 60.0));
        }
        assert!(!heard.is_empty(), "a landing in silence");
        assert_eq!(heard[0].material, Material::Stone);

        // And the other way round: a wooden crate on a metal plate reports the
        // plate.
        let mut plate = floor();
        plate.material = Material::Metal;
        let mut b = cube_at(0.0, 100.0, 20.0);
        b.material = Material::Wood;
        let mut w = vec![plate, b];
        let mut heard = Vec::new();
        for _ in 0..120 {
            heard.extend(solve_world(&mut w, 1.0 / 60.0));
        }
        assert_eq!(heard[0].material, Material::Metal);
    }

    #[test]
    fn a_soft_floor_dents_then_keeps_a_shallow_set() {
        let mut soft = floor();
        soft.give = 1.0;
        let mut w = vec![soft, cube_at(0.0, 100.0, 20.0)];
        let mut peak: f32 = 0.0;
        let mut heard = Vec::new();
        for _ in 0..150 {
            heard.extend(solve_world(&mut w, 1.0 / 60.0));
            peak = peak.max(w[0].dent[1]);
        }
        assert!(peak > 0.05, "the floor took no dent: {peak}");
        assert!(w[0].set[1] > 0.0, "a soft floor forgot being hit");
        assert!(
            w[0].dent[1] < peak - 0.01 && w[0].dent[1] >= w[0].set[1] - 1e-4,
            "the elastic part did not recover: peak {peak}, now {}, set {}",
            w[0].dent[1],
            w[0].set[1]
        );
        assert!(heard.iter().any(|t| t.soft > 0.0), "the dent was silent");
        assert_eq!(w[0].dent[0], 0.0, "a landing dented a side face");
    }

    #[test]
    fn a_rigid_floor_does_not_dent() {
        let mut w = vec![floor(), cube_at(0.0, 100.0, 20.0)];
        let heard: Vec<_> = (0..120)
            .flat_map(|_| solve_world(&mut w, 1.0 / 60.0))
            .collect();
        assert!(!heard.is_empty(), "the crate landed in silence");
        assert_eq!(w[0].dent, [0.0; 3]);
        assert!(heard.iter().all(|t| t.soft == 0.0));
    }

    #[test]
    fn a_sideways_hit_dents_the_side_not_the_top() {
        let wall = Body {
            p: [40.0, 0.0, 0.0],
            half: [10.0, 40.0, 40.0],
            give: 1.0,
            ..Default::default()
        };
        let mut w = vec![wall, cube_at(0.0, 0.0, 20.0)];
        w[1].gravity = 0.0;
        w[1].v = [900.0, 0.0, 0.0];
        let heard: Vec<_> = (0..30)
            .flat_map(|_| solve_world(&mut w, 1.0 / 60.0))
            .collect();
        assert!(
            w[0].dent[0] > 0.02,
            "the wall's side did not give: {:?}",
            w[0].dent
        );
        assert_eq!(w[0].dent[1], 0.0, "a sideways hit dented the top");
        assert!(heard.iter().any(|t| t.is_knock() && t.soft > 0.0));
    }

    #[test]
    fn a_box_shoved_into_a_wall_knocks_once() {
        let wall = Body {
            p: [40.0, 0.0, 0.0],
            half: [10.0, 40.0, 40.0],
            material: Material::Stone,
            ..Default::default()
        };
        let mut w = vec![wall, cube_at(0.0, 0.0, 20.0)];
        w[1].v = [900.0, 0.0, 0.0];
        let mut heard = Vec::new();
        for _ in 0..30 {
            heard.extend(solve_world(&mut w, 1.0 / 60.0));
        }
        let knocks: Vec<_> = heard.iter().filter(|t| t.is_knock()).collect();
        assert_eq!(knocks.len(), 1, "one arrival is one knock: {heard:?}");
        assert_eq!(knocks[0].material, Material::Stone);
        assert!(
            knocks[0].impact > 800.0,
            "a knock is as hard as the arrival: {}",
            knocks[0].impact
        );
    }

    #[test]
    fn a_box_sliding_along_a_wall_is_silent() {
        // Touching the wall's face, moving *along* it: no approach speed into
        // the surface, so there is nothing to hear. This is the sentence the
        // old test got wrong in the other direction — a contact is not a hit.
        let wall = Body {
            p: [40.0, 0.0, 0.0],
            half: [10.0, 40.0, 40.0],
            ..Default::default()
        };
        let mut crate_ = cube_at(22.0, 0.0, 20.0);
        crate_.v = [0.0, 0.0, 600.0];
        let mut w = vec![wall, crate_];
        let mut heard = Vec::new();
        for _ in 0..30 {
            heard.extend(solve_world(&mut w, 1.0 / 60.0));
        }
        assert!(
            heard.is_empty(),
            "a box scraping along a wall made noises: {heard:?}"
        );
    }

    /// Two boxes 60 px apart, both free to turn, with the second one struck
    /// sideways. No gravity, so only the joint and the impact decide what
    /// happens to their relative pose.
    fn joined_pair(kind: TieKind) -> Vec<Body> {
        let mut a = box_at(0.0, 0.0, 4.0);
        a.gravity = 0.0;
        a.half = [8.0, 8.0, 8.0];
        a.inertia = 40.0;
        let mut b = box_at(60.0, 0.0, 4.0);
        b.gravity = 0.0;
        b.half = [8.0, 8.0, 8.0];
        b.inertia = 40.0;
        b.v[2] = 400.0;
        b.tie = Some(Tie {
            to: 0,
            len: 60.0,
            kind,
            bearing: 0.0,
            rel: 0.0,
            limit: std::f32::consts::FRAC_PI_2,
        });
        vec![a, b]
    }

    #[test]
    fn a_weld_keeps_the_whole_relative_pose() {
        let mut w = joined_pair(TieKind::Weld);
        for _ in 0..120 {
            solve_world(&mut w, 1.0 / 60.0);
        }
        let (a, b) = (&w[0], &w[1]);
        let dist = ((b.p[0] - a.p[0]).powi(2) + (b.p[2] - a.p[2]).powi(2)).sqrt();
        let bearing = (b.p[2] - a.p[2]).atan2(b.p[0] - a.p[0]) - a.angle;
        let rel = b.angle - a.angle;
        assert!(
            (dist - 60.0).abs() < 1.0,
            "the weld stretched: {dist:.2} px"
        );
        assert!(
            wrap(bearing).abs() < 0.03,
            "the pair folded about each other: {:.3} rad",
            wrap(bearing)
        );
        assert!(
            wrap(rel).abs() < 0.01,
            "the pair ended up facing different ways: {:.3} rad",
            wrap(rel)
        );
        // A rigid pair shares one spin; a rod would leave the two turning
        // independently even while it held their distance.
        assert!(
            (a.omega - b.omega).abs() < 0.01,
            "the two halves spin apart: {} vs {}",
            a.omega,
            b.omega
        );
    }

    #[test]
    fn a_hinge_turns_up_to_its_stop_and_no_further() {
        let mut w = joined_pair(TieKind::Hinge);
        w[0].inv_mass = 0.0;
        w[0].inertia = 0.0;
        w[1].omega = 4.0;
        w[1].v = [0.0, 0.0, 0.0];
        if let Some(t) = w[1].tie.as_mut() {
            t.limit = 30.0_f32.to_radians();
        }
        for _ in 0..120 {
            solve_world(&mut w, 1.0 / 60.0);
            let turn = wrap(w[1].angle - w[0].angle);
            assert!(
                turn <= 30.0_f32.to_radians() + 0.002,
                "passed the stop: {turn}, angles {} {}, spins {} {}",
                w[0].angle,
                w[1].angle,
                w[0].omega,
                w[1].omega
            );
        }
        let turn = wrap(w[1].angle - w[0].angle);
        let dist = (w[1].p[0] - w[0].p[0]).hypot(w[1].p[2] - w[0].p[2]);
        assert!(
            (turn - 30.0_f32.to_radians()).abs() < 0.002,
            "never reached the stop: {turn}"
        );
        assert!(
            (dist - 60.0).abs() < 0.5,
            "the door left its radius: {dist}"
        );
        assert!(
            w[1].omega.abs() < 0.01,
            "kept pushing through the stop: {}",
            w[1].omega
        );
        // The other way is a stop too, not a one-way latch.
        w[1].omega = -4.0;
        for _ in 0..120 {
            solve_world(&mut w, 1.0 / 60.0);
            assert!(wrap(w[1].angle - w[0].angle) >= -30.0_f32.to_radians() - 0.002);
        }
        assert!((wrap(w[1].angle - w[0].angle) + 30.0_f32.to_radians()).abs() < 0.002);
    }

    #[test]
    fn a_rod_folds_where_a_weld_does_not() {
        let mut w = joined_pair(TieKind::Rod);
        // A short window: over two seconds the free pair can swing all the
        // way round and land anywhere, including almost back where it began.
        for _ in 0..20 {
            solve_world(&mut w, 1.0 / 60.0);
        }
        let (a, b) = (&w[0], &w[1]);
        let heading = (b.p[2] - a.p[2]).atan2(b.p[0] - a.p[0]);
        assert!(
            heading.abs() > 0.5,
            "a rod should let the pair swing round: {:.3} rad",
            heading
        );
    }

    #[test]
    fn a_ray_is_stopped_by_a_wall_between_two_points() {
        let wall = Aabb::new(Vec3::new(0.0, 0.0, 0.0), Vec3::new(10.0, 50.0, 50.0));
        assert!(wall.blocks([-100.0, 0.0, 0.0], [100.0, 0.0, 0.0]));
        assert!(!wall.blocks([-100.0, 60.0, 0.0], [100.0, 60.0, 0.0]));
        // A wall beside the line is not between the points.
        assert!(!wall.blocks([-100.0, 0.0, 80.0], [100.0, 0.0, 80.0]));
    }

    #[test]
    fn a_crossing_reports_how_much_of_the_path_was_solid() {
        // 20 px thick, 200 px path: a tenth of it is inside the box.
        let wall = Aabb::new(Vec3::ZERO, Vec3::new(10.0, 50.0, 50.0));
        let (t0, t1) = wall
            .crossing([-100.0, 0.0, 0.0], [100.0, 0.0, 0.0])
            .unwrap();
        assert!((t0 - 0.45).abs() < 1e-5);
        assert!((t1 - 0.55).abs() < 1e-5);
        // Which is exactly the 20 px span divided by the 200 px path.
        assert!(((t1 - t0) * 200.0 - 20.0).abs() < 1e-3);
        assert!(wall
            .crossing([-100.0, 60.0, 0.0], [100.0, 60.0, 0.0])
            .is_none());
    }

    #[test]
    fn the_eight_corners_are_the_eight_corners() {
        let box_ = Aabb::new(Vec3::new(5.0, -5.0, 0.0), Vec3::new(1.0, 2.0, 3.0));
        let corners = box_.corners();
        assert_eq!(corners.len(), 8);
        // Every corner is a corner: all three coordinates are on a face.
        for c in corners {
            assert!((c[0] - 4.0).abs() < 1e-5 || (c[0] - 6.0).abs() < 1e-5);
            assert!((c[1] + 7.0).abs() < 1e-5 || (c[1] + 3.0).abs() < 1e-5);
            assert!((c[2] + 3.0).abs() < 1e-5 || (c[2] - 3.0).abs() < 1e-5);
        }
        // And there are no duplicates, which a wrong bit mask would produce.
        let mut seen = corners.to_vec();
        seen.sort_by(|a, b| a.partial_cmp(b).unwrap());
        seen.dedup();
        assert_eq!(seen.len(), 8);
    }
}
