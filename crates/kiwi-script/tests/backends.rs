//! One project, five targets, all of them real.
//!
//! The point of this test is not that the output is pretty. It is that a single
//! `.kiwi` source reaches every backend and produces something a tool would
//! accept: Rust that names the right APIs, JavaScript that carries the rules,
//! GDScript with tabs, Lua that `luac` could parse, and JSON that parses.
//!
//! If any of the five quietly stops being generated, this fails.

use kiwi_script::{compile_v3, Target};

const LEVEL: &str = r##"
#![scene(name = "Test Level", window = (800, 600), background = "#101820")]

#[part]
struct Player { pos: Vec2, speed: f32, fall: f32, body: Square, player: bool }

#[part]
struct Coin { pos: Vec2, body: Square, edible: bool }

spawn Player at (40.0, 40.0) {
    speed: 200.0,
    fall: 800.0,
    body: Square { w: 24.0, h: 24.0, color: "#17A34A" },
    player: true,
};

spawn Coin at (300.0, 300.0) {
    body: Square { w: 12.0, h: 12.0, color: "#FFD34D" },
    edible: true,
};

#[rule("Steer")]
fn steer(keys: Res<Keys>, q: Query<&mut Player>) {
    for p in &mut q {
        if keys.held(Left) { p.speed = -200.0; }
        else { p.speed = 200.0; }
    }
}

#[rule("Eat")]
fn eat(coins: Query<&mut Coin>, players: Query<&mut Player>) {
    for coin in &mut coins {
        for hero in &mut players {
            if near(coin, hero, 20.0) {
                vanish(coin);
                add_score(1);
            }
        }
    }
}
"##;

fn build(target: Target) -> kiwi_script::Build {
    let files = vec![("level.kiwi".to_string(), LEVEL.to_string())];
    let b = compile_v3(&files, target);
    assert!(
        b.ok(),
        "{:?} reported errors: {:#?}",
        target,
        b.errors().collect::<Vec<_>>()
    );
    b
}

#[test]
fn every_target_is_produced() {
    for target in Target::all() {
        let b = build(target);
        assert!(!b.files.is_empty(), "{} produced nothing", target.name());
        assert!(
            b.files.iter().all(|f| !f.content.trim().is_empty()),
            "{} produced an empty file",
            target.name()
        );
        assert_eq!(
            b.files[0].path,
            target.primary_path(),
            "{} puts its main file somewhere else",
            target.name()
        );
    }
}

#[test]
fn bevy_names_the_api_it_actually_calls() {
    let b = build(Target::Bevy);
    let code = &b.code;
    // The builder, the scene, and the rules as data.
    assert!(code.contains("Kiwi::new(\"Test Level\")"), "{code}");
    assert!(code.contains(".at(40.0, 40.0)"), "{code}");
    assert!(code.contains(".moves(200.0)"), "{code}");
    assert!(code.contains(".falls(800.0)"), "{code}");
    assert!(code.contains("Color::srgb("), "{code}");
    assert!(code.contains(".rules_ir(vec!["), "{code}");
    assert!(code.contains("Op::ForEach"), "{code}");
    assert!(code.contains("RuleIr { name: \"Eat\""), "{code}");
    // And it must not leave a v1 rule table behind.
    assert!(!code.contains("RuleRow"), "old rule table leaked:\n{code}");
}

#[test]
fn html_carries_the_rules_and_runs_them() {
    let b = build(Target::Html);
    let code = &b.code;
    assert!(code.starts_with("<!doctype html>"), "not a page");
    assert!(
        code.contains("\"part\":\"Player\""),
        "no things in the data"
    );
    assert!(code.contains("\"op\":\"each\""), "no rule body in the data");
    // The interpreter that walks them has to be in the same file, or it is not
    // one file you can double-click.
    assert!(code.contains("function run(ops, env)"), "no interpreter");
    assert!(code.contains("function step(dt)"), "no frame");
}

#[test]
fn gdscript_is_tab_indented_and_has_the_rules() {
    let b = build(Target::Godot);
    let main = b
        .files
        .iter()
        .find(|f| f.path.ends_with("main.gd"))
        .expect("main.gd");
    assert!(main.content.contains("extends Node2D"));
    assert!(main.content.contains("func rule_Steer():"));
    assert!(main.content.contains("key_held(\"left\")"));
    // Mixing spaces and tabs is a parse error in Godot, not a style choice.
    let bad_indent = main.content.lines().any(|l| {
        l.starts_with("    ") && l.trim_start().starts_with(char::is_alphabetic) && l.contains('=')
    });
    assert!(!bad_indent, "a line is space-indented in a tab file");
    assert!(
        b.files.iter().any(|f| f.path.ends_with("project.godot")),
        "a Godot project needs project.godot"
    );
    assert!(
        b.files.iter().any(|f| f.path.ends_with("main.tscn")),
        "a Godot project needs a scene to open"
    );
}

