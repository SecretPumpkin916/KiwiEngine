//! Parser: tokens in, tree out, diagnostics as data.
//!
//! Two rules shape this file.
//!
//! 1. **Never stop at the first error.** A build that reports one problem, you fix
//!    it, rebuild, and get the next one is a compiler that wastes your afternoon.
//!    This one collects everything it can.
//! 2. **Every error carries a span.** Column and length, from the token that is
//!    actually wrong, so the editor can underline exactly it.

use crate::ast::*;
use crate::diag::{closest, Diagnostic};
use crate::lexer::{Kind, Line, Token};
use crate::vocab::{all_spellings, canon};

/// Words that can start a line, for "did you mean".
const STARTERS: &[&str] = &[
    "scene",
    "window",
    "background",
    "thing",
    "rule",
    "when",
    "rust",
    "warp",
    "node",
    "link",
    "star",
    "axis",
    "segment",
    "at",
    "moves",
    "falls",
    "square",
    "player",
    "static",
    "spins",
    "edible",
    "text",
];

// ============================================================
// `.kiwi` — scene + rules
// ============================================================

pub fn parse_script(file: &str, src: &str, project: &mut Project) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    let mut current: Option<usize> = None;
    let mut rule_name = String::new();
    let mut raw: Option<String> = None;

    for (i, text) in src.lines().enumerate() {
        let line = Line::new(i + 1, text);

        // inside `rust { ... }`: copy until the closing brace
        if let Some(buf) = raw.as_mut() {
            if text.trim() == "}" {
                project.scene.raw.push(buf.trim_end().to_string());
                raw = None;
            } else {
                buf.push_str(text);
                buf.push('\n');
            }
            continue;
        }

        if line.is_empty() {
            continue;
        }

        let head = line.tokens[0].clone();
        if head.is_word("rust") {
            raw = Some(String::new());
            continue;
        }

        match canon(&head.text) {
            "scene" => match line.at(1) {
                Some(t) if t.is(Kind::Text) => project.scene.name = t.text.clone(),
                _ => out.push(missing(file, &line, 1, "a name", "scene \"First Level\"")),
            },
            "window" => match two_numbers(&line.tokens[1..]) {
                Some((w, h)) => {
                    project.scene.width = w;
                    project.scene.height = h;
                }
                None => out.push(missing(file, &line, 1, "two sizes", "window 960 x 540")),
            },
            "background" => match line.at(1) {
                Some(t) if t.is(Kind::Colour) => project.scene.background = t.text.clone(),
                Some(t) => out.push(
                    Diagnostic::error(
                        file,
                        line.number,
                        t.col,
                        t.text.chars().count(),
                        format!("`{}` is not a colour", t.text),
                    )
                    .hint("colours look like #RRGGBB"),
                ),
                None => out.push(missing(file, &line, 1, "a colour", "background #F2F5FB")),
            },
            "thing" => {
                let (name, next) = match line.at(1) {
                    Some(t) if t.is(Kind::Word) => (t.text.clone(), 2),
                    Some(t) => {
                        out.push(
                            Diagnostic::error(
                                file,
                                line.number,
                                t.col,
                                t.text.chars().count(),
                                "a thing needs a name",
                            )
                            .hint("names are bare words: thing Player at (100, 100)"),
                        );
                        continue;
                    }
                    None => {
                        out.push(missing(
                            file,
                            &line,
                            1,
                            "a name",
                            "thing Player at (100, 100)",
                        ));
                        continue;
                    }
                };

                let mut pos = (0.0, 0.0);
                let mut idx = next;
                if let Some(t) = line.at(idx) {
                    if t.is_word("at") {
                        idx += 1;
                    }
                }
                if let Some((x, y)) = two_numbers(&line.tokens[idx..]) {
                    pos = (x, y);
                } else {
                    out.push(
                        Diagnostic::error(
                            file,
                            line.number,
                            line.end_col(),
                            1,
                            "a thing needs a position",
                        )
                        .hint("write `thing Player at (100, 100)`"),
                    );
                }

                project.scene.things.push(Thing::new(name, pos.0, pos.1));
                current = Some(project.scene.things.len() - 1);
            }
            "at" => {
                let Some((x, y)) = two_numbers(&line.tokens[1..]) else {
                    out.push(missing(file, &line, 1, "two numbers", "at (100, 100)"));
                    continue;
                };
                match current {
                    Some(i) => {
                        project.scene.things[i].x = x;
                        project.scene.things[i].y = y;
                    }
                    None => out.push(orphan(file, &line)),
                }
            }
            "moves" => {
                let Some(v) = one_number(&line.tokens[1..]) else {
                    out.push(missing(file, &line, 1, "a speed", "moves 220"));
                    continue;
                };
                match current {
                    Some(i) => project.scene.things[i].moves = Some(v),
                    None => out.push(orphan(file, &line)),
                }
            }
            "falls" => {
                let Some(v) = one_number(&line.tokens[1..]) else {
                    out.push(missing(file, &line, 1, "a gravity", "falls 900"));
                    continue;
                };
                match current {
                    Some(i) => project.scene.things[i].falls = Some(v),
                    None => out.push(orphan(file, &line)),
                }
            }
            "square" => match rect(&line, 1) {
                Ok(r) => match current {
                    Some(i) => project.scene.things[i].square = Some(r),
                    None => out.push(orphan(file, &line)),
                },
                Err(d) => out.push(d),
            },
            "spins" | "edible" => {
                let is_spins = canon(&head.text) == "spins";
                match current {
                    Some(i) => {
                        if is_spins {
                            project.scene.things[i].spins = true;
                        } else {
                            project.scene.things[i].edible = true;
                        }
                    }
                    None => out.push(orphan(file, &line)),
                }
            }
            "player" | "static" => {
                let is_player = canon(&head.text) == "player";
                match current {
                    Some(i) => {
                        if is_player {
                            project.scene.things[i].is_player = true;
                        } else {
                            project.scene.things[i].is_static = true;
                        }
                    }
                    None => out.push(orphan(file, &line)),
                }
            }
            "text" => {
                let value = match line.at(1) {
                    Some(t) if t.is(Kind::Text) => t.text.clone(),
                    _ => {
                        out.push(missing(
                            file,
                            &line,
                            1,
                            "quoted text",
                            "text \"A / D to move\"",
                        ));
                        continue;
                    }
                };
                match current {
                    Some(i) => project.scene.things[i].text = Some(value),
                    None => out.push(orphan(file, &line)),
                }
            }
            "rule" => match line.at(1) {
                Some(t) if t.is(Kind::Text) => rule_name = t.text.clone(),
                _ => out.push(missing(file, &line, 1, "a name in quotes", "rule \"Jump\"")),
            },
            "when" => {
                let Some(split) = line.tokens.iter().rposition(|t| t.is(Kind::Arrow)) else {
                    out.push(
                        Diagnostic::error(
                            file,
                            line.number,
                            line.end_col(),
                            1,
                            "this line has no `->`",
                        )
                        .hint("a rule reads `when <condition> -> <actions>`"),
                    );
                    continue;
                };
                // A condition may itself end in an arrow, when the key is the
                // arrow key: `when hold →`. So we take the *last* arrow.
                let cond = &line.tokens[1..split];
                let acts = &line.tokens[split + 1..];

                let when = match parse_when(cond, file, line.number) {
                    Ok(w) => w,
                    Err(d) => {
                        out.push(d);
                        continue;
                    }
                };
                let run = match parse_actions(acts, file, line.number) {
                    Ok(r) => r,
                    Err(mut d) => {
                        out.append(&mut d);
                        continue;
                    }
                };
                project.scene.rules.push(Rule {
                    name: if rule_name.is_empty() {
                        "rule".into()
                    } else {
                        rule_name.clone()
                    },
                    when,
                    run,
                    at: Loc {
                        file: file.to_string(),
                        line: line.number,
                    },
                });
            }
            other => {
                let near = closest(other, STARTERS.iter().copied());
                let mut d = Diagnostic::error(
                    file,
                    line.number,
                    head.col,
                    head.text.chars().count(),
                    format!("unknown word `{other}`"),
                );
                if let Some(n) = near {
                    d = d.hint(format!("did you mean `{n}`?"));
                }
                out.push(d);
            }
        }
    }

    if let Some(buf) = raw {
        out.push(
            Diagnostic::error(
                file,
                src.lines().count().max(1),
                1,
                1,
                "`rust {` is never closed",
            )
            .hint("add a line with a single `}`"),
        );
        project.scene.raw.push(buf.trim_end().to_string());
    }

    out
}

