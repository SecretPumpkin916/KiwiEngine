//! # kiwi-script — three formats, one output
//!
//! | File | For people who | Looks like |
//! |---|---|---|
//! | `.kiwi` | like typing | a plain-text scene + rule script |
//! | `.kiwiwarp` | like dragging wires | nodes and links |
//! | `.kiwistar` | like timelines | a flow chart over a time axis |
//!
//! All three compile to the same `RuleRow` table in `kiwi_core`, so a single
//! game can mix all three without conflict.
//!
//! ## English is the canonical language
//!
//! The parser never compares raw words. Every token goes through [`VOCAB`],
//! which maps *any* language's spelling onto one canonical English key:
//!
//! ```text
//! "场景"  ─┐
//! "szene" ─┼─>  "scene"
//! "scene" ─┘
//! ```
//!
//! That means a Chinese studio can write `场景/东西/规则` and an English studio
//! can write `scene/thing/rule`, and both produce byte-identical rule tables.
//! Adding a language means adding a column to [`VOCAB`] — no parser change.
//!
//! ## Why comments are `//` and not `#`
//!
//! Because `#` is reserved for colours: `#5B7CFA` must survive as a colour, not
//! be eaten as a comment. `//` happens to be Rust's comment too, which keeps the
//! "it is real Rust underneath" promise.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::OnceLock;

// ============================================================
// Vocabulary
// ============================================================

/// Canonical key first, then every spelling that maps onto it.
///
/// Rules for adding a word:
/// 1. The first alias **must** be the English one — it is what we generate.
/// 2. Lowercase only; scripts are case-sensitive to keep parsing predictable.
/// 3. A new language is just more strings in the same array.
pub const VOCAB: &[(&str, &[&str])] = &[
    // ---- scene structure ----
    ("scene", &["scene", "场景", "シーン", "escena", "szene", "scène"]),
    ("window", &["window", "窗口", "ウインドウ", "ventana", "fenster"]),
    ("background", &["background", "背景", "背景色", "fondo", "hintergrund"]),
    ("thing", &["thing", "东西", "对象", "モノ", "cosa", "ding"]),
    ("rule", &["rule", "规则", "ルール", "regla", "regel"]),
    ("when", &["when", "当", "如果", "とき", "cuando", "wenn"]),
    ("rust", &["rust", "原生", "ネイティブ"]),
    // ---- parts of a thing ----
    ("at", &["at", "放", "放在", "位置", "に"]),
    ("moves", &["moves", "会动", "移动", "うごく", "se-mueve"]),
    ("falls", &["falls", "会掉", "重力", "おちる", "cae"]),
    ("square", &["square", "是方块", "方块", "四角", "cuadrado"]),
    ("player", &["player", "是玩家", "玩家", "プレイヤー", "jugador"]),
    ("static", &["static", "不会动", "固定", "静止", "fijo"]),
    ("spins", &["spins", "会转", "旋转", "回る", "gira"]),
    ("edible", &["edible", "能吃", "可吃", "たべられる", "comestible"]),
    ("text", &["text", "是文字", "文字", "テキスト", "texto"]),
    // ---- conditions ----
    ("always", &["always", "总是", "一直", "いつも", "siempre"]),
    ("hold", &["hold", "按住", "押す", "mantener"]),
    ("release", &["release", "松开", "离す", "soltar"]),
    ("press", &["press", "按下", "押した", "pulsar"]),
    ("grounded", &["grounded", "站在地上", "着地", "en-suelo"]),
    ("hits", &["hits", "碰到", "当たる", "toca"]),
    ("offscreen", &["offscreen", "掉出屏幕", "掉出世界", "画面外", "fuera"]),
    ("and", &["and", "且", "并且", "而且", "かつ", "y"]),
    ("or", &["or", "或", "或者", "または", "o"]),
    // ---- actions ----
    ("speed", &["speed", "速度", "速さ", "velocidad"]),
    ("jump", &["jump", "往上跳", "跳", "ジャンプ", "saltar"]),
    ("vanish", &["vanish", "消失", "消える", "desaparecer"]),
    ("respawn", &["respawn", "回到", "重生", "復帰", "reaparecer"]),
    ("say", &["say", "说", "言う", "decir"]),
    ("score", &["score", "分数", "点", "スコア", "puntos"]),
    // ---- keys ----
    ("left", &["left", "←", "a", "A", "左"]),
    ("right", &["right", "→", "d", "D", "右"]),
    ("up", &["up", "↑", "w", "W", "上"]),
    ("down", &["down", "↓", "s", "S", "下"]),
    ("space", &["space", "空格", "スペース"]),
    ("enter", &["enter", "回车", "エンター"]),
    // ---- warp (node graph) ----
    ("warp", &["warp", "图形", "节点图"]),
    ("node", &["node", "节点", "ノード"]),
    ("do", &["do", "做", "する"]),
    ("link", &["link", "连", "连接", "つなぐ"]),
    // ---- star (timeline) ----
    ("star", &["star", "星轨", "时间轴", "星の軌道"]),
    ("axis", &["axis", "轴", "时间轴长", "じく"]),
    ("segment", &["segment", "段", "片段", "区間"]),
    ("use", &["use", "用", "使用", "つかう"]),
];

