//! # kiwi — the command line
//!
//! Six verbs, that is all:
//!
//! ```text
//! kiwi new   <name> [--lang en|zh]   create a game
//! kiwi build [name]                  compile .kiwi/.kiwiwarp/.kiwistar to Rust
//! kiwi run   [name]                  build + run
//! kiwi list                          what games exist
//! kiwi editor                        open the editor
//! kiwi doctor                        is this machine ready
//! ```
//!
//! No clap, no dependencies: a CLI for six arguments should not take twenty
//! seconds to compile.

use std::{
    env, fs,
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const PORT: u16 = 4270;

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let cmd = args.first().map(String::as_str).unwrap_or("help");
    let rest = args.get(1).cloned();

    // `--lang` can appear anywhere after the verb.
    let mut lang = "en";
    let mut positional: Vec<String> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--lang" {
            if let Some(v) = args.get(i + 1) {
                lang = Box::leak(v.clone().into_boxed_str());
            }
            i += 2;
            continue;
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
        "build" => build_game(&root, rest.as_deref()),
        "list" => list_games(&root),
        "editor" => editor(&root),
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
    kiwi build [name]                  compile .kiwi / .kiwiwarp / .kiwistar to Rust
    kiwi run   [name]                  compile, then run
    kiwi list                          list games
    kiwi editor                        open the editor (VSCode-shaped, 18px radii)
    kiwi doctor                        check the environment
    kiwi help                          this message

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
    let dir = root.join("games").join(name);
    if dir.exists() {
        fail(&format!("games/{name} already exists"));
    }
    if let Err(e) = fs::create_dir_all(dir.join("src")) {
        fail(&format!("cannot create directory: {e}"));
    }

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
    fs::write(dir.join("Cargo.toml"), manifest).expect("write Cargo.toml");

    let _ = fs::create_dir_all(dir.join("scripts"));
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
    .expect("write scene");
    fs::write(dir.join("scripts").join(rules_file), rules_body).expect("write rules");

    // Add to the workspace members list.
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

    // Compile once so src/main.rs is there to read.
    build_one(root, name);

    println!("+ created games/{name} ({lang})");
    println!("  edit scripts/*.kiwi, then `kiwi run {name}`");
}

const STARTER_SCENE_EN: &str = r#"// scene.kiwi -- only things live here
// comments are //, # belongs to colours

scene "{name}"
  window 960 x 540
  background #F2F5FB

  thing Player at (100, 100)
    moves 200
    falls 900
    square 32 x 32 #5B7CFA
    player

  thing Ground at (0, 460)
    square 960 x 40 #D8DEF0
    static
"#;

const STARTER_RULES_EN: &str = r#"// rules.kiwi -- when something holds, do something

rule "Steer"
  when hold left  -> Player.speed = -200
  when hold right -> Player.speed = 200
  when release    -> Player.speed = 0

rule "Jump"
  when press space and Player.grounded -> Player.jump 520
"#;

const STARTER_SCENE_ZH: &str = r#"// 场景.kiwi —— 这里只有「东西」
// 注释用 //，# 留给颜色

场景 "{name}"
  窗口 960 × 540
  背景 #F2F5FB

  东西 玩家 放 (100, 100)
    会动 200
    会掉 900
    是方块 32 × 32 #5B7CFA
    是玩家

  东西 地面 放 (0, 460)
    是方块 960 × 40 #D8DEF0
    不会动
"#;

const STARTER_RULES_ZH: &str = r#"// 规则.kiwi —— 当什么成立 → 就做什么

规则 「左右移动」
  当 按住 ← → 玩家.速度 = -200
  当 按住 → → 玩家.速度 = 200
  当 松开 ← → 玩家.速度 = 0

规则 「跳跃」
  当 按下 空格 并且 玩家.站在地上 → 玩家.往上跳 520
"#;

// ============================================================
// kiwi run
// ============================================================

