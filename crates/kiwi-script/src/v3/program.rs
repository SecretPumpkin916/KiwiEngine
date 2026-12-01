//! Several `.kiwi` files, joined into one thing a backend can walk.
//!
//! A backend needs answers to questions the parser never asks: *which* scene is
//! this, *which* functions are rules, in *what* order, and what does a graph mean
//! once it is no longer a picture. This module answers them once, so the five
//! backends do not each invent their own answer.
//!
//! ## Why `Rule` is not just `FnDecl`
//!
//! A `#[rule]` function is a rule. A `graph` is also a rule — its gate is the
//! condition and its linked nodes are the body. If both did not reduce to one
//! shape, every backend would need a graph path *and* a function path, and the two
//! would drift. They reduce here, once.
//!
//! The original `FnDecl` is kept alongside, because the Bevy backend passes rule
//! functions through to `rustc` untouched; it only needs to synthesise code for
//! the rules that came from a graph.

use crate::diag::Diagnostic;
use crate::v3::syntax::*;

/// The `#![scene(…)]`, with defaults for anything left out.
#[derive(Debug, Clone, PartialEq)]
pub struct SceneInfo {
    pub name: String,
    pub width: f32,
    pub height: f32,
    pub background: String,
}

impl Default for SceneInfo {
    fn default() -> Self {
        Self {
            name: "Untitled".into(),
            width: 960.0,
            height: 540.0,
            background: "#F2F5FB".into(),
        }
    }
}

/// Where a rule came from. Backends that pass Rust through care; the ones that
/// translate the body do not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleSource {
    /// `#[rule("Name")] fn name(…) { … }` — already a function.
    Fn,
    /// A `graph { … }` — the gate is the condition, linked nodes are the body.
    Graph,
    /// A `timeline` span wrapping a graph, with a time window added.
    Timeline,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    /// What the rule is called in the editor and in the generated code.
    pub name: String,
    /// `None` means "every frame". A graph with no gate has no condition, and
    /// inventing one would change what it does.
    pub gate: Option<Expr>,
    /// What runs when the gate passes.
    pub body: Block,
    pub source: RuleSource,
    /// Present only for `RuleSource::Fn`: the function as written.
    pub decl: Option<FnDecl>,
    /// Set by `timeline`, so a backend can compare against the clock.
    pub window: Option<(f32, f32)>,
}

impl Rule {
    /// The function's parameters, if this rule is a function. A graph rule has
    /// none, which is why backends that need a signature synthesise one.
    pub fn params(&self) -> &[Param] {
        self.decl
            .as_ref()
            .map(|f| f.params.as_slice())
            .unwrap_or(&[])
    }

    pub fn span(&self) -> Span {
        self.decl
            .as_ref()
            .map(|f| f.span)
            .unwrap_or_else(|| self.body.span)
    }
}

/// Every file, joined. This is what a backend takes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Program {
    pub scene: SceneInfo,
    pub uses: Vec<String>,
    pub structs: Vec<StructDecl>,
    pub consts: Vec<ConstDecl>,
    pub spawns: Vec<SpawnDecl>,
    /// Rules in the order they must run: file order, then the order written.
    pub rules: Vec<Rule>,
    /// Plain `fn`s — helpers a rule calls. Not scheduled.
    pub helpers: Vec<FnDecl>,
    pub graphs: Vec<GraphDecl>,
    pub timelines: Vec<TimelineDecl>,
}

impl Program {
    pub fn struct_named(&self, name: &str) -> Option<&StructDecl> {
        self.structs.iter().find(|s| s.name == name)
    }

    /// The struct marked `player: bool` in its spawn, or the first spawn.
    ///
    /// Backends that draw something need to know which thing the camera follows.
    /// If no spawn says `player: true`, the first spawned thing is used rather
    /// than failing — a level with no player is still worth rendering.
    pub fn player_part(&self) -> Option<&str> {
        self.spawns
            .iter()
            .find(|s| {
                s.fields
                    .iter()
                    .any(|(n, v)| n == "player" && matches!(v, Expr::Bool(true, _)))
            })
            .or_else(|| self.spawns.first())
            .map(|s| s.part.as_str())
    }

    /// Component names a rule asks for — `Query<&mut Speed>` → `Speed`.
    pub fn queried_parts(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for rule in &self.rules {
            for p in rule.params() {
                let Some(ty) = &p.ty else { continue };
                for name in query_components(ty) {
                    if !out.contains(&name) {
                        out.push(name);
                    }
                }
            }
        }
        out
    }
}

