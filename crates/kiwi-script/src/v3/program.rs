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

use crate::diag::{closest, Diagnostic};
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
    /// `graph "Hop" for Player` — the part each body statement runs once per.
    /// `None` for functions and for graphs without a subject.
    pub subject: Option<String>,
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
                        subject: None,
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

    // A graph that a timeline plays is *only* the timed rule. Emitting it twice
    // — once standing, once from the span — is how a demo silently does its
    // thing at double strength (`add_score(1)` twice a frame) while looking
    // right in the editor.
    let played: Vec<&str> = timelines
        .iter()
        .flat_map(|t| t.spans.iter())
        .map(|s| s.warp.as_str())
        .collect();

    // ---- graphs become rules -------------------------------------------
    for graph in &graphs {
        if played.contains(&graph.name.as_str()) {
            continue;
        }
        if let Some(rule) = rule_from_graph(
            graph,
            graph.name.clone(),
            RuleSource::Graph,
            None,
            &program.structs,
            &mut diags,
        ) {
            program.rules.push(rule);
        }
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
                    .hint("a timeline span plays a graph; the name has to match a `graph` item")
                    .hint(
                        graph_names(&graphs)
                            .unwrap_or_else(|| "this project has no graphs yet".into()),
                    ),
                );
                continue;
            };
            if span.to > tl.length + 0.0001 {
                diags.push(
                    Diagnostic::warn(
                        "",
                        span.span.line,
                        span.span.col,
                        span.span.len,
                        format!(
                            "this span ends at {:.1}s but the timeline is {:.1}s long",
                            span.to, tl.length
                        ),
                    )
                    .hint("the tail of the span is never played; widen the `axis` or shorten the span"),
                );
            }
            if let Some(rule) = rule_from_graph(
                graph,
                format!("{} @ {:.1}s", graph.name, span.from),
                RuleSource::Timeline,
                Some((span.from, span.to)),
                &program.structs,
                &mut diags,
            ) {
                program.rules.push(rule);
            }
        }
    }

    // Now that every file has been joined, names can be checked across files:
    // a typo in a rule is an error here, not a zero at run time.
    // These are project-level errors: the part may be declared in a different
    // file from the rule. Stamp no file name rather than a confident wrong one.
    diags.extend(crate::v3::names::check(&program));

    (program, diags)
}

/// One `graph` item, as a rule.
///
/// The gate stays separate from the body here. It is the *ordering* that
/// differs: a graph with a subject tests its gate once per thing, so `lower`
/// puts the test inside the loop; a graph without one tests it once, against
/// the world.
fn rule_from_graph(
    graph: &GraphDecl,
    name: String,
    source: RuleSource,
    window: Option<(f32, f32)>,
    structs: &[StructDecl],
    diags: &mut Vec<Diagnostic>,
) -> Option<Rule> {
    let Some(gate_node) = graph.gate() else {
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
        return None;
    };
    let NodeBody::Expr(gate) = &gate_node.body else {
        // The parser refuses `when { … }`, so this is a shape the AST cannot
        // have; refusing here keeps the invariant in one place.
        return None;
    };

    let subject = match &graph.subject {
        Some(part) => {
            if !structs.iter().any(|s| &s.name == part) {
                let mut d = Diagnostic::error(
                    "",
                    graph.span.line,
                    graph.span.col,
                    part.chars().count().max(1),
                    format!("`{part}` is not a part in this project"),
                );
                if let Some(n) = closest(part, structs.iter().map(|s| s.name.as_str())) {
                    d = d.hint(format!("did you mean `{n}`?"));
                } else {
                    d = d.hint("a `#[part]` struct is what a graph can act on");
                }
                diags.push(d);
                return None;
            }
            Some(part.clone())
        }
        None => None,
    };

    let mut stmts: Vec<Stmt> = graph
        .reachable()
        .into_iter()
        .flat_map(|n| n.body.stmts())
        .collect();

    if subject.is_none() {
        // `self` is the thing the subject loop binds. Without a subject there is
        // no thing, and a rule that quietly does nothing is worse than an error.
        for stmt in &stmts {
            stmt.visit_paths(&mut |name, span| {
                if name == "self" {
                    diags.push(
                        Diagnostic::error(
                            "",
                            span.line,
                            span.col,
                            span.len,
                            "`self` is the thing the graph acts on, and this graph has no `for`"
                                .to_string(),
                        )
                        .hint(format!("write `graph \"{}\" for <Part>`", graph.name)),
                    );
                }
            });
        }
    }

    if stmts.is_empty() {
        // A gate with nothing behind it is a graph that was started and not
        // finished; say so instead of shipping an empty rule.
        diags.push(
            Diagnostic::warn(
                "",
                graph.span.line,
                graph.span.col,
                graph.name.len().max(1),
                format!("graph `{}` gates on something but does nothing", graph.name),
            )
            .hint("connect the gate to a `do` node with `link gate -> …;`"),
        );
        stmts.push(Stmt::Expr(Expr::Underscore(graph.span)));
    }

    Some(Rule {
        name,
        gate: Some(gate.clone()),
        subject,
        body: Block {
            stmts,
            span: graph.span,
        },
        source,
        decl: None,
        window,
    })
}

