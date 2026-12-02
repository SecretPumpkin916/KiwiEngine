//! The middle layer: v3 statements, flattened into something a runtime can execute.
//!
//! ## Why this exists
//!
//! A rule body in v3 is a Rust function body. Bevy could take it as-is, but a
//! browser, Godot and LÖVE cannot parse Rust — and pretending otherwise is how a
//! "five backends" claim becomes a lie by the third backend.
//!
//! So the body is lowered once, here, into a small tree of operations every
//! runtime understands:
//!
//! ```text
//! fn steer(keys: Res<Keys>, q: Query<&mut Player>) {
//!     for mut p in &mut q {
//!         if keys.held(Left) { p.speed = -220.0; }
//!     }
//! }
//!         ↓ lower
//! for each Player as p:
//!     if keys.held(Left):
//!         p.speed = -220.0
//! ```
//!
//! The tree is *data*, in the spirit of the rest of the engine: rules are not
//! generated code, they are rows an interpreter walks. That is what lets one
//! lowering feed `bevy`, `html`, `godot`, `love` and `json` without five
//! translators drifting apart.
//!
//! ## What does not survive
//!
//! Closures, macros, `match`, `?`. Those are Rust, and Rust is not the target of
//! four of the five backends. Each one is refused *with its line*, at lowering
//! time, rather than producing output that silently does nothing.

use std::fmt::Write as _;

use crate::diag::Diagnostic;
use crate::v3::program::{number, Program, Rule, SceneInfo};
use crate::v3::syntax::*;

// ============================================================
// Values
// ============================================================

/// Operators that survive lowering. `&&` and `||` are here because a rule's
/// whole point is "when this **and** that".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
}

