//! # Kiwi v3 — a cut-down Rust, and nothing else
//!
//! The v1 language invented its own words (`thing`, `rule`, `when … -> …`). That
//! was fine for a demo and wrong for a tool: nobody wants a fourth scripting
//! language to learn, and every word we invented was a word the editor, the
//! highlighter, the formatter and the docs each had to learn too.
//!
//! v3 throws that away and keeps one promise:
//!
//! > **A `.kiwi` file is a Rust file.** Not "Rust-like". A subset of Rust, using
//! > Rust's tokens, Rust's blocks, Rust's expressions — so anything you already
//! > know about Rust is true here, and the Bevy backend can pass your code
//! > through to `rustc` without translating it.
//!
//! ## The three rules
//!
//! 1. **Braces, never indentation.** A block is `{ … }`. Indentation is for
//!    humans; the parser never looks at it. Change the whitespace of a file and
//!    the tree must be identical — there is a test for exactly that.
//! 2. **One grammar, three files.** `.kiwi` uses `struct`/`const`/`fn`. The two
//!    visual formats add `graph` and `timeline` items and then fill them with the
//!    *same* expressions, parsed by the *same* code. There is no second parser.
//! 3. **What is removed is removed out loud.** Lifetimes, traits, generics on
//!    declarations, macros, `unsafe`, `async`. Each one has a message that says
//!    what to write instead, because "syntax error" is not a lesson.
//!
//! ## What a game looks like now
//!
//! ```rust,ignore
//! #![scene(name = "Level 1", window = (960, 540), background = "#F2F5FB")]
//! use kiwi::prelude::*;
//!
//! #[part]
//! struct Player {
//!     pos: Vec2,
//!     speed: f32,
//!     body: Square,
//!     player: bool,
//! }
//!
//! const PLAYER: Player = Player {
//!     pos: (100.0, 100.0),
//!     speed: 220.0,
//!     body: Square { w: 24.0, h: 24.0, color: "#17A34A" },
//!     player: true,
//! };
//!
//! #[rule("Steer")]
//! fn steer(keys: Res<Keys>, q: Query<&mut Speed>) {
//!     for mut s in &mut q {
//!         if keys.held(Left) {
//!             s.0 = -220.0;
//!         } else if keys.held(Right) {
//!             s.0 = 220.0;
//!         } else {
//!             s.0 = 0.0;
//!         }
//!     }
//! }
//! ```
//!
//! That is a `const` in Rust, a `struct` in Rust, and a Bevy system in Rust. The
//! compiler's job is not to translate it. The compiler's job is to *check* it, to
//! pull the scene out of it, and to make the same tree playable in a browser.

pub mod ir;
pub mod lex;
pub mod names;
pub mod parse;
pub mod program;
pub mod syntax;

pub use lex::{lex, Tok, Token};
pub use parse::parse_file;
pub use syntax::*;

#[cfg(test)]
mod tests {
    use super::*;

    const LEVEL: &str = r##"
#![scene(name = "Level 1", window = (960, 540), background = "#F2F5FB")]
use kiwi::prelude::*;

#[part]
struct Player {
    pos: Vec2,
    speed: f32,
    fall: f32,
    body: Square,
    player: bool,
}

#[part]
struct Coin {
    pos: Vec2,
    body: Square,
    edible: bool,
}

const PLAYER: Player = Player {
    pos: (100.0, 100.0),
    speed: 220.0,
    fall: 900.0,
    body: Square { w: 24.0, h: 24.0, color: "#17A34A" },
    player: true,
};

const COIN: Coin = Coin {
    pos: (200.0, 100.0),
    body: Square { w: 16.0, h: 16.0, color: "#FFD34D" },
    edible: true,
};

#[rule("Steer")]
fn steer(keys: Res<Keys>, mut q: Query<&mut Speed>) {
    for mut s in &mut q {
        if keys.held(Left) {
            s.0 = -220.0;
        } else if keys.held(Right) {
            s.0 = 220.0;
        } else {
            s.0 = 0.0;
        }
    }
}

#[rule("Jump")]
fn jump(keys: Res<Keys>, mut q: Query<(&mut Pos, &mut Speed)>) {
    let height = 520.0;
    if keys.pressed(Space) && q.grounded() {
        q.jump(height);
        say("pop!");
    }
}
"##;

