// Copyright (C) 2026 SecretPumpkin
// SPDX-License-Identifier: LicenseRef-RSL-1.0
// Licensed under the Reciprocal Source License (RSL) v1.0.
// Full terms in the LICENSE file at the project root.
// This is a source-available license, not an OSI-approved open source license.

//! # kiwi — the command line
//!
//! Six verbs, that is all:
//!
//! ```text
//! kiwi new   <name> [--lang en|zh]   create a game
//! kiwi build [name] [--target T]     compile to bevy | html | json | godot | love
//! kiwi check [name]                  compile and print diagnostics only
//! kiwi pack  [name] [-o FILE]        whole project as one .KiwiCat
//! kiwi unpack FILE [-d DIR]          .KiwiCat back to scripts
//! kiwi export [name] --to T          another engine's project format
//! kiwi export [name] --os OS         standalone crate + native executable
//! kiwi run   [name]                  build + run
//! kiwi list                          what games exist
//! kiwi editor [--window]             open the editor, in a tab or a window
//! kiwi doctor                        is this machine ready
//! ```
//!
//! No clap, no dependencies: a CLI for six arguments should not take twenty
//! seconds to compile.

use std::{
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

mod export;
mod server;
#[cfg(feature = "desktop")]
mod window;

const PORT: u16 = 4270;

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let cmd = args.first().map(String::as_str).unwrap_or("help");
    let rest = args.get(1).cloned();

    // `--lang` and `--target` may appear anywhere after the verb.
    let mut lang = "en";
    let mut target = kiwi_script::Target::Bevy;
    let mut os: Option<String> = None;
    let mut out: Option<String> = None;
    let mut dir: Option<String> = None;
    let mut in_window = false;
    // A bundle is a thing you hand to someone else, so it is built optimised
    // unless asked otherwise. `--debug` exists because a release build of the
    // desktop editor takes minutes and a quick look at the menu does not.
    let mut release = true;
    let mut positional: Vec<String> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--lang" => {
                if let Some(v) = args.get(i + 1) {
                    lang = Box::leak(v.clone().into_boxed_str());
                }
                i += 2;
                continue;
            }
            "--target" | "-t" | "--to" => {
                match args.get(i + 1).and_then(|v| kiwi_script::Target::parse(v)) {
                    Some(t) => target = t,
                    None => fail("--to must be bevy, html, json, godot or love"),
                }
                i += 2;
                continue;
            }
            "--os" => {
                match args.get(i + 1) {
                    Some(v) => os = Some(v.clone()),
                    None => fail("--os needs a system: native, macos, linux, windows, freebsd, netbsd, openbsd"),
                }
                i += 2;
                continue;
            }
            "--window" => {
                in_window = true;
                i += 1;
                continue;
            }
            "--debug" => {
                release = false;
                i += 1;
                continue;
            }
            "--out" | "-o" => {
                out = args.get(i + 1).cloned();
                i += 2;
                continue;
            }
            "--dir" | "-d" => {
                dir = args.get(i + 1).cloned();
                i += 2;
                continue;
            }
            _ => {}
        }
        positional.push(args[i].clone());
        i += 1;
    }
    let rest = positional.get(1).cloned().or(rest);
    let frames = positional
        .get(2)
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(600);

    let root = match find_root() {
        Some(r) => r,
        None => {
            fail("not inside a Kiwi project (no Cargo.toml with [workspace] above)");
        }
    };

    match cmd {
        "new" => match rest {
            Some(name) => new_game(&root, &name, lang),
            None => fail("usage: kiwi new <name> [--lang en|zh]"),
        },
        "run" => run_game(&root, rest.as_deref()),
        "build" => build_game(&root, rest.as_deref(), target),
        "check" => check_game(&root, rest.as_deref()),
        "bench" => bench_game(&root, rest.as_deref(), frames),
        "pack" => pack_game(&root, rest.as_deref(), out.as_deref()),
        "unpack" => unpack_cat(rest.as_deref(), dir.as_deref()),
        "export" => export_game(
            &root,
            rest.as_deref(),
            target,
            os.as_deref(),
            out.as_deref(),
        ),
        "list" => list_games(&root),
        "editor" => editor(&root, in_window),
        "structure" => structure(&root, rest.as_deref()),
        "bundle" => bundle_app(&root, release),
        "doctor" => doctor(&root),
        "help" | "-h" | "--help" => help(),
        other => fail(&format!("unknown command `{other}`. try `kiwi help`")),
    }
}

