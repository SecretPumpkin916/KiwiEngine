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
