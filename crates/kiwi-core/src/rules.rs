//! # Rules (Bevy: System)
//!
//! A rule is one thing worth checking every frame.
//!
//! Writing a rule, you never need to know:
//! - how many things there are (zero is fine)
//! - what order they sit in memory
//! - how any of it is threaded
//!
//! You say two things: **who to look at** (the filter) and **what to do**.
//!
//! ```text
//! when hold left  ->  Player.speed = -200
//! ~~~~~~ who ~~~~~    ~~~~~ what ~~~~~~
//! ```

use bevy::prelude::*;

use crate::parts::*;
use crate::{Score, SpawnPoint, WorldSize};

/// One rule. Install it and it starts working every frame.
pub trait Rule: Send + Sync + 'static {
    /// Its name (printed to the log).
    fn name(&self) -> &'static str;
    /// How to install it.
    fn install(&self, app: &mut App);
}

/// How hard a jump pushes.
pub const JUMP_POWER: f32 = 520.0;

// ============================================================
// Rule "Steer"
// ============================================================

/// ```text
/// rule "Steer"
///   when hold left  -> Player.speed = -200
///   when hold right -> Player.speed =  200
///   when release    -> Player.speed =    0
/// ```
pub struct LeftRight;

impl Rule for LeftRight {
    fn name(&self) -> &'static str {
        "Steer"
    }
    fn install(&self, app: &mut App) {
        app.add_systems(Update, left_right);
    }
}

fn left_right(
    keys: Res<ButtonInput<KeyCode>>,
    // Filter: the player that has Speed. Nobody else.
    mut player: Query<(&Speed, &mut Velocity), With<Player>>,
) {
    let Ok((speed, mut v)) = player.single_mut() else {
        return;
    };
    let left = keys.pressed(KeyCode::KeyA) || keys.pressed(KeyCode::ArrowLeft);
    let right = keys.pressed(KeyCode::KeyD) || keys.pressed(KeyCode::ArrowRight);

    v.0.x = if left {
        -speed.0
    } else if right {
        speed.0
    } else {
        0.0
    };
}

// ============================================================
// Rule "Jump"
// ============================================================

/// ```text
/// rule "Jump"
///   when press space and Player.grounded -> Player.jump 520
/// ```
pub struct Jump;

impl Rule for Jump {
    fn name(&self) -> &'static str {
        "Jump"
    }
    fn install(&self, app: &mut App) {
        app.add_systems(Update, jump);
    }
}

fn jump(
    keys: Res<ButtonInput<KeyCode>>,
    mut player: Query<(&mut Velocity, &mut Standing), With<Player>>,
) {
    let Ok((mut v, mut standing)) = player.single_mut() else {
        return;
    };
    // just_pressed: only the frame the key goes down, so holding it does not
    // machine-gun jumps.
    let pressed = keys.just_pressed(KeyCode::Space) || keys.just_pressed(KeyCode::KeyW);
    if pressed && standing.0 {
        v.0.y = JUMP_POWER;
        standing.0 = false;
    }
}

// ============================================================
// Rule "Eat coin"
// ============================================================

/// ```text
/// rule "Eat coin"
///   when Player hits coin -> coin.vanish, score += 1
/// ```
pub struct EatCoins;

impl Rule for EatCoins {
    fn name(&self) -> &'static str {
        "Eat coin"
    }
    fn install(&self, app: &mut App) {
        app.add_systems(Update, (eat_coins, refresh_score).chain());
    }
}

fn eat_coins(
    mut commands: Commands,
    mut score: ResMut<Score>,
    player: Query<(&Transform, &BoxShape), (With<Player>, Without<Edible>)>,
    coins: Query<(Entity, &Transform, &BoxShape), With<Edible>>,
) {
    let Ok((pt, ps)) = player.single() else {
        return;
    };

    for (entity, ct, cs) in &coins {
        if overlap(
            pt.translation.truncate(),
            ps.size,
            ct.translation.truncate(),
            cs.size,
        ) {
            commands.entity(entity).despawn();
            **score += 1;
            info!("+1  ->  score {}", score.0);
        }
    }
}

/// The score changed; rewrite the number on screen.
fn refresh_score(score: Res<Score>, mut texts: Query<&mut Text2d>) {
    if !score.is_changed() {
        return;
    }
    for mut text in &mut texts {
        text.0 = score.0.to_string();
    }
}

/// Do two squares overlap?
pub fn overlap(a: Vec2, a_size: Vec2, b: Vec2, b_size: Vec2) -> bool {
    (a.x - b.x).abs() < (a_size.x + b_size.x) * 0.5
        && (a.y - b.y).abs() < (a_size.y + b_size.y) * 0.5
}

// ============================================================
// Rule "Fall out"
// ============================================================

/// ```text
/// rule "Fall out"
///   when Player.offscreen -> Player.respawn (100, 100)
/// ```
pub struct FallOut;

impl Rule for FallOut {
    fn name(&self) -> &'static str {
        "Fall out"
    }
    fn install(&self, app: &mut App) {
        app.add_systems(Update, fall_out);
    }
}

fn fall_out(
    world: Res<WorldSize>,
    spawn: Res<SpawnPoint>,
    mut player: Query<(&mut Transform, &mut Velocity), With<Player>>,
) {
    let Ok((mut t, mut v)) = player.single_mut() else {
        return;
    };
    let bottom = -world.0.y * 0.5 - 60.0;
    if t.translation.y < bottom {
        t.translation = spawn.0;
        v.0 = Vec2::ZERO;
        warn!("fell out, back to spawn");
    }
}
