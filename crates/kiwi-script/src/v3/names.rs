//! Name resolution for rule bodies.
//!
//! Before this, a typo in a rule was data: `p.speeed = 1.0` lowered to a field
//! nobody had, the interpreter read `None` as `0.0`, and the game ran with a
//! player that quietly never moved. That is the worst kind of bug in a language
//! whose selling point is "it is just Rust" — Rust would never do that.
//!
//! This pass runs after every file has been joined, so it knows all parts and
//! all functions no matter which file declared them. It deliberately checks
//! only names it can prove wrong: a part in a `Query`, a field on a variable
//! whose part is known, a method on `keys`, and a call to a function nobody
//! declared. Everything else stays alone rather than producing a confident lie.

use std::collections::HashMap;

use crate::diag::{closest, Diagnostic};

use super::program::{query_components, Program, Rule};
use super::syntax::{Block, Expr, Span, Stmt};

/// Fields the engine adds to a thing, regardless of what the part struct says.
/// `vy` is the example that matters: scripts set it, but nobody declares it.
const ENGINE_FIELDS: &[&str] = &[
    "x",
    "y",
    "z",
    "vx",
    "vy",
    "zspeed",
    "speed",
    "fall",
    "on_ground",
    "pos",
    "alive",
    "angle",
    "text",
    "w",
    "h",
    "d",
    "color",
    "fields",
    "score",
    "clock",
    "keys",
];

const ENGINE_CALLS: &[&str] = &[
    "near",
    "vanish",
    "add_score",
    "say",
    "random",
    "jump",
    "restart",
    "println",
    "format",
    "vec",
    "min",
    "max",
    "abs",
];

const KEY_METHODS: &[&str] = &["held", "pressed", "released", "down", "up"];

struct Names<'a> {
    /// Every declared part, for did-you-mean.
    parts: Vec<&'a str>,
    /// part -> the fields its struct declares.
    fields: HashMap<&'a str, Vec<&'a str>>,
    /// Functions and rules that exist, plus the engine's own calls.
    calls: Vec<&'a str>,
    diags: Vec<Diagnostic>,
}

impl<'a> Names<'a> {
    fn field_list(&self, part: &str) -> Vec<&str> {
        let mut out = ENGINE_FIELDS.to_vec();
        if let Some(own) = self.fields.get(part) {
            out.extend(own.iter().copied());
        }
        out
    }

    fn bad_field(&mut self, part: &str, name: &str, at: Span) {
        let options = self.field_list(part);
        if options.contains(&name) {
            return;
        }
        let mut d = Diagnostic::error(
            "",
            at.line,
            at.col,
            at.len,
            format!("`{part}` has no field called `{name}`"),
        );
        if let Some(near) = closest(name, options.iter().copied()) {
            d = d.hint(format!("did you mean `{near}`?"));
        } else {
            d = d.hint("the engine also has x, y, vx, vy, speed, fall and on_ground");
        }
        self.diags.push(d);
    }

    fn bad_part(&mut self, name: &str, at: Span) {
        if self.parts.contains(&name) {
            return;
        }
        let mut d = Diagnostic::error(
            "",
            at.line,
            at.col,
            at.len,
            format!("there is no part called `{name}` in this project"),
        );
        if let Some(near) = closest(name, self.parts.iter().copied()) {
            d = d.hint(format!("did you mean `{near}`?"));
        }
        self.diags.push(d);
    }

    fn bad_call(&mut self, name: &str, at: Span) {
        if self.calls.contains(&name) {
            return;
        }
        let mut d = Diagnostic::error(
            "",
            at.line,
            at.col,
            at.len,
            format!("no function called `{name}` in this project"),
        );
        if let Some(near) = closest(name, self.calls.iter().copied()) {
            d = d.hint(format!("did you mean `{near}`?"));
        }
        self.diags.push(d);
    }

    fn bad_method(&mut self, name: &str, at: Span) {
        if KEY_METHODS.contains(&name) {
            return;
        }
        let mut d = Diagnostic::error(
            "",
            at.line,
            at.col,
            at.len,
            format!("`keys` has no method called `{name}`"),
        );
        if let Some(near) = closest(name, KEY_METHODS.iter().copied()) {
            d = d.hint(format!("did you mean `keys.{near}(…)`?"));
        }
        self.diags.push(d);
    }

