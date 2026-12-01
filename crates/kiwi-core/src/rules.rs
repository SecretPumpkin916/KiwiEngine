//! # 规则（Bevy: System）
//!
//! 一条规则 = 一件「每帧都该检查一下」的事。
//!
//! 写规则时你不需要知道：
//! - 有多少个东西（0 个也不会崩）
//! - 它们按什么顺序存在内存里
//! - 怎么多线程
//!
//! 你只需要说清两件事：**看谁**（筛选）和 **做什么**（动作）。
//!
//! ```text
//! when hold left  ->  Player.speed = -200
//! ~~~~~~ who ~~~~~    ~~~~~ what ~~~~~~
//! ```

use bevy::prelude::*;

use crate::parts::*;
use crate::{Score, SpawnPoint, WorldSize};

/// 一条规则。装到引擎上，它就开始每帧工作。
pub trait Rule: Send + Sync + 'static {
    /// 它叫什么（会打印到日志里）。
    fn name(&self) -> &'static str;
    /// 怎么装。
    fn install(&self, app: &mut App);
}

/// 跳一下有多高。
pub const JUMP_POWER: f32 = 520.0;

// ============================================================
// 规则「左右移动」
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
    // 筛选：我要「有 Speed 的玩家」，别的都不要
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
// 规则「跳跃」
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
    // just_pressed：只认按下去的那一下，按住不会连跳
    let pressed = keys.just_pressed(KeyCode::Space) || keys.just_pressed(KeyCode::KeyW);
    if pressed && standing.0 {
        v.0.y = JUMP_POWER;
        standing.0 = false;
    }
}

// ============================================================
// 规则「吃金币」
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
        if overlap(pt.translation.truncate(), ps.size, ct.translation.truncate(), cs.size) {
            commands.entity(entity).despawn();
            **score += 1;
            info!("+1  ->  score {}", score.0);
        }
    }
}

/// 分数变了，就把屏幕上的数字改掉。
fn refresh_score(score: Res<Score>, mut texts: Query<&mut Text2d>) {
    if !score.is_changed() {
        return;
    }
    for mut text in &mut texts {
        text.0 = score.0.to_string();
    }
}

/// 两个方块撞上了没有。
pub fn overlap(a: Vec2, a_size: Vec2, b: Vec2, b_size: Vec2) -> bool {
    (a.x - b.x).abs() < (a_size.x + b_size.x) * 0.5
        && (a.y - b.y).abs() < (a_size.y + b_size.y) * 0.5
}

// ============================================================
// 规则「掉出世界」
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