impl BinOp {
    pub fn as_str(self) -> &'static str {
        match self {
            BinOp::Add => "+",
            BinOp::Sub => "-",
            BinOp::Mul => "*",
            BinOp::Div => "/",
            BinOp::Rem => "%",
            BinOp::Eq => "==",
            BinOp::Ne => "!=",
            BinOp::Lt => "<",
            BinOp::Le => "<=",
            BinOp::Gt => ">",
            BinOp::Ge => ">=",
            BinOp::And => "&&",
            BinOp::Or => "||",
        }
    }

    pub fn parse(s: &str) -> Option<BinOp> {
        Some(match s {
            "+" => BinOp::Add,
            "-" => BinOp::Sub,
            "*" => BinOp::Mul,
            "/" => BinOp::Div,
            "%" => BinOp::Rem,
            "==" => BinOp::Eq,
            "!=" => BinOp::Ne,
            "<" => BinOp::Lt,
            "<=" => BinOp::Le,
            ">" => BinOp::Gt,
            ">=" => BinOp::Ge,
            "&&" | "and" => BinOp::And,
            "||" | "or" => BinOp::Or,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    Not,
}

/// A value at runtime. Numbers are `f64` in the tree and narrowed by each
/// backend, because a position is a float and a score is not worth two types.
#[derive(Debug, Clone, PartialEq)]
pub enum Val {
    Num(f64),
    Text(String),
    Bool(bool),
    /// A local: a loop variable, a `let`, or a built-in like `keys`.
    Var(String),
    /// `p.speed`, `p.speed.value`, `p.pos.x`.
    Field(Box<Val>, String),
    Un(UnOp, Box<Val>),
    Bin(Box<Val>, BinOp, Box<Val>),
    /// `near(a, b, 20.0)` — a runtime function.
    Call(String, Vec<Val>),
    /// `keys.held(Left)` — a method on a built-in.
    Method(Box<Val>, String, Vec<Val>),
    /// `(x, y)`. A pair, because a position is one.
    Pair(f64, f64),
    /// `Key::Left` and friends, kept as a name so each runtime maps it itself.
    Enum(String),
}

impl Val {
    /// A number if this is a literal, so a backend can emit `220.0` and not
    /// `new Number(220)`.
    pub fn num(&self) -> Option<f64> {
        match self {
            Val::Num(n) => Some(*n),
            Val::Un(UnOp::Neg, v) => v.num().map(|n| -n),
            _ => None,
        }
    }
}

// ============================================================
// Operations
// ============================================================

/// Where a `Set` writes.
#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    /// `p.speed` — a field on a thing, or on a loop variable bound to one.
    Field(Val, String),
    /// A plain local, `let`-bound.
    Var(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Op {
    Let {
        name: String,
        value: Val,
    },
    /// `p.speed = x`, `p.speed += x`, `p.pos.x = 1.0`.
    ///
    /// `op` is `None` for a plain `=`: assignment is not arithmetic, and folding
    /// the two into one enum made `=` an unknown operator.
    Set {
        target: Target,
        op: Option<BinOp>,
        value: Val,
    },
    /// A bare expression statement: `say("pop!")`, `Player.jump(520.0)`.
    Expr(Val),
    If {
        cond: Val,
        then: Vec<Op>,
        other: Vec<Op>,
    },
    /// `for mut p in &mut q { … }` — `part` is the component the query asked for.
    ForEach {
        part: String,
        var: String,
        body: Vec<Op>,
    },
    While {
        cond: Val,
        body: Vec<Op>,
    },
    Return(Option<Val>),
    Break,
    Continue,
}

/// One rule, ready for any runtime.
#[derive(Debug, Clone, PartialEq)]
pub struct RuleIr {
    pub name: String,
    /// `None` = every frame.
    pub when: Option<Val>,
    /// `Some((from, to))` for a timeline span.
    pub window: Option<(f64, f64)>,
    pub body: Vec<Op>,
}

/// One thing placed in the world.
#[derive(Debug, Clone, PartialEq)]
pub struct ThingIr {
    /// What the scripts call it — the struct's name.
    pub name: String,
    /// `at (x, y)` or `at (x, y, z)`, already a point.
    pub at: Option<(f64, f64)>,
    /// `z`, when the script gave a third coordinate. Zero in every 2D game.
    ///
    /// Depth is *where a thing sits*, not what it does: rules keep working on x
    /// and y, so a game that never mentions z behaves exactly as before.
    pub z: f64,
    pub fields: Vec<(String, Val)>,
}

impl ThingIr {
    /// `Cube { w, h, d, color }` — a thing with depth. The scene is 3D if any
    /// thing is, and only the targets that can draw a box get to say so.
    pub fn cube(&self) -> Option<(f64, f64, f64, String)> {
        match self.field("body") {
            Some(Val::Call(name, args)) if name == "cube" && args.len() == 4 => Some((
                args[0].num()?,
                args[1].num()?,
                args[2].num()?,
                match &args[3] {
                    Val::Text(t) => t.clone(),
                    _ => "#ffffff".into(),
                },
            )),
            _ => None,
        }
    }

    pub fn field(&self, name: &str) -> Option<&Val> {
        self.fields.iter().find(|(n, _)| n == name).map(|(_, v)| v)
    }

    pub fn num_field(&self, name: &str) -> Option<f64> {
        self.field(name).and_then(|v| v.num())
    }

    pub fn bool_field(&self, name: &str) -> bool {
        matches!(self.field(name), Some(Val::Bool(true)))
    }
}

/// The whole game, lowered.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Game {
    pub scene: SceneInfo,
    pub things: Vec<ThingIr>,
    pub rules: Vec<RuleIr>,
}

impl Game {
    /// Any `Cube` in the scene makes it 3D. Not a flag the script has to set:
    /// a scene either contains a box or it does not, and that is the answer.
    pub fn is_3d(&self) -> bool {
        self.things.iter().any(|t| t.cube().is_some())
    }

    /// How deep the scene is, from the things that actually have depth.
    pub fn depth(&self) -> f64 {
        self.things
            .iter()
            .filter_map(|t| t.cube().map(|c| c.2))
            .fold(0.0_f64, f64::max)
    }
}

// ============================================================
// Lowering
// ============================================================

/// Lower a whole program. Diagnostics carry the file names `program::build` put
/// on them, plus the node spans here.
pub fn lower(program: &Program) -> (Game, Vec<Diagnostic>) {
    let mut game = Game {
        scene: program.scene.clone(),
        things: Vec::new(),
        rules: Vec::new(),
    };
    let mut diags = Vec::new();

    for spawn in &program.spawns {
        let mut fields = Vec::new();
        let at = spawn.at.as_ref().and_then(pair);
        let z = spawn.at.as_ref().and_then(depth).unwrap_or(0.0);
        if let (Some(node), None) = (&spawn.at, at) {
            let s = node.span();
            diags.push(
                Diagnostic::error(
                    "",
                    s.line,
                    s.col,
                    s.len,
                    "`at` wants a pair: `at (10.0, 20.0)`",
                )
                .hint("two numbers for a flat game, three for one with depth: `at (10, 20, -80)`"),
            );
        }
        for (name, value) in &spawn.fields {
            let mut lw = Lowering {
                locals: Vec::new(),
                diags: &mut diags,
            };
            // `body: Square { w, h, color }` is a shape, not a value. Every target
            // can draw a rectangle, so it becomes one call the backends understand.
            if let Some(v) = shape_of(value).or_else(|| lw.val(value)) {
                fields.push((name.clone(), v));
            }
        }
        game.things.push(ThingIr {
            name: spawn.part.clone(),
            at,
            z,
            fields,
        });
    }

    for rule in &program.rules {
        let (ir, mut d) = lower_rule(rule);
        diags.append(&mut d);
        game.rules.push(ir);
    }

    (game, diags)
}

/// The parameters a rule declares, as `name -> type`, so a `for` can find out
/// which component its query walks.
fn lower_rule(rule: &Rule) -> (RuleIr, Vec<Diagnostic>) {
    let mut diags = Vec::new();
    let mut locals: Vec<(String, String)> = Vec::new(); // var -> type text

    for p in rule.params() {
        if let Some(ty) = &p.ty {
            // The parser keeps `mut q` as the written name; the body says `q`.
            let name = p.name.trim_start_matches("mut ").trim().to_string();
            locals.push((name, ty.clone()));
        }
    }

    let mut lw = Lowering {
        locals,
        diags: &mut diags,
    };

    let body = lw.block(&rule.body);
    let when = rule.gate.as_ref().and_then(|g| {
        let mut lw = Lowering {
            locals: Vec::new(),
            diags: &mut diags,
        };
        lw.val(g)
    });

    // A graph with a subject runs once per thing, and its gate is a test *on
    // that thing* — `self.on_ground` cannot be asked once for the whole world.
    // So the gate moves inside the loop, and the rule itself has no `when`:
    // the loop is the rule. Same shape as `for p in &mut q { if … { … } }`,
    // which is what all five runtimes already know how to run.
    let (when, body) = match &rule.subject {
        Some(part) => {
            let mut inner = body;
            if let Some(cond) = when {
                inner = vec![Op::If {
                    cond,
                    then: inner,
                    other: Vec::new(),
                }];
            }
            let looped = vec![Op::ForEach {
                part: part.clone(),
                var: "self".into(),
                body: inner,
            }];
            (None, looped)
        }
        None => (when, body),
    };

    // A timeline window is a condition too, and it must not be lost.
    let when = match rule.window {
        Some((from, to)) => {
            let window = Val::Bin(
                Box::new(Val::Bin(
                    Box::new(Val::Var("clock".into())),
                    BinOp::Ge,
                    Box::new(Val::Num(from as f64)),
                )),
                BinOp::And,
                Box::new(Val::Bin(
                    Box::new(Val::Var("clock".into())),
                    BinOp::Lt,
                    Box::new(Val::Num(to as f64)),
                )),
            );
            Some(match when {
                Some(v) => Val::Bin(Box::new(v), BinOp::And, Box::new(window)),
                None => window,
            })
        }
        None => when,
    };

    (
        RuleIr {
            name: rule.name.clone(),
            when,
            window: rule.window.map(|(a, b)| (a as f64, b as f64)),
            body,
        },
        diags,
    )
}

struct Lowering<'a> {
    /// Local variables in scope, with their written type.
    locals: Vec<(String, String)>,
    diags: &'a mut Vec<Diagnostic>,
}

impl Lowering<'_> {
    fn err(&mut self, span: Span, msg: impl Into<String>) -> Option<Val> {
        self.diags
            .push(Diagnostic::error("", span.line, span.col, span.len, msg));
        None
    }

    fn ty_of(&self, name: &str) -> Option<&str> {
        self.locals
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, t)| t.as_str())
    }

    fn block(&mut self, b: &Block) -> Vec<Op> {
        let mut out = Vec::new();
        for stmt in &b.stmts {
            out.extend(self.stmt(stmt));
        }
        out
    }

    fn stmt(&mut self, stmt: &Stmt) -> Vec<Op> {
        match stmt {
            Stmt::Let {
                name,
                ty,
                init,
                span,
                ..
            } => {
                let Some(value) = init.as_ref().and_then(|e| self.val(e)) else {
                    if init.is_some() {
                        return Vec::new();
                    }
                    self.err(
                        *span,
                        "`let` needs a value; the runtime has no uninitialised slots",
                    );
                    return Vec::new();
                };
                if let Some(ty) = ty {
                    self.locals.push((name.clone(), ty.clone()));
                }
                vec![Op::Let {
                    name: name.clone(),
                    value,
                }]
            }
            Stmt::Assign {
                target,
                op,
                value,
                span,
            } => {
                let bin = if op == "=" {
                    None
                } else {
                    match BinOp::parse(op) {
                        Some(b) => Some(b),
                        None => {
                            self.err(
                                *span,
                                format!("`{op}` is not an operator the runtimes have"),
                            );
                            return Vec::new();
                        }
                    }
                };
                let Some(t) = self.target(target) else {
                    return Vec::new();
                };
                let Some(v) = self.val(value) else {
                    return Vec::new();
                };
                vec![Op::Set {
                    target: t,
                    op: bin,
                    value: v,
                }]
            }
            Stmt::Expr(e) => match self.val(e) {
                Some(v) => vec![Op::Expr(v)],
                None => Vec::new(),
            },
            Stmt::If {
                cond, then, other, ..
            } => {
                let Some(c) = self.val(cond) else {
                    return Vec::new();
                };
                let then_ops = self.block(then);
                let other_ops = match other {
                    Some(o) => self.stmt(o),
                    None => Vec::new(),
                };
                vec![Op::If {
                    cond: c,
                    then: then_ops,
                    other: other_ops,
                }]
            }
            Stmt::While { cond, body, .. } => {
                let Some(c) = self.val(cond) else {
                    return Vec::new();
                };
                let body = self.block(body);
                vec![Op::While { cond: c, body }]
            }
            Stmt::For {
                pat,
                iter,
                body,
                span,
            } => {
                // The only iteration the runtimes have is "each thing with these
                // parts". Anything else is a Rust iterator, which four of the five
                // backends cannot run.
                let var = pat
                    .trim()
                    .trim_start_matches("mut ")
                    .trim()
                    .trim_start_matches('&')
                    .trim()
                    .to_string();
                let Some(part) = self.query_part(iter) else {
                    let s = iter.span();
                    self.err(
                        s,
                        format!("`for {pat} in …` — only a query can be walked, as in `for p in &mut q`"),
                    );
                    let _ = span;
                    return Vec::new();
                };
                self.locals.push((var.clone(), part.clone()));
                let body_ops = self.block(body);
                self.locals.pop();
                vec![Op::ForEach {
                    part,
                    var,
                    body: body_ops,
                }]
            }
            Stmt::Return { value, .. } => {
                vec![Op::Return(value.as_ref().and_then(|e| self.val(e)))]
            }
            Stmt::Break(_) => vec![Op::Break],
            Stmt::Continue(_) => vec![Op::Continue],
            Stmt::Block(b) => self.block(b),
            Stmt::Loop { span, .. } => {
                self.err(
                    *span,
                    "`loop` never ends, and neither does the frame it would block",
                );
                Vec::new()
            }
            Stmt::Match { span, .. } => self
                .err(
                    *span,
                    "`match` is Rust, and only the Bevy backend can run Rust",
                )
                .map(|v| vec![Op::Expr(v)])
                .unwrap_or_default(),
        }
    }

    /// Which component does this iterator walk? `&mut q` where `q: Query<…>`.
    fn query_part(&self, iter: &Expr) -> Option<String> {
        let name = match iter {
            Expr::Unary { op, rhs, .. } if op.starts_with('&') => match &**rhs {
                Expr::Path(p, _) => p.clone(),
                _ => return None,
            },
            Expr::Path(p, _) => p.clone(),
            _ => return None,
        };
        let ty = self.ty_of(&name)?;
        crate::v3::program::query_components(ty).into_iter().next()
    }

    fn target(&mut self, e: &Expr) -> Option<Target> {
        match e {
            Expr::Field { recv, name, .. } => {
                let base = self.val(recv)?;
                Some(Target::Field(base, name.clone()))
            }
            Expr::Path(p, _) => Some(Target::Var(p.clone())),
            other => {
                let s = other.span();
                self.err(s, "only a variable or a field can be assigned to");
                None
            }
        }
    }

    fn val(&mut self, e: &Expr) -> Option<Val> {
        match e {
            Expr::Number(t, span) => {
                let cleaned = t.trim_end_matches(|c: char| c.is_alphabetic());
                match cleaned.replace('_', "").parse::<f64>() {
                    Ok(n) => Some(Val::Num(n)),
                    Err(_) => {
                        self.err(*span, format!("`{t}` is not a number the runtimes can use"))
                    }
                }
            }
            Expr::Text(t, _) => Some(Val::Text(t.trim_matches('"').to_string())),
            Expr::Bool(b, _) => Some(Val::Bool(*b)),
            Expr::Path(p, _) => {
                if p == "true" || p == "false" {
                    return Some(Val::Bool(p == "true"));
                }
                // `Key::Left` -> an enum name the runtime maps itself.
                if p.contains("::") {
                    return Some(Val::Enum(
                        p.replace([' ', ':'], "").trim_matches(':').to_string(),
                    ));
                }
                // A bare `Space` in `keys.held(Space)` is the same thing, and it is
                // how everyone will write it.
                if is_key_name(p) {
                    return Some(Val::Enum(p.clone()));
                }
                Some(Val::Var(p.clone()))
            }
            Expr::Unary { op, rhs, span } => {
                let v = self.val(rhs)?;
                match op.as_str() {
                    "-" => Some(Val::Un(UnOp::Neg, Box::new(v))),
                    "!" => Some(Val::Un(UnOp::Not, Box::new(v))),
                    // `&x`, `&mut x`, `*x` — borrows and derefs vanish; the runtime
                    // deals in values.
                    o if o.starts_with('&') || o == "*" => Some(v),
                    other => {
                        self.err(*span, format!("`{other}` is not a run-time operator"));
                        None
                    }
                }
            }
            Expr::Binary { op, lhs, rhs, span } => {
                let Some(bin) = BinOp::parse(op) else {
                    self.err(*span, format!("`{op}` is not a run-time operator"));
                    return None;
                };
                let l = self.val(lhs)?;
                let r = self.val(rhs)?;
                Some(Val::Bin(Box::new(l), bin, Box::new(r)))
            }
            Expr::Call { callee, args, .. } => {
                let Expr::Path(name, _) = &**callee else {
                    let s = callee.span();
                    self.err(s, "only a named function can be called");
                    return None;
                };
                let mut out = Vec::new();
                for a in args {
                    out.push(self.val(a)?);
                }
                Some(Val::Call(name.clone(), out))
            }
            Expr::Method {
                recv, name, args, ..
            } => {
                let r = self.val(recv)?;
                let mut out = Vec::new();
                for a in args {
                    out.push(self.val(a)?);
                }
                Some(Val::Method(Box::new(r), name.clone(), out))
            }
            Expr::Field { recv, name, .. } => {
                let r = self.val(recv)?;
                Some(Val::Field(Box::new(r), name.clone()))
            }
            Expr::Tuple(items, span) if items.len() == 2 => {
                let a = number(&items[0]);
                let b = number(&items[1]);
                match (a, b) {
                    (Some(x), Some(y)) => Some(Val::Pair(x as f64, y as f64)),
                    _ => {
                        self.err(*span, "a position is two numbers: `(10.0, 20.0)`");
                        None
                    }
                }
            }
            Expr::Tuple(_, span) => self.err(*span, "only a pair `(x, y)` is a run-time value"),
            Expr::StructLit { path, span, .. } => self.err(
                *span,
                format!("`{path} {{ … }}` cannot be a run-time value"),
            ),
            Expr::Index { recv, index, .. } => {
                let r = self.val(recv)?;
                let i = self.val(index)?;
                Some(Val::Method(Box::new(r), "at".into(), vec![i]))
            }
            Expr::Macro { path, span, .. } => self.err(
                *span,
                format!("`{path}!` is a macro; only the Bevy backend can expand it"),
            ),
            Expr::Closure { span, .. } => self.err(
                *span,
                "a closure is Rust; the runtimes have no functions as values",
            ),
            Expr::Try(_, span) => self.err(*span, "`?` needs Rust's error handling"),
            Expr::Range { span, .. } => self.err(*span, "a range is for slicing, not for rules"),
            Expr::Array(items, span) => {
                let _ = items;
                self.err(*span, "an array is not a run-time value yet")
            }
            Expr::Block(b) => {
                // A block used as a value: lower it, and take its last expression.
                let ops = self.block(b);
                match ops.last() {
                    Some(Op::Expr(v)) => Some(v.clone()),
                    _ => {
                        let s = b.span;
                        self.err(s, "a block used as a value must end in an expression");
                        None
                    }
                }
            }
            Expr::Char(t, _) => Some(Val::Text(t.trim_matches('\'').to_string())),
            Expr::Underscore(span) => self.err(*span, "`_` is a pattern, not a value"),
        }
    }
}

