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

/// Whether its feet are on the ground right now.
#[derive(Component, Default)]
pub struct Standing(pub bool);

// ============================================================
// Built-in part behaviour
// ============================================================
//
// These are not rules; they are the engine's common sense. You never write
// them. Stick the part on and they start working.

/// Anything with "falls" drops a little each frame.
pub fn pull_down(time: Res<Time>, mut q: Query<(&Falling, &mut Velocity)>) {
    let dt = time.delta_secs();
    for (falling, mut v) in &mut q {
        v.0.y -= falling.gravity * dt;
    }
}

/// Anything with "spins" turns a little each frame.
pub fn spin(time: Res<Time>, mut q: Query<(&Spins, &mut Transform, Option<&BoxDepth>)>) {
    let step = 1.8 * time.delta_secs();
    for (_, mut t, depth) in &mut q {
        if depth.is_some() {
            t.rotate_y(step);
        } else {
            t.rotate_z(step);
        }
    }
}

/// Everything that is moving shifts by its velocity.
pub fn go(time: Res<Time>, mut q: Query<(&mut Transform, &Velocity)>) {
    let dt = time.delta_secs();
    for (mut t, v) in &mut q {
        t.translation.x += v.0.x * dt;
        t.translation.y += v.0.y * dt;
    }
}

/// Depth is a place you can walk through, not just a number on a thing.
pub fn go_depth(time: Res<Time>, mut q: Query<(&mut Transform, &DepthVelocity)>) {
    let dt = time.delta_secs();
    for (mut t, v) in &mut q {
        t.translation.z += v.0 * dt;
    }
}

/// When the player meets the ground, it stands on the ground.
pub fn land(
    mut player: Query<
        (
            &mut Transform,
            &mut Velocity,
            &mut Standing,
            &BoxShape,
            Option<&BoxDepth>,
        ),
        (With<Player>, Without<Ground>),
    >,
    ground: Query<(&Transform, &BoxShape, Option<&BoxDepth>), With<Ground>>,
) {
    let Ok((mut pt, mut pv, mut standing, pshape, pdepth)) = player.single_mut() else {
        return;
    };

    let half_h = pshape.size.y * 0.5;

    // Clear "standing" first; whoever touches ground switches it back on.
    let was_standing = standing.0;
    standing.0 = false;

    let half_d = pdepth.map(|d| d.0 * 0.5).unwrap_or(0.0);
    for (gt, gshape, gdepth) in &ground {
        // A floor is only under you if you are actually over it in depth.
        let reach = half_d + gdepth.map(|d| d.0 * 0.5).unwrap_or(0.0);
        if (pt.translation.z - gt.translation.z).abs() > reach {
            continue;
        }
        let top = gt.translation.y + gshape.size.y * 0.5;
        let bottom = pt.translation.y - half_h;

        // Falling, and the feet have already sunk into the surface.
        if pv.0.y <= 0.0 && bottom <= top && bottom > top - 40.0 {
            pt.translation.y = top + half_h;
            pv.0.y = 0.0;
            standing.0 = true;
        }
    }

    // The exact frame it lands.
    if standing.0 && !was_standing {
        info!("landed");
    }
}

/// The world's edge: do not let things fly out sideways.
pub fn keep_inside(
    world: Res<WorldSize>,
    depth: Res<crate::WorldDepth>,
    mut q: Query<(&mut Transform, &BoxShape)>,
) {
    for (mut t, shape) in &mut q {
        let half_w = shape.size.x * 0.5;
        let limit = (world.0.x * 0.5 - half_w).max(0.0);
        t.translation.x = t.translation.x.clamp(-limit, limit);
        if depth.0 > 0.0 {
            let limit = (depth.0 * 0.5).max(0.0);
            t.translation.z = t.translation.z.clamp(-limit, limit);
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
