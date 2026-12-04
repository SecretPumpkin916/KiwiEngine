// Copyright (C) 2026 SecretPumpkin
// SPDX-License-Identifier: LicenseRef-RSL-1.0
// Licensed under the Reciprocal Source License (RSL) v1.0.
// Full terms in the LICENSE file at the project root.
// This is a source-available license, not an OSI-approved open source license.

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

use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::light::CascadeShadowConfigBuilder;
use bevy::prelude::*;

use crate::physics::TieKind;
use bevy::window::WindowResolution;

pub mod acoustics;
pub mod audio;
pub mod dsl;
pub mod ir;
pub mod material;
pub mod parts;
pub mod physics;
pub mod rules;

pub use dsl::*;
pub use parts::*;
pub use rules::*;

/// `use kiwi_core::prelude::*;` is all you need. Nothing else to memorise.
pub mod prelude {
    pub use crate::acoustics::{between, Muffled, Room};
    pub use crate::audio::{attenuate, Sound};
    pub use crate::dsl::*;
    pub use crate::material::Material;
    pub use crate::parts::*;
    pub use crate::physics::{Aabb, Body, Thud};
    pub use crate::rules::{EatCoins, FallOut, Jump, LeftRight, Rule};
    pub use crate::{Kiwi, Score, SpawnPoint, Thing, WorldSize};
    pub use bevy::prelude::{Color, Vec2, Vec3};
}

// ============================================================
// Settings (Bevy: Resource)
// ============================================================

/// How big the screen is. Every coordinate is written "top-left is (0,0), y goes
/// down", which matches what people are taught at school.
#[derive(Resource, Clone, Copy)]
pub struct WorldSize(pub Vec2);

/// How deep the playable space is, measured from the deepest box in the scene.
/// Flat games have zero depth and are clamped on x only, as before.
#[derive(Resource, Clone, Copy, Default)]
pub struct WorldDepth(pub f32);

/// The score. It belongs to no thing, so it is a setting.
#[derive(Resource, Default, Deref, DerefMut)]
pub struct Score(pub u32);

/// Where the player starts. Falls out of the world, comes back here.
#[derive(Resource, Clone, Copy)]
pub struct SpawnPoint(pub Vec3);

// ============================================================
// Things (Bevy: Entity + a bundle of parts)
// ============================================================

/// A thing. Describe it with chained calls, one per part it has.
#[derive(Clone, Debug)]
pub struct Thing {
    name: &'static str,
    x: f32,
    y: f32,
    /// Depth, when the script said `at (x, y, z)`. Zero means "on the glass".
    z: f32,
    speed: Option<f32>,
    gravity: Option<f32>,
    size: Option<Vec2>,
    /// `Some(d)` when the thing is a box rather than a rectangle.
    depth: Option<f32>,
    color: Option<Color>,
    is_player: bool,
    is_ground: bool,
    spins: bool,
    edible: bool,
    text: Option<&'static str>,
    text_size: f32,
    /// Numbers a script named, for rules to read back (`p.lives`).
    fields: Vec<(&'static str, f64)>,
}

impl Thing {
    /// Make a thing. It starts with nothing but a name.
    pub fn new(name: &'static str) -> Self {
        Self {
            name,
            x: 0.0,
            y: 0.0,
            z: 0.0,
            speed: None,
            gravity: None,
            size: None,
            depth: None,
            color: None,
            is_player: false,
            is_ground: false,
            spins: false,
            edible: false,
            text: None,
            text_size: 22.0,
            fields: Vec::new(),
        }
    }

    /// Where it sits (top-left coordinates, y down).
    pub fn at(mut self, x: f32, y: f32) -> Self {
        self.x = x;
        self.y = y;
        self
    }

    /// Where it sits in space. Positive `z` is nearer the viewer.
    ///
    /// The same top-left coordinates as [`Thing::at`]; z is only how far in or
    /// out the thing is. Rules keep working on x and y, so depth never changes
    /// what a game *does* — only where you see it do it.
    pub fn at3(mut self, x: f32, y: f32, z: f32) -> Self {
        self.x = x;
        self.y = y;
        self.z = z;
        self
    }

