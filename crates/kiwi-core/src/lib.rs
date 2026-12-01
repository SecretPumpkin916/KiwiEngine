//! # Kiwi — a small game engine that speaks plainly
//!
//! A thin translation layer over Bevy. One belief:
//!
//! > **Bevy is not hard. It is just named for compilers, not for people.**
//!
//! So this crate keeps Bevy's power and swaps the vocabulary:
//!
//! | Bevy | Kiwi | What it means |
//! |---|---|---|
//! | `Entity` | **Thing** | an object in the world: player, ground, coin |
//! | `Component` | **Part** | what it *has* decides what it *does* |
//! | `System` | **Rule** | when this -> do that, every frame |
//! | `Query` | **Filter** | say who you want, the engine iterates |
//! | `Resource` | **Setting** | global values: score, time |
//! | `Schedule` | **Order** | rules run in the order you wrote them |
//! | `Event` | **Message** | things talking to each other |
//! | `Bundle` | **Part group** | fit several parts at once |
//! | `Plugin` | **Module** | a whole bag of features |
//! | `World` | **Scene** | every thing + every setting |
//! | `Commands` | **To-do** | "do it after this frame" |
//!
//! ## Usage
//!
//! ```no_run
//! use kiwi_core::prelude::*;
//!
//! Kiwi::new("My first game")
//!     .size(960.0, 540.0)
//!     .thing(
//!         Thing::new("Player")
//!             .at(100.0, 100.0)
//!             .moves(200.0)          // part: it moves
//!             .falls(900.0)          // part: it falls
//!             .square(32.0, 32.0, Color::srgb(0.36, 0.49, 0.98))
//!             .player(),             // part: it is the player
//!     )
//!     .rule(LeftRight)               // rule: steer left/right
//!     .rule(Jump)                    // rule: jump
//!     .run();
//! ```

use bevy::prelude::*;
use bevy::window::WindowResolution;

pub mod dsl;
pub mod parts;
pub mod rules;

pub use dsl::*;
pub use parts::*;
pub use rules::*;

/// 只 `use kiwi_core::prelude::*;` 就够了，别的一律不用记。
pub mod prelude {
    pub use crate::dsl::*;
    pub use crate::parts::*;
    pub use crate::rules::{EatCoins, FallOut, Jump, LeftRight, Rule};
    pub use crate::{Kiwi, Score, SpawnPoint, Thing, WorldSize};
    pub use bevy::prelude::{Color, Vec2};
}

// ============================================================
// 世界设定（Bevy: Resource）
// ============================================================

/// 屏幕有多大。所有坐标都按「左上角是 (0,0)，y 往下」来写 —— 和被教会的直觉一致。
#[derive(Resource, Clone, Copy)]
pub struct WorldSize(pub Vec2);

/// 分数。不属于任何东西，所以是「世界设定」。
#[derive(Resource, Default, Deref, DerefMut)]
pub struct Score(pub u32);

/// 玩家出生点，掉出世界后送回这里。
#[derive(Resource, Clone, Copy)]
pub struct SpawnPoint(pub Vec3);

// ============================================================
// 东西（Bevy: Entity + 部件集合）
// ============================================================

/// 一个「东西」。用链式调用描述它有什么部件。
#[derive(Clone, Debug)]
pub struct Thing {
    name: &'static str,
    x: f32,
    y: f32,
    speed: Option<f32>,
    gravity: Option<f32>,
    size: Option<Vec2>,
    color: Option<Color>,
    is_player: bool,
    is_ground: bool,
    spins: bool,
    edible: bool,
    text: Option<&'static str>,
    text_size: f32,
}

impl Thing {
    /// 造一个东西，先只有名字。
    pub fn new(name: &'static str) -> Self {
        Self {
            name,
            x: 0.0,
            y: 0.0,
            speed: None,
            gravity: None,
            size: None,
            color: None,
            is_player: false,
            is_ground: false,
            spins: false,
            edible: false,
            text: None,
            text_size: 22.0,
        }
    }

    /// 放在哪（左上角坐标，y 往下）。
    pub fn at(mut self, x: f32, y: f32) -> Self {
        self.x = x;
        self.y = y;
        self
    }

    /// 部件「会动」：给它一个左右移动的速度。
    pub fn moves(mut self, speed: f32) -> Self {
        self.speed = Some(speed);
        self
    }

    /// 部件「会掉」：重力。
    pub fn falls(mut self, gravity: f32) -> Self {
        self.gravity = Some(gravity);
        self
    }

    /// 部件「是方块」。
    pub fn square(mut self, w: f32, h: f32, color: Color) -> Self {
        self.size = Some(Vec2::new(w, h));
        self.color = Some(color);
        self
    }

    /// 部件「是玩家」。
    pub fn player(mut self) -> Self {
        self.is_player = true;
        self
    }

    /// 部件「不会动」：地面。别人可以站在上面。
    pub fn ground(mut self) -> Self {
        self.is_ground = true;
        self
    }

    /// 部件「会转」。
    pub fn spins(mut self) -> Self {
        self.spins = true;
        self
    }

    /// 部件「能吃」：碰到就消失并加分。
    pub fn edible(mut self) -> Self {
        self.edible = true;
        self
    }

    /// 部件「是文字」。
    pub fn text(mut self, content: &'static str) -> Self {
        self.text = Some(content);
        self
    }
}

// ============================================================
// 引擎本体
// ============================================================