#[test]
fn lua_has_no_rust_comments() {
    let b = build(Target::Love);
    let main = b
        .files
        .iter()
        .find(|f| f.path.ends_with("main.lua"))
        .expect("main.lua");
    assert!(main.content.contains("function love.draw()"));
    assert!(main.content.contains("local function rule_Steer()"));
    assert!(
        !main.content.contains("//"),
        "a Lua file with `//` comments will not load"
    );
    assert!(
        main.content.contains("-- rule: Steer"),
        "comments should be --"
    );
}

#[test]
fn json_is_a_document_not_a_string() {
    let b = build(Target::Json);
    let code = &b.code;
    assert!(code.trim_start().starts_with('{'), "not an object");
    assert!(code.contains("\"format\": \"kiwi-ir\""));
    assert!(code.contains("\"language\": \"v3\""));
    // Balanced braces and brackets: the whole thing is hand-written, so this is
    // the cheapest check that the writer did not drop one.
    let open = code.matches('{').count() as i64 + code.matches('[').count() as i64;
    let close = code.matches('}').count() as i64 + code.matches(']').count() as i64;
    assert_eq!(open, close, "unbalanced JSON");
}

#[test]
fn a_written_rule_that_cannot_be_lowered_says_where() {
    let files = vec![(
        "bad.kiwi".to_string(),
        "#![scene(name = \"X\")]\n\n#[rule(\"R\")]\nfn r() {\n    let v = vec![1, 2];\n}\n"
            .to_string(),
    )];
    let b = compile_v3(&files, Target::Html);
    let e = b.errors().next().expect("a diagnostic");
    assert!(e.message.contains("vec"), "{}", e.message);
    assert_eq!(e.line, 5);
}

// ============================================================
// The two Kiwi-specific files, in every target
// ============================================================

const HOP_LEVEL: &str = r##"
#![scene(name = "Hop Test", window = (800, 600))]

#[part]
struct Player { pos: Vec2, fall: f32, vy: f32, on_ground: bool, body: Square, player: bool }

spawn Player at (40.0, 40.0) {
    fall: 800.0,
    body: Square { w: 24.0, h: 24.0, color: "#17A34A" },
    player: true,
};
"##;

const HOP_GRAPH: &str = r##"
graph "Hop" for Player {
    node gate when keys.pressed(Space) && self.on_ground @ (120.0, 80.0);
    node lift do { self.vy = -600.0; } @ (380.0, 80.0);
    link gate -> lift;
}
"##;

const HOP_STAR: &str = r##"
timeline "Act 1" {
    axis 0.0 .. 12.0;
    span 0.0 .. 12.0 { warp "Hop"; }
}
"##;

#[test]
fn a_graph_for_a_part_reaches_every_target_as_one_loop() {
    let files = vec![
        ("level.kiwi".to_string(), HOP_LEVEL.to_string()),
        ("hop.kiwiwarp".to_string(), HOP_GRAPH.to_string()),
        ("act1.kiwistar".to_string(), HOP_STAR.to_string()),
    ];

    let bevy = compile_v3(&files, Target::Bevy);
    assert!(bevy.ok(), "{:#?}", bevy.diagnostics);
    assert!(
        bevy.code.contains("var: \"self\".into()"),
        "bevy lost the loop variable:\n{}",
        bevy.code
    );
    // One rule, not a standing one plus a timed one: that would run the jump
    // twice a frame and nothing in the source would say why.
    assert_eq!(
        bevy.code.matches("name: \"Hop").count(),
        1,
        "the graph became more than one rule:\n{}",
        bevy.code
    );

    let godot = compile_v3(&files, Target::Godot);
    assert!(godot.ok(), "{:#?}", godot.diagnostics);
    let gd = &godot
        .files
        .iter()
        .find(|f| f.path.ends_with("main.gd"))
        .expect("main.gd")
        .content;
    assert!(
        gd.contains("for _self in"),
        "`self` is a GDScript keyword; the loop variable has to be renamed:\n{gd}"
    );
    assert!(
        !gd.contains("for self in"),
        "GDScript will not parse `for self in`"
    );

    let html = compile_v3(&files, Target::Html);
    assert!(html.ok(), "{:#?}", html.diagnostics);
    assert!(
        html.code.contains("\"as\":\"self\""),
        "html lost the loop binding"
    );

    let love = compile_v3(&files, Target::Love);
    assert!(love.ok(), "{:#?}", love.diagnostics);
    let lua = &love
        .files
        .iter()
        .find(|f| f.path.ends_with("main.lua"))
        .expect("main.lua")
        .content;
    assert!(
        lua.contains("for _, self in ipairs(query(\"Player\"))"),
        "lua lost the loop"
    );
}

