//! The syntax tree. Small on purpose: everything a Kiwi file can say.

use std::collections::BTreeMap;

/// Where a declaration came from. Diagnostics about it need to point somewhere.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Loc {
    pub file: String,
    pub line: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Rect {
    pub w: f32,
    pub h: f32,
    pub color: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Thing {
    pub name: String,
    pub x: f32,
    pub y: f32,
    pub moves: Option<f32>,
    pub falls: Option<f32>,
    pub square: Option<Rect>,
    pub is_player: bool,
    pub is_static: bool,
    pub spins: bool,
    pub edible: bool,
    pub text: Option<String>,
}

impl Thing {
    pub fn new(name: impl Into<String>, x: f32, y: f32) -> Self {
        Self {
            name: name.into(),
            x,
            y,
            moves: None,
            falls: None,
            square: None,
            is_player: false,
            is_static: false,
            spins: false,
            edible: false,
            text: None,
        }
    }
}

/// Who a rule talks about.
///
/// `Player` means "the thing marked player", resolved at generation time so a
/// rule can be written before anyone decides what the player is called.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Who {
    Player,
    Named(String),
}

impl Who {
    pub fn name(&self, player: &str) -> String {
        match self {
            Who::Player => player.to_string(),
            Who::Named(n) => n.clone(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Left,
    Right,
    Up,
    Down,
    Space,
    Enter,
}

impl Key {
    pub fn name(self) -> &'static str {
        match self {
            Key::Left => "left",
            Key::Right => "right",
            Key::Up => "up",
            Key::Down => "down",
            Key::Space => "space",
            Key::Enter => "enter",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum When {
    Always,
    Hold(Key),
    Release(Key),
    Press(Key),
    /// Nothing held: "when I let go of everything".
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
pub struct Rule {
    pub name: String,
    pub when: When,
    pub run: Vec<Do>,
    pub at: Loc,
}

impl Rule {
    /// "in this time window AND the original premise" — how a timeline segment
    /// constrains the graph it plays.
    pub fn within(&self, from: f32, to: f32, name: impl Into<String>) -> Rule {
        Rule {
            name: name.into(),
            when: When::And(
                Box::new(When::InTime(from, to)),
                Box::new(self.when.clone()),
            ),
            run: self.run.clone(),
            at: self.at.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    pub name: String,
    pub width: f32,
    pub height: f32,
    pub background: String,
    pub things: Vec<Thing>,
    pub rules: Vec<Rule>,
    /// `rust { ... }` blocks, copied verbatim into the Bevy target.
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
    pub fn player_name(&self) -> String {
        self.things
            .iter()
            .find(|t| t.is_player)
            .map(|t| t.name.clone())
            .unwrap_or_else(|| "Player".into())
    }

    pub fn thing(&self, name: &str) -> Option<&Thing> {
        self.things.iter().find(|t| t.name == name)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    /// A gate: `node x when <condition>`
    When,
    /// A lever: `node x do <action>`
    Do,
}

/// A node's meaning, resolved when the file is read so nothing is parsed twice.
#[derive(Debug, Clone, PartialEq)]
pub enum Parsed {
    None,
    When(When),
    Do(Vec<Do>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub id: String,
    pub kind: NodeKind,
    /// The text after `when` / `do`, kept verbatim so the editor can write the
    /// file back without retyping it.
    pub body: String,
    pub parsed: Parsed,
    /// Canvas position. Compiling ignores it; the editor owns it.
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Warp {
    pub name: String,
    pub nodes: Vec<Node>,
    pub links: Vec<(String, String)>,
    pub at: Loc,
}

impl Warp {
    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }

    /// The gate: the first `when` node. More than one is allowed; the first wins,
    /// which is why the editor sorts nodes by x before writing the file.
    pub fn gate(&self) -> Option<&Node> {
        self.nodes.iter().find(|n| n.kind == NodeKind::When)
    }

    /// Actions reachable from the gate, in link order.
    pub fn levers(&self) -> Vec<&Node> {
        self.links
            .iter()
            .filter_map(|(_, to)| self.node(to))
            .filter(|n| n.kind == NodeKind::Do)
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Segment {
    pub from: f32,
    pub to: f32,
    pub uses: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Star {
    pub name: String,
    pub length: f32,
    pub segments: Vec<Segment>,
    pub at: Loc,
}

/// Everything one build sees. Keyed by name so output order is stable.
#[derive(Debug, Default)]
pub struct Project {
    pub scene: Scene,
    pub warps: BTreeMap<String, Warp>,
    pub stars: BTreeMap<String, Star>,
}

impl Project {
    /// Rules a timeline contributes: each segment wraps the graph it plays.
    pub fn star_rules(&self) -> Vec<Rule> {
        let mut out = Vec::new();
        for (star_name, star) in &self.stars {
            for seg in &star.segments {
                if let Some(warp) = self.warps.get(&seg.uses) {
                    if let Some(rule) = self.warp_rule(warp, Some(star_name)) {
                        out.push(rule.within(seg.from, seg.to, star_name.clone()));
                    }
                }
            }
        }
        out
    }

    /// Turn one graph into one rule: gate = condition, linked levers = actions.
    ///
    /// A graph with a broken node produces no rule and no panic; the diagnostic
    /// already told the user which node, and the rest of the project still builds.
    pub fn warp_rule(&self, warp: &Warp, name: Option<&str>) -> Option<Rule> {
        let gate = warp.gate()?;
        let Parsed::When(when) = &gate.parsed else {
            return None;
        };
        let mut run = Vec::new();
        for lever in warp.levers() {
            if let Parsed::Do(actions) = &lever.parsed {
                run.extend(actions.clone());
            }
        }
        Some(Rule {
            name: name.unwrap_or(&warp.name).to_string(),
            when: when.clone(),
            run,
            at: warp.at.clone(),
        })
    }

    /// Everything, in a stable order: hand-written rules, then graphs (by name),
    /// then timelines.
    pub fn all_rules(&self) -> Vec<Rule> {
        let mut v = self.scene.rules.clone();
        for warp in self.warps.values() {
            if let Some(rule) = self.warp_rule(warp, None) {
                v.push(rule);
            }
        }
        v.extend(self.star_rules());
        v
    }

    pub fn player_name(&self) -> String {
        self.scene.player_name()
    }
}