fn fail(message: &str) -> ! {
    eprintln!("x {message}");
    std::process::exit(1);
}

fn help() {
    println!(
        r#"
  meow. kiwi here.

  usage
    kiwi new   <name> [--lang en|zh]   create a game under games/
    kiwi build [name] [--target T]     compile to bevy | html | json | godot | love
    kiwi check [name]                  compile, print diagnostics, write nothing
    kiwi bench [name] [frames]         run the generated browser game headlessly
    kiwi pack  [name] [-o FILE]        the whole project as one .KiwiCat
    kiwi unpack FILE [-d DIR]          a .KiwiCat back into scripts
    kiwi export [name] --to T          project for another engine
    kiwi export [name] --os OS         standalone crate + native executable
    kiwi run   [name]                  compile, then run
    kiwi list                          list games
    kiwi editor                        serve the editor (VSCode-shaped, 18px radii)
    kiwi editor --window               the same page in a real window (desktop feature)
    kiwi bundle [--debug]              build Kiwi.app (macOS, release, signed, movable)
    kiwi doctor                        check the environment
    kiwi help                          this message

  targets
    bevy   Rust for kiwi-core (Bevy)        -> games/<name>/src/main.rs
    html   one self-contained web page      -> games/<name>/dist/game.html
    json   the syntax tree, for your tools  -> games/<name>/dist/game.json
    godot  a Godot 4 project (GDScript)     -> games/<name>/dist/godot/
    love   a LOVE project (Lua)             -> games/<name>/dist/love/

  systems for --os
    native macos linux windows freebsd netbsd openbsd
    native builds on this machine and leaves the executable in the bundle;
    the others need `rustup target add <triple>` and a linker for that system.

  scripts are English by default; --lang zh scaffolds Chinese keywords.
  both compile to exactly the same rules.
"#
    );
}

// ============================================================
// Find the project root
// ============================================================

fn find_root() -> Option<PathBuf> {
    let mut dir = env::current_dir().ok()?;
    loop {
        let manifest = dir.join("Cargo.toml");
        if let Ok(text) = fs::read_to_string(&manifest) {
            if text.contains("[workspace]") {
                return Some(dir);
            }
        }
        if !dir.pop() {
            return None;
        }
    }
}

// ============================================================
// kiwi new
// ============================================================

fn new_game(root: &Path, name: &str, lang: &str) {
    match scaffold(root, name, lang) {
        Ok(()) => {}
        Err(e) => fail(&e),
    }
    build_one(root, name, kiwi_script::Target::Bevy);
    println!("+ created games/{name} ({lang})");
    println!("  edit scripts/*.kiwi, then `kiwi run {name}`");
}

/// Create a game on disk. Shared by `kiwi new` and the editor's POST /api/new,
/// so the two can never disagree about what a project looks like.
pub fn scaffold(root: &Path, name: &str, lang: &str) -> Result<(), String> {
    let dir = root.join("games").join(name);
    if dir.exists() {
        return Err(format!("games/{name} already exists"));
    }
    fs::create_dir_all(dir.join("src")).map_err(|e| format!("cannot create directory: {e}"))?;

    let manifest = format!(
        r#"[package]
name = "{name}"
version.workspace = true
edition.workspace = true
license.workspace = true
authors.workspace = true
rust-version.workspace = true

[dependencies]
kiwi-core = {{ path = "../../crates/kiwi-core" }}

[lints]
workspace = true
"#
    );
    fs::write(dir.join("Cargo.toml"), manifest).map_err(|e| e.to_string())?;

    fs::create_dir_all(dir.join("scripts")).map_err(|e| e.to_string())?;
    let (scene_file, rules_file, scene_body, rules_body) = if lang == "zh" {
        ("场景.kiwi", "规则.kiwi", STARTER_SCENE_ZH, STARTER_RULES_ZH)
    } else {
        (
            "scene.kiwi",
            "rules.kiwi",
            STARTER_SCENE_EN,
            STARTER_RULES_EN,
        )
    };
    fs::write(
        dir.join("scripts").join(scene_file),
        scene_body.replace("{name}", name),
    )
    .map_err(|e| e.to_string())?;
    fs::write(dir.join("scripts").join(rules_file), rules_body).map_err(|e| e.to_string())?;

    // Add to the workspace members list so `cargo build` sees it.
    let ws = root.join("Cargo.toml");
    if let Ok(text) = fs::read_to_string(&ws) {
        let need = format!("\"games/{name}\"");
        if !text.contains(&need) {
            if let Some(pos) = text.find("members = [") {
                if let Some(end) = text[pos..].find(']') {
                    let at = pos + end;
                    let mut out = String::with_capacity(text.len() + need.len() + 8);
                    out.push_str(&text[..at]);
                    out.push_str(&format!("    {need},\n"));
                    out.push_str(&text[at..]);
                    let _ = fs::write(&ws, out);
                }
            }
        }
    }
    Ok(())
}

