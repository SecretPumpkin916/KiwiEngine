//! # Physics
//!
//! Bevy ships no physics. The usual answer is a physics crate — but a physics
//! crate arrives with `RigidBody`, `Collider`, `Restitution`, `Sleeping`,
//! `AngularVelocity`, and a fixed set of units. Kiwi's whole promise is six
//! words, so those cannot leak into the language a person writes.
//!
//! So this is a small, exact solver for the only shape a Kiwi game has: an
//! axis-aligned box. It is not a rigid-body engine and does not pretend to be.
//! What it does do, it does exactly, and every part of it is a pure function
//! that can be tested without a window.
//!
//! Three things here are real physics rather than "move it and hope":
//!
//! 1. **Sub-stepping inside the solver.** A frame that takes 100 ms moves a
//!    falling player 140 px. If the floor is 32 px thick, that is a player
//!    inside the floor. `solve` never integrates more than [`MAX_STEP`] at
//!    once — and because the sub-stepping is *inside* the pure function, no
//!    caller can forget to do it.
//! 2. **Axis separation.** x, then z, then y, each resolved on its own. That is
//!    why standing on a floor while walking along it does not catch on the
//!    floor's corner and stop you dead.
//! 3. **A terminal velocity.** Gravity keeps accelerating, and a box that
//!    reaches 10 000 px/s is a box that has left the world. The clamp is what a
//!    real falling body has and what makes a long drop survivable.

use bevy::prelude::*;

use crate::parts::{
    BoxDepth, BoxShape, DepthVelocity, Edible, Extra, Falling, Player, Standing, Velocity,
};
use crate::{WorldDepth, WorldSize};

/// Nothing falls faster than this (px/s).
pub const MAX_FALL: f32 = 1400.0;

/// The longest slice of time integrated in one go (s). 240 Hz — fast enough
/// that a 3000 px/s fall moves 12 px per step and cannot skip a 32 px floor.
pub const MAX_STEP: f32 = 1.0 / 240.0;

/// Never integrate a frame longer than this, even if the machine stalled.
pub const MAX_FRAME: f32 = 0.1;

/// A box in world space, as the solver sees it.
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

    /// Do two boxes overlap?
    ///
    /// An axis with no extent on *either* box cannot separate them: a flat
    /// game has zero thickness in z, and pretending otherwise would make every
    /// two boxes in a flat game miss each other entirely.
    ///
    /// Touching exactly (`==`) does not count as overlapping. A box resting on
    /// a floor is not inside it, and treating it as inside would push it up
    /// every single frame — which reads as a player who cannot stand still.
    pub fn hits(&self, p: [f32; 3], h: [f32; 3]) -> bool {
        (0..3).all(|i| {
            let span = h[i] + self.h[i];
            span <= 0.0 || (p[i] - self.c[i]).abs() < span - 1e-4
        })
    }
}

/// The result of one call to [`solve`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Solved {
    pub p: [f32; 3],
    pub v: [f32; 3],
    pub grounded: bool,
}

/// Move a box by its velocity for `dt`, under `gravity`, stopping at every
/// solid it meets.
///
/// `half` is half the box's size, `solids` are the boxes it cannot pass
/// through, and `bounce` is the fraction of downward speed returned on impact
/// (0 = a thud, 0.8 = a rubber ball).
///
/// Pure: same arguments, same answer, no world. That is what makes the tests
/// below possible, and why a physics bug shows up as a failing assertion rather
/// than as "the player felt weird on Tuesday".
pub fn solve(
    p: [f32; 3],
    half: [f32; 3],
    v: [f32; 3],
    gravity: f32,
    solids: &[Aabb],
    dt: f32,
    bounce: f32,
) -> Solved {
    let steps = ((dt / MAX_STEP).ceil() as usize).clamp(1, 256);
    let h = dt / steps as f32;

    let mut p = p;
    let mut v = v;
    let mut grounded = false;

    for _ in 0..steps {
        v[1] = (v[1] - gravity * h).clamp(-MAX_FALL, MAX_FALL);

        // y last: the floor's opinion about where the feet are is the one that
        // decides "standing", and it should see the x/z move already applied.
        for axis in [0usize, 2, 1] {
            let delta = v[axis] * h;
            if delta == 0.0 {
                continue;
            }
            let before = p[axis];
            p[axis] += delta;

            for s in solids {
                if !s.hits(p, half) {
                    continue;
                }
                // Which side of the solid the box was on before this axis
                // moved decides where to push it back to. Using the sign of
                // `delta` instead would pick the wrong side after a deep
                // penetration, which is exactly when it matters.
                let low = s.c[axis] - s.h[axis] - half[axis];
                let high = s.c[axis] + s.h[axis] + half[axis];
                p[axis] = if before <= s.c[axis] { low } else { high };

                if axis == 1 {
                    if delta < 0.0 {
                        grounded = true;
                        // A bounce is only a bounce above a threshold;
                        // otherwise a box at rest jitters forever on an
                        // epsilon of gravity.
                        v[1] = if bounce > 0.0 && v[1] < -160.0 {
                            -v[1] * bounce
                        } else {
                            0.0
                        };
                    } else {
                        v[1] = 0.0; // head hit something
                    }
                } else {
                    v[axis] = 0.0;
                }
            }
        }
    }

    // Standing still is not the same as moving zero distance. A box resting on
    // a floor has v.y already zeroed, so it never entered the collision branch
    // this frame — probe just beneath the feet to find out.
    if !grounded && v[1] <= 0.0 {
        let probe = [p[0], p[1] - 0.01, p[2]];
        if solids.iter().any(|s| s.hits(probe, half)) {
            grounded = true;
        }
    }

    Solved { p, v, grounded }
}