/// A box, a depth, and five targets: the two that can draw it must, and the
/// three that cannot must say so rather than draw a lie.
const BOX: &str = r##"
#![scene(name = "Boxes", window = (960, 540), background = "#101820")]

#[part]
struct Player { pos: Vec2, zspeed: f32, fall: f32, body: Cube, player: bool }

spawn Player at (100.0, 100.0, 60.0) {
    zspeed: 0.0,
    fall: 900.0,
    body: Cube { w: 40.0, h: 40.0, d: 40.0, color: "#4C8DFF" },
    player: true,
};

#[rule("Steer")]
fn steer(keys: Res<Keys>, q: Query<&mut Player>) {
    for p in &mut q {
        if keys.held(Up) { p.zspeed = 220.0; }
        else if keys.held(Down) { p.zspeed = -220.0; }
        else { p.zspeed = 0.0; }
    }
}

#[rule("Hop")]
fn hop(keys: Res<Keys>, q: Query<&mut Player>) {
    for p in &mut q { if keys.pressed(Space) { p.vy = -600.0; } }
}
"##;

fn build_box(target: Target) -> kiwi_script::Build {
    compile_v3(&[("level.kiwi".to_string(), BOX.to_string())], target)
}

#[test]
fn a_cube_is_a_box_in_space() {
    let bevy = build_box(Target::Bevy);
    assert!(bevy.ok(), "{:#?}", bevy.diagnostics);
    assert!(
        bevy.code.contains(".cube(40.0, 40.0, 40.0,"),
        "the native build has no box: {}",
        bevy.code
    );
    assert!(
        bevy.code.contains(".at3(100.0, 100.0, 60.0)"),
        "the depth never reached the native build: {}",
        bevy.code
    );

    let json = build_box(Target::Json);
    assert!(json.code.contains("\"is3d\": true"), "{}", json.code);
    assert!(json.code.contains("\"z\": 60"), "{}", json.code);

    let html = build_box(Target::Html);
    assert!(html.ok(), "{:#?}", html.diagnostics);
    assert!(html.code.contains("\"is3d\":true"), "{}", html.code);
    assert!(
        html.code.contains("function drawBox"),
        "the browser has no way to draw a box"
    );
}

#[test]
fn love_says_it_only_projects_boxes() {
    let b = build_box(Target::Love);
    assert!(b.ok(), "{:#?}", b.diagnostics);
    assert!(
        b.diagnostics
            .iter()
            .any(|d| d.message.contains("no 3D GPU")),
        "LÖVE drew a box and said nothing: {:#?}",
        b.diagnostics
    );
    let lua = &b
        .files
        .iter()
        .find(|f| f.path.ends_with("main.lua"))
        .expect("main.lua")
        .content;
    assert!(lua.contains("draw_box"), "no projected box in Lua");
    assert!(lua.contains("camX"), "no camera follow in Lua");
}

#[test]
fn godot_builds_a_real_3d_scene() {
    let b = build_box(Target::Godot);
    assert!(b.ok(), "{:#?}", b.diagnostics);
    assert!(
        !b.diagnostics
            .iter()
            .any(|d| d.message.contains("no 3D GPU")),
        "Godot has a 3D scene now: {:#?}",
        b.diagnostics
    );
    let gd = &b
        .files
        .iter()
        .find(|f| f.path.ends_with("main.gd"))
        .expect("main.gd")
        .content;
    assert!(gd.contains("extends Node3D"), "{}", gd);
    assert!(gd.contains("BoxMesh"), "no geometry in Godot");
    assert!(
        gd.contains("$Camera3D.position.z"),
        "no camera follow in Godot"
    );
    let scene = &b
        .files
        .iter()
        .find(|f| f.path.ends_with("main.tscn"))
        .expect("main.tscn")
        .content;
    assert!(scene.contains("Camera3D"), "{}", scene);
    assert!(scene.contains("DirectionalLight3D"), "{}", scene);
}