/// Pull the component names out of a `Query<…>` type.
///
/// `Query<(&mut Alive, &Pos), With<Player>>` → `["Alive", "Pos"]`. The `With`
/// filter is a selector, not a field, so it is not included. Anything that is not
/// a `Query` has no components and returns empty.
pub fn query_components(ty: &str) -> Vec<String> {
    let ty = ty.trim();
    let Some(rest) = ty.strip_prefix("Query") else {
        return Vec::new();
    };
    let Some(open) = rest.find('<') else {
        return Vec::new();
    };
    let Some(inner) = inside(&rest[open..]) else {
        return Vec::new();
    };

    // The first top-level piece is the data. Anything after it is a filter.
    let data = split_top(inner, ',').into_iter().next().unwrap_or("");
    let mut data = data.trim();
    // `Query<(&mut A, &B)>` wraps the data in one pair of parentheses.
    while data.starts_with('(') && data.ends_with(')') {
        match inside(data) {
            Some(rest) if rest.len() + 2 == data.len() => data = rest.trim(),
            _ => break,
        }
    }

    let mut out: Vec<String> = Vec::new();
    for piece in split_top(data, ',') {
        let name = piece.trim().trim_start_matches('&').trim();
        let name = name.strip_prefix("mut ").unwrap_or(name).trim();
        if name.is_empty() {
            continue;
        }
        let base = name.split(['<', ' ']).next().unwrap_or(name).trim();
        if is_component_name(base) && !out.iter().any(|n| n == base) {
            out.push(base.to_string());
        }
    }
    out
}

/// The text between the first `<` and its matching `>`.
fn inside(s: &str) -> Option<&str> {
    let mut depth = 0i32;
    let mut start = None;
    for (i, c) in s.char_indices() {
        match c {
            '<' | '(' | '[' => {
                depth += 1;
                if start.is_none() {
                    start = Some(i + 1);
                }
            }
            '>' | ')' | ']' => {
                depth -= 1;
                if depth == 0 {
                    return start.map(|st| &s[st..i]);
                }
            }
            _ => {}
        }
    }
    None
}

/// Split on `sep`, ignoring separators inside brackets.
fn split_top(s: &str, sep: char) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut start = 0;
    for (i, c) in s.char_indices() {
        match c {
            '<' | '(' | '[' => depth += 1,
            '>' | ')' | ']' => depth -= 1,
            c if c == sep && depth == 0 => {
                out.push(&s[start..i]);
                start = i + c.len_utf8();
            }
            _ => {}
        }
    }
    out.push(&s[start..]);
    out
}

/// `Vec2` is a value type, not a component. Filtering them out here keeps the
/// generated `Query` from asking for a component nobody registered.
fn is_component_name(s: &str) -> bool {
    if s.is_empty() || s == "Entity" || s == "Vec2" || s == "Vec3" || s == "f32" || s == "bool" {
        return false;
    }
    s.chars().next().is_some_and(|c| c.is_uppercase())
}

