//! Packing a project into one file, and turning it into something you can ship.
//!
//! Three jobs:
//!
//! 1. `pack` — a whole game becomes one `.KiwiCat`.
//! 2. `unpack` — and back again, on any machine, with the scripts intact.
//! 3. `native` — generate a self-contained Rust crate for one operating system
//!    and build it, so the deliverable is an executable, not a web page.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use kiwi_cat::Cat;
use kiwi_script::{Build, Target};

/// Read every script in a game and compile it for one target.
pub fn compile(root: &Path, game: &str, target: Target) -> Build {
    let mut files = Vec::new();
    let dir = root.join("games").join(game).join("scripts");
    if let Ok(rd) = fs::read_dir(&dir) {
        let mut paths: Vec<PathBuf> = rd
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
            if let Ok(src) = fs::read_to_string(&p) {
                let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("?");
                files.push((format!("games/{game}/scripts/{name}"), src));
            }
        }
    }
    kiwi_script::compile_v3(&files, target)
}

/// A game as a `.KiwiCat`: manifest, scripts, and any `assets/` beside them.
pub fn to_cat(root: &Path, game: &str) -> Result<Cat, String> {
    let dir = root.join("games").join(game);
    if !dir.is_dir() {
        return Err(format!("no game called `{game}`"));
    }

    let scripts = dir.join("scripts");
    if !scripts.is_dir() {
        return Err(format!("games/{game} has no scripts/"));
    }

    let build = compile(root, game, Target::Bevy);
    if !build.ok() {
        let first = build
            .errors()
            .next()
            .map(|d| format!("{}:{}:{}: {}", d.file, d.line, d.col, d.message))
            .unwrap_or_default();
        return Err(format!(
            "this game does not compile, so it is not packed\n  {first}"
        ));
    }

    let mut cat = Cat::new(game);
    cat.manifest.entry = "scripts/scene.kiwi".into();

    let mut names: Vec<PathBuf> = fs::read_dir(&scripts)
        .map_err(|e| e.to_string())?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .collect();
    names.sort();

    for p in &names {
        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
        if !matches!(ext, "kiwi" | "kiwiwarp" | "kiwistar") {
            continue;
        }
        let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("file");
        let text = fs::read_to_string(p).map_err(|e| format!("cannot read {name}: {e}"))?;
        cat.add_text(format!("scripts/{name}"), text);
        if name == "scene.kiwi" {
            cat.manifest.entry = format!("scripts/{name}");
        }
    }

    // assets are whatever the person put next to the scripts
    let assets = dir.join("assets");
    if assets.is_dir() {
        collect_dir(&assets, "assets", &mut cat)?;
    }

    // remember which scene the game is called, in case someone unzips it
    if let Some(scene) = cat.text("scripts/scene.kiwi") {
        for line in scene.lines() {
            let t = line.trim();
            if let Some(rest) = t.strip_prefix("scene ") {
                let name = rest.trim().trim_matches('"');
                if !name.is_empty() {
                    cat.manifest.name = name.to_string();
                }
                break;
            }
        }
    }

    Ok(cat)
}

fn collect_dir(dir: &Path, prefix: &str, cat: &mut Cat) -> Result<(), String> {
    let rd = fs::read_dir(dir).map_err(|e| e.to_string())?;
    for entry in rd.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if path.is_dir() {
            collect_dir(&path, &format!("{prefix}/{name}"), cat)?;
        } else if let Ok(bytes) = fs::read(&path) {
            cat.add(format!("{prefix}/{name}"), bytes);
        }
    }
    Ok(())
}

/// `kiwi pack` — write the container next to the game.
pub fn pack(root: &Path, game: &str, out: Option<&Path>) -> Result<PathBuf, String> {
    let cat = to_cat(root, game)?;
    let bytes = cat.write();
    let path = match out {
        Some(p) => p.to_path_buf(),
        None => root
            .join("games")
            .join(game)
            .join("dist")
            .join(format!("{game}.KiwiCat")),
    };
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(&path, &bytes).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    Ok(path)
}