#[test]
fn depth_is_something_a_player_can_do() {
    let html = build_box(Target::Html);
    assert!(
        html.code.contains("function solveWorld"),
        "the browser has no solver"
    );
    assert!(
        html.code.contains("function resolvePair"),
        "the browser has no contact solver"
    );
    assert!(
        html.code.contains("Math.ceil(dt / MAX_STEP)"),
        "the browser solves a whole frame at once, so a fast fall tunnels"
    );
    assert!(
        html.code.contains("a.inv"),
        "the browser has no masses, so a crate cannot be pushed"
    );
    assert!(
        html.code.contains("camX +="),
        "the browser camera does not follow"
    );
    assert!(
        html.code.contains("var dz"),
        "near() ignores depth in the browser"
    );
    assert!(
        html.code.contains("<kbd>W</kbd>"),
        "the keys hint forgets depth"
    );

    let bevy = build_box(Target::Bevy);
    assert!(
        bevy.code.contains("zspeed"),
        "the native build lost the depth speed: {}",
        bevy.code
    );
}

#[test]
fn depth_has_edges_and_boxes_turn() {
    let html = build_box(Target::Html);
    assert!(
        html.code.contains("depthWorld"),
        "the browser has no depth bounds"
    );
    assert!(
        html.code.contains("var lim = G.depthWorld / 2"),
        "nothing stops walking out"
    );
    assert!(
        html.code.contains("Math.cos(e.angle || 0)"),
        "a spinning box still looks flat"
    );
    assert!(
        html.code.contains("var spanY = a.h[1] + b.h[1]"),
        "collision ignores depth"
    );
}

#[test]
fn the_browser_has_light_and_sound() {
    let html = build_box(Target::Html);

    // Light: a real normal per face, a highlight, and haze with distance.
    assert!(html.code.contains("function lit"), "no lighting model");
    assert!(
        html.code.contains("Math.pow(s, 28)"),
        "no specular term: every face is flat"
    );
    assert!(
        html.code.contains("0.28 + 0.14 * normal[1]"),
        "no hemisphere ambient: the underside of a box is as bright as its top"
    );

    // Sound: inverse-square attenuation, stereo placement, and three events.
    assert!(html.code.contains("function hear"), "no sound");
    assert!(
        html.code.contains("1 + Math.pow(d / REF_DISTANCE, 2)"),
        "attenuation is not inverse square"
    );
    assert!(
        html.code.contains("createStereoPanner"),
        "no panning: a sound on the left arrives in the middle"
    );
    assert!(
        html.code.contains("'soft' : 'land'"),
        "landing is silent: the soft/land dispatch is gone"
    );
    assert!(
        html.code.contains("var SOFT ="),
        "a giving surface has no voice"
    );
    assert!(html.code.contains("hear('bite'"), "a coin is silent");
    assert!(html.code.contains("hear('jump'"), "jumping is silent");

    // And the browser must not page in an audio file: there is none.
    assert!(
        !html.code.contains("new Audio("),
        "sound came from a file after all"
    );
}

#[test]
fn the_browser_has_masses_and_a_wall_between_you_and_a_sound() {
    let html = build_box(Target::Html);

    // Multi-body: masses, iterations, and the pair solver.
    assert!(html.code.contains("function solveWorld"), "no world solver");
    assert!(
        html.code.contains("ITER = 4"),
        "one pass cannot hold a stack together"
    );
    assert!(
        html.code.contains("e.fields.mass"),
        "crates all weigh the same, so nothing can be pushed"
    );
    assert!(
        html.code.contains("var d = Math.max(0, 1 - b.drag * h)"),
        "no friction: a shoved crate slides forever"
    );

    // Acoustics: a wall quiets a sound, removes its treble, and lets some of it
    // round the edge — the same model as `kiwi-core::acoustics`, transcribed.
    assert!(
        html.code.contains("function acoustics"),
        "sound passes through walls"
    );
    assert!(
        html.code.contains("WALL_THICKNESS"),
        "occlusion counts walls instead of measuring the path through them"
    );
    assert!(
        html.code.contains("/ BEND"),
        "no diffraction: sound stops dead at an edge"
    );
    assert!(
        html.code.contains("solid * bend"),
        "the way round a wall does not reach the ear"
    );
    assert!(
        html.code.contains("createBiquadFilter"),
        "no low-pass, so an occluded sound keeps its treble"
    );
    assert!(
        html.code.contains("createConvolver"),
        "no reverb: every sound happens inside your ear"
    );
}