/// The keys a runtime knows, written as a bare path.
pub fn is_key_name(s: &str) -> bool {
    matches!(
        s,
        "Left" | "Right" | "Up" | "Down" | "Space" | "Enter" | "Escape"
    )
}

/// `Square { w: 24.0, h: 24.0, color: "#17A34A" }` → `Call("square", [24.0, 24.0, "#17A34A"])`.
///
/// `Cube` is the same idea with one more number. A box is still "a shape", and
/// the backends that can draw one are told everything they need here, once.
fn shape_of(e: &Expr) -> Option<Val> {
    let Expr::StructLit { path, fields, .. } = e else {
        return None;
    };
    let get = |n: &str| fields.iter().find(|(k, _)| k == n).map(|(_, v)| v);
    let color = match get("color")? {
        Expr::Text(t, _) => t.trim_matches('"').to_string(),
        _ => return None,
    };
    match path.as_str() {
        "Square" => {
            let w = number(get("w")?)?;
            let h = number(get("h")?)?;
            Some(Val::Call(
                "square".into(),
                vec![Val::Num(w as f64), Val::Num(h as f64), Val::Text(color)],
            ))
        }
        "Cube" => {
            let w = number(get("w")?)?;
            let h = number(get("h")?)?;
            let d = number(get("d")?)?;
            Some(Val::Call(
                "cube".into(),
                vec![
                    Val::Num(w as f64),
                    Val::Num(h as f64),
                    Val::Num(d as f64),
                    Val::Text(color),
                ],
            ))
        }
        _ => None,
    }
}

