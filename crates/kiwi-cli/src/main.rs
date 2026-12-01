//! # kiwi —— Kiwi 引擎的命令行
//!
//! 只有四个词，够用了：
//!
//! ```text
//! kiwi new  <名字>    新建一个游戏
//! kiwi run  [名字]    跑起来
//! kiwi list           看看有哪些游戏
//! kiwi editor         打开编辑器
//! kiwi doctor         我这台机器行不行
//! ```
//!
//! 故意不加 clap、不拉任何依赖 —— 一个命令行工具不该为了三个参数编译二十秒。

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

    let root = match find_root() {
        Some(r) => r,
        None => {
            eprintln!("✕ 找不到 Kiwi 项目根目录（往上找 Cargo.toml 没找到）");
            std::process::exit(1);
        }
    };

    match cmd {
        "new" => match rest {
            Some(name) => new_game(&root, &name),
            None => eprintln!("用法：kiwi new <名字>"),
        },
        "run" => run_game(&root, rest.as_deref()),
        "build" => build_game(&root, rest.as_deref()),
        "list" => list_games(&root),
        "editor" => editor(&root),
        "doctor" => doctor(&root),
        "help" | "-h" | "--help" => help(),
        other => {
            eprintln!("✕ 不认识「{other}」。试试 kiwi help");
            std::process::exit(1);
        }
    }
}

fn help() {
    println!(
        r#"
  喵。我是 kiwi。

  用法
    kiwi new  <名字>     新建一个游戏（会帮你放进 games/）
    kiwi run  [名字]     编译 + 跑起来
    kiwi build [名字]    只把 .kiwi / .kiwiwarp / .kiwistar 编译成 Rust
    kiwi list            看看有哪些游戏
    kiwi editor          打开编辑器（像 VSCode，全 18px 圆角）
    kiwi doctor          检查环境
    kiwi help            这句话
"#
    );
}

// ============================================================
// 找项目根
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

fn new_game(root: &Path, name: &str) {
    let dir = root.join("games").join(name);
    if dir.exists() {
        eprintln!("✕ games/{name} 已经存在了");
        std::process::exit(1);
    }
    if let Err(e) = fs::create_dir_all(dir.join("src")) {
        eprintln!("✕ 建目录失败：{e}");
        std::process::exit(1);
    }

    let manifest = format!(
        r#"[package]
name = "{name}"
version.workspace = true
edition.workspace = true
license.workspace = true

[dependencies]
kiwi-core = {{ path = "../../crates/kiwi-core" }}
"#
    );
    fs::write(dir.join("Cargo.toml"), manifest).expect("写 Cargo.toml 失败");

    let _ = fs::create_dir_all(dir.join("scripts"));
    fs::write(
        dir.join("scripts/场景.kiwi"),
        STARTER_SCENE.replace("{名字}", name),
    )
    .expect("写 场景.kiwi 失败");
    fs::write(dir.join("scripts/规则.kiwi"), STARTER_RULES).expect("写 规则.kiwi 失败");

    // 加进 workspace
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

    // 立刻编一次，让 src/main.rs 有个能看的样子
    build_one(root, name);

    println!("✓ 建好了 games/{name}");
    println!("  改 scripts/*.kiwi，然后 kiwi run {name}");
}

const STARTER_SCENE: &str = r#"// 场景.kiwi —— 这里只有「东西」
// 注释用 //，# 留给颜色

场景 「{名字}」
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

const STARTER_RULES: &str = r#"// 规则.kiwi —— 当什么成立 → 就做什么

规则 「左右移动」
  当 按住 ← → 玩家.速度 = -200
  当 按住 → → 玩家.速度 = 200
  当 松开 ← → 玩家.速度 = 0

规则 「跳跃」
  当 按下 空格 → 玩家.往上跳 520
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

fn run_game(root: &Path, name: Option<&str>) {
    let list = games(root);
    let target = match name {
        Some(n) => n.to_string(),
        None => {
            if list.is_empty() {
                eprintln!("✕ 还没有游戏。先 kiwi new 我的游戏");
                return;
            }
            list[0].clone()
        }
    };

    if !list.iter().any(|g| g == &target) {
        eprintln!("✕ 没有 games/{target}。现有：{}", list.join(", "));
        std::process::exit(1);
    }

    if !build_one(root, &target) {
        return;
    }

    println!("▶ 跑 games/{target} …");
    let status = Command::new("cargo")
        .args(["run", "-p", &target])
        .current_dir(root)
        .status();

    match status {
        Ok(s) if !s.success() => eprintln!("✕ 退出码 {:?}", s.code()),
        Err(e) => eprintln!("✕ 起不来：{e}"),
        _ => {}
    }
}