fn games(root: &Path) -> Vec<String> {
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
    if !build_one(root, &target) {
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

fn build_game(root: &Path, name: Option<&str>) {
    let targets: Vec<String> = match name {
        Some(n) => vec![n.to_string()],
        None => games(root),
    };
    if targets.is_empty() {
        eprintln!("no games yet. try `kiwi new hello`");
        return;
    }
    for t in targets {
        build_one(root, &t);
    }
}

/// Compile everything under `games/<name>/scripts` into `games/<name>/src/main.rs`.
fn build_one(root: &Path, name: &str) -> bool {
    use kiwi_script::{read_script, read_star, read_warp, Project};

    let dir = root.join("games").join(name);
    let scripts = dir.join("scripts");
    if !scripts.exists() {
        println!("- games/{name} has no scripts/, skipping");
        return true;
    }

    // .kiwi first (scene), then .kiwiwarp (graphs), then .kiwistar (timelines
    // that reference those graphs).
    let order = ["kiwi", "kiwiwarp", "kiwistar"];
    let mut files: Vec<PathBuf> = match fs::read_dir(&scripts) {
        Ok(rd) => rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file())
            .collect(),
        Err(e) => {
            eprintln!("x cannot read scripts/: {e}");
            return false;
        }
    };
    files.sort_by_key(|p| {
        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
        (
            order.iter().position(|o| *o == ext).unwrap_or(99),
            p.file_name().map(|n| n.to_owned()),
        )
    });

    if files.is_empty() {
        println!("- games/{name}/scripts is empty");
        return true;
    }

    let mut project = Project::default();
    let mut counts = (0, 0, 0);

    for f in &files {
        let source = match fs::read_to_string(f) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("x cannot read {}: {e}", f.display());
                return false;
            }
        };
        let ext = f.extension().and_then(|e| e.to_str()).unwrap_or("");
        let parsed = match ext {
            "kiwi" => {
                counts.0 += 1;
                read_script(&source, &mut project)
            }
            "kiwiwarp" => {
                counts.1 += 1;
                read_warp(&source, &mut project)
            }
            "kiwistar" => {
                counts.2 += 1;
                read_star(&source, &mut project)
            }
            _ => continue,
        };
        if let Err(e) = parsed {
            let file = f.file_name().and_then(|s| s.to_str()).unwrap_or("?");
            eprintln!("x {file}\n  {e}");
            return false;
        }
    }

    let rust = project.generate();
    let out = dir.join("src/main.rs");
    if let Some(parent) = out.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Err(e) = fs::write(&out, &rust) {
        eprintln!("x cannot write {}: {e}", out.display());
        return false;
    }

    println!(
        "+ {name}: {} scripts / {} graphs / {} timelines -> src/main.rs ({} lines)",
        counts.0,
        counts.1,
        counts.2,
        rust.lines().count()
    );
    true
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
// kiwi editor -- a tiny local server that hosts design/editor.html
// ============================================================

fn editor(root: &Path) {
    let page = root.join("design/editor.html");
    if !page.exists() {
        fail("design/editor.html is missing");
    }

    let addr = format!("127.0.0.1:{PORT}");
    let listener = match TcpListener::bind(&addr) {
        Ok(l) => l,
        Err(e) => fail(&format!("port {PORT} is busy: {e}")),
    };

    let url = format!("http://{addr}");
    println!("+ editor at {url}");
    println!("  ctrl-c to stop");

    // Open a browser; every platform, ignore failures.
    let _ = if cfg!(target_os = "macos") {
        Command::new("open").arg(&url).spawn()
    } else if cfg!(target_os = "windows") {
        Command::new("cmd").args(["/C", "start", &url]).spawn()
    } else {
        Command::new("xdg-open").arg(&url).spawn()
    };

    let root_owned = root.to_path_buf();
    for stream in listener.incoming() {
        let Ok(mut stream) = stream else { continue };
        let reader = BufReader::new(match stream.try_clone() {
            Ok(s) => s,
            Err(_) => continue,
        });

        // Only the request line matters.
        let mut first = String::new();
        if let Some(Ok(line)) = reader.lines().next() {
            first = line;
        }

        let path = first.split_whitespace().nth(1).unwrap_or("/");
        let (body, ctype, code) = route(&root_owned, path);

        let resp = format!(
            "HTTP/1.1 {code}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
            body.len()
        );
        let _ = stream.write_all(resp.as_bytes());
        let _ = stream.write_all(&body);
        let _ = stream.flush();
    }
}

fn route(root: &Path, path: &str) -> (Vec<u8>, &'static str, &'static str) {
    let path = path.split('?').next().unwrap_or("/");
    let file = match path {
        "/" | "/index.html" => root.join("design/editor.html"),
        p if p.starts_with("/design/") => root.join(p.trim_start_matches('/')),
        _ => {
            return (
                b"404 -- nothing here".to_vec(),
                "text/plain; charset=utf-8",
                "404 Not Found",
            )
        }
    };

    match fs::read(&file) {
        Ok(bytes) => {
            let ctype = if file.extension().and_then(|e| e.to_str()) == Some("css") {
                "text/css; charset=utf-8"
            } else {
                "text/html; charset=utf-8"
            };
            (bytes, ctype, "200 OK")
        }
        Err(_) => (
            b"404".to_vec(),
            "text/plain; charset=utf-8",
            "404 Not Found",
        ),
    }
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