    /// A variable's part, known from a `Query<…>` parameter, a loop over one,
    /// or a graph's declared subject. Unknown variables are left alone: a local
    /// holding a struct literal is not a thing and has no parts to check.
    fn expr(&mut self, e: &Expr, env: &HashMap<String, String>) {
        match e {
            Expr::Field { recv, name, span } => {
                if let Expr::Path(var, _) = &**recv {
                    if let Some(part) = env.get(var) {
                        self.bad_field(part, name, *span);
                    }
                }
                self.expr(recv, env);
            }
            Expr::Method {
                recv,
                name,
                args,
                span,
            } => {
                let is_keys = matches!(&**recv, Expr::Path(v, _) if v == "keys");
                if is_keys {
                    self.bad_method(name, *span);
                }
                self.expr(recv, env);
                for a in args {
                    self.expr(a, env);
                }
            }
            Expr::Call { callee, args, .. } => {
                if let Expr::Path(name, span) = &**callee {
                    self.bad_call(name, *span);
                } else {
                    self.expr(callee, env);
                }
                for a in args {
                    self.expr(a, env);
                }
            }
            Expr::Unary { rhs, .. } | Expr::Try(rhs, _) => self.expr(rhs, env),
            Expr::Binary { lhs, rhs, .. } => {
                self.expr(lhs, env);
                self.expr(rhs, env);
            }
            Expr::Index { recv, index, .. } => {
                self.expr(recv, env);
                self.expr(index, env);
            }
            Expr::Tuple(items, _) | Expr::Array(items, _) => {
                for i in items {
                    self.expr(i, env);
                }
            }
            Expr::StructLit { fields, base, .. } => {
                for (_, v) in fields {
                    self.expr(v, env);
                }
                if let Some(b) = base {
                    self.expr(b, env);
                }
            }
            Expr::Block(b) => self.block(b, env),
            Expr::Range { from, to, .. } => {
                if let Some(v) = from {
                    self.expr(v, env);
                }
                if let Some(v) = to {
                    self.expr(v, env);
                }
            }
            Expr::Closure { body, .. } => self.expr(body, env),
            Expr::Macro { args, .. } => {
                for a in args {
                    self.expr(a, env);
                }
            }
            Expr::Path(..)
            | Expr::Number(..)
            | Expr::Text(..)
            | Expr::Char(..)
            | Expr::Bool(..)
            | Expr::Underscore(_) => {}
        }
    }

    fn block(&mut self, b: &Block, env: &HashMap<String, String>) {
        for s in &b.stmts {
            self.stmt(s, env);
        }
    }

    fn stmt(&mut self, s: &Stmt, env: &HashMap<String, String>) {
        match s {
            Stmt::Let { name, ty, init, .. } => {
                // `let p: &mut Player = …` is rare, but when it happens the
                // type is right there and ignoring it would be a missed check.
                let mut scope = env.clone();
                if let (Some(name), Some(ty)) = (Some(name.as_str()), ty.as_deref()) {
                    if let Some(part) = part_in_type(ty) {
                        if self.parts.contains(&part.as_str()) {
                            scope.insert(name.to_string(), part);
                        }
                    }
                }
                if let Some(v) = init {
                    self.expr(v, &scope);
                }
            }
            Stmt::Assign { target, value, .. } => {
                if let Expr::Field { recv, name, span } = target {
                    if let Expr::Path(var, _) = &**recv {
                        if let Some(part) = env.get(var.as_str()) {
                            self.bad_field(part, name.as_str(), *span);
                        }
                    }
                }
                self.expr(target, env);
                self.expr(value, env);
            }
            Stmt::Expr(e) => self.expr(e, env),
            Stmt::If {
                cond, then, other, ..
            } => {
                self.expr(cond, env);
                self.block(then, env);
                if let Some(o) = other {
                    self.stmt(o, env);
                }
            }
            Stmt::While { cond, body, .. } => {
                self.expr(cond, env);
                self.block(body, env);
            }
            Stmt::For {
                pat, iter, body, ..
            } => {
                self.expr(iter, env);
                let mut scope = env.clone();
                // `for p in &mut q` where `q: Query<&mut Player>`.
                if let Some(root) = root_path(iter) {
                    if let Some(part) = env.get(&root) {
                        scope.insert(clean_pat(pat), part.clone());
                    } else if self.parts.contains(&root.as_str()) {
                        // `for self in &mut Player` — a graph with a subject.
                        scope.insert(clean_pat(pat), root);
                    }
                }
                self.block(body, &scope);
            }
            Stmt::Loop { body, .. } | Stmt::Block(body) => self.block(body, env),
            Stmt::Match { value, arms, .. } => {
                self.expr(value, env);
                for a in arms {
                    self.expr(&a.body, env);
                }
            }
            Stmt::Return { value, .. } => {
                if let Some(v) = value {
                    self.expr(v, env);
                }
            }
            Stmt::Break(_) | Stmt::Continue(_) => {}
        }
    }
}