/// `kiwi unpack` — a `.KiwiCat` becomes `scripts/` on disk again.
pub fn unpack(file: &Path, into: Option<&Path>) -> Result<PathBuf, String> {
    let bytes = fs::read(file).map_err(|e| format!("cannot read {}: {e}", file.display()))?;
    let (cat, broken) = Cat::read(&bytes).map_err(|e| e.to_string())?;

    let name = if cat.manifest.name.is_empty() {
        file.file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("project")
            .to_string()
    } else {
        cat.manifest.name.clone()
    };

    let dir = match into {
        Some(p) => p.to_path_buf(),
        None => PathBuf::from("games").join(&name),
    };
    if dir.exists() {
        return Err(format!("{} already exists", dir.display()));
    }

    for (path, data) in &cat.entries {
        let target = dir.join(path);
        if !target.starts_with(&dir) {
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::write(&target, data).map_err(|e| format!("cannot write {}: {e}", target.display()))?;
    }

    if !broken.is_empty() {
        return Err(format!(
            "unpacked {}, but these files failed their checksum: {}",
            dir.display(),
            broken.join(", ")
        ));
    }
    Ok(dir)
}

/// Which triple an operating system means.
pub fn triple(os: &str) -> Option<&'static str> {
    match os {
        "macos" | "darwin" | "osx" => Some("aarch64-apple-darwin"),
        "macos-intel" | "darwin-x64" => Some("x86_64-apple-darwin"),
        "linux" => Some("x86_64-unknown-linux-gnu"),
        "linux-arm" => Some("aarch64-unknown-linux-gnu"),
        "windows" | "win" => Some("x86_64-pc-windows-gnu"),
        "freebsd" => Some("x86_64-unknown-freebsd"),
        "netbsd" => Some("x86_64-unknown-netbsd"),
        "openbsd" => Some("x86_64-unknown-openbsd"),
        _ => None,
    }
}

pub const OPERATING_SYSTEMS: &[&str] = &[
    "native", "macos", "linux", "windows", "freebsd", "netbsd", "openbsd",
];

/// `kiwi export --os <os>` — build a standalone crate and, when we can, the binary.
///
/// "Standalone" is literal: the engine source is copied in, so the folder builds
/// on a machine that has never heard of this repository.
pub fn native(root: &Path, game: &str, os: &str) -> Result<PathBuf, String> {
    let build = compile(root, game, Target::Bevy);
    if !build.ok() {
        let first = build
            .errors()
            .next()
            .map(|d| format!("{}:{}:{}: {}", d.file, d.line, d.col, d.message))
            .unwrap_or_default();
        return Err(format!("this game does not compile\n  {first}"));
    }

    let bundle = root
        .join("games")
        .join(game)
        .join("dist")
        .join(format!("{game}-{os}"));
    if bundle.exists() {
        fs::remove_dir_all(&bundle).map_err(|e| e.to_string())?;
    }
    fs::create_dir_all(bundle.join("src")).map_err(|e| e.to_string())?;

    fs::write(bundle.join("Cargo.toml"), standalone_manifest(game)).map_err(|e| e.to_string())?;
    fs::write(bundle.join("src/main.rs"), &build.code).map_err(|e| e.to_string())?;

    // Section 2.1 of the license: the notice and the full text travel with
    // every copy. A bundle that links the engine is a copy of the engine.
    let license = root.join("LICENSE");
    fs::copy(&license, bundle.join("LICENSE")).map_err(|e| e.to_string())?;

    // the engine, copied in and de-workspaced
    let core_src = root.join("crates/kiwi-core/src");
    let core_out = bundle.join("kiwi-core");
    fs::create_dir_all(core_out.join("src")).map_err(|e| e.to_string())?;
    fs::write(core_out.join("Cargo.toml"), engine_manifest()).map_err(|e| e.to_string())?;
    fs::copy(&license, core_out.join("LICENSE")).map_err(|e| e.to_string())?;
    for entry in fs::read_dir(&core_src)
        .map_err(|e| e.to_string())?
        .flatten()
    {
        let p = entry.path();
        if p.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        let name = entry.file_name();
        fs::copy(&p, core_out.join("src").join(&name)).map_err(|e| e.to_string())?;
    }

    let triple = if os == "native" { None } else { triple(os) };
    let mut notes = String::new();
    notes.push_str(&format!("Kiwi export: {game} for {os}\n\n"));
    notes.push_str("This folder is a complete Rust project. It contains the engine\n");
    notes.push_str("source, so it builds without the Kiwi repository.\n\n");
    notes.push_str("The engine in kiwi-core/ is under the Reciprocal Source License v1.0;\n");
    notes.push_str("LICENSE must stay with it. Your own game code is yours to license.\n\n");
    notes.push_str("  cd here, then:\n");

    let mut cmd = Command::new("cargo");
    cmd.current_dir(&bundle).args(["build", "--release"]);
    if let Some(t) = triple {
        cmd.args(["--target", t]);
        notes.push_str(&format!("  rustup target add {t}\n"));
        notes.push_str(&format!("  cargo build --release --target {t}\n\n"));
        notes.push_str(&format!(
            "The binary lands in target/{t}/release/{game}{}\n",
            if os == "windows" { ".exe" } else { "" }
        ));
        notes.push_str("\nNote: cross-compiling needs a linker for the target. On macOS,\n");
        notes.push_str("Windows needs mingw-w64; Linux and the BSDs need their toolchain.\n");
        notes.push_str("The engine's own platform support is Bevy's: wgpu + winit must\n");
        notes.push_str("support that OS. FreeBSD works through Vulkan; NetBSD usually does not.\n");
    } else {
        notes.push_str("  cargo build --release\n\n");
        notes.push_str(&format!("The binary lands in target/release/{game}\n"));
    }
    fs::write(bundle.join("BUILD.txt"), notes).map_err(|e| e.to_string())?;

    // Try the build. A missing target std is a normal, explainable outcome, not a
    // crash: the folder is still a working project.
    if let Some(t) = triple {
        let installed = target_installed(t);
        if !installed {
            return Err(format!(
                "bundle written to {}\n  the Rust target `{t}` is not installed.\n  run: rustup target add {t}\n  then: cargo build --release --target {t}",
                bundle.display()
            ));
        }
    }

    let status = cmd.status().map_err(|e| format!("cannot run cargo: {e}"))?;
    if !status.success() {
        return Err(format!(
            "bundle written to {}, but the build failed (see the output above)",
            bundle.display()
        ));
    }

    let produced = match triple {
        Some(t) => bundle
            .join("target")
            .join(t)
            .join("release")
            .join(exe_name(game, os)),
        None => bundle.join("target/release").join(exe_name(game, os)),
    };
    if produced.is_file() {
        let final_path = bundle.join(exe_name(game, os));
        let _ = fs::copy(&produced, &final_path);
        Ok(final_path)
    } else {
        Ok(bundle)
    }
}

