//! Backends. One tree, several languages out.
//!
//! A backend returns **artifacts** — files with paths relative to the game
//! directory — because "export to Godot" is a project, not a string. Single-file
//! targets just return one artifact.

pub mod bevy;
pub mod godot;
pub mod html;
pub mod json;
pub mod love;

use crate::ast::Project;

/// One file a backend produced.
#[derive(Debug, Clone, PartialEq)]
pub struct Artifact {
    /// Relative to the game directory, forward slashes: `dist/godot/main.gd`.
    pub path: String,
    pub content: String,
}

impl Artifact {
    pub fn new(path: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            content: content.into(),
        }
    }
}

/// Where the tree goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// Rust source for `kiwi-core` (Bevy). The native target.
    Bevy,
    /// One self-contained HTML file. Open it and play; needs no toolchain.
    Html,
    /// The tree as JSON. For editors, linters, and code generators of your own.
    Json,
    /// A Godot 4 project: `project.godot` plus one GDScript that runs the rules.
    Godot,
    /// A LÖVE project: `conf.lua` plus `main.lua`.
    Love,
}

impl Target {
    pub fn name(self) -> &'static str {
        match self {
            Target::Bevy => "bevy",
            Target::Html => "html",
            Target::Json => "json",
            Target::Godot => "godot",
            Target::Love => "love",
        }
    }

    /// Primary output file, used by `kiwi build` for single-file targets and by
    /// the editor to say where things went.
    pub fn primary_path(self) -> &'static str {
        match self {
            Target::Bevy => "src/main.rs",
            Target::Html => "dist/game.html",
            Target::Json => "dist/game.json",
            Target::Godot => "dist/godot/project.godot",
            Target::Love => "dist/love/main.lua",
        }
    }

    pub fn parse(s: &str) -> Option<Target> {
        match s {
            "bevy" | "rust" => Some(Target::Bevy),
            "html" | "web" | "browser" | "js" => Some(Target::Html),
            "json" | "ir" => Some(Target::Json),
            "godot" | "gdscript" | "gd" => Some(Target::Godot),
            "love" | "love2d" | "lua" => Some(Target::Love),
            _ => None,
        }
    }

    /// Everything a CLI can offer, for help text and the editor menu.
    pub fn all() -> [Target; 5] {
        [
            Target::Bevy,
            Target::Html,
            Target::Json,
            Target::Godot,
            Target::Love,
        ]
    }
}

pub fn build(project: &Project, target: Target) -> Vec<Artifact> {
    match target {
        Target::Bevy => vec![Artifact::new(
            Target::Bevy.primary_path(),
            bevy::generate(project),
        )],
        Target::Html => vec![Artifact::new(
            Target::Html.primary_path(),
            html::generate(project),
        )],
        Target::Json => vec![Artifact::new(
            Target::Json.primary_path(),
            json::generate(project),
        )],
        Target::Godot => godot::generate(project),
        Target::Love => love::generate(project),
    }
}
