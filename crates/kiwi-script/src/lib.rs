//! # kiwi-script — a small language for 2D games, and several ways out of it
//!
//! | File | For people who | Looks like |
//! |---|---|---|
//! | `.kiwi` | like typing | a plain-text scene + rule script |
//! | `.kiwiwarp` | like dragging wires | nodes and links |
//! | `.kiwistar` | like timelines | a flow chart over a time axis |
//!
//! All three parse into one tree ([`Project`]), and the tree has three backends
//! ([`Target`]): Bevy Rust, one self-contained HTML file, or JSON for your own
//! tools. The language is not tied to the engine — that is the point of having a
//! tree in the middle.
//!
//! ## English is the canonical language
//!
//! The parser never compares raw words. Every token goes through [`vocab::VOCAB`],
//! which maps *any* language's spelling onto one canonical English key:
//!
//! ```text
//! "场景"  ─┐
//! "szene" ─┼─>  "scene"
//! "scene" ─┘
//! ```
//!
//! A Chinese studio writes `场景/东西/规则`, an English studio writes
//! `scene/thing/rule`, and both produce byte-identical output. Adding a language
//! is adding a string to the table; the parser does not change.
//!
//! ## Why comments are `//` and not `#`
//!
//! Because `#` is reserved for colours: `#5B7CFA` has to survive as a colour, not
//! be eaten as a comment. `//` happens to be Rust's comment too, which keeps the
//! "it is real Rust underneath" promise.
//!
//! ## Usage
//!
//! ```
//! use kiwi_script::{compile, Target};
//!
//! let files = vec![(
//!     "scene.kiwi".to_string(),
//!     "scene \"Demo\"\n  thing Player at (10, 10)\n    square 20 x 20 #17A34A\n    player\n".to_string(),
//! )];
//! let build = compile(&files, Target::Json);
//! assert!(build.ok());
//! assert!(build.code.contains("\"format\": \"kiwi-ir\""));
//! ```

pub mod ast;
pub mod diag;
pub mod gen;
pub mod lexer;
pub mod parser;
pub mod vocab;

pub use ast::*;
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

/// Compile every file into one build.
///
/// Files are ordered `.kiwi`, `.kiwiwarp`, `.kiwistar`, because a timeline refers
/// to a graph and a graph may refer to things from the scene.
pub fn compile(files: &[(String, String)], target: Target) -> Build {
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
        compile(&[("scene.kiwi".to_string(), src.to_string())], Target::Bevy)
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
        let b = compile(&files, Target::Bevy);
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
        let b = compile(&files, Target::Bevy);
        assert!(!b.ok());
        let d = b.errors().next().unwrap();
        assert!(d.message.contains("not a graph"), "{}", d.message);
    }

    #[test]
    fn html_target_is_a_whole_page() {
        let b = compile(&[("scene.kiwi".to_string(), EN.to_string())], Target::Html);
        assert!(b.ok(), "{:?}", b.diagnostics);
        assert!(b.code.starts_with("<!doctype html>"));
        assert!(b.code.contains("requestAnimationFrame"));
        assert!(b.code.contains("\"name\":\"Player\""));
    }

    #[test]
    fn each_engine_target_produces_a_whole_project() {
        let files = vec![("scene.kiwi".to_string(), EN.to_string())];

        let godot = compile(&files, Target::Godot);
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

        let love = compile(&files, Target::Love);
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
        let b = compile(&[("scene.kiwi".to_string(), EN.to_string())], Target::Json);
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