    const GRAPH: &str = r#"
graph "Jumping" {
    node gate when press(Space) @ (120.0, 80.0);
    node lift do Player.jump(520.0) @ (380.0, 80.0);
    link gate -> lift;
}
"#;

    const STAR: &str = r#"
timeline "Level 1" {
    axis 0.0 .. 12.0;
    span 0.0 .. 4.0 { warp "Jumping"; }
    span 6.0 .. 9.0 { warp "Jumping"; }
}
"#;

    fn parse(src: &str) -> (File, Vec<crate::Diagnostic>) {
        parse_file(src)
    }

    #[test]
    fn a_whole_level_parses_with_no_complaints() {
        let (file, errs) = parse(LEVEL);
        assert!(errs.is_empty(), "{errs:#?}");
        assert_eq!(file.structs().count(), 2);
        assert_eq!(file.fns().count(), 2);
        let scene = file.scene().expect("the #![scene] attribute must be found");
        assert_eq!(scene.args.len(), 3);
    }

    #[test]
    fn part_marks_a_struct_as_a_component() {
        let (file, _) = parse(LEVEL);
        let player = file.structs().find(|s| s.name == "Player").unwrap();
        assert!(player.is_part());
        assert_eq!(player.fields.len(), 5);
        assert_eq!(player.fields[2].name, "fall");
        assert_eq!(player.fields[2].ty, "f32");
    }

    #[test]
    fn a_type_with_angle_brackets_survives_its_own_commas() {
        let (file, errs) = parse(LEVEL);
        assert!(errs.is_empty(), "{errs:#?}");
        let jump = file.fns().find(|f| f.name == "jump").unwrap();
        assert_eq!(jump.params.len(), 2);
        assert_eq!(
            jump.params[1].ty.as_deref(),
            Some("Query<(&mut Pos, &mut Speed)>")
        );
    }

    #[test]
    fn rule_attributes_carry_the_display_name() {
        let (file, _) = parse(LEVEL);
        let steer = file.fns().find(|f| f.name == "steer").unwrap();
        assert_eq!(steer.rule_name().as_deref(), Some("Steer"));
    }

    #[test]
    fn else_if_chains_into_one_statement() {
        let (file, _) = parse(LEVEL);
        let steer = file.fns().find(|f| f.name == "steer").unwrap();
        // for { if { } else if { } else { } }
        let Stmt::For { body, .. } = &steer.body.stmts[0] else {
            panic!("expected the for loop");
        };
        let Stmt::If { other: Some(a), .. } = &body.stmts[0] else {
            panic!("expected if/else");
        };
        let Stmt::If { other: Some(b), .. } = &**a else {
            panic!("expected else if");
        };
        assert!(
            matches!(**b, Stmt::Block(_)),
            "the tail must be a plain else"
        );
    }

    #[test]
    fn indentation_means_nothing() {
        let flat = r#"#[part]
struct P { x: f32 }
const A: P = P { x: 1.0 };
fn f() { let a = 1; if a == 1 { say("y"); } }
"#;
        let squashed = r#"#[part] struct P { x: f32 }
const A: P = P { x: 1.0 }; fn f() { let a = 1;
        if a == 1 {
say("y");
} }
"#;
        let (a, ea) = parse(flat);
        let (b, eb) = parse(squashed);
        assert!(ea.is_empty(), "{ea:#?}");
        assert!(eb.is_empty(), "{eb:#?}");
        // Same tree, different whitespace. Spans differ, so compare shapes: the
        // number and nesting of statements is what "structure" means here.
        assert_eq!(a.items.len(), b.items.len());
        let fa = a.fns().next().unwrap();
        let fb = b.fns().next().unwrap();
        assert_eq!(fa.body.stmts.len(), fb.body.stmts.len());
        let Stmt::If { then: ta, .. } = &fa.body.stmts[1] else {
            panic!()
        };
        let Stmt::If { then: tb, .. } = &fb.body.stmts[1] else {
            panic!()
        };
        assert_eq!(ta.stmts.len(), tb.stmts.len());
    }

