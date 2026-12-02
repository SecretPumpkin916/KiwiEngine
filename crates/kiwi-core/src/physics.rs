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

use bevy::prelude::*;

use crate::parts::{
    BoxDepth, BoxShape, DepthVelocity, Edible, Extra, Falling, Ground, Player, Standing, Velocity,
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
    ///
    /// Slab method: for each axis, work out the interval of `t` where the point
    /// is inside the box, then intersect those intervals. An empty
    /// intersection means the segment missed.
    pub fn blocks(&self, a: [f32; 3], b: [f32; 3]) -> bool {
        let mut t0 = 0.0f32;
        let mut t1 = 1.0f32;
        for i in 0..3 {
            let dir = b[i] - a[i];
            let lo = self.c[i] - self.h[i];
            let hi = self.c[i] + self.h[i];
            if dir.abs() < 1e-6 {
                if a[i] < lo || a[i] > hi {
                    return false;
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
                return false;
            }
        }
        true
    }
}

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
    /// How fast horizontal speed bleeds away while standing. Zero for anything
    /// a rule drives (the player, a conveyor), because a rule sets that speed
    /// again next frame and friction would be a fight it always loses.
    pub drag: f32,
    pub grounded: bool,
}

impl Body {
    pub fn moving(&self) -> bool {
        self.inv_mass > 0.0
    }
}

/// One contact between two bodies.
///
/// Resolving a pair is: separate them along the axis of least penetration, and
/// take the approaching velocity out of them. Doing the two together is what
/// keeps momentum honest — a crate moves because the player lost the speed it
/// gave away.
fn resolve(a: &mut Body, b: &mut Body) {
    if !a.moving() && !b.moving() {
        return;
    }

    // The axis of least penetration is the axis they actually collided on.
    // Using it is why a box landing on a floor is pushed up, not sideways.
    let mut axis = usize::MAX;
    let mut penetration = f32::MAX;
    for i in 0..3 {
        let span = a.half[i] + b.half[i];
        // An axis with no extent on either box cannot separate them: a flat
        // game has zero thickness in z, and treating that as "already apart"
        // would make every pair of boxes miss each other entirely.
        if span <= 0.0 {
            continue;
        }
        let gap = (a.p[i] - b.p[i]).abs() - span;
        if gap > CONTACT_EPS {
            return; // a real gap on some axis: no contact at all
        }
        if -gap < penetration {
            penetration = -gap;
            axis = i;
        }
    }
    if axis == usize::MAX {
        return;
    }
    let penetration = penetration.max(0.0);

    // Which way is "apart"? From b toward a.
    let n = if a.p[axis] >= b.p[axis] { 1.0 } else { -1.0 };
    let (wa, wb) = (a.inv_mass, b.inv_mass);
    let wsum = wa + wb;
    if wsum <= 0.0 {
        return;
    }

    // 1. Separate. Weighted by inverse mass, so a crate moves and a floor does
    //    not, and two crates split the difference.
    let corr = penetration * RELAX * n / wsum;
    a.p[axis] += corr * wa;
    b.p[axis] -= corr * wb;

    // 2. Stop the approach. Only if they are still closing: a pair already
    //    separating must not be yanked back, or a bounce becomes a brake.
    let vn = (a.v[axis] - b.v[axis]) * n;
    if vn < 0.0 {
        let e = a.bounce.max(b.bounce);
        let j = -(1.0 + e) * vn / wsum;
        a.v[axis] += j * wa * n;
        b.v[axis] -= j * wb * n;
    }

    // Standing is a fact about the vertical axis and about being on top.
    if axis == 1 {
        if n > 0.0 {
            a.grounded = true;
        } else {
            b.grounded = true;
        }
    }
}

