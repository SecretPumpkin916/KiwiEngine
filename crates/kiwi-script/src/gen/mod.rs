//! Backends. One tree, several languages out.
//!
//! The point of a separate backend per target is that the language stops being
//! "the Kiwi engine's script" and becomes a description of a 2D game that happens
//! to have a Bevy target, a browser target, and a JSON target for your own tools.

pub mod bevy;
pub mod html;
pub mod json;

use crate::ast::Project;

/// Where the tree goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// Rust source for `kiwi-core` (Bevy). The native target.
    Bevy,
    /// One self-contained HTML file. Open it and play; needs no toolchain.
    Html,
    /// The tree as JSON. For editors, linters, and code generators of your own.
    Json,
}

impl Target {
    pub fn name(self) -> &'static str {
        match self {
            Target::Bevy => "bevy",
            Target::Html => "html",
            Target::Json => "json",
        }
    }

    /// Default file name for a build.
    pub fn file_name(self) -> &'static str {
        match self {
            Target::Bevy => "src/main.rs",
            Target::Html => "dist/game.html",
            Target::Json => "dist/game.json",
        }
    }

    pub fn parse(s: &str) -> Option<Target> {
        match s {
            "bevy" | "rust" => Some(Target::Bevy),
            "html" | "web" | "browser" | "js" => Some(Target::Html),
            "json" | "ir" => Some(Target::Json),
            _ => None,
        }
    }
}

pub fn generate(project: &Project, target: Target) -> String {
    match target {
        Target::Bevy => bevy::generate(project),
        Target::Html => html::generate(project),
        Target::Json => json::generate(project),
    }
}
