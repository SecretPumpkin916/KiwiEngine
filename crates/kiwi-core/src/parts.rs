//! # 部件（Bevy: Component）
//!
//! 每个部件都只做一件小事，而且只描述「它有什么」。
//!
//! 部件不是类，不写方法，不搞继承。它只是一张贴纸：贴上了，那个东西就多会一件事。
//!
//! 这就是为什么 Bevy 里你能随便给玩家加一个「会飞」——不用改任何基类。

use bevy::prelude::*;

use crate::{Score, SpawnPoint, WorldSize};

// ============================================================
// 贴纸本身
// ============================================================

/// 它叫什么。（Bevy 里叫 Name，这里加个前缀避免撞车）
#[derive(Component)]
pub struct ThingName(pub &'static str);

/// 它长什么样：一个方块，多大、什么颜色。
#[derive(Component)]
pub struct BoxShape {
    pub size: Vec2,
    pub color: Color,
}

/// 部件「会动」：它愿意以多快的速度左右走。
#[derive(Component, Deref, DerefMut)]
pub struct Speed(pub f32);

/// 部件「会掉」：重力多大。
#[derive(Component)]
pub struct Falling {
    pub gravity: f32,
}

/// 部件「是玩家」。
#[derive(Component)]
pub struct Player;

/// 部件「不会动」：别人能站在它上面。
#[derive(Component)]
pub struct Ground;

/// 部件「会转」。
#[derive(Component)]
pub struct Spins;

/// 部件「能吃」：被玩家碰到就消失。
#[derive(Component)]
pub struct Edible;

/// 它现在往哪飞。
#[derive(Component, Default)]
pub struct Velocity(pub Vec2);

/// 它现在站在地上没有。
#[derive(Component, Default)]
pub struct Standing(pub bool);

// ============================================================
// 部件自带的行为
// ============================================================
//
// 下面这几个不是「规则」，是引擎内建的物理常识。
// 你不需要写它们，贴了部件它们就自动开始工作。

/// 有「会掉」的东西，往下掉一点。
pub fn pull_down(time: Res<Time>, mut q: Query<(&Falling, &mut Velocity)>) {
    let dt = time.delta_secs();
    for (falling, mut v) in &mut q {
        v.0.y -= falling.gravity * dt;
    }
}

/// 有「会转」的东西，转一点。
pub fn spin(time: Res<Time>, mut q: Query<(&Spins, &mut Transform)>) {
    for (_, mut t) in &mut q {
        t.rotate_z(1.8 * time.delta_secs());
    }
}

/// 所有在飞的东西，按速度挪一点。
pub fn go(time: Res<Time>, mut q: Query<(&mut Transform, &Velocity)>) {
    let dt = time.delta_secs();
    for (mut t, v) in &mut q {
        t.translation.x += v.0.x * dt;
        t.translation.y += v.0.y * dt;
    }
}

/// 玩家和地面碰上了，就站在地上。
pub fn land(
    mut player: Query<
        (&mut Transform, &mut Velocity, &mut Standing, &BoxShape),
        (With<Player>, Without<Ground>),
    >,
    ground: Query<(&Transform, &BoxShape), With<Ground>>,
) {
    let Ok((mut pt, mut pv, mut standing, pshape)) = player.single_mut() else {
        return;
    };

    let half_h = pshape.size.y * 0.5;

    // 先把「站着」关掉，谁踩到地面谁再打开
    let was_standing = standing.0;
    standing.0 = false;

    for (gt, gshape) in &ground {
        let top = gt.translation.y + gshape.size.y * 0.5;
        let bottom = pt.translation.y - half_h;

        // 正在下落，且脚已经陷进地面
        if pv.0.y <= 0.0 && bottom <= top && bottom > top - 40.0 {
            pt.translation.y = top + half_h;
            pv.0.y = 0.0;
            standing.0 = true;
        }
    }

    // 刚落地的那一下
    if standing.0 && !was_standing {
        info!("landed");
    }
}

/// 世界边界：别让东西左右飞出去。
pub fn keep_inside(world: Res<WorldSize>, mut q: Query<(&mut Transform, &BoxShape)>) {
    for (mut t, shape) in &mut q {
        let half_w = shape.size.x * 0.5;
        let limit = world.0.x * 0.5 - half_w;
        t.translation.x = t.translation.x.clamp(-limit, limit);
    }
}

/// 掉出世界的玩家，送回出生点。
pub fn rescue(world: Res<WorldSize>, spawn: Res<SpawnPoint>, mut q: Query<&mut Transform, With<Player>>) {
    let Ok(mut t) = q.single_mut() else {
        return;
    };
    let floor = -world.0.y * 0.5 - 80.0;
    if t.translation.y < floor {
        t.translation = spawn.0;
        warn!("out of world - back to spawn");
    }
}

/// 加一分，并把分数写到屏幕上。
pub fn add_score(score: ResMut<Score>, mut q: Query<&mut Text2d, Without<ThingName>>) {
    if !score.is_changed() || score.0 == 0 {
        return;
    }
    for mut text in &mut q {
        text.0 = score.0.to_string();
    }
}