const STARTER_SCENE_EN: &str = r##"// scene.kiwi -- the things in the game. The rules are in rules.kiwi.
//
// The language is a slice of Rust: braces, no significant indentation, and the
// engine's own names passed straight through.
#![scene(name = "{name}", window = (960, 540), background = "#F2F5FB")]
use kiwi::prelude::*;

#[part]
struct Player {
    pos: Vec2,
    speed: f32,
    fall: f32,
    body: Square,
    on_ground: bool,
    player: bool,
}

#[part]
struct Ground {
    pos: Vec2,
    body: Square,
    ground: bool,
}

spawn Player at (100.0, 100.0) {
    speed: 200.0,
    fall: 900.0,
    body: Square { w: 32.0, h: 32.0, color: "#5B7CFA" },
    on_ground: false,
    player: true,
};

spawn Ground at (0.0, 460.0) {
    body: Square { w: 960.0, h: 40.0, color: "#D8DEF0" },
    ground: true,
};
"##;

const STARTER_RULES_EN: &str = r##"// rules.kiwi -- when something holds, do something.
use kiwi::prelude::*;

#[rule("Steer")]
fn steer(keys: Res<Keys>, q: Query<&mut Player>) {
    for p in &mut q {
        if keys.held(Left) {
            p.speed = -200.0;
        } else if keys.held(Right) {
            p.speed = 200.0;
        } else {
            p.speed = 0.0;
        }
    }
}

#[rule("Hop")]
fn hop(keys: Res<Keys>, q: Query<&mut Player>) {
    for p in &mut q {
        if keys.pressed(Space) && p.on_ground {
            p.vy = -520.0;
        }
    }
}
"##;

const STARTER_SCENE_ZH: &str = r##"// 场景.kiwi —— 游戏里的「东西」，规则在 规则.kiwi。
//
// 语言是 Rust 的一个子集：花括号、缩进不敏感、引擎自己的名字直接透传。
#![scene(name = "{name}", window = (960, 540), background = "#F2F5FB")]
use kiwi::prelude::*;

#[part]
struct Player {
    pos: Vec2,
    speed: f32,
    fall: f32,
    body: Square,
    on_ground: bool,
    player: bool,
}

#[part]
struct Ground {
    pos: Vec2,
    body: Square,
    ground: bool,
}

spawn Player at (100.0, 100.0) {
    speed: 200.0,
    fall: 900.0,
    body: Square { w: 32.0, h: 32.0, color: "#5B7CFA" },
    on_ground: false,
    player: true,
};

spawn Ground at (0.0, 460.0) {
    body: Square { w: 960.0, h: 40.0, color: "#D8DEF0" },
    ground: true,
};
"##;

const STARTER_RULES_ZH: &str = r##"// 规则.kiwi —— 当什么成立，就做什么。
use kiwi::prelude::*;

#[rule("Steer")]
fn steer(keys: Res<Keys>, q: Query<&mut Player>) {
    for p in &mut q {
        if keys.held(Left) {
            p.speed = -200.0;
        } else if keys.held(Right) {
            p.speed = 200.0;
        } else {
            p.speed = 0.0;
        }
    }
}

#[rule("Hop")]
fn hop(keys: Res<Keys>, q: Query<&mut Player>) {
    for p in &mut q {
        if keys.pressed(Space) && p.on_ground {
            p.vy = -520.0;
        }
    }
}
"##;

// ============================================================
// kiwi run
// ============================================================

pub fn games(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir(root.join("games")) {
        for e in rd.flatten() {
            if e.path().is_dir() {
                if let Some(n) = e.file_name().to_str() {
                    out.push(n.to_string());
                }
            }
        }
    }
    out.sort();
    out
}