/// Move every body for `dt`: gravity, integration, then contact resolution.
///
/// Pure: same bodies in, same bodies out, no world, no window.
pub fn solve_world(bodies: &mut [Body], dt: f32) {
    if bodies.is_empty() {
        return;
    }
    let steps = ((dt / MAX_STEP).ceil() as usize).clamp(1, 256);
    let h = dt / steps as f32;

    for _ in 0..steps {
        for body in bodies.iter_mut() {
            body.grounded = false;
            if !body.moving() {
                continue;
            }
            body.v[1] = (body.v[1] - body.gravity * h).clamp(-MAX_FALL, MAX_FALL);
            for i in 0..3 {
                body.p[i] += body.v[i] * h;
            }
        }

        // Gauss-Seidel: fix each pair in turn, several times over. Later pairs
        // see the corrections of earlier ones, which is what lets a correction
        // travel down a stack.
        for _ in 0..ITERATIONS {
            for i in 0..bodies.len() {
                let (head, tail) = bodies.split_at_mut(i + 1);
                let a = &mut head[i];
                for b in tail.iter_mut() {
                    resolve(a, b);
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
    mut q: Query<(
        Entity,
        &mut Transform,
        &BoxShape,
        Option<&BoxDepth>,
        Option<&mut Velocity>,
        Option<&mut DepthVelocity>,
        Option<&mut Standing>,
        Option<&Falling>,
        Option<&Extra>,
        Option<&Ground>,
        Option<&Edible>,
        Option<&Player>,
    )>,
) {
    let frame = time.delta_secs().min(MAX_FRAME);

    let mut bodies: Vec<Body> = Vec::new();
    let mut order: Vec<Entity> = Vec::new();
    // Horizontal speed comes from `Velocity`, which the solver deliberately does
    // not know about, so it is read in a second pass.
    let mut speeds: Vec<(f32, f32)> = Vec::new();

    for (entity, t, shape, d, vel, zvel, _, falling, extra, ground, edible, player) in q.iter_mut()
    {
        // What takes part is decided by whether something is *solid*, not by
        // whether it is edible: a coin has no body (you walk through it), a
        // crate has one and can also be eaten (you bump it, then it vanishes).
        if ground.is_none() && falling.is_none() && player.is_none() {
            continue;
        }
        let _ = edible;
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

        bodies.push(Body {
            p: [t.translation.x, t.translation.y, t.translation.z],
            half: [
                shape.size.x * 0.5,
                shape.size.y * 0.5,
                d.map(|x| x.0 * 0.5).unwrap_or(0.0),
            ],
            v: [0.0, 0.0, zvel.as_ref().map(|z| z.0).unwrap_or(0.0)],
            inv_mass,
            gravity: falling.map(|f| f.gravity).unwrap_or(0.0),
            bounce: extra
                .and_then(|e| e.0.get("bounce").copied())
                .unwrap_or(0.0) as f32,
            // A rule writes the player's speed every frame; friction there
            // would be a losing argument. A crate nobody drives keeps it.
            drag: if player.is_some() { 0.0 } else { FRICTION },
            grounded: false,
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

    solve_world(&mut bodies, frame);

    let mut i = 0;
    for (entity, mut t, shape, d, mut vel, mut zvel, standing, _, _, _, _, _) in q.iter_mut() {
        if i >= bodies.len() || order[i] != entity {
            continue;
        }
        let b = &bodies[i];
        i += 1;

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
            p: [0.0, 0.0, 0.0],
            half: [480.0, 16.0, 0.0],
            v: [0.0; 3],
            inv_mass: 0.0,
            gravity: 0.0,
            bounce: 0.0,
            drag: 0.0,
            grounded: false,
        }
    }

    fn box_at(x: f32, y: f32, mass: f32) -> Body {
        Body {
            p: [x, y, 0.0],
            half: [8.0, 8.0, 0.0],
            v: [0.0; 3],
            inv_mass: if mass > 0.0 { 1.0 / mass } else { 0.0 },
            gravity: 900.0,
            bounce: 0.0,
            drag: 0.0,
            grounded: false,
        }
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
            v: [0.0; 3],
            inv_mass: 0.0,
            gravity: 0.0,
            bounce: 0.0,
            drag: 0.0,
            grounded: false,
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
    fn a_ray_is_stopped_by_a_wall_between_two_points() {
        let wall = Aabb::new(Vec3::new(0.0, 0.0, 0.0), Vec3::new(10.0, 50.0, 50.0));
        assert!(wall.blocks([-100.0, 0.0, 0.0], [100.0, 0.0, 0.0]));
        assert!(!wall.blocks([-100.0, 60.0, 0.0], [100.0, 60.0, 0.0]));
        // A wall beside the line is not between the points.
        assert!(!wall.blocks([-100.0, 0.0, 80.0], [100.0, 0.0, 80.0]));
    }
}