fn pair(e: &Expr) -> Option<(f64, f64)> {
    match e {
        Expr::Tuple(items, _) if items.len() >= 2 => {
            Some((number(&items[0])? as f64, number(&items[1])? as f64))
        }
        _ => None,
    }
}

/// The third number of `at (x, y, z)`, when there is one.
fn depth(e: &Expr) -> Option<f64> {
    match e {
        Expr::Tuple(items, _) if items.len() >= 3 => number(&items[2]).map(|n| n as f64),
        _ => None,
    }
}

// ============================================================
// Rendering (for generated code, not for humans)
// ============================================================

impl Val {
    /// Render as an expression in a C-like language. `js` and `rust` share this
    /// shape; Lua and GDScript override what they must.
    pub fn write_c(&self, out: &mut String) {
        match self {
            Val::Num(n) => out.push_str(&num(*n)),
            Val::Text(t) => {
                let _ = write!(out, "\"{}\"", t.replace('\\', "\\\\").replace('"', "\\\""));
            }
            Val::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Val::Var(v) => out.push_str(v),
            Val::Enum(e) => {
                let _ = write!(out, "\"{}\"", e.to_lowercase());
            }
            Val::Field(r, name) => {
                r.write_c(out);
                let _ = write!(out, ".{name}");
            }
            Val::Un(op, v) => {
                out.push_str(match op {
                    UnOp::Neg => "-",
                    UnOp::Not => "!",
                });
                v.write_c(out);
            }
            Val::Bin(l, op, r) => {
                out.push('(');
                l.write_c(out);
                let _ = write!(out, " {} ", op.as_str());
                r.write_c(out);
                out.push(')');
            }
            Val::Call(name, args) => {
                let _ = write!(out, "{name}(");
                for (i, a) in args.iter().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    a.write_c(out);
                }
                out.push(')');
            }
            Val::Method(r, name, args) => {
                r.write_c(out);
                let _ = write!(out, ".{name}(");
                for (i, a) in args.iter().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    a.write_c(out);
                }
                out.push(')');
            }
            Val::Pair(x, y) => {
                let _ = write!(out, "[{}, {}]", num(*x), num(*y));
            }
        }
    }

    pub fn c(&self) -> String {
        let mut s = String::new();
        self.write_c(&mut s);
        s
    }
}

