//! # 脚本规则（`.kiwi` 的心脏）
//!
//! 为什么规则不是「生成的 Rust 代码」，而是一份**数据**？
//!
//! 因为同一套规则要被三个地方用：
//!
//! 1. `.kiwi` 脚本（人写的文本）
//! 2. `.kiwiwarp` 图形编程（连线连出来的）
//! 3. KiwiStar 星轨（时间轴上摆的片段）
//!
//! 如果规则变成 Rust 代码，那图形编辑器和时间轴就没法共用它了 ——
//! 它们只能在旁边生成代码，越走越偏。
//!
//! 所以规则是一张表：**当什么成立，就做什么**。三个入口都只负责把表填出来。
//!
//! ```text
//! 当 按住 ←      →  玩家.速度 = -200
//! ~~~~~~~~条件~~~~    ~~~~~~动作~~~~~~
//! ```

use std::collections::HashMap;

use bevy::prelude::*;

use crate::parts::*;
use crate::{Score, WorldSize};

// ============================================================
// 条件：什么时候成立
// ============================================================

/// 能按的键。故意只有这几个 —— 想加再加，不要一次给一百个。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum 键 {
    左,
    右,
    上,
    下,
    空格,
    回车,
}

impl 键 {
    fn 键码(self) -> KeyCode {
        match self {
            键::左 => KeyCode::ArrowLeft,
            键::右 => KeyCode::ArrowRight,
            键::上 => KeyCode::ArrowUp,
            键::下 => KeyCode::ArrowDown,
            键::空格 => KeyCode::Space,
            键::回车 => KeyCode::Enter,
        }
    }
}