    #[test]
    fn a_struct_literal_round_trips_through_render() {
        let (file, _) = parse(LEVEL);
        let coin = file
            .items
            .iter()
            .find_map(|i| match i {
                Item::Const(c) if c.name == "COIN" => Some(c),
                _ => None,
            })
            .unwrap();
        let text = coin.value.render();
        assert_eq!(text.matches('{').count(), text.matches('}').count());
        assert!(text.contains("color: \"#FFD34D\""));
        // And re-parsing the rendered text gives the same value.
        let (again, errs) = parse(&format!("const COIN: Coin = {text};"));
        assert!(errs.is_empty(), "{errs:#?}");
        let Item::Const(c2) = &again.items[0] else {
            panic!()
        };
        // Spans move, values must not: the round trip is about meaning.
        assert_eq!(c2.value.render(), text);
    }

    #[test]
    fn spawn_is_sugar_that_round_trips() {
        let src = r#"
#[part]
struct Player { pos: Vec2, speed: f32, player: bool }

spawn Player at (100.0, 100.0) { speed: 220.0, player: true };
"#;
        let (file, errs) = parse(src);
        assert!(errs.is_empty(), "{errs:#?}");
        let sp = file.spawns().next().unwrap();
        assert_eq!(sp.part, "Player");
        assert_eq!(sp.fields.len(), 2);
        // `at` counts as the `pos` field, which is what a backend iterates.
        assert_eq!(sp.all_fields().len(), 3);
        assert_eq!(sp.const_name(), "PLAYER");
        assert_eq!(
            render_spawn(sp),
            "spawn Player at (100.0, 100.0) { speed: 220.0, player: true };"
        );
    }

    #[test]
    fn a_bare_spawn_needs_no_braces() {
        let (file, errs) = parse(
            "#[part]
struct Coin { pos: Vec2 }
spawn Coin at (2.0, 1.0);
",
        );
        assert!(errs.is_empty(), "{errs:#?}");
        let sp = file.spawns().next().unwrap();
        assert!(sp.fields.is_empty());
        assert_eq!(render_spawn(sp), "spawn Coin at (2.0, 1.0);");
    }

    #[test]
    fn a_typo_in_a_spawn_is_caught_like_a_typo_anywhere_else() {
        let src = "#[part]
struct P { speed: f32 }
spawn P { speeed: 1.0 };
";
        let (_, errs) = parse(src);
        let e = errs.iter().find(|d| d.is_error()).expect("one error");
        assert!(e.message.contains("no field `speeed`"), "{}", e.message);
        assert!(
            e.hint
                .as_deref()
                .unwrap_or("")
                .contains("did you mean `speed`"),
            "{:?}",
            e.hint
        );
    }

    #[test]
    fn at_needs_a_pos_field_to_land_in() {
        let src = "#[part]
struct P { speed: f32 }
spawn P at (1.0, 2.0);
";
        let (_, errs) = parse(src);
        let e = errs.iter().find(|d| d.is_error()).expect("one error");
        assert!(e.message.contains("wants a `pos` field"), "{}", e.message);
        // And it is said once, not once for `at` plus once for `pos`.
        assert_eq!(errs.iter().filter(|d| d.is_error()).count(), 1, "{errs:#?}");
    }

    #[test]
    fn a_spawn_of_a_struct_in_another_file_says_nothing() {
        // Cross-file checking needs name resolution; guessing here would produce
        // a warning for every perfectly good spawn of a component defined elsewhere.
        let (_, errs) = parse("spawn Ghost at (1.0, 2.0) { anything: 3.0 };\n");
        assert!(errs.is_empty(), "{errs:#?}");
    }