/// What a word means, whatever language it was written in.
///
/// Unknown words come back unchanged so the caller can report them in the
/// user's own spelling.
pub fn canon(word: &str) -> &str {
    static MAP: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    let map = MAP.get_or_init(|| {
        let mut m = HashMap::new();
        for (key, aliases) in VOCAB {
            for a in *aliases {
                m.insert(*a, *key);
            }
        }
        m
    });
    map.get(word.trim()).copied().unwrap_or(word.trim())
}

// ============================================================
// Errors
// ============================================================

#[derive(Debug, Clone, PartialEq)]
pub struct Error {
    pub line: usize,
    pub text: String,
    pub why: String,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "line {}: `{}` -- {}", self.line, self.text, self.why)
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

fn err(line: usize, text: &str, why: impl Into<String>) -> Error {
    Error {
        line,
        text: text.trim().to_string(),
        why: why.into(),
    }
}

// ============================================================
// Intermediate representation
// ============================================================

/// Who a rule talks about. `Player` means "the thing marked player", resolved
/// at generation time so rule lines can stay short.
#[derive(Debug, Clone, PartialEq)]
pub enum Who {
    Player,
    Named(String),
}

impl Who {
    fn name(&self, player: &str) -> String {
        match self {
            Who::Player => player.to_string(),
            Who::Named(n) => n.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum When {
    Always,
    Hold(String),
    Release(String),
    Press(String),
    /// Nothing held: "when I let go".
    Idle,
    Grounded(Who),
    Hits(Who, String),
    Offscreen(Who),
    InTime(f32, f32),
    And(Box<When>, Box<When>),
    Or(Box<When>, Box<When>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Do {
    SetSpeed(Who, f32),
    Jump(Who, f32),
    Vanish(Who),
    AddScore(u32),
    Say(String),
    Respawn(Who, f32, f32),
}

#[derive(Debug, Clone, PartialEq)]
pub struct RuleRow {
    pub name: String,
    pub when: When,
    pub run: Vec<Do>,
}

#[derive(Debug, Clone, Default)]
pub struct Thing {
    pub name: String,
    pub x: f32,
    pub y: f32,
    pub moves: Option<f32>,
    pub falls: Option<f32>,
    pub square: Option<(f32, f32, String)>,
    pub is_player: bool,
    pub is_static: bool,
    pub spins: bool,
    pub edible: bool,
    pub text: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Scene {
    pub name: String,
    pub width: f32,
    pub height: f32,
    pub background: String,
    pub things: Vec<Thing>,
    pub rules: Vec<RuleRow>,
    pub raw: Vec<String>,
}

impl Default for Scene {
    fn default() -> Self {
        Self {
            name: "Untitled".into(),
            width: 960.0,
            height: 540.0,
            background: "#F2F5FB".into(),
            things: Vec::new(),
            rules: Vec::new(),
            raw: Vec::new(),
        }
    }
}

impl Scene {
    /// The name of the thing marked `player`. Falls back to `"Player"`.
    pub fn player_name(&self) -> String {
        self.things
            .iter()
            .find(|t| t.is_player)
            .map(|t| t.name.clone())
            .unwrap_or_else(|| "Player".into())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Segment {
    pub from: f32,
    pub to: f32,
    pub uses: String,
}

/// Everything one `kiwi build` sees.
#[derive(Debug, Default)]
pub struct Project {
    pub scene: Scene,
    /// node graphs: name -> rules
    pub warps: HashMap<String, Vec<RuleRow>>,
    /// timelines: name -> (length, segments)
    pub stars: HashMap<String, (f32, Vec<Segment>)>,
}

// ============================================================
// `.kiwi` — scene + rules
// ============================================================

pub fn read_script(src: &str, project: &mut Project) -> Result<()> {
    let mut current: Option<usize> = None;
    let mut rule_name = String::new();
    let mut in_raw = false;
    let mut raw = String::new();

    for (i, raw_line) in src.lines().enumerate() {
        let line_no = i + 1;

        // ---- raw Rust block, copied verbatim ----
        if in_raw {
            if raw_line.trim() == "}" {
                project.scene.raw.push(raw.trim_end().to_string());
                raw.clear();
                in_raw = false;
            } else {
                raw.push_str(raw_line);
                raw.push('\n');
            }
            continue;
        }

        let line = strip_comment(raw_line).trim().to_string();
        if line.is_empty() {
            continue;
        }

        let (head, tail) = split_first(&line);

        if canon(head) == "rust" {
            if tail.trim_start().starts_with('{') {
                in_raw = true;
            }
            continue;
        }

        match canon(head) {
            "scene" => {
                project.scene.name = quoted(tail).unwrap_or_else(|| "Untitled".into());
            }
            "window" => {
                let (w, h) = two_numbers(tail)
                    .ok_or_else(|| err(line_no, &line, "write `window 960 x 540`"))?;
                project.scene.width = w;
                project.scene.height = h;
            }
            "background" => {
                project.scene.background = first_word(tail).to_string();
            }
            "thing" => {
                // thing Player at (100, 100)
                let (name, rest) = split_first(tail);
                let (x, y) = position(rest)
                    .ok_or_else(|| err(line_no, &line, "write `thing Player at (100, 100)`"))?;
                project.scene.things.push(Thing {
                    name: name.to_string(),
                    x,
                    y,
                    ..Default::default()
                });
                current = Some(project.scene.things.len() - 1);
            }
            "at" => {
                let (x, y) = position(tail)
                    .ok_or_else(|| err(line_no, &line, "write `at (100, 100)`"))?;
                let t = thing_mut(&mut project.scene, &current, line_no, &line)?;
                t.x = x;
                t.y = y;
            }
            "moves" => {
                let v = number(tail, line_no, &line)?;
                thing_mut(&mut project.scene, &current, line_no, &line)?.moves = Some(v);
            }
            "falls" => {
                let v = number(tail, line_no, &line)?;
                thing_mut(&mut project.scene, &current, line_no, &line)?.falls = Some(v);
            }
            "square" => {
                let (w, h) = two_numbers(tail)
                    .ok_or_else(|| err(line_no, &line, "write `square 32 x 32 #5B7CFA`"))?;
                let color = hash_color(tail).unwrap_or_else(|| "#FFFFFF".into());
                thing_mut(&mut project.scene, &current, line_no, &line)?.square =
                    Some((w, h, color));
            }
            "player" => thing_mut(&mut project.scene, &current, line_no, &line)?.is_player = true,
            "static" => thing_mut(&mut project.scene, &current, line_no, &line)?.is_static = true,
            "spins" => thing_mut(&mut project.scene, &current, line_no, &line)?.spins = true,
            "edible" => thing_mut(&mut project.scene, &current, line_no, &line)?.edible = true,
            "text" => {
                let t = quoted(tail).unwrap_or_default();
                thing_mut(&mut project.scene, &current, line_no, &line)?.text = Some(t);
            }
            "rule" => {
                rule_name = quoted(tail).unwrap_or_else(|| "rule".into());
            }
            "when" => {
                let (premise, consequence) = split_arrow(tail)
                    .ok_or_else(|| err(line_no, &line, "missing `->`"))?;
                let when = parse_when(premise.trim(), line_no, &line)?;
                let run = parse_actions(consequence.trim(), line_no, &line)?;
                project.scene.rules.push(RuleRow {
                    name: if rule_name.is_empty() {
                        "rule".into()
                    } else {
                        rule_name.clone()
                    },
                    when,
                    run,
                });
            }
            other => {
                return Err(err(
                    line_no,
                    &line,
                    format!("unknown word `{other}` (see the vocabulary in kiwi-script)"),
                ))
            }
        }
    }

    Ok(())
}

fn thing_mut<'a>(
    scene: &'a mut Scene,
    slot: &Option<usize>,
    line_no: usize,
    line: &str,
) -> Result<&'a mut Thing> {
    match slot {
        Some(i) => Ok(&mut scene.things[*i]),
        None => Err(err(
            line_no,
            line,
            "this line must sit under a `thing` first",
        )),
    }
}

// ============================================================
// `.kiwiwarp` — node graph
// ============================================================

/// ```text
/// warp "Jump"
///   node press when press space @ 120 80
///   node up do Player.jump 520 @ 380 80
///   link press -> up
/// ```
pub fn read_warp(src: &str, project: &mut Project) -> Result<()> {
    let mut name = String::new();
    let mut nodes: HashMap<String, (bool, String)> = HashMap::new();
    let mut links: Vec<(String, String)> = Vec::new();

    for (i, raw_line) in src.lines().enumerate() {
        let line_no = i + 1;
        let line = strip_comment(raw_line).trim().to_string();
        if line.is_empty() {
            continue;
        }
        let (head, tail) = split_first(&line);
        match canon(head) {
            "warp" => name = quoted(tail).unwrap_or_else(|| "untitled".into()),
            "node" => {
                let (node_name, rest) = split_first(tail);
                let rest = rest.split('@').next().unwrap_or(rest).trim();
                let (kind, body) = split_first(rest);
                match canon(kind) {
                    "when" => {
                        nodes.insert(node_name.into(), (true, body.to_string()));
                    }
                    "do" => {
                        nodes.insert(node_name.into(), (false, body.to_string()));
                    }
                    _ => {
                        return Err(err(
                            line_no,
                            &line,
                            "a node is either `when ...` or `do ...`",
                        ))
                    }
                }
            }
            "link" => {
                let (a, b) = split_arrow(tail)
                    .ok_or_else(|| err(line_no, &line, "a link needs `->`"))?;
                links.push((a.trim().into(), b.trim().into()));
            }
            other => {
                return Err(err(
                    line_no,
                    &line,
                    format!("`.kiwiwarp` has no `{other}`"),
                ))
            }
        }
    }

    // The first `when` node is the gate; every node it links to becomes an action.
    let mut gate: Option<&String> = None;
    for (is_when, body) in nodes.values() {
        if *is_when {
            gate = Some(body);
            break;
        }
    }
    let when = match gate {
        Some(body) => parse_when(body, 0, body)?,
        None => When::Always,
    };

    let mut run = Vec::new();
    for (_, to) in &links {
        if let Some((is_when, body)) = nodes.get(to.as_str()) {
            if !*is_when {
                run.push(parse_action(body, 0, body)?);
            }
        }
    }

    project.warps.insert(
        name.clone(),
        vec![RuleRow {
            name,
            when,
            run,
        }],
    );
    Ok(())
}

// ============================================================
// `.kiwistar` — flow chart + timeline
// ============================================================

/// ```text
/// star "Level 1"
///   axis 0 12
///   segment 0 2 use "Jump"
///   segment 2 5 use "Steer"
/// ```
pub fn read_star(src: &str, project: &mut Project) -> Result<()> {
    let mut name = String::new();
    let mut length = 10.0f32;
    let mut segments: Vec<Segment> = Vec::new();

    for (i, raw_line) in src.lines().enumerate() {
        let line_no = i + 1;
        let line = strip_comment(raw_line).trim().to_string();
        if line.is_empty() {
            continue;
        }
        let (head, tail) = split_first(&line);
        match canon(head) {
            "star" => name = quoted(tail).unwrap_or_else(|| "untitled".into()),
            "axis" => {
                if let Some((_, to)) = two_numbers(tail) {
                    length = to;
                }
            }
            "segment" => {
                let parts: Vec<&str> = tail.split_whitespace().collect();
                if parts.len() < 2 {
                    return Err(err(line_no, &line, "write `segment 0 2 use \"Jump\"`"));
                }
                let from = parts[0]
                    .parse::<f32>()
                    .map_err(|_| err(line_no, &line, "segment start must be a number (seconds)"))?;
                let to = parts[1]
                    .parse::<f32>()
                    .map_err(|_| err(line_no, &line, "segment end must be a number (seconds)"))?;
                let rest: String = parts[2..].join(" ");
                let (kw, who) = split_first(&rest);
                if canon(kw) != "use" {
                    return Err(err(line_no, &line, "write `segment 0 2 use \"Jump\"`"));
                }
                segments.push(Segment {
                    from,
                    to,
                    uses: quoted(who).unwrap_or_default(),
                });
            }
            other => {
                return Err(err(
                    line_no,
                    &line,
                    format!("`.kiwistar` has no `{other}`"),
                ))
            }
        }
    }

    project.stars.insert(name, (length, segments));
    Ok(())
}

// ============================================================
// Small tools
// ============================================================

/// Drop everything after `//`. `#` is a colour, never a comment.
fn strip_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut i = 0;
    while i + 1 < bytes.len() {
        if bytes[i] == b'/' && bytes[i + 1] == b'/' {
            return &line[..i];
        }
        i += 1;
    }
    line
}

/// First whitespace-delimited word, and the rest.
fn split_first(s: &str) -> (&str, &str) {
    let s = s.trim();
    match s.find(char::is_whitespace) {
        Some(i) => (&s[..i], s[i..].trim()),
        None => (s, ""),
    }
}

fn first_word(s: &str) -> &str {
    s.trim().split_whitespace().next().unwrap_or("")
}

/// Split at the **rightmost** `->` or `->`-like arrow.
///
/// Rightmost, because a condition may itself contain arrow glyphs when the
/// script is written in a non-English key style (`hold →`).
fn split_arrow(s: &str) -> Option<(&str, &str)> {
    let a = s.rfind('→').map(|i| (i, '→'.len_utf8()));
    let b = s.rfind("->").map(|i| (i, 2));
    let (i, n) = match (a, b) {
        (Some(x), Some(y)) => {
            if x.0 > y.0 {
                x
            } else {
                y
            }
        }
        (Some(x), None) => x,
        (None, Some(y)) => y,
        (None, None) => return None,
    };
    Some((&s[..i], &s[i + n..]))
}

/// A `"quoted"`, `「bracketed」` or bare value.
fn quoted(s: &str) -> Option<String> {
    let s = s.trim();
    for (open, close) in [('"', '"'), ('「', '」'), ('\'', '\'')] {
        if let Some(a) = s.find(open) {
            let body = &s[a + open.len_utf8()..];
            if let Some(b) = body.find(close) {
                return Some(body[..b].to_string());
            }
        }
    }
    if s.is_empty() {
        None
    } else {
        Some(s.to_string())
    }
}

/// First `#RRGGBB` in the text.
fn hash_color(s: &str) -> Option<String> {
    s.split_whitespace()
        .find(|w| w.starts_with('#') && w.len() == 7)
        .map(|w| w.to_string())
}

/// Up to two numbers in the text. Handles `960 x 540`, `32×32`, `(100, 100)`.
fn two_numbers(s: &str) -> Option<(f32, f32)> {
    let nums: Vec<f32> = s
        .split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .filter(|t| !t.is_empty())
        .filter_map(|t| t.parse().ok())
        .collect();
    if nums.len() >= 2 {
        Some((nums[0], nums[1]))
    } else {
        None
    }
}

fn position(s: &str) -> Option<(f32, f32)> {
    two_numbers(s)
}

fn number(s: &str, line_no: usize, line: &str) -> Result<f32> {
    s.trim()
        .split_whitespace()
        .next()
        .and_then(|t| t.parse().ok())
        .ok_or_else(|| err(line_no, line, "a number goes here"))
}

// ============================================================
// Conditions
// ============================================================

fn parse_when(s: &str, line_no: usize, line: &str) -> Result<When> {
    let s = s.trim();
    if s.is_empty() {
        return Ok(When::Always);
    }

    // `or` binds looser than `and`.
    if let Some((a, b)) = split_on_word(s, "or") {
        return Ok(When::Or(
            Box::new(parse_when(&a, line_no, line)?),
            Box::new(parse_when(&b, line_no, line)?),
        ));
    }
    if let Some((a, b)) = split_on_word(s, "and") {
        return Ok(When::And(
            Box::new(parse_when(&a, line_no, line)?),
            Box::new(parse_when(&b, line_no, line)?),
        ));
    }

    if canon(s) == "always" {
        return Ok(When::Always);
    }
    if canon(s) == "grounded" {
        return Ok(When::Grounded(Who::Player));
    }
    if canon(s) == "offscreen" {
        return Ok(When::Offscreen(Who::Player));
    }

    let (head, tail) = split_first(s);
    match canon(head) {
        "hold" => Ok(When::Hold(key(tail, line_no, line)?)),
        "release" => {
            let k = key(tail, line_no, line)?;
            if k.is_empty() {
                Ok(When::Idle)
            } else {
                Ok(When::Release(k))
            }
        }
        "press" => Ok(When::Press(key(tail, line_no, line)?)),
        "hits" => Ok(When::Hits(Who::Player, subject(tail))),
        "grounded" => Ok(When::Grounded(Who::Named(subject(tail)))),
        "offscreen" => Ok(When::Offscreen(Who::Named(subject(tail)))),
        _ => {
            // `Player.grounded`, `Player.hits coin`, `Player.offscreen`
            if let Some((who, what)) = s.split_once('.') {
                let (verb, object) = split_first(what);
                let who = who.trim().to_string();
                return match canon(verb) {
                    "grounded" => Ok(When::Grounded(Who::Named(who))),
                    "offscreen" => Ok(When::Offscreen(Who::Named(who))),
                    "hits" => Ok(When::Hits(Who::Named(who), subject(object))),
                    other => Err(err(line_no, line, format!("unknown check `{other}`"))),
                };
            }
            Err(err(line_no, line, format!("unknown check `{s}`")))
        }
    }
}

/// A key name. Empty means "no key given", which only `release` accepts.
fn key(s: &str, line_no: usize, line: &str) -> Result<String> {
    let word = first_word(s);
    if word.is_empty() {
        return Ok(String::new());
    }
    let k = canon(word);
    let known = ["left", "right", "up", "down", "space", "enter"];
    if !known.contains(&k) {
        return Err(err(
            line_no,
            line,
            format!("`{word}` is not a key (left/right/up/down/space/enter)"),
        ));
    }
    Ok(k.to_string())
}

fn subject(s: &str) -> String {
    first_word(s).to_string()
}

/// Split a condition at the first top-level `and`/`or` of the given kind.
fn split_on_word(s: &str, target: &str) -> Option<(String, String)> {
    let mut offset = 0;
    for part in s.split_whitespace() {
        let start = s[offset..].find(part).unwrap_or(0) + offset;
        let end = start + part.len();
        if canon(part) == target && start > 0 {
            let left = s[..start].trim().to_string();
            let right = s[end..].trim().to_string();
            if !left.is_empty() && !right.is_empty() {
                return Some((left, right));
            }
        }
        offset = end;
    }
    None
}

// ============================================================
// Actions
// ============================================================

/// One line can carry several actions, comma-separated:
/// `-> coin.vanish, score += 1, say "pop!"`
fn parse_actions(s: &str, line_no: usize, line: &str) -> Result<Vec<Do>> {
    let mut out = Vec::new();
    for piece in split_commas(s) {
        let piece = piece.trim();
        if piece.is_empty() {
            continue;
        }
        out.push(parse_action(piece, line_no, line)?);
    }
    if out.is_empty() {
        return Err(err(line_no, line, "`->` needs something after it"));
    }
    Ok(out)
}

/// Split on commas, but not inside parens or quotes: `(100, 100)` stays whole.
fn split_commas(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut buf = String::new();
    let mut depth = 0i32;
    let mut in_quote = false;
    for c in s.chars() {
        match c {
            '"' | '「' | '」' => {
                in_quote = !in_quote;
                buf.push(c);
            }
            '(' | '（' if !in_quote => {
                depth += 1;
                buf.push(c);
            }
            ')' | '）' if !in_quote => {
                depth -= 1;
                buf.push(c);
            }
            ',' | '，' if depth == 0 && !in_quote => {
                out.push(buf.clone());
                buf.clear();
            }
            _ => buf.push(c),
        }
    }
    if !buf.trim().is_empty() {
        out.push(buf);
    }
    out
}

fn parse_action(s: &str, line_no: usize, line: &str) -> Result<Do> {
    let s = s.trim();

    // say "pop!"
    let (head, tail) = split_first(s);
    match canon(head) {
        "say" => {
            return Ok(Do::Say(
                quoted(tail).unwrap_or_else(|| tail.trim().to_string()),
            ))
        }
        "score" => {
            let n = tail
                .trim_start_matches('+')
                .trim_start_matches('=')
                .trim()
                .trim_start_matches('+')
                .trim()
                .parse::<u32>()
                .map_err(|_| err(line_no, line, "score needs an integer, e.g. `score += 1`"))?;
            return Ok(Do::AddScore(n));
        }
        _ => {}
    }

    // Player.speed = -200
    if let Some((left, right)) = s.split_once('=') {
        let (who, what) = left
            .trim()
            .split_once('.')
            .ok_or_else(|| err(line_no, line, "write `Player.speed = 200`"))?;
        if canon(what.trim()) != "speed" {
            return Err(err(
                line_no,
                line,
                format!("only `speed` can be assigned, not `{}`", what.trim()),
            ));
        }
        let v: f32 = right
            .trim()
            .parse()
            .map_err(|_| err(line_no, line, "speed must be a number"))?;
        return Ok(Do::SetSpeed(Who::Named(who.trim().into()), v));
    }

    // Player.jump 520 / coin.vanish / Player.respawn (100, 100)
    if let Some((who, what)) = s.split_once('.') {
        let (verb, object) = split_first(what.trim());
        let who = Who::Named(who.trim().into());
        return match canon(verb) {
            "vanish" => Ok(Do::Vanish(who)),
            "jump" => Ok(Do::Jump(who, number(object, line_no, line)?)),
            "respawn" => {
                let (x, y) = position(object)
                    .ok_or_else(|| err(line_no, line, "write `Player.respawn (100, 100)`"))?;
                Ok(Do::Respawn(who, x, y))
            }
            other => Err(err(line_no, line, format!("unknown action `{other}`"))),
        };
    }

    Err(err(line_no, line, format!("unknown action `{s}`")))
}

// ============================================================
// Generate Rust
// ============================================================

impl Project {
    /// A timeline segment becomes "in this time window AND the original premise".
    fn star_rules(&self) -> Vec<RuleRow> {
        let mut out = Vec::new();
        let mut stars: Vec<(&String, &(f32, Vec<Segment>))> = self.stars.iter().collect();
        stars.sort_by(|a, b| a.0.cmp(b.0));
        for (star_name, (_, segments)) in stars {
            for seg in segments {
                let Some(warp) = self.warps.get(&seg.uses) else {
                    continue;
                };
                for r in warp {
                    out.push(RuleRow {
                        name: star_name.clone(),
                        when: When::And(
                            Box::new(When::InTime(seg.from, seg.to)),
                            Box::new(r.when.clone()),
                        ),
                        run: r.run.clone(),
                    });
                }
            }
        }
        out
    }

    /// Everything: hand-written rules, node graphs (sorted), then timeline clips.
    pub fn all_rules(&self) -> Vec<RuleRow> {
        let mut v = self.scene.rules.clone();
        let mut warps: Vec<&RuleRow> = self.warps.values().flatten().collect();
        warps.sort_by(|a, b| a.name.cmp(&b.name));
        v.extend(warps.into_iter().cloned());
        v.extend(self.star_rules());
        v
    }

    pub fn generate(&self) -> String {
        let mut s = String::new();
        let version = env!("CARGO_PKG_VERSION");
        let player = self.scene.player_name();

        let _ = writeln!(
            s,
            "// Generated by Kiwi v{version}. Do not edit -- edit the .kiwi / .kiwiwarp / .kiwistar files."
        );
        let _ = writeln!(s);
        let _ = writeln!(s, "use kiwi_core::prelude::*;");
        let _ = writeln!(s);
        let _ = writeln!(s, "fn main() {{");

        for block in &self.scene.raw {
            let _ = writeln!(s, "    // ---- raw Rust ----");
            for l in block.lines() {
                let _ = writeln!(s, "    {l}");
            }
        }

        let _ = writeln!(
            s,
            "    let game = Kiwi::new(\"{}\").size({:.1}, {:.1})",
            escape(&self.scene.name),
            self.scene.width,
            self.scene.height
        );

        for t in &self.scene.things {
            let _ = write!(
                s,
                "        .thing(Thing::new(\"{}\").at({:.1}, {:.1})",
                escape(&t.name),
                t.x,
                t.y
            );
            if let Some(v) = t.moves {
                let _ = write!(s, ".moves({v:.1})");
            }
            if let Some(v) = t.falls {
                let _ = write!(s, ".falls({v:.1})");
            }
            if let Some((w, h, color)) = &t.square {
                let _ = write!(s, ".square({w:.1}, {h:.1}, {})", color_expr(color));
            }
            if t.is_player {
                let _ = write!(s, ".player()");
            }
            if t.is_static {
                let _ = write!(s, ".ground()");
            }
            if t.spins {
                let _ = write!(s, ".spins()");
            }
            if t.edible {
                let _ = write!(s, ".edible()");
            }
            if let Some(text) = &t.text {
                let _ = write!(s, ".text(\"{}\")", escape(text));
            }
            let _ = writeln!(s, ")");
        }

        let rules = self.all_rules();
        if !rules.is_empty() {
            let _ = writeln!(s, "        .rules(vec![");
            for r in &rules {
                let _ = writeln!(
                    s,
                    "            RuleRow::new(\"{}\", {}, vec![{}]),",
                    escape(&r.name),
                    when_expr(&r.when, &player),
                    r.run
                        .iter()
                        .map(|d| do_expr(d, &player))
                        .collect::<Vec<_>>()
                        .join(", ")
                );
            }
            let _ = writeln!(s, "        ])");
        }

        let _ = writeln!(s, "        ;");
        let _ = writeln!(s, "    game.run();");
        let _ = writeln!(s, "}}");
        s
    }
}

fn escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

fn color_expr(s: &str) -> String {
    let h = s.trim().trim_start_matches('#');
    if h.len() == 6 {
        let r = u8::from_str_radix(&h[0..2], 16).unwrap_or(255) as f32 / 255.0;
        let g = u8::from_str_radix(&h[2..4], 16).unwrap_or(255) as f32 / 255.0;
        let b = u8::from_str_radix(&h[4..6], 16).unwrap_or(255) as f32 / 255.0;
        format!("Color::srgb({r:.3}, {g:.3}, {b:.3})")
    } else {
        "Color::WHITE".into()
    }
}

fn key_expr(k: &str) -> String {
    let name = match k {
        "left" => "Left",
        "right" => "Right",
        "up" => "Up",
        "down" => "Down",
        "enter" => "Enter",
        _ => "Space",
    };
    format!("Key::{name}")
}

fn when_expr(w: &When, player: &str) -> String {
    match w {
        When::Always => "When::Always".into(),
        When::Hold(k) => format!("When::Hold({})", key_expr(k)),
        When::Release(k) => format!("When::Release({})", key_expr(k)),
        When::Press(k) => format!("When::Press({})", key_expr(k)),
        When::Idle => "When::Idle".into(),
        When::Grounded(who) => format!("When::Grounded(\"{}\")", escape(&who.name(player))),
        When::Hits(a, b) => format!(
            "When::Hits(\"{}\", \"{}\")",
            escape(&a.name(player)),
            escape(b)
        ),
        When::Offscreen(who) => format!("When::Offscreen(\"{}\")", escape(&who.name(player))),
        When::InTime(a, b) => format!("When::InTime({a:.2}, {b:.2})"),
        When::And(a, b) => format!(
            "When::And(Box::new({}), Box::new({}))",
            when_expr(a, player),
            when_expr(b, player)
        ),
        When::Or(a, b) => format!(
            "When::Or(Box::new({}), Box::new({}))",
            when_expr(a, player),
            when_expr(b, player)
        ),
    }
}

fn do_expr(d: &Do, player: &str) -> String {
    match d {
        Do::SetSpeed(who, v) => format!("Do::SetSpeed(\"{}\", {v:.1})", escape(&who.name(player))),
        Do::Jump(who, v) => format!("Do::Jump(\"{}\", {v:.1})", escape(&who.name(player))),
        Do::Vanish(who) => format!("Do::Vanish(\"{}\")", escape(&who.name(player))),
        Do::AddScore(n) => format!("Do::AddScore({n})"),
        Do::Say(t) => format!("Do::Say(\"{}\")", escape(t)),
        Do::Respawn(who, x, y) => format!(
            "Do::Respawn(\"{}\", {x:.1}, {y:.1})",
            escape(&who.name(player))
        ),
    }
}

// ============================================================
// Tests: the whole point of the vocabulary
// ============================================================

#[cfg(test)]
mod tests {
    use super::*;

    const EN: &str = r#"
scene "Test"
  window 800 x 450
  background #FFFFFF

  thing Player at (10, 20)
    moves 180
    falls 900
    square 24 x 24 #17A34A
    player

  thing Coin at (200, 100)
    square 16 x 16 #FFD34D
    edible

rule "Steer"
  when hold left -> Player.speed = -180
  when press space and Player.grounded -> Player.jump 500
  when Player.hits Coin -> Coin.vanish, score += 1, say "pop"
rule "Fall"
  when offscreen -> Player.respawn (10, 20)
"#;

    /// Same scene, same names, only the *keywords* translated.
    /// If the language changes nothing but the keywords, the two projects must
    /// be byte-identical after parsing.
    const ZH: &str = r#"
场景 "Test"
  窗口 800 × 450
  背景 #FFFFFF

  东西 Player 放 (10, 20)
    会动 180
    会掉 900
    是方块 24 × 24 #17A34A
    是玩家

  东西 Coin 放 (200, 100)
    是方块 16 × 16 #FFD34D
    能吃

规则 "Steer"
  当 按住 ← → Player.速度 = -180
  当 按下 空格 并且 Player.站在地上 → Player.往上跳 500
  当 Player.碰到 Coin → Coin.消失, 分数 + 1, 说 "pop"
规则 "Fall"
  当 掉出屏幕 → Player.回到 (10, 20)
"#;

    /// A fully Chinese script: names too, not just keywords.
    const ZH_FULL: &str = r#"
场景 「测试」
  东西 玩家 放 (0, 0)
    是玩家
  东西 金币 放 (50, 50)
    能吃
规则 「吃」
  当 碰到 金币 → 金币.消失, 分数 + 1
"#;

    fn build(src: &str) -> Project {
        let mut p = Project::default();
        read_script(src, &mut p).expect("script should parse");
        p
    }

    #[test]
    fn keywords_translate_but_semantics_do_not() {
        let en = build(EN);
        let zh = build(ZH);
        assert_eq!(en.scene.things.len(), zh.scene.things.len());
        assert_eq!(en.all_rules(), zh.all_rules(), "both languages must agree");
        assert_eq!(en.scene.width, zh.scene.width);
        assert_eq!(en.scene.background, zh.scene.background);
        assert_eq!(en.generate(), zh.generate(), "output must be identical");
    }

    #[test]
    fn a_fully_chinese_script_still_works() {
        let p = build(ZH_FULL);
        assert_eq!(p.scene.name, "测试");
        assert_eq!(p.scene.player_name(), "玩家");
        let generated = p.generate();
        // 隐式的「玩家」被解析成场景里那一个，而不是硬编码的英文 Player
        assert!(generated.contains("When::Hits(\"玩家\", \"金币\")"));
        assert!(generated.contains("Do::Vanish(\"金币\")"));
    }

    #[test]
    fn implicit_player_resolves_to_the_thing_marked_player() {
        let p = build(EN);
        assert_eq!(p.scene.player_name(), "Player");
        let generated = p.generate();
        assert!(generated.contains("When::Hits(\"Player\", \"Coin\")"));
        assert!(generated.contains("When::Press(Key::Space)"));
        assert!(generated.contains("When::And("));
    }

    #[test]
    fn every_language_round_trips_through_the_vocabulary() {
        for (canonical, aliases) in VOCAB {
            for a in *aliases {
                assert_eq!(canon(a), *canonical, "`{a}` should mean `{canonical}`");
            }
        }
    }

    #[test]
    fn warp_and_star_compose_with_time() {
        let mut p = Project::default();
        read_script(EN, &mut p).unwrap();
        read_warp(
            r#"
warp "Jumping"
  node gate when press space @ 120 80
  node lift do Player.jump 520 @ 380 80
  link gate -> lift
"#,
            &mut p,
        )
        .unwrap();
        read_star(
            r#"
star "Level 1"
  axis 0 12
  segment 0 4 use "Jumping"
"#,
            &mut p,
        )
        .unwrap();
        let all = p.all_rules();
        let timed = all.iter().find(|r| r.name == "Level 1").expect("level 1");
        assert!(matches!(timed.when, When::And(_, _)));
        assert!(p.generate().contains("When::InTime(0.00, 4.00)"));
    }
}