    /// Part "moves": give it a walking speed.
    pub fn moves(mut self, speed: f32) -> Self {
        self.speed = Some(speed);
        self
    }

    /// Part "falls": gravity.
    pub fn falls(mut self, gravity: f32) -> Self {
        self.gravity = Some(gravity);
        self
    }

    /// Part "is a square".
    pub fn square(mut self, w: f32, h: f32, color: Color) -> Self {
        self.size = Some(Vec2::new(w, h));
        self.color = Some(color);
        self
    }

    /// Part "is a box": a rectangle with a thickness.
    ///
    /// A scene with one box in it is a 3D scene — the camera moves back and the
    /// world gets a light, because a box without a light is a silhouette. Nothing
    /// else in the game changes.
    pub fn cube(mut self, w: f32, h: f32, d: f32, color: Color) -> Self {
        self.size = Some(Vec2::new(w, h));
        self.depth = Some(d);
        self.color = Some(color);
        self
    }

    /// Part "is the player".
    pub fn player(mut self) -> Self {
        self.is_player = true;
        self
    }

    /// Part "does not move": ground. Others can stand on it.
    pub fn ground(mut self) -> Self {
        self.is_ground = true;
        self
    }

    /// Part "spins".
    pub fn spins(mut self) -> Self {
        self.spins = true;
        self
    }

    /// Part "edible": touched, it vanishes and scores a point.
    pub fn edible(mut self) -> Self {
        self.edible = true;
        self
    }

    /// Part "is text".
    pub fn text(mut self, content: &'static str) -> Self {
        self.text = Some(content);
        self
    }

    /// A number a script gave a thing by name, for rules to read back.
    ///
    /// The Bevy backend emits this for every spawn field that is not one of the
    /// named parts (`speed`, `fall`, …). Without it, `spawn Coin { lives: 3.0 }`
    /// generated Rust that did not compile — a bug hiding behind the fact that
    /// the bundled games happened to use only named parts.
    pub fn field(mut self, name: &'static str, value: f64) -> Self {
        self.fields.push((name, value));
        self
    }
}

// ============================================================
// The engine itself
// ============================================================

/// A game you can run. Describe it with chained calls, finish with `.run()`.
pub struct Kiwi {
    app: App,
    title: &'static str,
    size: Vec2,
    things: Vec<Thing>,
    rules: Vec<Box<dyn Rule>>,
    /// Rule rows compiled from `.kiwi` / `.kiwiwarp` / `.kiwistar`
    script: Vec<RuleRow>,
    /// The v3 rules: lowered operations, run by one interpreter.
    script_ir: Vec<ir::RuleIr>,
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
            script_ir: Vec::new(),
        }
    }

    /// How big the window is.
    pub fn size(mut self, w: f32, h: f32) -> Self {
        self.size = Vec2::new(w, h);
        self
    }

    /// Put a thing into the scene.
    pub fn thing(mut self, thing: Thing) -> Self {
        self.things.push(thing);
        self
    }

    /// Install one rule.
    pub fn rule<R: Rule>(mut self, rule: R) -> Self {
        // Hold on to it; the App is not built yet.
        self.rules.push(Box::new(rule));
        self
    }

    /// Install v3 rules — the lowered operations a `.kiwi` rule becomes.
    pub fn rules_ir(mut self, list: Vec<ir::RuleIr>) -> Self {
        self.script_ir.extend(list);
        self
    }

    /// Install a batch of v1 script rules (`.kiwi` and `.kiwiwarp` both compile to this).
    ///
    /// Difference from `.rule(...)`: `.rule()` needs a Rust system, while
    /// `.rules(...)` only fills a "when -> do" table, which a node editor can emit.
    pub fn rules(mut self, list: Vec<RuleRow>) -> Self {
        self.script.extend(list);
        self
    }

    /// Start. Nothing runs until this line.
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

        // settings
        self.app.insert_resource(WorldSize(self.size));
        self.app.insert_resource(Score::default());
        self.app.insert_resource(physics::Thuds::default());
        self.app
            .insert_resource(ClearColor(Color::srgb(0.949, 0.961, 0.984)));
        self.app.insert_resource(ThingsToSpawn(self.things.clone()));

        // Spawning the things is always the first thing that happens.
        self.app.add_systems(
            Startup,
            (born, audio::setup_sounds, audio::spawn_ears).chain(),
        );

        // Built-in behaviour, in the only order that is physically honest:
        // rules decide what a thing *wants* to do, then the solver finds out
        // what it *can* do, then the camera and the visuals catch up.
        self.app.insert_resource(audio::Sound::default());
        self.app.insert_resource(audio::KnockClocks::default());
        self.app.add_systems(
            Update,
            (
                parts::patrol,
                physics::integrate,
                parts::rescue,
                audio::move_ears,
                audio::hear_events,
                audio::play_echoes,
                follow,
                parts::spin,
            )
                .chain(),
        );

        // v3 rules: one interpreter, same as the browser's.
        if !self.script_ir.is_empty() {
            info!("v3 rules: {}", self.script_ir.len());
            self.app
                .insert_resource(ir::IrRules(self.script_ir.clone()));
            self.app.add_systems(
                Update,
                (ir::stash_keys, ir::run_rules)
                    .chain()
                    .before(physics::integrate),
            );
        }

        // Script rules: one table, one interpreter.
        if !self.script.is_empty() {
            info!("script rules: {}", self.script.len());
            self.app.insert_resource(RuleSet(self.script.clone()));
            self.app
                .add_systems(Update, dsl::run_rules.before(physics::integrate));
        }

        // Then the rules you wrote in Rust.
        for rule in self.rules.drain(..) {
            rule.install(&mut self.app);
            info!("rule installed: {}", rule.name());
        }

        self.app.run();
    }

    /// Skip the window; useful in tests.
    pub fn app(&mut self) -> &mut App {
        &mut self.app
    }
}