    #[test]
    fn the_same_field_twice_is_refused() {
        let src = "#[part]
struct P { speed: f32 }
spawn P { speed: 1.0, speed: 2.0 };
";
        let (_, errs) = parse(src);
        assert!(
            errs.iter().any(|d| d.message.contains("set twice")),
            "{errs:#?}"
        );
    }

    #[test]
    fn a_graph_is_nodes_and_links() {
        let (file, errs) = parse(GRAPH);
        assert!(errs.is_empty(), "{errs:#?}");
        let g = file.graphs().next().unwrap();
        assert_eq!(g.name, "Jumping");
        assert_eq!(g.nodes.len(), 2);
        assert_eq!(g.link_count(), 1);
        assert_eq!(g.gate().unwrap().id, "gate");
        assert_eq!(g.gate().unwrap().body.render(), "press(Space)");
        assert_eq!(g.reachable()[0].body.render(), "Player.jump(520.0)");
        assert_eq!(g.nodes[0].at, Some((120.0, 80.0)));
    }

    #[test]
    fn a_graph_may_name_the_part_it_acts_on_and_hold_blocks() {
        let (file, errs) = parse(
            "graph \"Hop\" for Player {\n    node gate when keys.pressed(Space);\n    \
             node lift do { self.vy = -600.0; } @ (300.0, 80.0);\n    link gate -> lift;\n}\n",
        );
        assert!(errs.is_empty(), "{errs:#?}");
        let g = file.graphs().next().unwrap();
        assert_eq!(g.subject.as_deref(), Some("Player"));
        let lift = g.node("lift").unwrap();
        assert_eq!(lift.body.render(), "{\n    self.vy = -600.0;\n}");
        assert_eq!(lift.at, Some((300.0, 80.0)));
    }

    #[test]
    fn a_when_node_cannot_be_a_block_because_a_block_is_not_true() {
        let (_, errs) = parse("graph \"G\" {\n    node gate when { a(); };\n}\n");
        let e = errs.iter().find(|d| d.is_error()).expect("one error");
        assert!(e.message.contains("condition"), "{}", e.message);
    }

    #[test]
    fn a_timeline_is_spans_over_an_axis() {
        let (file, errs) = parse(STAR);
        assert!(errs.is_empty(), "{errs:#?}");
        let t = match file.items.first().unwrap() {
            Item::Timeline(t) => t,
            other => panic!("expected a timeline, got {other:?}"),
        };
        assert_eq!(t.length, 12.0);
        assert_eq!(t.spans.len(), 2);
        assert_eq!(t.spans[0].from, 0.0);
        assert_eq!(t.spans[0].to, 4.0);
        assert_eq!(t.spans[0].warp, "Jumping");
    }

    #[test]
    fn a_missing_brace_is_reported_once_and_named() {
        let (_, errs) = parse("fn f() {\n  let x = 1;\n");
        let e: Vec<_> = errs.iter().filter(|d| d.is_error()).collect();
        assert_eq!(
            e.len(),
            1,
            "one message, not one per unclosed brace: {errs:#?}"
        );
        assert!(e[0].message.contains("never closed"), "{}", e[0].message);
    }

    #[test]
    fn a_typo_gets_a_suggestion_not_a_stack_trace() {
        let (_, errs) = parse("fnn main() {}\n");
        assert!(!errs.is_empty());
        assert!(
            errs[0]
                .hint
                .as_deref()
                .unwrap_or("")
                .contains("did you mean `fn`"),
            "{errs:#?}"
        );
    }

    #[test]
    fn one_bad_statement_does_not_eat_the_next() {
        let src = "fn f() {\n  let = ;\n  let good = 1;\n  let also_good = 2;\n}\n";
        let (file, errs) = parse(src);
        assert!(!errs.is_empty());
        let body = &file.fns().next().unwrap().body;
        assert!(
            body.stmts.len() >= 2,
            "the two good statements must survive: {:?}",
            body.stmts
        );
    }