/// `try one of: "Hop", "Sprint"` — the names a person could have meant.
fn graph_names(graphs: &[GraphDecl]) -> Option<String> {
    if graphs.is_empty() {
        return None;
    }
    let names: Vec<String> = graphs.iter().map(|g| format!("\"{}\"", g.name)).collect();
    Some(format!("this project's graphs: {}", names.join(", ")))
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
             #[rule(\"Steer\")]\nfn steer(keys: Res<Keys>) { say(\"hi\"); }\n"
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
            "graph \"Jumping\" {\n    node gate when keys.pressed(Space) @ (10.0, 10.0);\n    \
             node lift do Player.jump(520.0) @ (300.0, 10.0);\n    link gate -> lift;\n}\n"
                .to_string(),
        )];
        let (p, errs) = build(&files);
        assert!(errs.is_empty(), "{errs:#?}");
        assert_eq!(p.rules.len(), 1);
        let r = &p.rules[0];
        assert_eq!(r.name, "Jumping");
        assert_eq!(r.source, RuleSource::Graph);
        assert_eq!(r.gate.as_ref().unwrap().render(), "keys.pressed(Space)");
        assert_eq!(r.body.stmts.len(), 1);
        assert!(r.body.stmts[0].span().len >= 1);
    }

    #[test]
    fn a_timeline_span_replaces_the_standing_rule_instead_of_doubling_it() {
        let files = vec![
            (
                "jump.kiwiwarp".to_string(),
                "graph \"Jumping\" {\n    node gate when keys.pressed(Space);\n    \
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
        // One rule, not two: a graph a timeline plays *is* the timed rule. Two
        // would run the body twice a frame and nobody would see why.
        assert_eq!(p.rules.len(), 1);
        let timed = &p.rules[0];
        assert_eq!(timed.source, RuleSource::Timeline);
        assert_eq!(timed.window, Some((0.0, 4.0)));
    }

    #[test]
    fn a_graph_with_a_subject_keeps_its_gate_for_the_loop_to_test() {
        let files = vec![(
            "jump.kiwiwarp".to_string(),
            "#[part]\nstruct Player { vy: f32 }\n\
             graph \"Hop\" for Player {\n    node gate when keys.pressed(Space);\n    \
             node lift do { self.vy = -600.0; };\n    link gate -> lift;\n}\n"
                .to_string(),
        )];
        let (p, errs) = build(&files);
        assert!(errs.is_empty(), "{errs:#?}");
        let r = &p.rules[0];
        assert_eq!(r.subject.as_deref(), Some("Player"));
        assert_eq!(r.gate.as_ref().unwrap().render(), "keys.pressed(Space)");
        assert_eq!(
            r.body.stmts.len(),
            1,
            "the block contributed its statements"
        );
        assert!(matches!(r.body.stmts[0], Stmt::Assign { .. }));
    }

    #[test]
    fn a_subject_that_is_not_a_part_is_an_error_that_suggests_one() {
        let files = vec![(
            "jump.kiwiwarp".to_string(),
            "#[part]\nstruct Player { vy: f32 }\n\
             graph \"Hop\" for Playr {\n    node gate when keys.pressed(Space);\n    \
             node lift do { self.vy = -600.0; };\n    link gate -> lift;\n}\n"
                .to_string(),
        )];
        let (_, errs) = build(&files);
        let e = errs.iter().find(|d| d.is_error()).expect("one error");
        assert!(e.message.contains("not a part"), "{}", e.message);
        assert!(e.hint.as_deref().unwrap_or("").contains("Player"), "{e:?}");
    }

    #[test]
    fn self_without_a_subject_is_refused_rather_than_silently_nothing() {
        let files = vec![(
            "jump.kiwiwarp".to_string(),
            "graph \"Hop\" {\n    node gate when keys.pressed(Space);\n    \
             node lift do { self.vy = -600.0; };\n    link gate -> lift;\n}\n"
                .to_string(),
        )];
        let (_, errs) = build(&files);
        let e = errs.iter().find(|d| d.is_error()).expect("one error");
        assert!(e.message.contains("`self`"), "{}", e.message);
        assert!(
            e.hint.as_deref().unwrap_or("").contains("for <Part>"),
            "{e:?}"
        );
    }

    #[test]
    fn a_span_past_the_axis_is_a_warning_with_the_number_in_it() {
        let files = vec![
            (
                "jump.kiwiwarp".to_string(),
                "graph \"Jumping\" {\n    node gate when keys.pressed(Space);\n    \
                 node lift do Player.jump(520.0);\n    link gate -> lift;\n}\n"
                    .to_string(),
            ),
            (
                "level.kiwistar".to_string(),
                "timeline \"Level 1\" {\n    axis 0.0 .. 4.0;\n    span 0.0 .. 9.0 { warp \"Jumping\"; }\n}\n"
                    .to_string(),
            ),
        ];
        let (_, errs) = build(&files);
        let w = errs
            .iter()
            .find(|d| !d.is_error())
            .expect("a warning, not an error");
        assert!(
            w.message.contains("9.0s") && w.message.contains("4.0s"),
            "{w}"
        );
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

    #[test]
    fn a_typo_in_a_rule_is_an_error_not_a_zero() {
        let files = vec![(
            "level.kiwi".to_string(),
            r#"
            #![scene(name = "X")]
            #[part]
            struct Player { pos: Vec2, speed: f32 }
            #[rule("Steer")]
            fn steer(q: Query<&mut Player>) {
                for p in &mut q { p.speeed = 1.0; }
            }
            "#
            .to_string(),
        )];
        let (_, errs) = build(&files);
        let e = errs
            .iter()
            .find(|d| d.message.contains("no field called `speeed`"))
            .unwrap_or_else(|| panic!("the typo became a zero: {errs:#?}"));
        assert!(
            e.hint.as_deref().is_some_and(|h| h.contains("speed")),
            "no did-you-mean: {e:#?}"
        );
        assert_eq!(e.line, 7);
    }

    #[test]
    fn names_resolve_across_files() {
        let files = vec![
            (
                "scene.kiwi".to_string(),
                "#![scene(name = \"X\")]\n#[part]\nstruct Player { pos: Vec2, speed: f32 }\n"
                    .to_string(),
            ),
            (
                "rules.kiwi".to_string(),
                "#[rule(\"Steer\")]\nfn steer(q: Query<&mut Player>) {\n\
                 for p in &mut q { p.speed = 1.0; }\n}\n"
                    .to_string(),
            ),
        ];
        let (_, errs) = build(&files);
        assert!(
            errs.is_empty(),
            "the part in scene.kiwi was not seen: {errs:#?}"
        );
    }

    #[test]
    fn zspeed_is_known_without_a_declaration() {
        let files = vec![(
            "level.kiwi".to_string(),
            r#"
            #![scene(name = "X")]
            #[part]
            struct Player { pos: Vec2 }
            #[rule("Depth")]
            fn depth(q: Query<&mut Player>) {
                for p in &mut q { p.zspeed = 120.0; }
            }
            "#
            .to_string(),
        )];
        let (_, errs) = build(&files);
        assert!(errs.is_empty(), "zspeed is an engine field: {errs:#?}");
    }

    #[test]
    fn a_missing_part_function_and_method_are_named() {
        let files = vec![(
            "level.kiwi".to_string(),
            r#"
            #![scene(name = "X")]
            #[part]
            struct Player { pos: Vec2, speed: f32 }
            #[rule("R")]
            fn r(keys: Res<Keys>, q: Query<&mut Playr>) {
                for p in &mut q { p.speed = 1.0; }
                keys.heald(Left);
                nera(1.0);
            }
            "#
            .to_string(),
        )];
        let (_, errs) = build(&files);
        for want in [
            "no part called `Playr`",
            "no method called `heald`",
            "no function called `nera`",
        ] {
            assert!(
                errs.iter().any(|d| d.message.contains(want)),
                "missed {want}: {errs:#?}"
            );
        }
        assert!(errs
            .iter()
            .any(|d| d.hint.as_deref().is_some_and(|h| h.contains("Player"))));
        assert!(errs
            .iter()
            .any(|d| d.hint.as_deref().is_some_and(|h| h.contains("near"))));
    }
}