fn pick_game(root: &Path, name: Option<&str>) -> Option<String> {
    let list = games(root);
    if let Some(n) = name {
        return Some(n.to_string());
    }
    match list.len() {
        0 => {
            eprintln!("no games yet. try `kiwi new hello`");
            None
        }
        1 => Some(list[0].clone()),
        _ => {
            println!("which one?");
            for (i, g) in list.iter().enumerate() {
                println!("  {}. {g}", i + 1);
            }
            print!("> ");
            let _ = std::io::stdout().flush();
            let mut line = String::new();
            if std::io::stdin().read_line(&mut line).is_err() {
                return None;
            }
            let n: usize = line.trim().parse().ok()?;
            list.get(n.checked_sub(1)?).cloned()
        }
    }
}

fn run_game(root: &Path, name: Option<&str>) {
    let Some(target) = pick_game(root, name) else {
        return;
    };
    if build_one(root, &target, kiwi_script::Target::Bevy) == BuildOutcome::Failed {
        return;
    }

    println!("running games/{target} ...");
    let status = Command::new("cargo")
        .current_dir(root)
        .args(["run", "-p", &target])
        .status();

    match status {
        Ok(s) if s.success() => {}
        Ok(s) => eprintln!("exited with {s}"),
        Err(e) => eprintln!("cannot run cargo: {e}"),
    }
}

// ============================================================
// kiwi build
// ============================================================

fn build_game(root: &Path, name: Option<&str>, target: kiwi_script::Target) {
    let targets: Vec<String> = match name {
        Some(n) => vec![n.to_string()],
        None => games(root),
    };
    if targets.is_empty() {
        eprintln!("no games yet. try `kiwi new hello`");
        return;
    }
    let mut all_ok = true;
    for t in targets {
        all_ok &= build_one(root, &t, target) != BuildOutcome::Failed;
    }
    if !all_ok {
        std::process::exit(1);
    }
}

/// `kiwi bundle` — a double-clickable Kiwi.app for the editor.
///
/// A bare binary is not software you can hand to anyone: Finder has no icon, no
/// name, and no idea what to do with it. This writes a real Contents tree.
///
/// Three things make the result something you can *move* rather than something
/// that happens to work where it was built:
///
/// * the binary is copied **into** the bundle, so `target/` is not a dependency
///   and the app still opens after a `cargo clean`;
/// * the launcher resolves its own directory before doing anything, so moving
///   `Kiwi.app` to `/Applications` does not break it;
/// * the project it opens is recorded in `Contents/Resources/project`, so the
///   path is data rather than a hard-coded line in a shell script — and can be
///   overridden with `KIWI_PROJECT`.
///
/// The one thing it cannot do is carry your games: an editor edits the project
/// it was pointed at, and that project is a directory of `.kiwi` files.
fn bundle_app(root: &Path, release: bool) {
    if !cfg!(target_os = "macos") {
        fail("`kiwi bundle` makes a macOS .app");
    }

    let cargo = env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let mut build = Command::new(&cargo);
    build
        .current_dir(root)
        .args(["build", "-p", "kiwi-cli", "--features", "desktop"]);
    if release {
        build.arg("--release");
    }
    if !build.status().is_ok_and(|s| s.success()) {
        fail("the desktop build failed");
    }

    let root = fs::canonicalize(root).unwrap_or_else(|_| fail("cannot resolve the project root"));
    let profile = if release { "release" } else { "debug" };
    let binary = fs::canonicalize(root.join("target").join(profile).join("kiwi"))
        .unwrap_or_else(|_| fail("the desktop binary is missing"));
    let app = root.join("dist/Kiwi.app");
    if app.exists() {
        let _ = fs::remove_dir_all(&app);
    }
    let macos = app.join("Contents/MacOS");
    let resources = app.join("Contents/Resources");
    for d in [&macos, &resources] {
        if fs::create_dir_all(d).is_err() {
            fail("cannot create the app bundle");
        }
    }

    // The editor, inside the thing that runs it.
    if fs::copy(&binary, macos.join("kiwi-bin")).is_err() {
        fail("cannot copy the editor into the bundle");
    }

    let launcher = macos.join("kiwi");
    let script = r#"#!/bin/sh
# The bundle finds itself, then finds the project it edits. Both are relative
# lookups: nothing here was baked in at build time except the fallback.
MACOS=$(cd "$(dirname "$0")" && pwd)
BUNDLE=$(dirname "$MACOS")
PROJECT="${KIWI_PROJECT:-$(cat "$BUNDLE/Resources/project" 2>/dev/null)}"
if [ -n "$PROJECT" ] && [ -d "$PROJECT" ]; then
	cd "$PROJECT" || true
else
	echo "Kiwi: the project it was bundled with is gone ($PROJECT)." >&2
	echo "Set KIWI_PROJECT to the folder that holds your games and reopen." >&2
	open "$BUNDLE/Resources" 2>/dev/null
	exit 1
fi
exec "$MACOS/kiwi-bin" editor --window "$@"
"#;
    if fs::write(&launcher, script).is_err() {
        fail("cannot write the launcher");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&launcher, fs::Permissions::from_mode(0o755));
    }
    // Which project this app opens. A file, not a line of code, because it is
    // the one thing that legitimately differs between two builds.
    if fs::write(resources.join("project"), format!("{}\n", root.display())).is_err() {
        fail("cannot record the project path");
    }

    let mut plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Kiwi</string>
  <key>CFBundleDisplayName</key><string>Kiwi editor</string>
  <key>CFBundleExecutable</key><string>kiwi</string>
  <key>CFBundleIdentifier</key><string>dev.kiwi.editor</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>{version}</string>
  <key>CFBundleVersion</key><string>1</string>
  <key>CFBundleIconFile</key><string>Kiwi</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