/// Every box you can stand on or bump into, rebuilt once per frame.
///
/// Rebuilt rather than cached at startup because a rule can `vanish` a thing:
/// a cache would keep a floor that is no longer there invisible-but-solid,
/// which is the worst kind of bug to debug.
#[derive(Resource, Default)]
pub struct Solids(pub Vec<Aabb>);

/// Collect the world's collision boxes. Edible things are not solid — you walk
/// through a coin to collect it — and the player is not solid to itself.
pub fn gather_solids(
    mut solids: ResMut<Solids>,
    q: Query<(
        &Transform,
        &BoxShape,
        Option<&BoxDepth>,
        Option<&Edible>,
        Option<&Player>,
    )>,
) {
    solids.0.clear();
    for (t, shape, depth, edible, player) in &q {
        if edible.is_some() || player.is_some() {
            continue;
        }
        solids.0.push(Aabb::new(
            t.translation,
            Vec3::new(
                shape.size.x * 0.5,
                shape.size.y * 0.5,
                depth.map(|d| d.0 * 0.5).unwrap_or(0.0),
            ),
        ));
    }
}

/// Gravity, integration and collision, in that order, inside one solver call.
pub fn integrate(
    time: Res<Time>,
    solids: Res<Solids>,
    world: Res<WorldSize>,
    depth: Res<WorldDepth>,
    mut q: Query<(
        &mut Transform,
        &mut Velocity,
        &mut Standing,
        &BoxShape,
        Option<&BoxDepth>,
        Option<&Falling>,
        Option<&Extra>,
        Option<&mut DepthVelocity>,
    )>,
) {
    let frame = time.delta_secs().min(MAX_FRAME);

    for (mut t, mut vel, mut standing, shape, box_depth, falling, extra, zvel) in &mut q {
        let half = [
            shape.size.x * 0.5,
            shape.size.y * 0.5,
            box_depth.map(|d| d.0 * 0.5).unwrap_or(0.0),
        ];
        let gravity = falling.map(|f| f.gravity).unwrap_or(0.0);
        // `bounce: 0.6` in a spawn block reaches here through Extra, so a
        // bounce costs no new keyword.
        let bounce = extra
            .and_then(|e| e.0.get("bounce").copied())
            .unwrap_or(0.0) as f32;

        let out = solve(
            [t.translation.x, t.translation.y, t.translation.z],
            half,
            [vel.0.x, vel.0.y, zvel.as_ref().map(|z| z.0).unwrap_or(0.0)],
            gravity,
            &solids.0,
            frame,
            bounce,
        );

        // The world's edge, applied after collision so a rule cannot walk a
        // thing through the boundary with a speed the solver never saw.
        let mut p = out.p;
        let mut v = out.v;
        let limit = (world.0.x * 0.5 - half[0]).max(0.0);
        if p[0] != p[0].clamp(-limit, limit) {
            p[0] = p[0].clamp(-limit, limit);
            v[0] = 0.0;
        }
        if depth.0 > 0.0 {
            let limit = (depth.0 * 0.5).max(0.0);
            if p[2] != p[2].clamp(-limit, limit) {
                p[2] = p[2].clamp(-limit, limit);
                v[2] = 0.0;
            }
        }

        t.translation = Vec3::new(p[0], p[1], p[2]);
        vel.0.x = v[0];
        vel.0.y = v[1];
        if let Some(mut z) = zvel {
            z.0 = v[2];
        }
        standing.0 = out.grounded;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn floor(y: f32) -> Aabb {
        Aabb::new(Vec3::new(0.0, y, 0.0), Vec3::new(480.0, 16.0, 0.0))
    }

    #[test]
    fn a_falling_box_stops_on_the_floor() {
        let s = solve(
            [0.0, 100.0, 0.0],
            [8.0, 8.0, 0.0],
            [0.0, 0.0, 0.0],
            900.0,
            &[floor(0.0)],
            0.5,
            0.0,
        );
        // Floor top is 16; half height is 8, so the centre rests at 24.
        assert!((s.p[1] - 24.0).abs() < 0.01, "{s:?}");
        assert_eq!(s.v[1], 0.0);
        assert!(s.grounded);
    }

    #[test]
    fn a_fast_box_does_not_tunnel_through_a_thin_floor() {
        // 3000 px/s for a whole 60 Hz frame is 50 px — more than the floor's
        // total thickness. One integration would put this box under the floor.
        let s = solve(
            [0.0, 60.0, 0.0],
            [8.0, 8.0, 0.0],
            [0.0, -3000.0, 0.0],
            0.0,
            &[floor(0.0)],
            1.0 / 60.0,
            0.0,
        );
        assert!(s.p[1] > 20.0, "tunnelled to {:?}", s.p);
    }

    #[test]
    fn a_wall_stops_sideways_movement_without_lifting() {
        let wall = Aabb::new(Vec3::new(50.0, 0.0, 0.0), Vec3::new(4.0, 200.0, 0.0));
        let s = solve(
            [0.0, 0.0, 0.0],
            [10.0, 10.0, 0.0],
            [200.0, 0.0, 0.0],
            0.0,
            &[wall],
            0.5,
            0.0,
        );
        // The wall's left face is at 46, so the box's right edge stops there.
        assert!((s.p[0] - 36.0).abs() < 0.01, "{s:?}");
        assert_eq!(s.v[0], 0.0);
        assert_eq!(s.p[1], 0.0, "a wall must not push the box up");
    }

    #[test]
    fn a_floor_does_not_stop_you_walking_along_it() {
        // The old bug: sitting a hair inside the floor and being pushed back
        // out along x as well, which reads as "the player stutters on the floor".
        let s = solve(
            [0.0, 24.0, 0.0],
            [8.0, 8.0, 0.0],
            [120.0, -1.0, 0.0],
            0.0,
            &[floor(0.0)],
            1.0 / 60.0,
            0.0,
        );
        assert!(s.p[0] > 1.0, "walking was blocked: {s:?}");
        assert!((s.p[1] - 24.0).abs() < 0.01, "{s:?}");
        assert!(s.grounded);
    }

    #[test]
    fn bounce_returns_part_of_the_speed_and_a_thud_returns_none() {
        let hard = solve(
            [0.0, 60.0, 0.0],
            [8.0, 8.0, 0.0],
            [0.0, -600.0, 0.0],
            0.0,
            &[floor(0.0)],
            0.1,
            0.0,
        );
        assert_eq!(hard.v[1], 0.0);

        let rubber = solve(
            [0.0, 60.0, 0.0],
            [8.0, 8.0, 0.0],
            [0.0, -600.0, 0.0],
            0.0,
            &[floor(0.0)],
            0.1,
            0.5,
        );
        assert!((rubber.v[1] - 300.0).abs() < 0.01, "{rubber:?}");
    }

    #[test]
    fn standing_is_reported_without_any_movement() {
        // v.y is zero, so no axis moves; the probe underneath is what finds the
        // floor. A box at rest must still know it is standing.
        let s = solve(
            [0.0, 24.0, 0.0],
            [8.0, 8.0, 0.0],
            [0.0, 0.0, 0.0],
            0.0,
            &[floor(0.0)],
            0.016,
            0.0,
        );
        assert!(s.grounded);
        assert!((s.p[1] - 24.0).abs() < 0.01, "resting must not sink: {s:?}");
    }

    #[test]
    fn depth_is_a_wall_too() {
        let slab = Aabb::new(Vec3::new(0.0, 0.0, 50.0), Vec3::new(200.0, 200.0, 6.0));
        let s = solve(
            [0.0, 0.0, 0.0],
            [10.0, 10.0, 10.0],
            [0.0, 0.0, 200.0],
            0.0,
            &[slab],
            0.5,
            0.0,
        );
        assert!((s.p[2] - 34.0).abs() < 0.01, "{s:?}");
        assert_eq!(s.v[2], 0.0);
    }

    #[test]
    fn standing_on_a_ledge_drops_when_you_walk_past_its_edge() {
        // A platform 100 px wide at z = 0. Walking off it in x must eventually
        // stop being "grounded", or the player walks on air.
        let ledge = Aabb::new(Vec3::new(0.0, 0.0, 0.0), Vec3::new(50.0, 8.0, 0.0));
        let on = solve(
            [0.0, 16.0, 0.0],
            [8.0, 8.0, 0.0],
            [0.0, 0.0, 0.0],
            0.0,
            &[ledge],
            0.016,
            0.0,
        );
        assert!(on.grounded);
        let off = solve(
            [200.0, 16.0, 0.0],
            [8.0, 8.0, 0.0],
            [0.0, 0.0, 0.0],
            0.0,
            &[ledge],
            0.016,
            0.0,
        );
        assert!(!off.grounded);
    }
}
