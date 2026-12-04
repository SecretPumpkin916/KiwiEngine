//! # Parts (Bevy: Component)
//!
//! Each part does one small thing, and only describes what a thing *has*.
//!
//! A part is not a class. No methods, no inheritance. It is a sticker: stick it
//! on and that thing can suddenly do one more thing.
//!
//! That is why, in Bevy, you can give the player a "flies" part without touching
//! any base class.

use bevy::prelude::*;

use crate::{Score, SpawnPoint, WorldSize};

// ============================================================
// The stickers themselves
// ============================================================

/// What it is called. (Bevy calls this `Name`; prefixed here to avoid a clash.)
#[derive(Component)]
pub struct ThingName(pub &'static str);

/// What it looks like: a square, this big, this colour.
#[derive(Component)]
pub struct BoxShape {
    pub size: Vec2,
    pub color: Color,
}

/// Part "gives": a surface that dents when struck and keeps some of it.
///
/// The solver only sees `give` and the two dent arrays; `base` lives here so
/// the drawn box and the collided box can be shrunk from the same numbers
/// without either of them forgetting how big the thing started.
#[derive(Component, Clone, Copy, Debug)]
pub struct Soft {
    pub give: f32,
    pub dent: [f32; 3],
    pub set: [f32; 3],
    pub base: [f32; 3],
}

impl Soft {
    pub fn new(give: f32, size: [f32; 3]) -> Self {
        Self {
            give,
            dent: [0.0; 3],
            set: [0.0; 3],
            base: size,
        }
    }
}

/// Part "moves": how fast it is willing to walk left and right.
#[derive(Component, Deref, DerefMut)]
pub struct Speed(pub f32);

/// Part "falls": how strong gravity is.
#[derive(Component)]
pub struct Falling {
    pub gravity: f32,
}

/// Part "is the player".
#[derive(Component)]
pub struct Player;

/// Part "does not move": others can stand on it.
#[derive(Component)]
pub struct Ground;

/// Part "spins".
#[derive(Component)]
pub struct Spins;

/// A thing with a thickness. A flat sprite spins on the screen; a box spins
/// around the vertical axis, which is what "spinning in 3D" means to a viewer.
#[derive(Component)]
pub struct BoxDepth(pub f32);

/// How fast a box is turning around the vertical axis (rad/s).
///
/// The solver owns this for solid boxes, because a collision can change it: an
/// off-centre hit spins a crate. A decoration that only turns has no such
/// component, so nothing has to fight over the same number.
#[derive(Component, Default)]
pub struct AngularVelocity(pub f32);

/// Part "edible": vanishes when the player touches it.
#[derive(Component)]
pub struct Edible;

/// Numbers a script gave a thing by name: `spawn Player { lives: 3.0 }`.
///
/// Most fields a thing needs already have a part (`Speed`, `Falling`, `Edible`).
/// This is the escape hatch for the rest, so a rule can say `p.lives` without the
/// engine having to know what `lives` means.
#[derive(Component, Default, Clone)]
pub struct Extra(pub std::collections::BTreeMap<String, f64>);

/// Which way it is flying right now.
#[derive(Component, Default)]
pub struct Velocity(pub Vec2);

/// How fast it is moving away from or toward the viewer.
///
/// Kept separate from `Velocity`: the flat game's rules speak in x and y, and
/// an engine that changed the meaning of `speed` under them would break every
/// script ever written. `zspeed` is new vocabulary for a new dimension.
#[derive(Component, Default)]
pub struct DepthVelocity(pub f32);

/// Part "walks": it goes somewhere by itself.
///
/// Not a rule and not a controller: it asks for a speed, and when the solver
/// refuses to give it — a wall, the edge of the world, a crate too heavy to
/// shift — it turns around. That is what makes it a *thing that lives here*
/// rather than the player with a different colour, and it is why its footsteps
/// are worth listening to: you can hear where it is before you can see it.
#[derive(Component)]
pub struct Walks {
    pub speed: f32,
    /// `1.0` or `-1.0`: which way it is trying to go.
    pub dir: f32,
    /// Set after the first frame, so the very first "blocked" reading — when
    /// there is no speed yet, because nothing has moved — is not a wall.
    pub started: bool,
}

/// Whether its feet are on the ground right now.
#[derive(Component, Default)]
pub struct Standing(pub bool);

/// Part "hangs": tied by a rope to a point in the world.
///
/// The pivot is fixed at spawn and does not follow the box, which is the whole
/// difference between hanging and being dragged: a hung crate swings back to
/// where it was hung, and a crate pushed sideways keeps going.
#[derive(Component)]
pub struct Rope {
    pub pivot: Vec3,
    /// How much rope, in px.
    pub len: f32,
}

/// Part "tied to the thing before it": a rope — or a rod — between two bodies
/// rather than between a body and the world.
///
/// A chain is a row of these, each holding the one above at arm's length, and a
/// truss is the same row with `rigid` set. The entity is resolved to an index by
/// the solver, which is the only place that knows the order the bodies were
/// gathered in.
#[derive(Component)]
pub struct Tied {
    pub to: Entity,
    pub len: f32,
    /// What is between: a rope pulls, a rod also pushes, a spring is a force,
    /// a weld fixes the whole relative pose, a hinge fixes the pivot and
    /// limits the turn around it.
    pub kind: crate::physics::TieKind,
    /// A hinge's maximum turn from its built pose, in radians.
    pub limit: f32,
    /// A weld or hinge frame, fixed the first time the solver sees the pair:
    /// where `to` sat in this body's coordinates, and how far their yaw differed.
    /// `NaN` means "not yet measured" — the spawn point knows nothing about
    /// the solver's bodies, and recomputing it every frame would make the weld
    /// chase its own error.
    pub bearing: f32,
    pub rel: f32,
}

// ============================================================
// Built-in part behaviour
// ============================================================
//
// These are not rules; they are the engine's common sense. You never write
// them. Stick the part on and they start working.
//
// Gravity, movement and collision are not here any more: they live in
// `crate::physics`, because they are one solver acting on the whole world, not
// six independent per-part habits. Splitting them by part is what let a fast
// fall tunnel through a thin floor.

/// Anything with "walks" asks for a speed every frame, and turns round when it
/// does not get it.
pub fn patrol(mut q: Query<(&mut Walks, &mut Velocity)>) {
    for (mut walks, mut vel) in &mut q {
        // The solver has the last word on speed, so a body that asked for 120
        // and ended the frame at 0 is against something. Turn.
        if walks.started && vel.0.x.abs() < walks.speed * 0.5 {
            walks.dir = -walks.dir;
        }
        vel.0.x = walks.dir * walks.speed;
        walks.started = true;
    }
}

/// Anything with "spins" turns a little each frame.
pub fn spin(
    time: Res<Time>,
    mut q: Query<(&Spins, &mut Transform, Option<&BoxDepth>), Without<AngularVelocity>>,
) {
    let step = 1.8 * time.delta_secs();
    for (_, mut t, depth) in &mut q {
        if depth.is_some() {
            t.rotate_y(step);
        } else {
            t.rotate_z(step);
        }
    }
}

/// A player that fell out of the world goes back to its spawn point.
pub fn rescue(
    world: Res<WorldSize>,
    spawn: Res<SpawnPoint>,
    mut q: Query<&mut Transform, With<Player>>,
) {
    let Ok(mut t) = q.single_mut() else {
        return;
    };
    let floor = -world.0.y * 0.5 - 80.0;
    if t.translation.y < floor {
        t.translation = spawn.0;
        warn!("out of world - back to spawn");
    }
}

/// Add a point, and write the score on screen.
pub fn add_score(score: ResMut<Score>, mut q: Query<&mut Text2d, Without<ThingName>>) {
    if !score.is_changed() || score.0 == 0 {
        return;
    }
    for mut text in &mut q {
        text.0 = score.0.to_string();
    }
}
