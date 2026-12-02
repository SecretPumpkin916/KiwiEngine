// Copyright (C) 2026 SecretPumpkin
// SPDX-License-Identifier: LicenseRef-RSL-1.0
// Licensed under the Reciprocal Source License (RSL) v1.0.
// Full terms in the LICENSE file at the project root.
// This is a source-available license, not an OSI-approved open source license.

//! # kiwi-script — the Kiwi language, and several ways out of it
//!
//! ## Two trees, on purpose, for now
//!
//! | Module | Is | Read by |
//! |---|---|---|
//! | [`v3`] | the language as it is meant to be: **a slice of Rust** | [`parse_file_v3`], the editor |
//! | [`ast`] | the v1 tree: a flat scene and a rule table | the five backends |
//!
//! v3 is the future, and its lexer and parser are finished. The backends still read
//! the v1 tree because re-pointing five generators at a tree full of real
//! expressions is the next job, not this one. Anything new should start at
//! [`v3::parse_file`]; `docs/LANG.md` is the specification.
//!
//! ## The three files
//!
//! | File | Adds | Still uses |
//! |---|---|---|
//! | `.kiwi` | `struct`, `const`, `fn`, `enum`, `use` | — |
//! | `.kiwiwarp` | `graph { node … link … }` | the same expressions |
//! | `.kiwistar` | `timeline { axis … span … }` | the same expressions |
//!
//! ## Why braces and not indentation
//!
//! Because a formatter, a diff, a merge tool and a text editor have to agree about
//! indentation for an indentation-sensitive language to work, and they never quite
//! do. With braces the tree is explicit, so tooling is a token stream away. There
//! is a test (`v3::tests::indentation_means_nothing`) that changes the whitespace of
//! a file and asserts the tree does not move.
//!
//! ## Usage (v3)
//!
//! ```
//! use kiwi_script::v3;
//!
//! let src = r#"
//! #[part]
//! struct Player { speed: f32 }
//!
//! #[rule("Steer")]
//! fn steer(keys: Res<Keys>) {
//!     if keys.held(Left) { go(-1.0); }
//! }
//! "#;
//! let (file, diagnostics) = v3::parse_file(src);
//! assert!(diagnostics.is_empty());
//! assert_eq!(file.structs().count(), 1);
//! ```
//!
//! ## Usage (v3, what every backend takes)
//!
//! ```
//! use kiwi_script::{compile_v3, Target};
//!
//! let files = vec![(
//!     "level.kiwi".to_string(),
//!     "#![scene(name = \"Demo\", window = (640, 360))]\n\
//!      use kiwi::prelude::*;\n\
//!      #[part]\n\
//!      struct Player { pos: Vec2, player: bool }\n"
//!         .to_string(),
//! )];
//! let build = compile_v3(&files, Target::Json);
//! assert!(build.ok(), "{:?}", build.diagnostics);
//! assert!(!build.code.is_empty());
//! ```

pub mod ast;
pub mod diag;
pub mod emit;
pub mod gen;
pub mod lexer;
pub mod parser;
pub mod v3;
pub mod vocab;

pub use ast::*;

/// Parse with the v3 language — the Rust-subset one. See [`v3`].
pub fn parse_file_v3(path: &str, src: &str) -> (v3::File, Vec<Diagnostic>) {
    let (file, mut diags) = v3::parse_file(src);
    // The tree does not carry the file name; the diagnostics do, because that is
    // what the editor needs to put a squiggle in the right file.
    for d in &mut diags {
        if d.file.is_empty() {
            d.file = path.to_string();
        }
    }
    (file, diags)
}
pub use diag::{Diagnostic, Severity};
pub use gen::{Artifact, Target};

use vocab::{all_spellings, canon};

/// One file in, diagnostics out. Everything a backend needs is added to `project`.
pub fn parse_file(path: &str, src: &str, project: &mut Project) -> Vec<Diagnostic> {
    let ext = path.rsplit('.').next().unwrap_or("");
    let mut out = match ext {
        "kiwi" => parser::parse_script(path, src, project),
        "kiwiwarp" => parser::parse_warp(path, src, project),
        "kiwistar" => parser::parse_star(path, src, project),
        _ => Vec::new(),
    };
    // The parser cannot always know the file name, so fill it in here rather than
    // threading the path through thirty call sites.
    for d in &mut out {
        if d.file.is_empty() {
            d.file = path.to_string();
        }
    }
    out
}