fn exe_name(game: &str, os: &str) -> String {
    if os == "windows" {
        format!("{game}.exe")
    } else {
        game.to_string()
    }
}

fn target_installed(triple: &str) -> bool {
    Command::new("rustup")
        .args(["target", "list", "--installed"])
        .output()
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .any(|l| l.trim() == triple)
        })
        .unwrap_or(false)
}

fn standalone_manifest(game: &str) -> String {
    format!(
        r#"# Generated by Kiwi. A complete game crate: no workspace, no repo needed.
[package]
name = "{game}"
version = "{}"
edition = "2021"
# Your game is yours to license. The engine in kiwi-core/ is not: it is under
# the Reciprocal Source License (see LICENSE), and the LICENSE file must stay
# next to it in any copy you distribute.

[dependencies]
kiwi-core = {{ path = "kiwi-core" }}

[profile.release]
opt-level = 3
lto = "thin"
codegen-units = 1

# Its own workspace root, so it can live inside the Kiwi repository (or inside
# nothing at all) and still build.
[workspace]
"#,
        env!("CARGO_PKG_VERSION")
    )
}

fn engine_manifest() -> String {
    format!(
        r#"# Generated by Kiwi. The engine, flattened out of its workspace.
[package]
name = "kiwi-core"
version = "{}"
edition = "2021"
license = "LicenseRef-RSL-1.0"
description = "Kiwi engine: Bevy concepts, named for people"

[dependencies]
bevy = {{ version = "0.20", default-features = false, features = [
    "bevy_asset",
    "bevy_core_pipeline",
    "bevy_log",
    "bevy_render",
    "bevy_sprite",
    "bevy_sprite_render",
    "bevy_text",
    "bevy_window",
    "bevy_winit",
    "default_font",
    "multi_threaded",
] }}

[lints.rust]
unexpected_cfgs = "allow"
"#,
        env!("CARGO_PKG_VERSION")
    )
}