    #[test]
    fn one_broken_signature_does_not_flood_the_output() {
        // A lifetime in the signature used to cost eight errors: one per token
        // left over. The item is dropped whole now, and the next one still parses.
        let src =
            "fn tick<'a>(t: &'a Time) {\n    jump(1.0)\n}\n\n#[part]\nstruct P { pos: Vec2 }\n";
        let (file, errs) = parse(src);
        assert!(
            errs.len() <= 4,
            "one mistake must not become a page of them: {errs:#?}"
        );
        assert_eq!(
            file.structs().count(),
            1,
            "the struct after it must survive"
        );
    }

    #[test]
    fn generic_parameters_are_refused_with_the_fix() {
        let (_, errs) = parse("fn tick<T>(x: T) {}\n");
        let e = errs
            .iter()
            .find(|d| d.message.contains("generic"))
            .expect("a generic complaint");
        assert!(
            e.hint.as_deref().unwrap_or("").contains("delete them"),
            "{:?}",
            e.hint
        );
    }

    #[test]
    fn operators_follow_rust_precedence() {
        let (file, errs) = parse("fn f() { let x = 1 + 2 * 3 == 7 && true; }");
        assert!(errs.is_empty(), "{errs:#?}");
        let Stmt::Let { init: Some(e), .. } = &file.fns().next().unwrap().body.stmts[0] else {
            panic!()
        };
        assert_eq!(e.render(), "1 + 2 * 3 == 7 && true");
    }

    #[test]
    fn a_range_is_a_value() {
        let (file, errs) = parse("fn f() { for i in 0..10 { say(i); } }");
        assert!(errs.is_empty(), "{errs:#?}");
        let Stmt::For { iter, .. } = &file.fns().next().unwrap().body.stmts[0] else {
            panic!()
        };
        assert!(matches!(
            iter,
            Expr::Range {
                inclusive: false,
                ..
            }
        ));
    }

    #[test]
    fn a_standard_macro_is_a_value() {
        let (file, errs) = parse(r#"fn f() { println!("hi {}", 1); vec![1, 2, 3]; }"#);
        assert!(errs.is_empty(), "{errs:#?}");
        let stmts = &file.fns().next().unwrap().body.stmts;
        let Stmt::Expr(Expr::Macro { path, args, .. }) = &stmts[0] else {
            panic!("expected a macro call, got {:?}", stmts[0]);
        };
        assert_eq!(path, "println");
        assert_eq!(args.len(), 2);
        let Stmt::Expr(m) = &stmts[0] else { panic!() };
        assert_eq!(m.render(), r#"println!("hi {}", 1)"#);
    }

    #[test]
    fn match_arms_keep_their_patterns() {
        let src = r#"fn f(k: Key) {
            match k {
                Key::Left => go(-1.0),
                Key::Right => go(1.0),
                _ => {}
            }
        }"#;
        let (file, errs) = parse(src);
        assert!(errs.is_empty(), "{errs:#?}");
        let Stmt::Match { arms, .. } = &file.fns().next().unwrap().body.stmts[0] else {
            panic!("expected match");
        };
        assert_eq!(arms.len(), 3);
        assert_eq!(arms[0].pattern, "Key::Left");
        assert_eq!(arms[0].body.render(), "go(-1.0)");
        assert!(matches!(arms[2].body, Expr::Block(_)));
    }

    #[test]
    fn a_method_chain_and_a_closure_both_parse() {
        let src = "fn f() { q.iter().filter(|e| e.alive).count(); }";
        let (file, errs) = parse(src);
        assert!(errs.is_empty(), "{errs:#?}");
        let Stmt::Expr(e) = &file.fns().next().unwrap().body.stmts[0] else {
            panic!()
        };
        assert_eq!(e.render(), "q.iter().filter(|e| e.alive).count()");
    }
}