/// The result of one compile.
///
/// Errors do not stop generation: you get the best tree we could build *and* the
/// list of what is wrong with it. An editor wants both; so does a person.
#[derive(Debug, Clone)]
pub struct Build {
    pub target: Target,
    /// Every file this build produced, paths relative to the game directory.
    pub files: Vec<gen::Artifact>,
    /// The primary artifact's text. An HTML build has exactly one, and that is
    /// what a preview needs; a Godot build has three and this is `project.godot`.
    pub code: String,
    pub diagnostics: Vec<Diagnostic>,
}

impl Build {
    pub fn ok(&self) -> bool {
        !self.diagnostics.iter().any(Diagnostic::is_error)
    }

    pub fn errors(&self) -> impl Iterator<Item = &Diagnostic> {
        self.diagnostics.iter().filter(|d| d.is_error())
    }
}

/// Compile a v3 project into one build.
///
/// The pipeline is: parse every file → join them (`v3::program`) → lower the
/// statements to runtime operations (`v3::ir`) → hand that to a backend
/// (`emit`). Each step is checked before the next one runs, so a diagnostic has
/// the file and line it came from.
pub fn compile_v3(files: &[(String, String)], target: Target) -> Build {
    let (program, mut diagnostics) = v3::program::build(files);
    let (game, mut more) = v3::ir::lower(&program);
    diagnostics.append(&mut more);

    // Two of the five targets draw on a flat canvas. A box there is a square,
    // and saying so once is better than a picture that quietly lies.
    if game.is_3d() && matches!(target, Target::Godot | Target::Love) {
        diagnostics.push(
            Diagnostic::warn(
                "",
                1,
                1,
                1,
                format!(
                    "this target draws in 2D: the {} thing(s) with depth become flat squares",
                    game.things.iter().filter(|t| t.cube().is_some()).count()
                ),
            )
            .hint("bevy and html draw real boxes; godot and love have no 3D backend yet"),
        );
    }

    let artifacts = emit::build(&game, target);
    let code = artifacts
        .first()
        .map(|a| a.content.clone())
        .unwrap_or_default();
    Build {
        target,
        files: artifacts,
        code,
        diagnostics,
    }
}

/// Compile every file with the **v2** pipeline.
///
/// This is the pipeline the language had before `v3`, and the old tests still
/// pin its output. Nothing in the CLI calls it: `kiwi build`, `kiwi check`,
/// `kiwi run`, `kiwi export` and the editor's Build button all go through
/// [`compile_v3`]. It was called `compile` until an editor that reported 82
/// errors on a file `kiwi build` compiled cleanly showed what that name cost.
pub fn compile_legacy(files: &[(String, String)], target: Target) -> Build {
    let mut ordered: Vec<&(String, String)> = files.iter().collect();
    ordered.sort_by_key(|(path, _)| rank(path));

    let mut project = Project::default();
    let mut diagnostics = Vec::new();
    for (path, src) in ordered {
        diagnostics.extend(parse_file(path, src, &mut project));
    }
    diagnostics.extend(check(&project));

    let files = gen::build(&project, target);
    let code = files.first().map(|a| a.content.clone()).unwrap_or_default();
    Build {
        target,
        files,
        code,
        diagnostics,
    }
}

fn rank(path: &str) -> u8 {
    match path.rsplit('.').next().unwrap_or("") {
        "kiwi" => 0,
        "kiwiwarp" => 1,
        "kiwistar" => 2,
        _ => 3,
    }
}

