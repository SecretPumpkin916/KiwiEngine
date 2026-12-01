//! The v3 backends. One lowered game, several languages out.
//!
//! These read [`crate::v3::ir::Game`] — the flat tree — not the v3 syntax tree.
//! That is the whole point of lowering: the four non-Rust targets never see a
//! `for x in &mut q`, so there is nothing language-specific for them to choke on.
//!
//! Everything here shares [`crate::gen::Artifact`] and [`crate::gen::Target`], so
//! the CLI does not care which pipeline produced a file.

pub mod bevy;
pub mod codegen;
pub mod godot;
pub mod html;
pub mod json;
pub mod love;

use crate::gen::{Artifact, Target};
use crate::v3::ir::{BinOp, Game, Op, RuleIr, Target as SetTarget, UnOp, Val};

pub fn build(game: &Game, target: Target) -> Vec<Artifact> {
    match target {
        Target::Bevy => vec![Artifact::new(
            Target::Bevy.primary_path(),
            bevy::generate(game),
        )],
        Target::Html => vec![Artifact::new(
            Target::Html.primary_path(),
            html::generate(game),
        )],
        Target::Json => vec![Artifact::new(
            Target::Json.primary_path(),
            json::generate(game),
        )],
        Target::Godot => godot::generate(game),
        Target::Love => love::generate(game),
    }
}

// ============================================================
// Rendering a value, per family of language
// ============================================================

/// How a target spells the things every language spells differently.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flavor {
    /// `&&`, `!`, `true`, `"text"`. JavaScript, and Bevy's Rust inside a rule.
    C,
    /// `and`, `not`, `true`, `"text"`, `:` for blocks.
    Gd,
    /// `and`, `not`, `true`, `"text"`, `then … end`.
    Lua,
}

/// Render a value in `flavor`.
///
/// The shapes are so close that one function with three switches beats three
/// near-identical ones; the switches are exactly the places the languages differ.
/// What a local is called in the target language.
///
/// `self` is a keyword in GDScript — `for self in query(...)` is a parse error,
/// not a warning, and the whole file stops loading. Kiwi's `self` means "the
/// thing this loop is about", so the rename is mechanical, and both the loop
/// header and every use of it go through here, which is what keeps them agreeing.
pub fn local_name(name: &str, f: Flavor) -> String {
    match (name, f) {
        ("self", Flavor::Gd) => "_self".to_string(),
        _ => name.to_string(),
    }
}

pub fn val(v: &Val, f: Flavor) -> String {
    match v {
        Val::Num(n) => crate::v3::ir::num(*n),
        Val::Text(t) => format!("\"{}\"", t.replace('\\', "\\\\").replace('"', "\\\"")),
        Val::Bool(b) => match (b, f) {
            (true, _) => "true".into(),
            (false, _) => "false".into(),
        },
        Val::Var(v) => local_name(v, f),
        // A key is a string in every runtime; the case is the runtime's own.
        Val::Enum(e) => format!("\"{}\"", e.to_lowercase()),
        Val::Field(r, name) => format!("{}.{name}", val(r, f)),
        Val::Un(UnOp::Neg, v) => format!("(-{})", val(v, f)),
        Val::Un(UnOp::Not, v) => match f {
            Flavor::C => format!("(!{})", val(v, f)),
            _ => format!("(not {})", val(v, f)),
        },
        Val::Bin(l, op, r) => {
            let o = match (op, f) {
                (BinOp::And, Flavor::C) => "&&",
                (BinOp::Or, Flavor::C) => "||",
                (BinOp::And, _) => "and",
                (BinOp::Or, _) => "or",
                (o, _) => o.as_str(),
            };
            format!("({} {o} {})", val(l, f), val(r, f))
        }
        Val::Call(name, args) => {
            let args: Vec<String> = args.iter().map(|a| val(a, f)).collect();
            format!("{name}({})", args.join(", "))
        }
        Val::Method(r, name, args) => {
            let args: Vec<String> = args.iter().map(|a| val(a, f)).collect();
            // `keys.held(Space)` is a method on a table in JavaScript, but GDScript
            // and Lua have no such table — they get a function with the same name.
            // Same meaning, spelled the way each language spells it.
            if let Val::Var(base) = &**r {
                if base == "keys" {
                    let call = match (f, name.as_str()) {
                        (Flavor::Gd | Flavor::Lua, "held" | "down") => Some("key_held"),
                        (Flavor::Gd | Flavor::Lua, "pressed") => Some("key_pressed"),
                        (Flavor::Gd | Flavor::Lua, "released") => Some("key_released"),
                        _ => None,
                    };
                    if let Some(call) = call {
                        return format!("{call}({})", args.join(", "));
                    }
                }
            }
            let sep = match f {
                Flavor::Lua => ":",
                _ => ".",
            };
            format!("{}{sep}{name}({})", val(r, f), args.join(", "))
        }
        Val::Pair(x, y) => match f {
            Flavor::C => format!("[{}, {}]", crate::v3::ir::num(*x), crate::v3::ir::num(*y)),
            _ => format!("({}, {})", crate::v3::ir::num(*x), crate::v3::ir::num(*y)),
        },
    }
}