// ============================================================
// `.kiwiwarp` — node graph
// ============================================================

pub fn parse_warp(file: &str, src: &str, project: &mut Project) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    let mut warp = Warp {
        name: "untitled".into(),
        nodes: Vec::new(),
        links: Vec::new(),
        at: Loc {
            file: file.to_string(),
            line: 1,
        },
    };

    for (i, text) in src.lines().enumerate() {
        let line = Line::new(i + 1, text);
        if line.is_empty() {
            continue;
        }
        let head = line.tokens[0].clone();
        match canon(&head.text) {
            "warp" => match line.at(1) {
                Some(t) if t.is(Kind::Text) => warp.name = t.text.clone(),
                _ => out.push(missing(file, &line, 1, "a name", "warp \"Jump\"")),
            },
            "node" => {
                let (id, next) = match line.at(1) {
                    Some(t) if t.is(Kind::Word) => (t.text.clone(), 2),
                    _ => {
                        out.push(missing(
                            file,
                            &line,
                            1,
                            "an id",
                            "node gate when press space",
                        ));
                        continue;
                    }
                };
                let kind_token = match line.at(next) {
                    Some(t) if t.is(Kind::Word) => t.clone(),
                    _ => {
                        out.push(missing(
                            file,
                            &line,
                            next,
                            "`when` or `do`",
                            "node gate when press space",
                        ));
                        continue;
                    }
                };

                // `@ x y` is a canvas position, not language. Split it off first.
                let at = line.tokens.iter().position(|t| t.text == "@");
                let stop = at.unwrap_or(line.tokens.len());
                let body_tokens = &line.tokens[next + 1..stop];
                let body = join_tokens(body_tokens);

                // Everything after @ should be two numbers; anything else is a typo
                // we can still be polite about.
                let (mut x, mut y) = (0.0, 0.0);
                if let Some(start) = at {
                    match two_numbers(&line.tokens[start + 1..]) {
                        Some(p) => (x, y) = p,
                        None => out.push(
                            Diagnostic::error(
                                file,
                                line.number,
                                line.tokens[start].col,
                                1,
                                "`@` needs two numbers",
                            )
                            .hint("`@ 120 96` is the canvas position"),
                        ),
                    }
                }

                let kind = match canon(&kind_token.text) {
                    "when" => NodeKind::When,
                    "do" => NodeKind::Do,
                    other => {
                        out.push(
                            Diagnostic::error(
                                file,
                                line.number,
                                kind_token.col,
                                kind_token.text.chars().count(),
                                format!("`{other}` is not a node kind"),
                            )
                            .hint("a node is either `when <condition>` or `do <action>`"),
                        );
                        continue;
                    }
                };

                if warp.nodes.iter().any(|n| n.id == id) {
                    out.push(
                        Diagnostic::error(
                            file,
                            line.number,
                            line.tokens[1].col,
                            id.chars().count(),
                            format!("two nodes named `{id}`"),
                        )
                        .hint("ids must be unique inside one graph"),
                    );
                    continue;
                }

                // The body must parse; if it does not, the node is still recorded
                // so the editor can show it while you fix it.
                let parsed = match kind {
                    NodeKind::When => match parse_when(body_tokens, file, line.number) {
                        Ok(w) => Parsed::When(w),
                        Err(d) => {
                            out.push(d);
                            Parsed::None
                        }
                    },
                    NodeKind::Do => match parse_actions(body_tokens, file, line.number) {
                        Ok(d) => Parsed::Do(d),
                        Err(mut d) => {
                            out.append(&mut d);
                            Parsed::None
                        }
                    },
                };

                warp.nodes.push(Node {
                    id,
                    kind,
                    body,
                    parsed,
                    x,
                    y,
                });
            }
            "link" => {
                let arrow = line.tokens.iter().position(|t| t.is(Kind::Arrow));
                let Some(i) = arrow else {
                    out.push(
                        Diagnostic::error(
                            file,
                            line.number,
                            line.end_col(),
                            1,
                            "a link needs `->`",
                        )
                        .hint("`link gate -> lift`"),
                    );
                    continue;
                };
                let from = line.tokens[..i].last().map(|t| t.text.clone());
                let to = line.tokens[i + 1..].first().map(|t| t.text.clone());
                match (from, to) {
                    (Some(a), Some(b)) => warp.links.push((a, b)),
                    _ => out.push(missing(file, &line, i, "two node ids", "link gate -> lift")),
                }
            }
            other => {
                let mut d = Diagnostic::error(
                    file,
                    line.number,
                    head.col,
                    head.text.chars().count(),
                    format!("`.kiwiwarp` has no `{other}`"),
                );
                if let Some(n) = closest(other, ["warp", "node", "link"]) {
                    d = d.hint(format!("did you mean `{n}`?"));
                }
                out.push(d);
            }
        }
    }

    // Links must join nodes that exist.
    for (from, to) in &warp.links {
        for id in [from, to] {
            if warp.node(id).is_none() {
                out.push(
                    Diagnostic::error(
                        file,
                        1,
                        1,
                        1,
                        format!("link points at `{id}`, which is not a node"),
                    )
                    .hint("check the ids on the `node` lines"),
                );
            }
        }
    }
    if warp.gate().is_none() && !warp.nodes.is_empty() {
        out.push(
            Diagnostic::warn(
                file,
                1,
                1,
                1,
                format!("graph `{}` has no `when` node", warp.name),
            )
            .hint("without a gate it never fires"),
        );
    }

    project.warps.insert(warp.name.clone(), warp);
    out
}