"#,
        version = env!("CARGO_PKG_VERSION")
    );

    // The icon is drawn from code, so it can be regenerated rather than
    // trusted as a binary blob. If the tools are absent the app still works —
    // it just wears the default Finder icon.
    let iconset = app.join("Contents/Resources/Kiwi.iconset");
    let made = Command::new("python3")
        .arg(root.join("tools/make-icon.py"))
        .arg(&iconset)
        .status()
        .is_ok_and(|s| s.success());
    let iced = made
        && Command::new("iconutil")
            .args(["-c", "icns"])
            .arg(&iconset)
            .args([
                "-o",
                resources.join("Kiwi.icns").to_str().unwrap_or("Kiwi.icns"),
            ])
            .status()
            .is_ok_and(|s| s.success());
    if iced {
        let _ = fs::remove_dir_all(&iconset);
    } else {
        plist = plist.replace("  <key>CFBundleIconFile</key><string>Kiwi</string>\n", "");
        println!("  note: no icon — python3 or iconutil is unavailable");
    }
    if fs::write(app.join("Contents/Info.plist"), &plist).is_err() {
        fail("cannot write Info.plist");
    }

    // Ad-hoc signature. Without one, a bundle whose contents changed after the
    // linker signed it is refused by Gatekeeper on another Mac with "damaged",
    // which is a terrible thing to tell someone about a working app.
    let signed = Command::new("codesign")
        .args(["--force", "--deep", "--sign", "-"])
        .arg(&app)
        .status()
        .is_ok_and(|s| s.success());
    if !signed {
        println!("  note: could not sign — the app runs here but will be refused elsewhere");
    }

    let size = Command::new("du")
        .args(["-sh"])
        .arg(&app)
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| s.split_whitespace().next().map(str::to_string))
        .unwrap_or_else(|| "?".into());

    println!("+ {} ({size}, {profile})", app.display());
    println!(
        "  opens {} — move the app anywhere, or set KIWI_PROJECT",
        root.display()
    );
}

/// `kiwi bench [game] [frames]` — the game's own browser runtime, run against
/// a stub canvas, so a backend change that doubles the per-frame cost is seen
/// before it ships. No browser, no GPU, no timing noise from a compositor.
fn bench_game(root: &Path, name: Option<&str>, frames: usize) {
    let game = match name {
        Some(n) => n.to_string(),
        None => games(root)
            .into_iter()
            .next()
            .unwrap_or_else(|| fail("no games yet. try `kiwi new hello`")),
    };
    let (build, _) = compile_game(root, &game, kiwi_script::Target::Html);
    if !build.ok() {
        report(&game, &build);
        fail(&format!("{game} does not compile"));
    }

    let dir = root.join("games").join(&game).join("dist");
    if fs::create_dir_all(&dir).is_err() {
        fail("cannot create the dist directory");
    }
    let page = dir.join("game.html");
    if fs::write(&page, &build.code).is_err() {
        fail("cannot write game.html");
    }
    let script = root.join("tools").join("bench-html.mjs");
    if !script.is_file() {
        fail("tools/bench-html.mjs is missing");
    }
    match Command::new("node")
        .arg(script)
        .arg(page)
        .arg(frames.to_string())
        .status()
    {
        Ok(s) if s.success() => {}
        Ok(_) => fail("the benchmark failed"),
        Err(e) => fail(&format!("`kiwi bench` needs node: {e}")),
    }
}