/// The identifier an iterator expression ultimately reads: `&mut q` → `q`.
fn root_path(e: &Expr) -> Option<String> {
    match e {
        Expr::Path(name, _) => Some(name.clone()),
        Expr::Unary { rhs, .. } | Expr::Try(rhs, _) | Expr::Closure { body: rhs, .. } => {
            root_path(rhs)
        }
        _ => None,
    }
}

/// `mut p` → `p`, `(a, b)` has no single part and stays as written.
fn clean_pat(p: &str) -> String {
    p.trim()
        .trim_start_matches("mut ")
        .trim()
        .trim_start_matches('&')
        .trim()
        .to_string()
}

/// A bare part name inside a type, if the type mentions one.
fn part_in_type(ty: &str) -> Option<String> {
    let c = query_components(ty).into_iter().next()?;
    Some(c)
}

fn initial_env(rule: &Rule, parts: &[&str]) -> (HashMap<String, String>, Vec<Diagnostic>) {
    let mut env = HashMap::new();
    let mut diags = Vec::new();
    if let Some(decl) = &rule.decl {
        for p in &decl.params {
            for c in query_components(p.ty.as_deref().unwrap_or("")) {
                if !parts.contains(&c.as_str()) && c != "Keys" {
                    let mut d = Diagnostic::error(
                        "",
                        p.span.line,
                        p.span.col,
                        p.span.len,
                        format!("there is no part called `{c}` in this project"),
                    );
                    if let Some(near) = closest(&c, parts.iter().copied()) {
                        d = d.hint(format!("did you mean `{near}`?"));
                    }
                    diags.push(d);
                }
                env.insert(p.name.clone(), c);
            }
            if let Some(ty) = &p.ty {
                if ty.contains("Keys") {
                    env.insert(p.name.clone(), "Keys".into());
                }
            }
        }
    }
    if let Some(subject) = &rule.subject {
        env.insert("self".into(), subject.clone());
    }
    (env, diags)
}

/// Check every rule after all files have been joined. Returns diagnostics with
/// no file name; the caller stamps the file when it knows it.
pub fn check(program: &Program) -> Vec<Diagnostic> {
    let parts: Vec<&str> = program
        .structs
        .iter()
        .filter(|s| s.is_part())
        .map(|s| s.name.as_str())
        .collect();

    let mut fields: HashMap<&str, Vec<&str>> = HashMap::new();
    for s in &program.structs {
        if s.is_part() {
            fields.insert(&s.name, s.fields.iter().map(|f| f.name.as_str()).collect());
        }
    }

    let mut calls: Vec<&str> = ENGINE_CALLS.to_vec();
    calls.extend(program.helpers.iter().map(|f| f.name.as_str()));
    calls.extend(program.rules.iter().map(|r| r.name.as_str()));

    let mut names = Names {
        parts,
        fields,
        calls,
        diags: Vec::new(),
    };
    let parts = names.parts.clone();

    for rule in &program.rules {
        if let Some(subject) = &rule.subject {
            if !parts.contains(&subject.as_str()) {
                names.bad_part(
                    subject,
                    rule.decl.as_ref().map(|d| d.span).unwrap_or_default(),
                );
            }
        }
        let (env, found) = initial_env(rule, &parts);
        names.diags.extend(found);
        if let Some(gate) = &rule.gate {
            names.expr(gate, &env);
        }
        names.block(&rule.body, &env);
    }

    names.diags
}
