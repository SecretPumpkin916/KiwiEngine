//! JSON backend: the lowered game, for other programs.
//!
//! This is the format the editor, the tests and anyone's own tools read. It is
//! written by hand — `kiwi-script` still has zero dependencies — and it is
//! deliberately *lowered*: you get operations, not a syntax tree, so a consumer
//! does not have to re-implement Kiwi's parser to know what a rule does.

use std::fmt::Write as _;

use crate::emit::{rules_json, value_json};
use crate::v3::ir::Game;

pub fn generate(game: &Game) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "{{");
    let _ = writeln!(s, "  \"format\": \"kiwi-ir\",");
    let _ = writeln!(s, "  \"version\": \"{}\",", env!("CARGO_PKG_VERSION"));
    let _ = writeln!(s, "  \"language\": \"v3\",");
    let _ = writeln!(s, "  \"scene\": {{");
    let _ = writeln!(s, "    \"name\": {},", string(&game.scene.name));
    let _ = writeln!(s, "    \"width\": {},", num(game.scene.width as f64));
    let _ = writeln!(s, "    \"height\": {},", num(game.scene.height as f64));
    let _ = writeln!(s, "    \"background\": {}", string(&game.scene.background));
    let _ = writeln!(s, "    \"is3d\": {},", game.is_3d());
    let _ = writeln!(s, "  }},");

    let _ = writeln!(s, "  \"things\": [");
    for (i, t) in game.things.iter().enumerate() {
        let comma = if i + 1 == game.things.len() { "" } else { "," };
        let at = match t.at {
            Some((x, y)) => format!("[{}, {}]", num(x), num(y)),
            None => "null".into(),
        };
        let fields: Vec<String> = t
            .fields
            .iter()
            .map(|(n, v)| format!("{}: {}", string(n), value_json(v)))
            .collect();
        let _ = writeln!(
            s,
            "    {{ \"name\": {}, \"at\": {at}, \"z\": {}, \"fields\": {{ {} }} }}{comma}",
            string(&t.name),
            num(t.z),
            fields.join(", ")
        );
    }
    let _ = writeln!(s, "  ],");

    let _ = writeln!(s, "  \"rules\": {}", rules_json(game));
    let _ = writeln!(s, "}}");
    s
}

/// Escape a string for JSON.
///
/// Kept here rather than borrowed from the v1 backend: a new pipeline that
/// depends on the one being replaced is how a codebase ends up with two of
/// everything and no way to delete either.
pub fn string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub fn num(n: f64) -> String {
    crate::v3::ir::num(n)
}