/// `kiwi check`: the diagnostics, without touching any output file.
fn check_game(root: &Path, name: Option<&str>) {
    let files = match name {
        Some(n) => vec![n.to_string()],
        None => games(root),
    };
    let mut bad = 0;
    for game in files {
        let (build, _) = compile_game(root, &game, kiwi_script::Target::Bevy);
        let (errors, warnings) = count(&build);
        if errors == 0 && warnings == 0 {
            println!("+ {game}: clean");
        } else {
            report(&game, &build);
        }
        bad += errors;
    }
    if bad > 0 {
        std::process::exit(1);
    }
}

#[derive(PartialEq)]
enum BuildOutcome {
    Ok,
    Warnings,
    Failed,
}

/// Read one game's scripts and compile them. Never panics on bad input: a broken
/// script produces diagnostics, which is the whole point of a compiler.
fn compile_game(
    root: &Path,
    name: &str,
    target: kiwi_script::Target,
) -> (kiwi_script::Build, PathBuf) {
    let dir = root.join("games").join(name);
    let scripts = dir.join("scripts");
    let mut files: Vec<(String, String)> = Vec::new();

    if scripts.is_dir() {
        let mut paths: Vec<PathBuf> = std::fs::read_dir(&scripts)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file())
            .collect();
        paths.sort();
        for p in paths {
            let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
            if !matches!(ext, "kiwi" | "kiwiwarp" | "kiwistar") {
                continue;
            }
            match fs::read_to_string(&p) {
                Ok(src) => {
                    let rel = format!(
                        "games/{name}/scripts/{}",
                        p.file_name().and_then(|s| s.to_str()).unwrap_or("?")
                    );
                    files.push((rel, src));
                }
                Err(e) => eprintln!("x cannot read {}: {e}", p.display()),
            }
        }
    }

    let build = kiwi_script::compile_v3(&files, target);
    (build, dir)
}

fn count(build: &kiwi_script::Build) -> (usize, usize) {
    let errors = build.diagnostics.iter().filter(|d| d.is_error()).count();
    let warnings = build.diagnostics.len() - errors;
    (errors, warnings)
}

fn report(game: &str, build: &kiwi_script::Build) {
    for d in &build.diagnostics {
        let kind = if d.is_error() { "error" } else { "warning" };
        let file = d
            .file
            .strip_prefix(&format!("games/{game}/"))
            .unwrap_or(&d.file);
        println!("{game}: {file}:{}:{}: {kind}: {}", d.line, d.col, d.message);
        if let Some(hint) = &d.hint {
            println!("    hint: {hint}");
        }
    }
}

/// Compile one game and write the target file. Returns whether it was clean.
fn build_one(root: &Path, name: &str, target: kiwi_script::Target) -> BuildOutcome {
    let (build, dir) = compile_game(root, name, target);
    let (errors, warnings) = count(&build);

    if errors > 0 || warnings > 0 {
        report(name, &build);
    }
    if errors > 0 {
        println!("x {name}: {errors} error(s), nothing written");
        return BuildOutcome::Failed;
    }

    for artifact in &build.files {
        let out = dir.join(&artifact.path);
        if let Some(parent) = out.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Err(e) = fs::write(&out, &artifact.content) {
            eprintln!("x cannot write {}: {e}", out.display());
            return BuildOutcome::Failed;
        }
        println!(
            "+ {name} -> games/{name}/{} ({} lines, {})",
            artifact.path,
            artifact.content.lines().count(),
            target.name()
        );
    }
    if warnings > 0 {
        BuildOutcome::Warnings
    } else {
        BuildOutcome::Ok
    }
}

// ============================================================
// pack / unpack / export
// ============================================================

fn pack_game(root: &Path, name: Option<&str>, out: Option<&str>) {
    let Some(game) = pick_game(root, name) else {
        return;
    };
    let path = out.map(PathBuf::from);
    match export::pack(root, &game, path.as_deref()) {
        Ok(p) => {
            let size = fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
            println!("+ {game} -> {} ({})", p.display(), human(size));
        }
        Err(e) => fail(&e),
    }
}