/// Checks that need the whole project: a rule may name a thing that lives in
/// another file, and a timeline may name a graph that does not exist.
pub fn check(project: &Project) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    let things: Vec<&str> = project
        .scene
        .things
        .iter()
        .map(|t| t.name.as_str())
        .collect();

    if project.scene.things.is_empty() {
        out.push(
            Diagnostic::warn("<project>", 1, 1, 1, "this project has no things yet")
                .hint("add `thing Player at (100, 100)` and mark it `player`"),
        );
    } else if project.scene.things.iter().all(|t| !t.is_player) {
        out.push(
            Diagnostic::warn("<project>", 1, 1, 1, "no thing is marked `player`")
                .hint("rules say `Player`, which points at the thing marked `player`"),
        );
    }

    // duplicate names would silently share one identity
    let mut seen: Vec<&str> = Vec::new();
    for t in &project.scene.things {
        if seen.contains(&t.name.as_str()) {
            out.push(
                Diagnostic::error(
                    "<project>",
                    1,
                    1,
                    1,
                    format!("two things are called `{}`", t.name),
                )
                .hint("names are how rules refer to things, so they must be unique"),
            );
        } else {
            seen.push(&t.name);
        }
    }

    // rules naming things that do not exist
    let player = project.player_name();
    for rule in &project.scene.rules {
        let mut names = Vec::new();
        collect_when(&rule.when, &mut names);
        for d in &rule.run {
            collect_do(d, &mut names);
        }
        for name in names {
            if name.is_empty() || name == player || things.contains(&name.as_str()) {
                continue;
            }
            let near = diag::closest(&name, things.iter().copied());
            let mut d = Diagnostic::warn(
                rule.at.file.clone(),
                rule.at.line,
                1,
                1,
                format!(
                    "rule `{}` mentions `{name}`, which is not a thing",
                    rule.name
                ),
            );
            d = match near {
                Some(n) => d.hint(format!("did you mean `{n}`?")),
                None => d.hint(format!("things in this project: {}", things.join(", "))),
            };
            out.push(d);
        }
    }

    // graphs need a gate, and need to lead somewhere
    for warp in project.warps.values() {
        if warp.gate().is_none() {
            out.push(
                Diagnostic::error(
                    warp.at.file.clone(),
                    warp.at.line,
                    1,
                    1,
                    format!("graph `{}` has no `when` node", warp.name),
                )
                .hint("a graph needs exactly one gate to decide when it fires"),
            );
        }
        if warp.levers().is_empty() {
            out.push(
                Diagnostic::warn(
                    warp.at.file.clone(),
                    warp.at.line,
                    1,
                    1,
                    format!("graph `{}` does nothing", warp.name),
                )
                .hint("link the gate to at least one `do` node"),
            );
        }
    }

    // timelines must point at graphs that exist
    for star in project.stars.values() {
        for seg in &star.segments {
            if !project.warps.contains_key(&seg.uses) {
                let known: Vec<&str> = project.warps.keys().map(String::as_str).collect();
                let mut d = Diagnostic::error(
                    star.at.file.clone(),
                    star.at.line,
                    1,
                    1,
                    format!(
                        "timeline `{}` plays `{}`, which is not a graph",
                        star.name, seg.uses
                    ),
                );
                d = if known.is_empty() {
                    d.hint("this project has no `.kiwiwarp` graphs at all")
                } else {
                    d.hint(format!("graphs available: {}", known.join(", ")))
                };
                out.push(d);
            }
            if seg.to > star.length {
                out.push(
                    Diagnostic::warn(
                        star.at.file.clone(),
                        star.at.line,
                        1,
                        1,
                        format!(
                            "segment {}..{} runs past the end of the axis ({})",
                            seg.from, seg.to, star.length
                        ),
                    )
                    .hint("extend the axis or shorten the segment"),
                );
            }
        }
    }

    // a bare word that is nearly a keyword is almost always a typo
    for rule in &project.scene.rules {
        let mut names = Vec::new();
        collect_when(&rule.when, &mut names);
        for name in names {
            if name.is_empty() || things.contains(&name.as_str()) || name == player {
                continue;
            }
            if let Some(near) = diag::closest(&name, all_spellings()) {
                out.push(
                    Diagnostic::warn(
                        rule.at.file.clone(),
                        rule.at.line,
                        1,
                        1,
                        format!("`{name}` looks like a keyword"),
                    )
                    .hint(format!("did you mean `{}`?", canon(near))),
                );
            }
        }
    }

    out
}

fn collect_when(w: &When, out: &mut Vec<String>) {
    match w {
        When::Grounded(who) | When::Offscreen(who) => out.push(who.name("")),
        When::Hits(who, what) => {
            out.push(who.name(""));
            out.push(what.clone());
        }
        When::And(a, b) | When::Or(a, b) => {
            collect_when(a, out);
            collect_when(b, out);
        }
        _ => {}
    }
}