/// Join the files a project is made of.
///
/// Diagnostics come back with file names attached, because a message without a
/// file is not actionable once a project is more than one file.
pub fn build(files: &[(String, String)]) -> (Program, Vec<Diagnostic>) {
    let mut program = Program::default();
    let mut diags = Vec::new();
    let mut scene_seen: Option<String> = None;
    let mut graphs: Vec<GraphDecl> = Vec::new();
    let mut timelines: Vec<TimelineDecl> = Vec::new();

    for (path, src) in files {
        let (file, mut errs) = parse_file(src);
        for d in &mut errs {
            if d.file.is_empty() {
                d.file = path.clone();
            }
        }
        diags.append(&mut errs);

        for attr in &file.attrs {
            if attr.name != "scene" {
                continue;
            }
            if let Some(prev) = &scene_seen {
                diags.push(
                    Diagnostic::error(
                        path,
                        attr.span.line,
                        attr.span.col,
                        6,
                        format!("this project already has a scene, in `{prev}`"),
                    )
                    .hint("one project is one level; make the other one its own project"),
                );
                continue;
            }
            scene_seen = Some(path.clone());
            apply_scene(&mut program.scene, attr, path, &mut diags);
        }

        for item in &file.items {
            match item {
                Item::Use(u) => {
                    if !program.uses.iter().any(|p| p == &u.path) {
                        program.uses.push(u.path.clone());
                    }
                }
                Item::Struct(s) => program.structs.push(s.clone()),
                Item::Const(c) => program.consts.push(c.clone()),
                Item::Spawn(s) => program.spawns.push(s.clone()),
                Item::Fn(f) => match f.rule_name() {
                    Some(name) => program.rules.push(Rule {
                        name,
                        gate: None,
                        body: f.body.clone(),
                        source: RuleSource::Fn,
                        decl: Some(f.clone()),
                        window: None,
                    }),
                    None => program.helpers.push(f.clone()),
                },
                Item::Graph(g) => graphs.push(g.clone()),
                Item::Timeline(t) => timelines.push(t.clone()),
                Item::Enum(_) => {}
            }
        }
    }

    program.graphs = graphs.clone();
    program.timelines = timelines.clone();

    // ---- graphs become rules -------------------------------------------
    for graph in &graphs {
        let Some(gate) = graph.gate() else {
            diags.push(
                Diagnostic::error(
                    "",
                    graph.span.line,
                    graph.span.col,
                    graph.name.len().max(1),
                    format!("graph `{}` has no `when` node", graph.name),
                )
                .hint("a graph needs one `node <id> when <condition>` to say when it runs"),
            );
            continue;
        };
        let body = Block {
            stmts: graph
                .reachable()
                .into_iter()
                .map(|n| Stmt::Expr(n.body.clone()))
                .collect(),
            span: graph.span,
        };
        program.rules.push(Rule {
            name: graph.name.clone(),
            gate: Some(gate.body.clone()),
            body,
            source: RuleSource::Graph,
            decl: None,
            window: None,
        });
    }

    // ---- timelines wrap graphs in a time window ------------------------
    for tl in &timelines {
        for span in &tl.spans {
            let Some(graph) = graphs.iter().find(|g| g.name == span.warp) else {
                diags.push(
                    Diagnostic::error(
                        "",
                        span.span.line,
                        span.span.col,
                        4,
                        format!("`{}` is not a graph in this project", span.warp),
                    )
                    .hint("a timeline span plays a graph; the name has to match a `graph` item"),
                );
                continue;
            };
            let Some(gate) = graph.gate() else { continue };
            let body = Block {
                stmts: graph
                    .reachable()
                    .into_iter()
                    .map(|n| Stmt::Expr(n.body.clone()))
                    .collect(),
                span: graph.span,
            };
            program.rules.push(Rule {
                name: format!("{} @ {:.1}s", graph.name, span.from),
                gate: Some(gate.body.clone()),
                body,
                source: RuleSource::Timeline,
                decl: None,
                window: Some((span.from, span.to)),
            });
        }
    }

    (program, diags)
}

/// `#![scene(name = "…", window = (960, 540), background = "#…")]`
fn apply_scene(scene: &mut SceneInfo, attr: &Attr, path: &str, diags: &mut Vec<Diagnostic>) {
    for arg in &attr.args {
        let Some(name) = &arg.name else { continue };
        match (name.as_str(), &arg.value) {
            ("name", Expr::Text(t, _)) => scene.name = unquote(t),
            ("background", Expr::Text(t, _)) => scene.background = unquote(t),
            ("window", Expr::Tuple(items, _)) if items.len() == 2 => {
                scene.width = number(&items[0]).unwrap_or(scene.width);
                scene.height = number(&items[1]).unwrap_or(scene.height);
            }
            ("name" | "background" | "window", v) => {
                let s = v.span();
                diags.push(
                    Diagnostic::error(
                        path,
                        s.line,
                        s.col,
                        s.len,
                        format!("`{name}` does not take that value"),
                    )
                    .hint(if name == "window" {
                        "write `window = (960, 540)`"
                    } else {
                        "write a string: `name = \"Level 1\"`"
                    }),
                );
            }
            (other, v) => {
                let s = v.span();
                diags.push(
                    Diagnostic::error(
                        path,
                        s.line,
                        s.col,
                        s.len,
                        format!("`{other}` is not a scene setting"),
                    )
                    .hint("a scene has `name`, `window`, and `background`"),
                );
            }
        }
    }
}

fn unquote(s: &str) -> String {
    s.trim_matches('"').replace("\\\"", "\"")
}

/// A number literal as a float, whether it was written `960`, `960.0` or `9.6e2`.
pub fn number(e: &Expr) -> Option<f32> {
    match e {
        Expr::Number(t, _) => t
            .trim_end_matches(|c: char| c.is_alphabetic())
            .replace('_', "")
            .parse()
            .ok(),
        Expr::Unary { op, rhs, .. } if op == "-" => number(rhs).map(|v| -v),
        _ => None,
    }
}