fn build_game(root: &Path, name: Option<&str>) {
    let list = games(root);
    let targets: Vec<String> = match name {
        Some(n) => vec![n.to_string()],
        None => list,
    };
    if targets.is_empty() {
        eprintln!("✕ 还没有游戏。先 kiwi new 我的游戏");
        return;
    }
    for t in targets {
        build_one(root, &t);
    }
}

/// 把 games/<名字>/scripts 下的三种文件，编成 games/<名字>/src/main.rs。
fn build_one(root: &Path, name: &str) -> bool {
    use kiwi_script::{读图形, 读星轨, 读脚本, 工程};

    let dir = root.join("games").join(name);
    let 脚本目录 = dir.join("scripts");
    if !脚本目录.exists() {
        println!("· games/{name} 没有 scripts/，跳过编译");
        return true;
    }

    // 先 .kiwi（场景），再 .kiwiwarp（图形），最后 .kiwistar（时间轴引用 warp）
    let 顺序 = ["kiwi", "kiwiwarp", "kiwistar"];
    let mut 文件: Vec<PathBuf> = match fs::read_dir(&脚本目录) {
        Ok(rd) => rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file())
            .collect(),
        Err(e) => {
            eprintln!("✕ 读不了 scripts/：{e}");
            return false;
        }
    };
    文件.sort_by_key(|p| {
        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
        顺序.iter().position(|o| *o == ext).unwrap_or(99)
    });

    if 文件.is_empty() {
        println!("· games/{name}/scripts 是空的");
        return true;
    }

    let mut 档 = 工程::default();
    let mut 数 = (0, 0, 0);

    for f in & 文件 {
        let 源 = match fs::read_to_string(f) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("✕ 读不了 {}：{e}", f.display());
                return false;
            }
        };
        let ext = f.extension().and_then(|e| e.to_str()).unwrap_or("");
        let r = match ext {
            "kiwi" => {
                数.0 += 1;
                读脚本(&源, &mut 档)
            }
            "kiwiwarp" => {
                数.1 += 1;
                读图形(&源, &mut 档)
            }
            "kiwistar" => {
                数.2 += 1;
                读星轨(&源, &mut 档)
            }
            _ => continue,
        };
        if let Err(e) = r {
            eprintln!("✕ {}\n  {}", f.file_name().and_then(|s| s.to_str()).unwrap_or("?"), e);
            return false;
        }
    }

    let rust = 档.生成();
    let out = dir.join("src/main.rs");
    if let Some(parent) = out.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Err(e) = fs::write(&out, &rust) {
        eprintln!("✕ 写不进 {}：{e}", out.display());
        return false;
    }

    println!(
        "✓ {name} 编译完成 · {} 个脚本 / {} 个图形 / {} 条星轨 → src/main.rs（{} 行）",
        数.0,
        数.1,
        数.2,
        rust.lines().count()
    );
    true
}

fn list_games(root: &Path) {
    let list = games(root);
    if list.is_empty() {
        println!("还没有游戏。kiwi new 我的游戏");
        return;
    }
    println!("games/");
    for g in list {
        println!("  · {g}");
    }
}

// ============================================================
// kiwi editor —— 起一个只读本地服务，把设计稿当编辑器外壳
// ============================================================

fn editor(root: &Path) {
    let page = root.join("design/editor.html");
    if !page.exists() {
        eprintln!("✕ 找不到 design/editor.html");
        std::process::exit(1);
    }

    let addr = format!("127.0.0.1:{PORT}");
    let listener = match TcpListener::bind(&addr) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("✕ 端口 {PORT} 起不来：{e}");
            std::process::exit(1);
        }
    };

    let url = format!("http://{addr}");
    println!("✓ 编辑器在 {url}");
    println!("  Ctrl-C 关掉");

    // 打开浏览器（macOS / Linux / Windows 都试一下，失败就算了）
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

        // 只读第一行，够判断了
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
        // 允许取设计稿旁边的静态资源
        p if p.starts_with("/design/") => root.join(p.trim_start_matches('/')),
        _ => {
            return (
                "404 —— 这里什么都没有".as_bytes().to_vec(),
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
    println!("Kiwi 体检\n");

    println!("项目根  {}", root.display());
    println!("版本    {}", env!("CARGO_PKG_VERSION"));

    let games_list = games(root);
    println!("游戏    {} 个{}", games_list.len(), if games_list.is_empty() { String::new() } else { format!("（{}）", games_list.join(", ")) });

    check("rustc", &["--version"]);
    check("cargo", &["--version"]);
    check("go", &["version"]);

    let editor_ok = root.join("design/editor.html").exists();
    println!(
        "编辑器  {}",
        if editor_ok { "✓ design/editor.html" } else { "✕ 缺文件" }
    );

    println!("\n好了就 kiwi run");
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
            println!("{:<7} ✓ {}", bin, first);
        }
        Err(_) => println!("{:<7} ✕ 没装", bin),
    }
}