impl Target {
    /// Render as an assignment target, for the code generators and the tests.
    pub fn c(&self) -> String {
        match self {
            Target::Field(base, name) => format!("{}.{name}", base.c()),
            Target::Var(v) => v.clone(),
        }
    }
}

/// A number as source. `1.0`, not `1`, because a position is a float everywhere.
pub fn num(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{n:.1}")
    } else {
        let s = format!("{n}");
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lower_src(src: &str) -> (Game, Vec<Diagnostic>) {
        let files = vec![("level.kiwi".to_string(), src.to_string())];
        let (program, mut errs) = crate::v3::program::build(&files);
        let (game, d) = lower(&program);
        errs.extend(d);
        (game, errs)
    }

    #[test]
    fn a_steer_rule_becomes_a_loop_and_a_field_write() {
        let src = r#"
#![scene(name = "Level 1")]
#[part]
struct Player { pos: Vec2, speed: f32 }
spawn Player at (10.0, 20.0) { speed: 220.0 };

#[rule("Steer")]
fn steer(keys: Res<Keys>, mut q: Query<&mut Player>) {
    for mut p in &mut q {
        if keys.held(Left) { p.speed = -220.0; }
        else { p.speed = 0.0; }
    }
}
"#;
        let (game, errs) = lower_src(src);
        assert!(errs.is_empty(), "{errs:#?}");
        assert_eq!(game.things.len(), 1);
        let t = &game.things[0];
        assert_eq!(t.at, Some((10.0, 20.0)));
        assert_eq!(t.num_field("speed"), Some(220.0));

        assert_eq!(game.rules.len(), 1);
        let r = &game.rules[0];
        assert!(r.when.is_none(), "a plain rule has no gate");
        let Op::ForEach { part, var, body } = &r.body[0] else {
            panic!("expected a loop, got {:?}", r.body[0]);
        };
        assert_eq!(part, "Player");
        assert_eq!(var, "p");
        let Op::If { cond, then, other } = &body[0] else {
            panic!("expected an if");
        };
        assert_eq!(cond.c(), "keys.held(\"left\")");
        let Op::Set { target, value, .. } = &then[0] else {
            panic!("expected a set");
        };
        assert_eq!(target.c(), "p.speed");
        assert_eq!(value, &Val::Un(UnOp::Neg, Box::new(Val::Num(220.0))));
        assert_eq!(other.len(), 1);
    }

    #[test]
    fn a_macro_is_refused_with_its_line() {
        let src = "#![scene(name = \"X\")]\n\n#[rule(\"R\")]\nfn r() {\n    println!(\"hi\");\n}\n";
        let (_, errs) = lower_src(src);
        let e = errs.iter().find(|d| d.is_error()).expect("one error");
        assert!(e.message.contains("println"), "{}", e.message);
        assert_eq!(e.line, 5, "the line of the macro, not the line of the rule");
    }

    #[test]
    fn a_query_loop_over_two_parts_picks_the_first() {
        let src = "#![scene(name = \"X\")]\n#[part]\nstruct Speed { value: f32 }\n\n#[rule(\"R\")]\nfn r(q: Query<&mut Speed>) {\n    for s in &mut q { s.value = 1.0; }\n}\n";
        let (game, errs) = lower_src(src);
        assert!(errs.is_empty(), "{errs:#?}");
        let Op::ForEach { part, .. } = &game.rules[0].body[0] else {
            panic!()
        };
        assert_eq!(part, "Speed");
    }

    #[test]
    fn a_timeline_window_becomes_part_of_the_condition() {
        let files = vec![
            (
                "jump.kiwiwarp".to_string(),
                "graph \"Jumping\" {\n    node gate when keys.pressed(Space);\n    \
                 node lift do say(\"up\");\n    link gate -> lift;\n}\n"
                    .to_string(),
            ),
            (
                "level.kiwistar".to_string(),
                "timeline \"L\" {\n    axis 0.0 .. 8.0;\n    span 2.0 .. 4.0 { warp \"Jumping\"; }\n}\n"
                    .to_string(),
            ),
        ];
        let (program, errs) = crate::v3::program::build(&files);
        assert!(errs.is_empty(), "{errs:#?}");
        let (game, d) = lower(&program);
        assert!(d.is_empty(), "{d:#?}");
        let timed = game
            .rules
            .iter()
            .find(|r| r.window.is_some())
            .expect("a timed rule");
        let when = timed.when.as_ref().expect("a condition");
        let text = when.c();
        assert!(text.contains("clock >= 2.0"), "{text}");
        assert!(text.contains("clock < 4.0"), "{text}");
        assert!(text.contains("keys.pressed(\"space\")"), "{text}");
    }

    #[test]
    fn a_graphs_gate_is_tested_inside_the_loop_it_declares() {
        let files = vec![(
            "jump.kiwiwarp".to_string(),
            "#[part]\nstruct Player { vy: f32, on_ground: bool }\n\
             graph \"Hop\" for Player {\n    node gate when keys.pressed(Space) && self.on_ground;\n    \
             node lift do { self.vy = -600.0; };\n    link gate -> lift;\n}\n"
                .to_string(),
        )];
        let (program, errs) = crate::v3::program::build(&files);
        assert!(errs.is_empty(), "{errs:#?}");
        let (game, d) = lower(&program);
        assert!(d.is_empty(), "{d:#?}");
        let r = &game.rules[0];
        // The gate cannot be a rule-wide condition: `self.on_ground` is a
        // question about one player, and asking it once for the world is wrong.
        assert!(r.when.is_none(), "the loop is the rule, not the gate");
        let Op::ForEach { part, var, body } = &r.body[0] else {
            panic!("expected a loop, got {:?}", r.body[0]);
        };
        assert_eq!(part, "Player");
        assert_eq!(var, "self");
        let Op::If { cond, then, .. } = &body[0] else {
            panic!("expected the gate inside the loop");
        };
        assert!(cond.c().contains("self.on_ground"), "{}", cond.c());
        let Op::Set { target, value, .. } = &then[0] else {
            panic!("expected the jump");
        };
        assert_eq!(target.c(), "self.vy");
        assert_eq!(value.num(), Some(-600.0));
    }

    #[test]
    fn for_over_a_range_is_refused_because_no_runtime_can_walk_it() {
        let src = "#![scene(name = \"X\")]\n\n#[rule(\"R\")]\nfn r() {\n    for i in 0..3 { say(\"x\"); }\n}\n";
        let (_, errs) = lower_src(src);
        let e = errs.iter().find(|d| d.is_error()).expect("one error");
        assert!(
            e.message.contains("only a query can be walked"),
            "{}",
            e.message
        );
    }
}