fn parse_file(src: &str) -> (File, Vec<Diagnostic>) {
    crate::v3::parse_file(src)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_types_give_up_their_components() {
        assert_eq!(query_components("Query<&mut Speed>"), ["Speed"]);
        assert_eq!(
            query_components("Query<(&mut Alive, &Pos)>"),
            ["Alive", "Pos"]
        );
        // The filter is a selector, not a field.
        assert_eq!(query_components("Query<&Pos, With<Player>>"), ["Pos"]);
        assert!(query_components("Res<Keys>").is_empty());
        assert!(!query_components("Query<&mut Transform>").is_empty());
    }

    #[test]
    fn a_scene_comes_from_a_file_attribute() {
        let files = vec![(
            "level.kiwi".to_string(),
            "#![scene(name = \"Level 1\", window = (960, 540), background = \"#F2F5FB\")]\n\
             #[part]\nstruct Player { pos: Vec2 }\n\
             #[rule(\"Steer\")]\nfn steer(keys: Res<Keys>) { go(1.0); }\n"
                .to_string(),
        )];
        let (p, errs) = build(&files);
        assert!(errs.is_empty(), "{errs:#?}");
        assert_eq!(p.scene.name, "Level 1");
        assert_eq!(p.scene.width, 960.0);
        assert_eq!(p.rules.len(), 1);
        assert_eq!(p.rules[0].name, "Steer");
        assert_eq!(p.rules[0].source, RuleSource::Fn);
    }

    #[test]
    fn a_graph_becomes_one_rule_with_the_gate_as_its_condition() {
        let files = vec![(
            "jump.kiwiwarp".to_string(),
            "graph \"Jumping\" {\n    node gate when press(Space) @ (10.0, 10.0);\n    \
             node lift do Player.jump(520.0) @ (300.0, 10.0);\n    link gate -> lift;\n}\n"
                .to_string(),
        )];
        let (p, errs) = build(&files);
        assert!(errs.is_empty(), "{errs:#?}");
        assert_eq!(p.rules.len(), 1);
        let r = &p.rules[0];
        assert_eq!(r.name, "Jumping");
        assert_eq!(r.source, RuleSource::Graph);
        assert_eq!(r.gate.as_ref().unwrap().render(), "press(Space)");
        assert_eq!(r.body.stmts.len(), 1);
        assert!(r.body.stmts[0].span().len >= 1);
    }

    #[test]
    fn a_timeline_span_adds_a_window_to_a_graph() {
        let files = vec![
            (
                "jump.kiwiwarp".to_string(),
                "graph \"Jumping\" {\n    node gate when press(Space);\n    \
                 node lift do Player.jump(520.0);\n    link gate -> lift;\n}\n"
                    .to_string(),
            ),
            (
                "level.kiwistar".to_string(),
                "timeline \"Level 1\" {\n    axis 0.0 .. 12.0;\n    span 0.0 .. 4.0 { warp \"Jumping\"; }\n}\n"
                    .to_string(),
            ),
        ];
        let (p, errs) = build(&files);
        assert!(errs.is_empty(), "{errs:#?}");
        // One rule from the graph, one from the timeline span.
        assert_eq!(p.rules.len(), 2);
        let timed = p
            .rules
            .iter()
            .find(|r| r.source == RuleSource::Timeline)
            .expect("a timeline rule");
        assert_eq!(timed.window, Some((0.0, 4.0)));
    }

    #[test]
    fn two_scenes_in_one_project_is_an_error_with_a_direction() {
        let files = vec![
            (
                "a.kiwi".to_string(),
                "#![scene(name = \"A\")]\n".to_string(),
            ),
            (
                "b.kiwi".to_string(),
                "#![scene(name = \"B\")]\n".to_string(),
            ),
        ];
        let (p, errs) = build(&files);
        assert_eq!(p.scene.name, "A", "the first one wins");
        let e = errs.iter().find(|d| d.is_error()).expect("one error");
        assert!(e.message.contains("already has a scene"), "{}", e.message);
        assert!(e.hint.as_deref().unwrap_or("").contains("its own project"));
    }

    #[test]
    fn a_bad_scene_setting_says_what_to_write_instead() {
        let files = vec![(
            "a.kiwi".to_string(),
            "#![scene(windows = (1, 2))]\n".to_string(),
        )];
        let (_, errs) = build(&files);
        let e = errs.iter().find(|d| d.is_error()).expect("one error");
        assert!(e.message.contains("not a scene setting"), "{}", e.message);
        assert!(e.hint.as_deref().unwrap_or("").contains("`name`"));
    }

    #[test]
    fn the_player_is_the_thing_that_says_it_is() {
        let files = vec![(
            "a.kiwi".to_string(),
            "#![scene(name = \"A\")]\n\
             #[part]\nstruct Rock { pos: Vec2 }\n\
             #[part]\nstruct Hero { pos: Vec2, player: bool }\n\
             spawn Rock at (1.0, 1.0);\n\
             spawn Hero at (2.0, 2.0) { player: true };\n"
                .to_string(),
        )];
        let (p, errs) = build(&files);
        assert!(errs.is_empty(), "{errs:#?}");
        assert_eq!(p.player_part(), Some("Hero"));
    }
}