/// In a 3D scene the camera travels with the player. Without it, walking away
/// from the viewer shrinks the player into the distance, which is physics but
/// not a game.
fn follow(
    time: Res<Time>,
    world: Res<WorldSize>,
    player: Query<&Transform, With<Player>>,
    mut cam: Query<&mut Transform, (With<Camera3d>, Without<Player>)>,
) {
    let Ok(pt) = player.single() else {
        return;
    };
    let fov = 45f32.to_radians();
    let dist = (world.0.y * 0.5) / (fov * 0.5).tan();
    let k = 1.0 - (-7.0 * time.delta_secs()).exp();
    for mut t in &mut cam {
        t.translation.x += (pt.translation.x - t.translation.x) * k;
        t.translation.z += (dist + pt.translation.z - t.translation.z) * k;
    }
}

/// A temporary queue of things to spawn. Dropped once spawning is done.
#[derive(Resource)]
struct ThingsToSpawn(Vec<Thing>);

/// Build every queued thing.
fn born(
    mut commands: Commands,
    list: Res<ThingsToSpawn>,
    world: Res<WorldSize>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    // One box makes the whole scene 3D. The camera is pulled back exactly far
    // enough that a pixel at z = 0 is still a pixel: 2·d·tan(fov/2) == height.
    // So a 3D game can keep using the same coordinates as a flat one.
    let three_d = list.0.iter().any(|t| t.depth.is_some());
    let world_depth = list
        .0
        .iter()
        .filter_map(|t| t.depth)
        .fold(0.0_f32, f32::max);
    commands.insert_resource(WorldDepth(world_depth));
    if three_d {
        let fov = 45f32.to_radians();
        let dist = (world.0.y * 0.5) / (fov * 0.5).tan();
        commands.spawn((
            Camera3d::default(),
            Projection::Perspective(PerspectiveProjection { fov, ..default() }),
            Transform::from_xyz(0.0, 0.0, dist).looking_at(Vec3::ZERO, Vec3::Y),
            // Edge geometry is what a box is made of. At 1x MSAA every corner
            // of every crate is a staircase; 4x is four samples per pixel for
            // the one shape this engine draws.
            Msaa::Sample4,
            // A filmic curve, so a highlight rolls off instead of clipping to
            // white. Bevy's default already does this; naming it means a
            // change of default cannot silently flatten the lighting.
            Tonemapping::TonyMcMapface,
        ));
        // A box lit from nowhere is a silhouette. One key light, one sky.
        //
        // The light casts shadows in three cascades: near geometry gets a
        // sharp map, distant geometry gets a coarse one. One cascade for the
        // whole scene is either blurry up close or wasteful far away.
        commands.spawn((
            DirectionalLight {
                illuminance: 9_000.0,
                shadow_maps_enabled: true,
                ..default()
            },
            CascadeShadowConfigBuilder {
                num_cascades: 3,
                first_cascade_far_bound: 240.0,
                maximum_distance: 900.0,
                ..default()
            }
            .build(),
            Transform::from_xyz(0.4, 0.9, 1.2).looking_at(Vec3::ZERO, Vec3::Y),
        ));
        commands.insert_resource(GlobalAmbientLight {
            color: Color::WHITE,
            brightness: 320.0,
            ..default()
        });
    } else {
        commands.spawn(Camera2d);
    }

    let mut spawn_at: Option<Vec3> = None;
    // The thing before this one, for `tie:` — a chain is a row of crates each
    // holding the one above, and "above" is simply "spawned first".
    let mut last: Option<Entity> = None;

    for t in &list.0 {
        // Top-left coordinates -> centre-origin coordinates.
        // This is the only place the y flip happens.
        let size = t.size.unwrap_or(Vec2::ZERO);
        let pos = Vec3::new(
            t.x + size.x * 0.5 - world.0.x * 0.5,
            world.0.y * 0.5 - (t.y + size.y * 0.5),
            t.z,
        );

        let mut e = commands.spawn((ThingName(t.name), Transform::from_translation(pos)));
        // Every thing can be given a `zspeed` by a rule. flat games never set
        // it, so the component costs them one zero and one no-op per frame.
        e.insert(DepthVelocity::default());

        if let Some(s) = t.size {
            let color = t.color.unwrap_or(Color::WHITE);
            e.insert(BoxShape { size: s, color });
            match t.depth {
                // A box: real geometry, so it gets smaller/larger with z.
                Some(d) => {
                    e.insert(BoxDepth(d));
                    e.insert((
                        Mesh3d(meshes.add(Cuboid::new(s.x, s.y, d))),
                        MeshMaterial3d(materials.add(StandardMaterial {
                            base_color: color,
                            // A floor is rough; a crate catches a highlight.
                            // One roughness for everything is why a first 3D
                            // scene looks like plastic toys on plastic.
                            perceptual_roughness: if t.is_ground { 0.92 } else { 0.55 },
                            metallic: 0.0,
                            ..default()
                        })),
                    ));
                }
                // A rectangle: the flat world this engine came from.
                None => {
                    e.insert(Sprite::from_color(color, s));
                }
            }
        }
        if let Some(sp) = t.speed {
            e.insert(Speed(sp));
        }
        if let Some(g) = t.gravity {
            e.insert(Falling { gravity: g });
            // A body needs somewhere to keep its speed between frames. Without
            // this a crate re-accelerates from zero every frame and drifts down
            // as if the air were treacle.
            e.insert(Velocity::default());
        }
        // A thing that walks by itself. It needs somewhere to keep its speed,
        // exactly like a falling body does, so it gets a `Velocity` whether or
        // not it also falls.
        if let Some(speed) = t
            .fields
            .iter()
            .find(|(n, _)| *n == "walks")
            .map(|(_, v)| *v)
        {
            if speed > 0.0 {
                e.insert(Walks {
                    speed: speed as f32,
                    dir: 1.0,
                    started: false,
                });
                if t.gravity.is_none() {
                    e.insert(Velocity::default());
                }
            }
        }
        if t.is_player {
            e.insert((Player, Velocity::default(), Standing(false)));
            // Remember the spawn point, write it as a setting once every
            // thing exists. Only one player; the last one wins.
            spawn_at = Some(pos);
        }
        if t.is_ground {
            e.insert(Ground);
        }
        if t.spins {
            e.insert(Spins);
        }
        // A surface that gives. `soft: 0.8` on a floor means a crate landing on
        // it leaves a dent; `soft: 0` (the default) is the rigid box every
        // level had before this field existed.
        let give = t
            .fields
            .iter()
            .find(|(n, _)| *n == "soft")
            .map(|(_, v)| *v)
            .unwrap_or(0.0);
        if give > 0.0 && t.size.is_some() {
            e.insert(Soft::new(
                give as f32,
                [size.x, size.y, t.depth.unwrap_or(0.0)],
            ));
        }
        // A solid box that turns is the solver's business: a collision can
        // change its spin, and two systems writing one rotation is a bug
        // waiting for a slow frame. A welded box needs the same component even
        // when nothing asked it to spin, because a weld aligns two spins.
        let oriented = t
            .fields
            .iter()
            .any(|(n, v)| matches!(*n, "weld" | "hinge") && *v > 0.0);
        if (t.spins || oriented) && t.depth.is_some() && t.gravity.is_some() {
            e.insert(AngularVelocity(if t.spins { 1.8 } else { 0.0 }));
        }
        if t.edible {
            e.insert(Edible);
        }
        // A rope, if the script asked for one. `hangs:` is the length and the
        // hook is that far above the box's spawn point; `sway:` moves the hook
        // sideways, which is how a level starts something already swinging.
        if let Some(len) = t
            .fields
            .iter()
            .find(|(n, _)| *n == "hangs")
            .map(|(_, v)| *v)
        {
            if len > 0.0 {
                let sway = t
                    .fields
                    .iter()
                    .find(|(n, _)| *n == "sway")
                    .map(|(_, v)| *v)
                    .unwrap_or(0.0);
                // The hook is always exactly `len` away: `sway` says how far
                // to the side it is, so a level can hang something already out
                // of its arc and the rope is taut from the first frame.
                let len = len as f32;
                let sw = (sway as f32).clamp(-0.95 * len, 0.95 * len);
                let up = (len * len - sw * sw).max(0.0).sqrt();
                e.insert(Rope {
                    // `pos` is already in the solver's coordinates: y up.
                    pivot: pos + Vec3::new(sw, up, 0.0),
                    len,
                });
            }
        }
        // Tied to the thing spawned just before it. A number is the rope's
        // length, so `tie: 26` means "hold the previous box 26 px away", and
        // `rod: 26` means the same with something that pushes back.
        // A rope only pulls, a rod pulls and pushes, a spring is a force, a
        // weld fixes the whole relative pose, and a hinge fixes the pivot but
        // limits the turn: five words for one joint.
        let joint = ["tie", "rod", "spring", "weld", "hinge"]
            .iter()
            .find_map(|name| {
                t.fields
                    .iter()
                    .find(|(n, _)| n == name)
                    .filter(|(_, v)| *v > 0.0)
                    .map(|(n, v)| {
                        let kind = match *n {
                            "rod" => TieKind::Rod,
                            "spring" => TieKind::Spring,
                            "weld" => TieKind::Weld,
                            "hinge" => TieKind::Hinge,
                            _ => TieKind::Rope,
                        };
                        (kind, *v)
                    })
            });
        if let Some((kind, len)) = joint {
            // A door turns no more than a quarter revolution from its built
            // pose unless the level says otherwise. `limit:` is in degrees,
            // like every angle a person writes in a scene.
            let limit = t
                .fields
                .iter()
                .find(|(n, _)| *n == "limit")
                .map(|(_, v)| *v as f32)
                .filter(|v| v.is_finite() && *v >= 0.0)
                .unwrap_or(90.0)
                .to_radians();
            match last {
                Some(to) => {
                    e.insert(Tied {
                        to,
                        len: len as f32,
                        kind,
                        bearing: f32::NAN,
                        rel: 0.0,
                        limit,
                    });
                }
                None => warn!(
                    "{} is tied to nothing: `{}:` wants a thing before it",
                    t.name,
                    match kind {
                        TieKind::Rod => "rod",
                        TieKind::Spring => "spring",
                        TieKind::Rope => "tie",
                        TieKind::Weld => "weld",
                        TieKind::Hinge => "hinge",
                    }
                ),
            }
        }
        if !t.fields.is_empty() {
            let mut map = std::collections::BTreeMap::new();
            for (name, value) in &t.fields {
                map.insert((*name).to_string(), *value);
            }
            e.insert(Extra(map));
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

        last = Some(e.id());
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
