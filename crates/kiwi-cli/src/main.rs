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
    kiwi pack  [name] [-o FILE]        the whole project as one .KiwiCat
    kiwi unpack FILE [-d DIR]          a .KiwiCat back into scripts
    kiwi export [name] --to T          project for another engine
    kiwi export [name] --os OS         standalone crate + native executable
    kiwi run   [name]                  compile, then run
    kiwi list                          list games
    kiwi editor                        serve the editor (VSCode-shaped, 18px radii)
    kiwi editor --window               the same page in a real window (desktop feature)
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