fn collect_do(d: &Do, out: &mut Vec<String>) {
    match d {
        Do::SetSpeed(who, _) | Do::Jump(who, _) | Do::Vanish(who) | Do::Respawn(who, _, _) => {
            out.push(who.name(""))
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EN: &str = r#"
scene "Test"
  window 800 x 450
  background #FFFFFF

  thing Player at (10, 20)
    moves 180
    falls 900
    square 24 x 24 #17A34A
    player

  thing Coin at (200, 100)
    square 16 x 16 #FFD34D
    edible

rule "Steer"
  when hold left -> Player.speed = -180
  when press space and Player.grounded -> Player.jump 500
  when Player.hits Coin -> Coin.vanish, score += 1, say "pop"
rule "Fall"
  when offscreen -> Player.respawn (10, 20)
"#;

    /// Same scene, same names, only the *keywords* translated. If the language
    /// changes nothing but the keywords, the two trees must be identical.
    const ZH: &str = r#"
场景 "Test"
  窗口 800 × 450
  背景 #FFFFFF

  东西 Player 放 (10, 20)
    会动 180
    会掉 900
    是方块 24 × 24 #17A34A
    是玩家

  东西 Coin 放 (200, 100)
    是方块 16 × 16 #FFD34D
    能吃

规则 "Steer"
  当 按住 ← → Player.速度 = -180
  当 按下 空格 并且 Player.站在地上 → Player.往上跳 500
  当 Player.碰到 Coin → Coin.消失, 分数 + 1, 说 "pop"
规则 "Fall"
  当 掉出屏幕 → Player.回到 (10, 20)
"#;

    const ZH_FULL: &str = r#"
场景 「测试」
  东西 玩家 放 (0, 0)
    是玩家
  东西 金币 放 (50, 50)
    能吃
规则 「吃」
  当 碰到 金币 → 金币.消失, 分数 + 1
"#;

    fn one(src: &str) -> Build {
        compile_legacy(&[("scene.kiwi".to_string(), src.to_string())], Target::Bevy)
    }

    #[test]
    fn clean_script_has_no_diagnostics() {
        let b = one(EN);
        assert!(b.diagnostics.is_empty(), "{:?}", b.diagnostics);
    }

    #[test]
    fn keywords_translate_but_semantics_do_not() {
        let en = one(EN);
        let zh = one(ZH);
        assert_eq!(
            en.code, zh.code,
            "the same project must compile the same way"
        );
    }

    #[test]
    fn a_fully_chinese_script_still_works() {
        let b = one(ZH_FULL);
        assert!(b.ok(), "{:?}", b.diagnostics);
        assert!(b.code.contains("When::Hits(\"玩家\", \"金币\")"));
        assert!(b.code.contains("Do::Vanish(\"金币\")"));
    }

    #[test]
    fn implicit_player_resolves_to_the_marked_thing() {
        let b = one(EN);
        assert!(b.code.contains("When::Hits(\"Player\", \"Coin\")"));
        assert!(b.code.contains("When::Press(Key::Space)"));
        assert!(b.code.contains("When::And("));
    }

    #[test]
    fn every_spelling_maps_to_one_key() {
        for (key, aliases) in vocab::VOCAB {
            for a in *aliases {
                assert_eq!(canon(a), *key, "`{a}` should mean `{key}`");
            }
        }
        // and no spelling is claimed twice
        let mut seen: Vec<&str> = Vec::new();
        for (_, aliases) in vocab::VOCAB {
            for a in *aliases {
                assert!(!seen.contains(a), "`{a}` is claimed by two keys");
                seen.push(a);
            }
        }
    }

    #[test]
    fn errors_point_at_the_right_line_and_column() {
        let src = "scene \"x\"\n  thing Player at (10, 10)\n    move 3\n";
        let b = one(src);
        let d = b.errors().next().expect("one error");
        assert_eq!(d.line, 3, "{d:?}");
        assert_eq!(d.col, 5, "{d:?}");
        assert!(d.message.contains("unknown word"), "{}", d.message);
        assert!(
            d.hint.as_deref().unwrap_or("").contains("did you mean"),
            "an unknown word deserves a guess"
        );
    }

    #[test]
    fn a_missing_arrow_is_reported_once_with_a_hint() {
        let src = "rule \"a\"\n  when hold left Player.speed = 1\n";
        let b = one(src);
        let d = b.errors().next().expect("one error");
        assert!(d.message.contains("no `->`"), "{}", d.message);
        assert_eq!(d.line, 2);
    }

    #[test]
    fn several_errors_are_reported_at_once() {
        let src = "scene \"x\"\n  thing Player at (10, 10)\n    move 3\n  thing Other at (1, 1)\n    fall 4\n";
        let b = one(src);
        assert_eq!(
            b.errors().count(),
            2,
            "a compiler should not stop at the first"
        );
    }

    #[test]
    fn warp_and_star_compose_with_time() {
        let files = vec![
            ("scene.kiwi".to_string(), EN.to_string()),
            (
                "jump.kiwiwarp".to_string(),
                "warp \"Jumping\"\n  node gate when press space @ 120 80\n  node lift do Player.jump 520 @ 380 80\n  link gate -> lift\n"
                    .to_string(),
            ),
            (
                "level1.kiwistar".to_string(),
                "star \"Level 1\"\n  axis 0 12\n  segment 0 4 use \"Jumping\"\n".to_string(),
            ),
        ];
        let b = compile_legacy(&files, Target::Bevy);
        assert!(b.ok(), "{:?}", b.diagnostics);
        assert!(b.code.contains("When::InTime(0.00, 4.00)"));
    }

    #[test]
    fn timeline_pointing_at_a_missing_graph_fails_loudly() {
        let files = vec![
            ("scene.kiwi".to_string(), EN.to_string()),
            (
                "level1.kiwistar".to_string(),
                "star \"L\"\n  axis 0 12\n  segment 0 4 use \"Nope\"\n".to_string(),
            ),
        ];
        let b = compile_legacy(&files, Target::Bevy);
        assert!(!b.ok());
        let d = b.errors().next().unwrap();
        assert!(d.message.contains("not a graph"), "{}", d.message);
    }

    #[test]
    fn html_target_is_a_whole_page() {
        let b = compile_legacy(&[("scene.kiwi".to_string(), EN.to_string())], Target::Html);
        assert!(b.ok(), "{:?}", b.diagnostics);
        assert!(b.code.starts_with("<!doctype html>"));
        assert!(b.code.contains("requestAnimationFrame"));
        assert!(b.code.contains("\"name\":\"Player\""));
    }

    #[test]
    fn each_engine_target_produces_a_whole_project() {
        let files = vec![("scene.kiwi".to_string(), EN.to_string())];

        let godot = compile_legacy(&files, Target::Godot);
        assert!(godot.ok(), "{:?}", godot.diagnostics);
        let paths: Vec<&str> = godot.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths.len(), 3);
        assert!(paths.contains(&"dist/godot/project.godot"));
        assert!(paths.contains(&"dist/godot/main.tscn"));
        assert!(paths.contains(&"dist/godot/main.gd"));
        let script = godot
            .files
            .iter()
            .find(|f| f.path.ends_with("main.gd"))
            .unwrap();
        assert!(script.content.starts_with("extends Node2D"));
        assert!(script.content.contains(r#""t": "hits""#));

        let love = compile_legacy(&files, Target::Love);
        assert!(love.ok(), "{:?}", love.diagnostics);
        let main = love
            .files
            .iter()
            .find(|f| f.path.ends_with("main.lua"))
            .unwrap();
        assert!(main.content.contains("function love.update"));
        assert!(main.content.contains(r#"t = "hits""#));
        assert!(love.files.iter().any(|f| f.path.ends_with("conf.lua")));
    }

    #[test]
    fn json_target_is_balanced() {
        let b = compile_legacy(&[("scene.kiwi".to_string(), EN.to_string())], Target::Json);
        assert!(b.ok());
        assert!(b.code.contains("\"format\": \"kiwi-ir\""));
        assert!(b.code.contains("\"t\":\"hits\""));
        // cheapest structural check without pulling a JSON parser into this crate
        for (open, close) in [('{', '}'), ('[', ']')] {
            let o = b.code.matches(open).count();
            let c = b.code.matches(close).count();
            assert_eq!(o, c, "{open}{close} unbalanced");
        }
    }
}
