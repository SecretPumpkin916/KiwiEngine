//! JSON backend: the tree, for other programs.
//!
//! Written by hand rather than with a serializer, because `kiwi-script` has no
//! dependencies and I would like to keep it that way — the JSON here is small,
//! fully controlled, and stable enough to be a public format.

use std::fmt::Write as _;

use crate::ast::*;

pub fn generate(project: &Project) -> String {
    let player = project.player_name();
    let mut s = String::new();

    let _ = writeln!(s, "{{");
    let _ = writeln!(s, "  \"format\": \"kiwi-ir\",");
    let _ = writeln!(s, "  \"version\": \"{}\",", env!("CARGO_PKG_VERSION"));
    let _ = writeln!(s, "  \"scene\": {{");
    let _ = writeln!(s, "    \"name\": {},", string(&project.scene.name));
    let _ = writeln!(s, "    \"width\": {},", num(project.scene.width));
    let _ = writeln!(s, "    \"height\": {},", num(project.scene.height));
    let _ = writeln!(
        s,
        "    \"background\": {},",
        string(&project.scene.background)
    );
    let _ = writeln!(s, "    \"player\": {},", string(&player));
    let _ = writeln!(s, "    \"things\": [");
    for (i, t) in project.scene.things.iter().enumerate() {
        let comma = if i + 1 == project.scene.things.len() {
            ""
        } else {
            ","
        };
        let _ = writeln!(
            s,
            "      {{ \"name\": {}, \"x\": {}, \"y\": {}, \"moves\": {}, \"falls\": {}, \"square\": {}, \"player\": {}, \"static\": {}, \"spins\": {}, \"edible\": {}, \"text\": {} }}{comma}",
            string(&t.name),
            num(t.x),
            num(t.y),
            opt_num(t.moves),
            opt_num(t.falls),
            match &t.square {
                Some(r) => format!(
                    "{{ \"w\": {}, \"h\": {}, \"color\": {} }}",
                    num(r.w),
                    num(r.h),
                    string(&r.color)
                ),
                None => "null".into(),
            },
            t.is_player,
            t.is_static,
            t.spins,
            t.edible,
            match &t.text {
                Some(x) => string(x),
                None => "null".into(),
            }
        );
    }
    let _ = writeln!(s, "    ]");
    let _ = writeln!(s, "  }},");

    let rules = project.all_rules();
    let _ = writeln!(s, "  \"rules\": [");
    for (i, r) in rules.iter().enumerate() {
        let comma = if i + 1 == rules.len() { "" } else { "," };
        let _ = writeln!(
            s,
            "    {{ \"name\": {}, \"when\": {}, \"run\": [{}] }}{comma}",
            string(&r.name),
            when(&r.when, &player),
            r.run
                .iter()
                .map(|d| action(d, &player))
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    let _ = writeln!(s, "  ]");
    let _ = writeln!(s, "}}");
    s
}

/// Condition as a tagged object. The tag names are part of the public format.
pub fn when(w: &When, player: &str) -> String {
    match w {
        When::Always => "{\"t\":\"always\"}".into(),
        When::Hold(k) => format!("{{\"t\":\"hold\",\"key\":\"{}\"}}", k.name()),
        When::Release(k) => format!("{{\"t\":\"release\",\"key\":\"{}\"}}", k.name()),
        When::Press(k) => format!("{{\"t\":\"press\",\"key\":\"{}\"}}", k.name()),
        When::Idle => "{\"t\":\"idle\"}".into(),
        When::Grounded(who) => format!(
            "{{\"t\":\"grounded\",\"who\":{}}}",
            string(&who.name(player))
        ),
        When::Hits(a, b) => format!(
            "{{\"t\":\"hits\",\"who\":{},\"what\":{}}}",
            string(&a.name(player)),
            string(b)
        ),
        When::Offscreen(who) => format!(
            "{{\"t\":\"offscreen\",\"who\":{}}}",
            string(&who.name(player))
        ),
        When::InTime(a, b) => format!("{{\"t\":\"time\",\"from\":{},\"to\":{}}}", num(*a), num(*b)),
        When::And(a, b) => format!(
            "{{\"t\":\"and\",\"a\":{},\"b\":{}}}",
            when(a, player),
            when(b, player)
        ),
        When::Or(a, b) => format!(
            "{{\"t\":\"or\",\"a\":{},\"b\":{}}}",
            when(a, player),
            when(b, player)
        ),
    }
}

pub fn action(d: &Do, player: &str) -> String {
    match d {
        Do::SetSpeed(who, v) => format!(
            "{{\"t\":\"speed\",\"who\":{},\"value\":{}}}",
            string(&who.name(player)),
            num(*v)
        ),
        Do::Jump(who, v) => format!(
            "{{\"t\":\"jump\",\"who\":{},\"value\":{}}}",
            string(&who.name(player)),
            num(*v)
        ),
        Do::Vanish(who) => format!("{{\"t\":\"vanish\",\"who\":{}}}", string(&who.name(player))),
        Do::AddScore(n) => format!("{{\"t\":\"score\",\"value\":{n}}}"),
        Do::Say(t) => format!("{{\"t\":\"say\",\"text\":{}}}", string(t)),
        Do::Respawn(who, x, y) => format!(
            "{{\"t\":\"respawn\",\"who\":{},\"x\":{},\"y\":{}}}",
            string(&who.name(player)),
            num(*x),
            num(*y)
        ),
    }
}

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

/// JSON has no `1.0`, and neither do we want `1.00000001` from a float round trip.
pub fn num(v: f32) -> String {
    if v.fract() == 0.0 && v.abs() < 1e9 {
        format!("{}", v as i64)
    } else {
        let s = format!("{v:.3}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

fn opt_num(v: Option<f32>) -> String {
    match v {
        Some(v) => num(v),
        None => "null".into(),
    }
}
