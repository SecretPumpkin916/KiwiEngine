//! Turning the lowered tree back into statements — in someone else's language.
//!
//! The HTML backend embeds the tree and interprets it in JavaScript. GDScript and
//! Lua do not need that: they are compiled, so the tree becomes statements and the
//! engine runs native code. Same tree, two strategies, both honest.
//!
//! The three languages differ in exactly four places — boolean operators, block
//! delimiters, loop syntax, and how a method is called — so those are the only
//! places this file branches.

use std::fmt::Write as _;

use crate::emit::{assign, target, val, Flavor};
use crate::v3::ir::{Op, Val};

/// Write `ops` as statements, indented by `level` (four spaces each).
pub fn body(ops: &[Op], f: Flavor, level: usize, out: &mut String) {
    for op in ops {
        stmt(op, f, level, out);
    }
}

/// GDScript's own files are tab-indented, and mixing tabs with spaces is a parse
/// error there rather than a style opinion.
fn pad(level: usize, f: Flavor) -> String {
    match f {
        Flavor::Gd => "\t".repeat(level),
        _ => "    ".repeat(level),
    }
}

fn stmt(op: &Op, f: Flavor, level: usize, out: &mut String) {
    let p = pad(level, f);
    match op {
        Op::Let { name, value } => {
            let v = val(value, f);
            match f {
                Flavor::Lua => {
                    let _ = writeln!(out, "{p}local {name} = {v}");
                }
                _ => {
                    let _ = writeln!(out, "{p}var {name} = {v}");
                }
            }
        }
        Op::Set {
            target: t,
            op,
            value,
        } => {
            let o = assign(*op);
            let _ = writeln!(out, "{p}{} {o} {}", target(t, f), val(value, f));
            let _ = f;
        }
        Op::Expr(v) => {
            let one = val(v, f);
            let needs_result = matches!(v, Val::Call(..) | Val::Method(..));
            if f == Flavor::Gd && needs_result {
                // GDScript refuses a bare call as a statement: it warns about an
                // unused return value, and a warning in generated code is noise.
                let _ = writeln!(out, "{p}{one}");
            } else {
                let _ = writeln!(out, "{p}{one}");
            }
        }
        Op::If { cond, then, other } => {
            let c = val(cond, f);
            match f {
                Flavor::C => {
                    let _ = writeln!(out, "{p}if {c} {{");
                    body(then, f, level + 1, out);
                    if other.is_empty() {
                        let _ = writeln!(out, "{p}}}");
                    } else {
                        let _ = writeln!(out, "{p}}} else {{");
                        body(other, f, level + 1, out);
                        let _ = writeln!(out, "{p}}}");
                    }
                }
                Flavor::Gd => {
                    let _ = writeln!(out, "{p}if {c}:");
                    body(then, f, level + 1, out);
                    if !other.is_empty() {
                        let _ = writeln!(out, "{p}else:");
                        body(other, f, level + 1, out);
                    }
                }
                Flavor::Lua => {
                    let _ = writeln!(out, "{p}if {c} then");
                    body(then, f, level + 1, out);
                    if !other.is_empty() {
                        let _ = writeln!(out, "{p}else");
                        body(other, f, level + 1, out);
                    }
                    let _ = writeln!(out, "{p}end");
                }
            }
        }
        Op::ForEach {
            part,
            var,
            body: inner,
        } => match f {
            Flavor::C => {
                let _ = writeln!(out, "{p}for (var {var} of query(\"{part}\")) {{");
                body(inner, f, level + 1, out);
                let _ = writeln!(out, "{p}}}");
            }
            Flavor::Gd => {
                let v = crate::emit::local_name(var, f);
                let _ = writeln!(out, "{p}for {v} in query(\"{part}\"):");
                body(inner, f, level + 1, out);
            }
            Flavor::Lua => {
                let _ = writeln!(out, "{p}for _, {var} in ipairs(query(\"{part}\")) do");
                body(inner, f, level + 1, out);
                let _ = writeln!(out, "{p}end");
            }
        },
        Op::While { cond, body: inner } => {
            let c = val(cond, f);
            match f {
                Flavor::C => {
                    let _ = writeln!(out, "{p}while {c} {{");
                    body(inner, f, level + 1, out);
                    let _ = writeln!(out, "{p}}}");
                }
                Flavor::Gd => {
                    let _ = writeln!(out, "{p}while {c}:");
                    body(inner, f, level + 1, out);
                }
                Flavor::Lua => {
                    let _ = writeln!(out, "{p}while {c} do");
                    body(inner, f, level + 1, out);
                    let _ = writeln!(out, "{p}end");
                }
            }
        }
        Op::Return(v) => match v {
            Some(v) => {
                let _ = writeln!(out, "{p}return {}", val(v, f));
            }
            None => {
                let _ = writeln!(out, "{p}return");
            }
        },
        Op::Break => {
            let _ = writeln!(out, "{p}break");
        }
        Op::Continue => {
            let _ = writeln!(out, "{p}continue");
        }
    }
}

/// A whole rule as a function: `function steer() … end`.
pub fn function(name: &str, rule: &crate::v3::ir::RuleIr, f: Flavor, out: &mut String) {
    let when = rule.when.as_ref().map(|w| val(w, f));
    // Every language comments differently, and a generated file that cannot be
    // parsed is not generated code.
    let doc = match f {
        Flavor::C => format!("// rule: {name}"),
        Flavor::Gd => format!("# rule: {name}"),
        Flavor::Lua => format!("-- rule: {name}"),
    };
    let _ = writeln!(out, "{doc}");

    match f {
        Flavor::Gd => {
            let _ = writeln!(out, "func rule_{}():", sanitize(name));
            if let Some(w) = &when {
                let _ = writeln!(out, "\tif not {w}:");
                let _ = writeln!(out, "\t\treturn");
            }
            body(&rule.body, f, 1, out);
            let _ = writeln!(out);
        }
        Flavor::Lua => {
            let _ = writeln!(out, "local function rule_{}()", sanitize(name));
            if let Some(w) = &when {
                let _ = writeln!(out, "    if not ({w}) then return end");
            }
            body(&rule.body, f, 1, out);
            let _ = writeln!(out, "end");
            let _ = writeln!(out);
        }
        Flavor::C => {
            let _ = writeln!(out, "function rule_{}() {{", sanitize(name));
            if let Some(w) = &when {
                let _ = writeln!(out, "    if (!{w}) return;");
            }
            body(&rule.body, f, 1, out);
            let _ = writeln!(out, "}}");
            let _ = writeln!(out);
        }
    }
}

/// A name that is legal in all three targets and still tells you where it came from.
pub fn sanitize(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for (i, c) in name.chars().enumerate() {
        if c.is_alphanumeric() || c == '_' {
            if i == 0 && c.is_numeric() {
                out.push('_');
            }
            out.push(c);
        } else if c == ' ' || c == '@' || c == '-' || c == '.' {
            out.push('_');
        }
    }
    if out.is_empty() {
        "rule".into()
    } else {
        out
    }
}