fn unpack_cat(file: Option<&str>, dir: Option<&str>) {
    let Some(file) = file else {
        fail("usage: kiwi unpack <file.KiwiCat> [-d DIR]");
    };
    let into = dir.map(PathBuf::from);
    match export::unpack(Path::new(file), into.as_deref()) {
        Ok(p) => println!("+ unpacked into {}", p.display()),
        Err(e) => fail(&e),
    }
}

fn export_game(
    root: &Path,
    name: Option<&str>,
    target: kiwi_script::Target,
    os: Option<&str>,
    out: Option<&str>,
) {
    let Some(game) = pick_game(root, name) else {
        return;
    };

    if let Some(os) = os {
        if !export::OPERATING_SYSTEMS.contains(&os) {
            fail(&format!(
                "`{os}` is not a system I can export to. try: {}",
                export::OPERATING_SYSTEMS.join(", ")
            ));
        }
        match export::native(root, &game, os) {
            Ok(path) => {
                let size = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                println!("+ {game} for {os} -> {} ({})", path.display(), human(size));
                if path.is_file() {
                    println!("  that is an executable: run it directly");
                }
            }
            Err(e) => fail(&e),
        }
        return;
    }

    // No --os: an engine export, which is a build with a different name.
    if build_one(root, &game, target) == BuildOutcome::Failed {
        std::process::exit(1);
    }
    if let Some(p) = out {
        println!("  (--out is only used by `kiwi pack`; target files go under games/{game}/)");
        let _ = p;
    }
}

fn human(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

fn list_games(root: &Path) {
    let list = games(root);
    if list.is_empty() {
        println!("no games yet. try `kiwi new hello`");
        return;
    }
    println!("games/");
    for g in list {
        println!("  - {g}");
    }
}

// ============================================================
// kiwi editor
// ============================================================

fn editor(root: &Path, in_window: bool) {
    if !root.join("design/editor.html").exists() {
        fail("design/editor.html is missing");
    }
    if in_window {
        // Three different messages, because "it did not open" has three
        // different fixes and one of them is "rebuild with a flag".
        #[cfg(feature = "desktop")]
        window::open(root);
        #[cfg(not(feature = "desktop"))]
        fail(
            "--window needs a build with the desktop feature, which pulls in a system WebView:\n  \
             cargo run -p kiwi-cli --features desktop -- editor --window\n\
             (without it, `kiwi editor` opens the same page in your browser)",
        );
    }
    server::serve(root.to_path_buf(), &format!("127.0.0.1:{PORT}"));
}

// ============================================================
// kiwi structure
// ============================================================
//
// The same JSON the editor's canvases are drawn from. It exists as a command
// because a picture nobody can inspect is a picture nobody can test: this is what
// `tools/test-editor.mjs` feeds the canvas code.

fn structure(root: &Path, rel: Option<&str>) {
    let Some(rel) = rel else {
        fail("usage: kiwi structure <file>");
    };
    let full = root.join(rel);
    let text = match std::fs::read_to_string(&full) {
        Ok(t) => t,
        Err(e) => fail(&format!("cannot read {rel}: {e}")),
    };
    let v = server::structure(root, rel, &text);
    println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
}

// ============================================================
// kiwi doctor
// ============================================================

fn doctor(root: &Path) {
    println!("Kiwi checkup\n");

    println!("root     {}", root.display());
    println!("version  {}", env!("CARGO_PKG_VERSION"));

    let list = games(root);
    println!(
        "games    {}{}",
        list.len(),
        if list.is_empty() {
            String::new()
        } else {
            format!(" ({})", list.join(", "))
        }
    );

    check("rustc", &["--version"]);
    check("cargo", &["--version"]);
    check("go", &["version"]);

    let editor_ok = root.join("design/editor.html").exists();
    println!(
        "editor   {}",
        if editor_ok {
            "ok design/editor.html"
        } else {
            "missing"
        }
    );

    println!("\nall good -> `kiwi run`");
}

fn check(bin: &str, args: &[&str]) {
    match Command::new(bin)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
    {
        Ok(o) => {
            let s = String::from_utf8_lossy(&o.stdout);
            let first = s.lines().next().unwrap_or("").trim();
            println!("{:<7}  ok  {}", bin, first);
        }
        Err(_) => println!("{:<7}  --  not installed", bin),
    }
}