/// Render a `set` target.
pub fn target(t: &SetTarget, f: Flavor) -> String {
    match t {
        SetTarget::Field(base, name) => format!("{}.{name}", val(base, f)),
        SetTarget::Var(v) => v.clone(),
    }
}

/// `x = y` / `x += y`. `op = None` is a plain assignment.
pub fn assign(op: Option<BinOp>) -> &'static str {
    match op {
        None => "=",
        Some(BinOp::Add) => "+=",
        Some(BinOp::Sub) => "-=",
        Some(BinOp::Mul) => "*=",
        Some(BinOp::Div) => "/=",
        Some(BinOp::Rem) => "%=",
        // Compound comparisons do not exist as assignments; the lowerer never
        // produces them, and `=` is the safe thing to emit if it ever does.
        Some(_) => "=",
    }
}

/// Every rule, as one JSON array. Shared by the JSON backend and the HTML one,
/// which embeds the same rules the interpreter walks.
pub fn rules_json(game: &Game) -> String {
    let mut out = String::from("[");
    for (i, r) in game.rules.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&rule_json(r));
    }
    out.push(']');
    out
}

fn rule_json(r: &RuleIr) -> String {
    let when = match &r.when {
        Some(v) => value_json(v),
        None => "null".into(),
    };
    let window = match r.window {
        Some((a, b)) => format!("[{}, {}]", crate::v3::ir::num(a), crate::v3::ir::num(b)),
        None => "null".into(),
    };
    format!(
        "{{\"name\":{},\"when\":{when},\"window\":{window},\"body\":{}}}",
        json::string(&r.name),
        ops_json(&r.body)
    )
}

fn ops_json(ops: &[Op]) -> String {
    let mut out = String::from("[");
    for (i, op) in ops.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&op_json(op));
    }
    out.push(']');
    out
}

fn op_json(op: &Op) -> String {
    match op {
        Op::Let { name, value } => format!(
            "{{\"op\":\"let\",\"name\":{},\"value\":{}}}",
            json::string(name),
            value_json(value)
        ),
        Op::Set { target, op, value } => format!(
            "{{\"op\":\"set\",\"target\":{},\"by\":{},\"value\":{}}}",
            target_json(target),
            match op {
                Some(o) => json::string(o.as_str()),
                None => "null".into(),
            },
            value_json(value)
        ),
        Op::Expr(v) => format!("{{\"op\":\"expr\",\"value\":{}}}", value_json(v)),
        Op::If { cond, then, other } => format!(
            "{{\"op\":\"if\",\"cond\":{},\"then\":{},\"else\":{}}}",
            value_json(cond),
            ops_json(then),
            ops_json(other)
        ),
        Op::ForEach { part, var, body } => format!(
            "{{\"op\":\"each\",\"part\":{},\"as\":{},\"body\":{}}}",
            json::string(part),
            json::string(var),
            ops_json(body)
        ),
        Op::While { cond, body } => format!(
            "{{\"op\":\"while\",\"cond\":{},\"body\":{}}}",
            value_json(cond),
            ops_json(body)
        ),
        Op::Return(v) => format!(
            "{{\"op\":\"return\",\"value\":{}}}",
            match v {
                Some(v) => value_json(v),
                None => "null".into(),
            }
        ),
        Op::Break => "{\"op\":\"break\"}".into(),
        Op::Continue => "{\"op\":\"continue\"}".into(),
    }
}

fn target_json(t: &SetTarget) -> String {
    match t {
        SetTarget::Field(base, name) => format!(
            "{{\"field\":{},\"of\":{}}}",
            json::string(name),
            value_json(base)
        ),
        SetTarget::Var(v) => format!("{{\"var\":{}}}", json::string(v)),
    }
}

pub fn value_json(v: &Val) -> String {
    match v {
        Val::Num(n) => crate::v3::ir::num(*n),
        Val::Text(t) => json::string(t),
        Val::Bool(b) => b.to_string(),
        Val::Var(name) => format!("{{\"var\":{}}}", json::string(name)),
        Val::Enum(e) => format!("{{\"key\":{}}}", json::string(&e.to_lowercase())),
        Val::Field(r, name) => format!(
            "{{\"field\":{},\"of\":{}}}",
            json::string(name),
            value_json(r)
        ),
        Val::Un(op, v) => format!(
            "{{\"un\":{},\"value\":{}}}",
            json::string(match op {
                UnOp::Neg => "-",
                UnOp::Not => "!",
            }),
            value_json(v)
        ),
        Val::Bin(l, op, r) => format!(
            "{{\"bin\":{},\"a\":{},\"b\":{}}}",
            json::string(op.as_str()),
            value_json(l),
            value_json(r)
        ),
        Val::Call(name, args) => format!(
            "{{\"call\":{},\"args\":[{}]}}",
            json::string(name),
            args.iter().map(value_json).collect::<Vec<_>>().join(",")
        ),
        Val::Method(r, name, args) => format!(
            "{{\"method\":{},\"of\":{},\"args\":[{}]}}",
            json::string(name),
            value_json(r),
            args.iter().map(value_json).collect::<Vec<_>>().join(",")
        ),
        Val::Pair(x, y) => format!("[{}, {}]", crate::v3::ir::num(*x), crate::v3::ir::num(*y)),
    }
}