// ============================================================
// `.kiwistar` — timeline
// ============================================================

pub fn parse_star(file: &str, src: &str, project: &mut Project) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    let mut star = Star {
        name: "untitled".into(),
        length: 10.0,
        segments: Vec::new(),
        at: Loc {
            file: file.to_string(),
            line: 1,
        },
    };

    for (i, text) in src.lines().enumerate() {
        let line = Line::new(i + 1, text);
        if line.is_empty() {
            continue;
        }
        let head = line.tokens[0].clone();
        match canon(&head.text) {
            "star" => match line.at(1) {
                Some(t) if t.is(Kind::Text) => star.name = t.text.clone(),
                _ => out.push(missing(file, &line, 1, "a name", "star \"Level 1\"")),
            },
            "axis" => match two_numbers(&line.tokens[1..]) {
                Some((_, to)) => star.length = to,
                None => out.push(missing(file, &line, 1, "two numbers", "axis 0 12")),
            },
            "segment" => {
                let Some((from, to)) = two_numbers(&line.tokens[1..]) else {
                    out.push(missing(
                        file,
                        &line,
                        1,
                        "a start and an end",
                        "segment 0 4 use \"Jump\"",
                    ));
                    continue;
                };
                let use_at = line.tokens.iter().position(|t| t.is_word("use"));
                let Some(u) = use_at else {
                    out.push(
                        Diagnostic::error(
                            file,
                            line.number,
                            line.end_col(),
                            1,
                            "a segment needs `use \"<graph>\"`",
                        )
                        .hint("segment 0 4 use \"Jump\""),
                    );
                    continue;
                };
                let uses = match line.at(u + 1) {
                    Some(t) if t.is(Kind::Text) => t.text.clone(),
                    _ => {
                        out.push(missing(
                            file,
                            &line,
                            u + 1,
                            "a graph name in quotes",
                            "segment 0 4 use \"Jump\"",
                        ));
                        continue;
                    }
                };
                if to <= from {
                    out.push(
                        Diagnostic::error(
                            file,
                            line.number,
                            line.tokens[1].col,
                            1,
                            "this segment ends before it starts",
                        )
                        .hint(format!(
                            "{from} to {to} is empty; try {from} to {}",
                            from + 1.0
                        )),
                    );
                    continue;
                }
                star.segments.push(Segment { from, to, uses });
            }
            other => {
                let mut d = Diagnostic::error(
                    file,
                    line.number,
                    head.col,
                    head.text.chars().count(),
                    format!("`.kiwistar` has no `{other}`"),
                );
                if let Some(n) = closest(other, ["star", "axis", "segment"]) {
                    d = d.hint(format!("did you mean `{n}`?"));
                }
                out.push(d);
            }
        }
    }

    star.segments.sort_by(|a, b| {
        a.from
            .partial_cmp(&b.from)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    project.stars.insert(star.name.clone(), star);
    out
}

// ============================================================
// Conditions
// ============================================================

pub fn parse_when(tokens: &[Token], file: &str, line_no: usize) -> Result<When, Diagnostic> {
    if tokens.is_empty() {
        return Ok(When::Always);
    }

    // `or` binds looser than `and`.
    if let Some(i) = find_word(tokens, "or") {
        return Ok(When::Or(
            Box::new(parse_when(&tokens[..i], file, line_no)?),
            Box::new(parse_when(&tokens[i + 1..], file, line_no)?),
        ));
    }
    if let Some(i) = find_word(tokens, "and") {
        return Ok(When::And(
            Box::new(parse_when(&tokens[..i], file, line_no)?),
            Box::new(parse_when(&tokens[i + 1..], file, line_no)?),
        ));
    }

    let first = &tokens[0];
    let key = canon(&first.text);

    match key {
        "always" => Ok(When::Always),
        "grounded" if tokens.len() == 1 => Ok(When::Grounded(Who::Player)),
        "offscreen" if tokens.len() == 1 => Ok(When::Offscreen(Who::Player)),
        "hold" | "press" => {
            let k = key_of(tokens.get(1), file, line_no)?;
            Ok(if key == "hold" {
                When::Hold(k)
            } else {
                When::Press(k)
            })
        }
        "release" => match tokens.get(1) {
            None => Ok(When::Idle),
            Some(_) => Ok(When::Release(key_of(tokens.get(1), file, line_no)?)),
        },
        "hits" => match tokens.get(1) {
            Some(t) if t.is(Kind::Word) => Ok(When::Hits(Who::Player, t.text.clone())),
            _ => Err(need_object(first, file, line_no, "hits")),
        },
        // `Player.hits Coin`, `Player.grounded`, `Player.offscreen`
        _ => {
            if tokens.len() >= 3 && tokens[1].is(Kind::Dot) {
                let who = Who::Named(tokens[0].text.clone());
                let verb = canon(&tokens[2].text);
                return match verb {
                    "grounded" => Ok(When::Grounded(who)),
                    "offscreen" => Ok(When::Offscreen(who)),
                    "hits" => match tokens.get(3) {
                        Some(t) if t.is(Kind::Word) => Ok(When::Hits(who, t.text.clone())),
                        _ => Err(need_object(&tokens[2], file, line_no, "hits")),
                    },
                    other => Err(Diagnostic::error(
                        file,
                        line_no,
                        tokens[2].col,
                        tokens[2].text.chars().count(),
                        format!("`{other}` is not a condition"),
                    )
                    .hint("known checks: grounded, offscreen, hits <thing>")),
                };
            }

            let typed = first.text.clone();
            Err(Diagnostic::error(
                file,
                line_no,
                first.col,
                typed.chars().count(),
                format!("`{typed}` is not a condition"),
            )
            .hint(
                "try: always, hold <key>, press <key>, release, grounded, hits <thing>, offscreen",
            )
            .hint_maybe(closest(&typed, all_spellings())))
        }
    }
}

// ============================================================
// Actions
// ============================================================

pub fn parse_actions(
    tokens: &[Token],
    file: &str,
    line_no: usize,
) -> Result<Vec<Do>, Vec<Diagnostic>> {
    if tokens.is_empty() {
        return Err(vec![Diagnostic::error(
            file,
            line_no,
            1,
            1,
            "`->` needs something after it",
        )
        .hint("for example: -> score += 1, say \"nice\"")]);
    }

    let mut out = Vec::new();
    let mut errors = Vec::new();
    let mut start = 0;
    let mut depth = 0i32;

    // Split on commas, but never inside parentheses: `respawn (10, 20)` is one
    // action with two numbers, not two actions.
    for (i, t) in tokens.iter().enumerate() {
        match t.kind {
            Kind::LParen => depth += 1,
            Kind::RParen => depth -= 1,
            Kind::Comma if depth <= 0 => {
                if i > start {
                    match parse_action(&tokens[start..i], file, line_no) {
                        Ok(d) => out.push(d),
                        Err(d) => errors.push(d),
                    }
                }
                start = i + 1;
            }
            _ => {}
        }
    }
    if start < tokens.len() {
        match parse_action(&tokens[start..], file, line_no) {
            Ok(d) => out.push(d),
            Err(d) => errors.push(d),
        }
    }
    if errors.is_empty() {
        Ok(out)
    } else {
        Err(errors)
    }
}

fn parse_action(tokens: &[Token], file: &str, line_no: usize) -> Result<Do, Diagnostic> {
    let first = &tokens[0];
    let head = canon(&first.text);

    match head {
        "say" => {
            return match tokens.get(1) {
                Some(t) if t.is(Kind::Text) => Ok(Do::Say(t.text.clone())),
                _ => Err(missing_at(
                    first,
                    file,
                    line_no,
                    "quoted text",
                    "say \"pop!\"",
                )),
            }
        }
        "score" => {
            let n = tokens
                .iter()
                .skip(1)
                .find_map(|t| t.text.parse::<u32>().ok());
            return match n {
                Some(n) => Ok(Do::AddScore(n)),
                None => Err(missing_at(
                    first,
                    file,
                    line_no,
                    "a whole number",
                    "score += 1",
                )),
            };
        }
        _ => {}
    }

    // The rest all address a named thing: `Player.speed = 200`
    if tokens.len() < 3 || !tokens[1].is(Kind::Dot) {
        let guess = if first.is(Kind::Word) {
            closest(&first.text, all_spellings())
        } else {
            None
        };
        return Err(
            Diagnostic::error(file, line_no, first.col, first.text.chars().count(), format!("`{}` is not an action", first.text))
                .hint("try: score += 1, say \"text\", <thing>.jump 400, <thing>.vanish, <thing>.respawn (x, y)")
                .hint_maybe(guess),
        );
    }

    let who = Who::Named(first.text.clone());
    let verb_token = &tokens[2];
    let verb = canon(&verb_token.text);
    let rest = &tokens[3..];

    match verb {
        "speed" => {
            let v = rest.iter().find_map(|t| t.text.parse::<f32>().ok());
            match v {
                Some(v) => Ok(Do::SetSpeed(who, v)),
                None => Err(missing_at(
                    verb_token,
                    file,
                    line_no,
                    "a number",
                    "Player.speed = 200",
                )),
            }
        }
        "jump" => {
            let v = rest.iter().find_map(|t| t.text.parse::<f32>().ok());
            match v {
                Some(v) => Ok(Do::Jump(who, v)),
                None => Err(missing_at(
                    verb_token,
                    file,
                    line_no,
                    "a height",
                    "Player.jump 520",
                )),
            }
        }
        "vanish" => Ok(Do::Vanish(who)),
        "respawn" => match two_numbers(rest) {
            Some((x, y)) => Ok(Do::Respawn(who, x, y)),
            None => Err(missing_at(
                verb_token,
                file,
                line_no,
                "two numbers",
                "Player.respawn (100, 100)",
            )),
        },
        "hits" | "grounded" | "offscreen" => Err(Diagnostic::error(
            file,
            line_no,
            verb_token.col,
            verb_token.text.chars().count(),
            format!("`{verb}` is a condition, not an action"),
        )
        .hint("put it before the `->`")),
        other => Err(Diagnostic::error(
            file,
            line_no,
            verb_token.col,
            verb_token.text.chars().count(),
            format!("`{other}` is not an action"),
        )
        .hint("known actions: speed = <n>, jump <n>, vanish, respawn (x, y)")),
    }
}

// ============================================================
// Small helpers
// ============================================================

fn find_word(tokens: &[Token], canonical: &str) -> Option<usize> {
    tokens
        .iter()
        .position(|t| t.is(Kind::Word) && canon(&t.text) == canonical)
}

fn key_of(token: Option<&Token>, file: &str, line_no: usize) -> Result<Key, Diagnostic> {
    let Some(t) = token else {
        return Err(Diagnostic::error(file, line_no, 1, 1, "this needs a key")
            .hint("keys: left, right, up, down, space, enter"));
    };
    // `←` and friends arrive as words; `->` as an arrow, which here means `right`.
    if t.is(Kind::Arrow) {
        return Ok(Key::Right);
    }
    match canon(&t.text) {
        "left" => Ok(Key::Left),
        "right" => Ok(Key::Right),
        "up" => Ok(Key::Up),
        "down" => Ok(Key::Down),
        "space" => Ok(Key::Space),
        "enter" => Ok(Key::Enter),
        _ => Err(Diagnostic::error(
            file,
            line_no,
            t.col,
            t.text.chars().count(),
            format!("`{}` is not a key", t.text),
        )
        .hint("keys: left, right, up, down, space, enter")),
    }
}

fn one_number(tokens: &[Token]) -> Option<f32> {
    tokens.iter().find_map(|t| t.text.parse::<f32>().ok())
}

/// Two numbers in order, wherever they sit. Handles `960 x 540`, `32×32`,
/// `(100, 100)` and `at 100 100`.
fn two_numbers(tokens: &[Token]) -> Option<(f32, f32)> {
    let nums: Vec<f32> = tokens
        .iter()
        .filter(|t| t.is(Kind::Number))
        .filter_map(|t| t.text.parse::<f32>().ok())
        .collect();
    if nums.len() >= 2 {
        Some((nums[0], nums[1]))
    } else {
        None
    }
}

fn rect(line: &Line, from: usize) -> Result<Rect, Diagnostic> {
    let tail = &line.tokens[from..];
    let Some((w, h)) = two_numbers(tail) else {
        return Err(missing(
            "",
            line,
            from,
            "a width and a height",
            "square 32 x 32 #17A34A",
        ));
    };
    let color = tail
        .iter()
        .find(|t| t.is(Kind::Colour))
        .map(|t| t.text.clone())
        .unwrap_or_else(|| "#FFFFFF".to_string());
    Ok(Rect { w, h, color })
}

fn join_tokens(tokens: &[Token]) -> String {
    let mut out = String::new();
    for (i, t) in tokens.iter().enumerate() {
        let piece = match t.kind {
            Kind::Text => format!("\"{}\"", t.text),
            Kind::Arrow => "->".to_string(),
            _ => t.text.clone(),
        };
        if i > 0 && !matches!(t.kind, Kind::Comma | Kind::RParen | Kind::Dot) {
            out.push(' ');
        }
        out.push_str(&piece);
    }
    out
}

fn missing(file: &str, line: &Line, at: usize, want: &str, example: &str) -> Diagnostic {
    let col = line.at(at).map(|t| t.col).unwrap_or_else(|| line.end_col());
    Diagnostic::error(file, line.number, col, 1, format!("expected {want}"))
        .hint(format!("for example: {example}"))
}

fn missing_at(token: &Token, file: &str, line_no: usize, want: &str, example: &str) -> Diagnostic {
    Diagnostic::error(
        file,
        line_no,
        token.col,
        token.text.chars().count(),
        format!("expected {want}"),
    )
    .hint(format!("for example: {example}"))
}

fn need_object(token: &Token, file: &str, line_no: usize, verb: &str) -> Diagnostic {
    Diagnostic::error(
        file,
        line_no,
        token.col + 1,
        1,
        format!("`{verb}` needs something to {verb}"),
    )
    .hint(format!("for example: {verb} Coin"))
}

fn orphan(file: &str, line: &Line) -> Diagnostic {
    let t = &line.tokens[0];
    Diagnostic::error(
        file,
        line.number,
        t.col,
        t.text.chars().count(),
        "this line belongs to no thing",
    )
    .hint("put it under a `thing` line, indented")
}

/// Give a diagnostic a second hint line without an extra wrapper type.
trait HintMaybe {
    fn hint_maybe(self, extra: Option<&str>) -> Self;
}

impl HintMaybe for Diagnostic {
    fn hint_maybe(self, extra: Option<&str>) -> Self {
        match (extra, &self.hint) {
            (Some(e), Some(existing)) => Self {
                hint: Some(format!("{existing}; did you mean `{e}`?")),
                ..self
            },
            (Some(e), None) => self.hint(format!("did you mean `{e}`?")),
            _ => self,
        }
    }
}