/// 一个能跑起来的游戏。链式描述，最后 `.run()`。
pub struct Kiwi {
    app: App,
    title: &'static str,
    size: Vec2,
    things: Vec<Thing>,
    rules: Vec<Box<dyn Rule>>,
    /// Rule rows compiled from `.kiwi` / `.kiwiwarp` / `.kiwiwarp`
    script: Vec<RuleRow>,
}

impl Kiwi {
    pub fn new(title: &'static str) -> Self {
        Self {
            app: App::new(),
            title,
            size: Vec2::new(960.0, 540.0),
            things: Vec::new(),
            rules: Vec::new(),
            script: Vec::new(),
        }
    }

    /// 窗口多大。
    pub fn size(mut self, w: f32, h: f32) -> Self {
        self.size = Vec2::new(w, h);
        self
    }

    /// 往场景里放一个东西。
    pub fn thing(mut self, thing: Thing) -> Self {
        self.things.push(thing);
        self
    }

    /// 装一条规则。
    pub fn rule<R: Rule>(mut self, rule: R) -> Self {
        // 规则先记下来，等 App 建好了再装进去
        self.rules.push(Box::new(rule));
        self
    }

    /// Install a batch of script rules (`.kiwi` and `.kiwiwarp` both compile to this).
    ///
    /// Difference from `.rule(...)`: `.rule()` needs a Rust system, while
    /// `.rules(...)` only fills a "when -> do" table, which a node editor can emit.
    pub fn rules(mut self, list: Vec<RuleRow>) -> Self {
        self.script.extend(list);
        self
    }

    /// 开始。这一句之后游戏才真正跑起来。
    pub fn run(mut self) {
        let (w, h) = (self.size.x, self.size.y);

        self.app.add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: self.title.to_string(),
                resolution: WindowResolution::new(w as u32, h as u32),
                resizable: false,
                ..default()
            }),
            ..default()
        }));

        // 世界设定
        self.app.insert_resource(WorldSize(self.size));
        self.app.insert_resource(Score::default());
        self.app.insert_resource(ClearColor(Color::srgb(0.949, 0.961, 0.984)));
        self.app
            .insert_resource(ThingsToSpawn(self.things.clone()));

        // 「东西」的出生，永远是第一件事
        self.app.add_systems(Startup, born);

        // 部件自带的行为，按「先算力 → 再移动 → 再碰撞」的顺序跑
        self.app.add_systems(
            Update,
            (parts::pull_down, parts::spin, parts::go, parts::land).chain(),
        );

        // 脚本规则：一张表，一个解释器
        if !self.script.is_empty() {
            info!("script rules: {}", self.script.len());
            self.app.insert_resource(RuleSet(self.script.clone()));
            self.app.add_systems(Update, dsl::run_rules);
        }

        // 然后才是你写的规则
        for rule in self.rules.drain(..) {
            rule.install(&mut self.app);
            info!("rule installed: {}", rule.name());
        }

        self.app.run();
    }

    /// 不跑窗口，只用来测试。
    pub fn app(&mut self) -> &mut App {
        &mut self.app
    }
}

/// 待出生清单 —— 一个临时世界设定，出生完就丢。
#[derive(Resource)]
struct ThingsToSpawn(Vec<Thing>);

/// 把清单上的东西逐个造出来。
fn born(mut commands: Commands, list: Res<ThingsToSpawn>, world: Res<WorldSize>) {
    commands.spawn(Camera2d);

    let mut spawn_at: Option<Vec3> = None;

    for t in &list.0 {
        // 左上角坐标 → 以屏幕中心为原点的坐标（y 轴翻转，只在这里做一次）
        let size = t.size.unwrap_or(Vec2::ZERO);
        let pos = Vec3::new(
            t.x + size.x * 0.5 - world.0.x * 0.5,
            world.0.y * 0.5 - (t.y + size.y * 0.5),
            0.0,
        );

        let mut e = commands.spawn((
            ThingName(t.name),
            Transform::from_translation(pos),
        ));

        if let Some(s) = t.size {
            e.insert(BoxShape {
                size: s,
                color: t.color.unwrap_or(Color::WHITE),
            });
            e.insert(Sprite::from_color(
                t.color.unwrap_or(Color::WHITE),
                s,
            ));
        }
        if let Some(sp) = t.speed {
            e.insert(Speed(sp));
        }
        if let Some(g) = t.gravity {
            e.insert(Falling { gravity: g });
        }
        if t.is_player {
            e.insert((Player, Velocity::default(), Standing(false)));
            // 出生点先记着，等所有东西都造完再写进世界设定
            // （只能有一个玩家，后写的会覆盖前面的）
            spawn_at = Some(pos);
        }
        if t.is_ground {
            e.insert(Ground);
        }
        if t.spins {
            e.insert(Spins);
        }
        if t.edible {
            e.insert(Edible);
        }
        if let Some(txt) = t.text {
            e.insert((
                Text2d::new(txt),
                TextFont {
                    font_size: FontSize::Px(t.text_size),
                    ..default()
                },
                TextColor(Color::srgb(0.36, 0.40, 0.47)),
            ));
        }

        info!("spawned {} at ({}, {})", t.name, t.x, t.y);
    }

    if let Some(p) = spawn_at {
        commands.insert_resource(SpawnPoint(p));
    }

    info!(
        "scene ready - {} things - window {}x{}",
        list.0.len(),
        world.0.x,
        world.0.y
    );
}