/// 一条规则的「前提」。
#[derive(Clone, Debug)]
pub enum 条件 {
    /// 一直成立（每帧都做）
    总是,
    /// 按住某键
    按住(键),
    /// 松开某键
    松开(键),
    /// 刚按下某键（只认按下那一瞬，按住不会连发）
    按下(键),
    /// 某个东西站在地上
    站在地上(&'static str),
    /// 两个东西撞上了
    碰到(&'static str, &'static str),
    /// 某个东西掉出屏幕了
    掉出屏幕(&'static str),
    /// 时间在 [开始, 结束) 之间（KiwiStar 星轨靠这个把片段摆到时间轴上）
    在时间(f32, f32),
    /// 两个条件同时成立
    并且(Box<条件>, Box<条件>),
}

// ============================================================
// 动作：成立之后做什么
// ============================================================

/// 一条规则的「后果」。
#[derive(Clone, Debug)]
pub enum 动作 {
    /// 把某个东西的左右速度设成多少
    设速度(&'static str, f32),
    /// 往上跳多高（瞬间给一个向上的速度）
    往上跳(&'static str, f32),
    /// 让某个东西消失
    消失(&'static str),
    /// 加分
    加分(u32),
    /// 说一句话（打到控制台）
    说(&'static str),
    /// 把某个东西送回某个坐标（左上角坐标）
    回到(&'static str, f32, f32),
}

// ============================================================
// 一条规则、一张表
// ============================================================

/// 一条规则：当前提成立，依次做这些事。
#[derive(Clone, Debug)]
pub struct 规则表 {
    pub 名: &'static str,
    pub 当: 条件,
    pub 就: Vec<动作>,
}

impl 规则表 {
    pub fn new(名: &'static str, 当: 条件, 就: Vec<动作>) -> Self {
        Self { 名, 当, 就 }
    }
}

/// 整个游戏的规则集合。塞进世界设定的那一个。
#[derive(Resource, Default)]
pub struct 规则集(pub Vec<规则表>);

// ============================================================
// 执行
// ============================================================

/// 某一帧里，某个东西的状态快照。
///
/// 为什么要快照？因为「玩家碰到金币」要同时知道两个东西的位置，
/// 但一次只能可变借一个。先拍一张全场照片，再动手改。
struct 快照 {
    entity: Entity,
    pos: Vec2,
    size: Vec2,
    ground: bool,
}

/// 每帧跑一遍所有规则。
pub fn 跑规则(
    keys: Res<ButtonInput<KeyCode>>,
    rules: Res<规则集>,
    world: Res<WorldSize>,
    time: Res<Time>,
    mut score: ResMut<Score>,
    mut 上次分数: Local<u32>,
    mut set: ParamSet<(
        Query<(Entity, &ThingName, &Transform, &BoxShape, Option<&Standing>)>,
        Query<(&ThingName, &mut Transform, Option<&mut Velocity>)>,
    )>,
    mut commands: Commands,
) {
    if rules.0.is_empty() {
        return;
    }

    // ---- 第一步：拍照片 ----
    let mut 全场: HashMap<&'static str, 快照> = HashMap::new();
    {
        let q = set.p0();
        for (e, name, t, shape, standing) in q.iter() {
            全场.insert(
                name.0,
                快照 {
                    entity: e,
                    pos: t.translation.truncate(),
                    size: shape.size,
                    ground: standing.map(|s| s.0).unwrap_or(false),
                },
            );
        }
    }

    // ---- 第二步：逐条判断，成立就做 ----
    for rule in &rules.0 {
        if !成立(&rule.当, &keys, &全场, &world, time.elapsed_secs()) {
            continue;
        }

        for act in &rule.就 {
            match act {
                动作::设速度(名, v) => {
                    if let Some(e) = id(&全场, 名) {
                        if let Ok((_, _, Some(mut vel))) = set.p1().get_mut(e) {
                            vel.0.x = *v;
                        }
                    }
                }
                动作::往上跳(名, 高度) => {
                    if let Some(e) = id(&全场, 名) {
                        if let Ok((_, _, Some(mut vel))) = set.p1().get_mut(e) {
                            vel.0.y = *高度;
                        }
                    }
                }
                动作::消失(名) => {
                    if let Some(s) = 全场.get(名) {
                        commands.entity(s.entity).despawn();
                    }
                }
                动作::加分(n) => {
                    **score += *n;
                }
                动作::说(话) => {
                    info!("{}", 话);
                }
                动作::回到(名, x, y) => {
                    let Some(s) = 全场.get(名) else { continue };
                    let (e, size) = (s.entity, s.size);
                    let pos = 左上角转坐标(*x, *y, size, world.0);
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

    // ---- 第三步：分数变了吱一声 ----
    if score.0 != *上次分数 {
        *上次分数 = score.0;
        info!("分数 → {}", score.0);
    }
}

fn id(全场: &HashMap<&'static str, 快照>, 名: &str) -> Option<Entity> {
    全场.get(名).map(|s| s.entity)
}

/// 左上角坐标 → 屏幕中心坐标（和界面上看到的那套坐标对齐）。
pub fn 左上角转坐标(x: f32, y: f32, size: Vec2, world: Vec2) -> Vec2 {
    Vec2::new(
        x + size.x * 0.5 - world.x * 0.5,
        world.y * 0.5 - (y + size.y * 0.5),
    )
}

fn 成立(
    条件: &条件,
    keys: &ButtonInput<KeyCode>,
    全场: &HashMap<&'static str, 快照>,
    world: &WorldSize,
    现在: f32,
) -> bool {
    match 条件 {
        条件::总是 => true,
        条件::按住(k) => keys.pressed(k.键码()),
        条件::松开(k) => !keys.pressed(k.键码()),
        条件::按下(k) => keys.just_pressed(k.键码()),
        条件::站在地上(名) => 全场.get(名).map(|s| s.ground).unwrap_or(false),
        条件::碰到(a, b) => match (全场.get(a), 全场.get(b)) {
            (Some(x), Some(y)) => 撞上了(x, y),
            _ => false,
        },
        条件::掉出屏幕(名) => 全场
            .get(名)
            .map(|s| s.pos.y < -world.0.y * 0.5 - 60.0)
            .unwrap_or(false),
        条件::在时间(开始, 结束) => 现在 >= *开始 && 现在 < *结束,
        条件::并且(a, b) => 成立(a, keys, 全场, world, 现在) && 成立(b, keys, 全场, world, 现在),
    }
}

fn 撞上了(a: &快照, b: &快照) -> bool {
    (a.pos.x - b.pos.x).abs() < (a.size.x + b.size.x) * 0.5
        && (a.pos.y - b.pos.y).abs() < (a.size.y + b.size.y) * 0.5
}
