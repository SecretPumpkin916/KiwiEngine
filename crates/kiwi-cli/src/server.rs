//! The editor's backend. A real HTTP server, not a static file drop.
//!
//! Why it exists: a page cannot write to disk, and an editor that cannot save is
//! a drawing. So the page talks to this process, and this process owns the
//! filesystem, the compiler, and the diagnostics.
//!
//! Endpoints. All JSON is `Content-Type: application/json`.
//!
//! ```text
//! GET  /                     the editor page
//! GET  /design/<file>        static assets
//! GET  /api/tree             every game and the scripts inside it
//! GET  /api/file?path=...    read one file
//! PUT  /api/file             {path, content} -> writes, returns ok
//! POST /api/build            {game, target} -> {ok, code, diagnostics[]}
//! POST /api/new              {name, lang}  -> scaffold a game
//! POST /api/pack             {game}        -> write dist/<game>.KiwiCat
//! GET  /api/health           {ok, version, root}
//! ```
//!
//! Security: every path is resolved and must stay inside the project root. A
//! request for `../../etc/passwd` gets a 403, not a file.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use serde_json::{json, Value};

use crate::{fail, games};

pub fn serve(root: PathBuf, addr: &str) {
    let listener = match TcpListener::bind(addr) {
        Ok(l) => l,
        Err(e) => fail(&format!("cannot listen on {addr}: {e}")),
    };
    println!("+ editor at http://{addr}");
    println!("  ctrl-c to stop");

    let open = format!("http://{addr}");
    let _ = if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg(&open).spawn()
    } else if cfg!(target_os = "windows") {
        std::process::Command::new("cmd")
            .args(["/C", "start", &open])
            .spawn()
    } else {
        std::process::Command::new("xdg-open").arg(&open).spawn()
    };

    let root = Arc::new(root);
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        let root = Arc::clone(&root);
        // One thread per connection: plenty for one editor, and it means a slow
        // file does not block the polling of another tab.
        std::thread::spawn(move || {
            let _ = handle(stream, &root);
        });
    }
}

struct Request {
    method: String,
    path: String,
    query: String,
    body: Vec<u8>,
}

impl Request {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    fn param(&self, key: &str) -> Option<String> {
        for pair in self.query.split('&') {
            let mut it = pair.splitn(2, '=');
            if it.next() == Some(key) {
                return it.next().map(percent_decode);
            }
        }
        None
    }
}

fn handle(mut stream: TcpStream, root: &Path) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);

    let mut line = String::new();
    if reader.read_line(&mut line)? == 0 {
        return Ok(());
    }
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or("GET").to_string();
    let target = parts.next().unwrap_or("/").to_string();
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (target.clone(), String::new()),
    };

    let mut length = 0usize;
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header)? == 0 {
            break;
        }
        if header.trim().is_empty() {
            break;
        }
        if let Some((k, v)) = header.split_once(':') {
            if k.eq_ignore_ascii_case("content-length") {
                length = v.trim().parse().unwrap_or(0);
            }
        }
    }

    let mut body = vec![0u8; length];
    if length > 0 {
        reader.read_exact(&mut body)?;
    }

    let req = Request {
        method,
        path,
        query,
        body,
    };

    let (status, ctype, payload) = route(&req, root);
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        payload.len()
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(&payload)?;
    stream.flush()
}

fn route(req: &Request, root: &Path) -> (&'static str, &'static str, Vec<u8>) {
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/") => serve_file(&root.join("design/editor.html")),
        ("GET", "/api/health") => json_ok(json!({
            "ok": true,
            "version": env!("CARGO_PKG_VERSION"),
            "root": root.display().to_string(),
        })),
        ("GET", "/api/tree") => json_ok(tree(root)),
        ("GET", "/api/file") => match req.param("path") {
            Some(rel) => match resolve(root, &rel) {
                Some(full) if full.is_file() => match std::fs::read_to_string(&full) {
                    Ok(text) => json_ok(json!({ "ok": true, "path": rel, "content": text })),
                    Err(e) => json_err(500, format!("cannot read {rel}: {e}")),
                },
                Some(_) => json_err(404, format!("{rel} is not a file")),
                None => json_err(403, "that path is outside the project"),
            },
            None => json_err(400, "missing ?path="),
        },
        ("PUT", "/api/file") => {
            let v = req.json();
            let rel = v.get("path").and_then(Value::as_str).unwrap_or("");
            let content = v.get("content").and_then(Value::as_str).unwrap_or("");
            match resolve(root, rel) {
                Some(full) => {
                    if let Some(parent) = full.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    match std::fs::write(&full, content) {
                        Ok(_) => {
                            json_ok(json!({ "ok": true, "path": rel, "bytes": content.len() }))
                        }
                        Err(e) => json_err(500, format!("cannot write {rel}: {e}")),
                    }
                }
                None => json_err(403, "that path is outside the project"),
            }
        }
        ("POST", "/api/build") => {
            let v = req.json();
            let game = v.get("game").and_then(Value::as_str).unwrap_or("");
            let target_name = v.get("target").and_then(Value::as_str).unwrap_or("bevy");
            let Some(target) = kiwi_script::Target::parse(target_name) else {
                return json_err(400, format!("unknown target `{target_name}`"));
            };
            if game.is_empty() || game.contains('/') || game.contains("..") {
                return json_err(400, "bad game name");
            }
            let build = compile_game(root, game, target);
            json_ok(json!({
                "ok": build.ok(),
                "target": target.name(),
                "files": build.files.iter().map(|f| json!({
                    "path": f.path,
                    "lines": f.content.lines().count(),
                })).collect::<Vec<_>>(),
                "code": build.code,
                "diagnostics": build.diagnostics.iter().map(|d| json!({
                    "file": d.file,
                    "line": d.line,
                    "col": d.col,
                    "len": d.len,
                    "severity": if d.is_error() { "error" } else { "warning" },
                    "message": d.message,
                    "hint": d.hint,
                })).collect::<Vec<_>>(),
            }))
        }
        ("POST", "/api/pack") => {
            let v = req.json();
            let game = v.get("game").and_then(Value::as_str).unwrap_or("");
            if game.is_empty() || game.contains('/') || game.contains("..") {
                return json_err(400, "bad game name");
            }
            match crate::export::pack(root, game, None) {
                Ok(path) => {
                    let bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                    json_ok(json!({
                        "ok": true,
                        "path": path.strip_prefix(root).unwrap_or(&path).display().to_string(),
                        "bytes": bytes,
                    }))
                }
                Err(e) => json_err(400, e.replace('\n', " ")),
            }
        }
        ("POST", "/api/new") => {
            let v = req.json();
            let name = v.get("name").and_then(Value::as_str).unwrap_or("");
            let lang = v.get("lang").and_then(Value::as_str).unwrap_or("en");
            if name.is_empty()
                || !name
                    .chars()
                    .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
            {
                return json_err(400, "a game name may use letters, digits, - and _");
            }
            match crate::scaffold(root, name, lang) {
                Ok(()) => json_ok(json!({ "ok": true, "game": name })),
                Err(e) => json_err(400, e),
            }
        }
        (method, path) if method == "GET" && path.starts_with("/design/") => {
            match resolve(root, path.trim_start_matches('/')) {
                Some(full) => serve_file(&full),
                None => json_err(403, "that path is outside the project"),
            }
        }
        (_, path) if path.starts_with("/api/") => json_err(404, "no such endpoint"),
        _ => json_err(404, "not found"),
    }
}

fn json_ok(v: Value) -> (&'static str, &'static str, Vec<u8>) {
    (
        "200 OK",
        "application/json; charset=utf-8",
        v.to_string().into_bytes(),
    )
}

fn json_err(code: u16, message: impl Into<String>) -> (&'static str, &'static str, Vec<u8>) {
    let status = match code {
        400 => "400 Bad Request",
        403 => "403 Forbidden",
        404 => "404 Not Found",
        _ => "500 Internal Server Error",
    };
    (
        status,
        "application/json; charset=utf-8",
        json!({ "ok": false, "error": message.into() })
            .to_string()
            .into_bytes(),
    )
}

fn serve_file(path: &Path) -> (&'static str, &'static str, Vec<u8>) {
    match std::fs::read(path) {
        Ok(bytes) => {
            let ctype = match path.extension().and_then(|e| e.to_str()) {
                Some("css") => "text/css; charset=utf-8",
                Some("js") => "text/javascript; charset=utf-8",
                Some("svg") => "image/svg+xml",
                Some("png") => "image/png",
                Some("json") => "application/json; charset=utf-8",
                _ => "text/html; charset=utf-8",
            };
            ("200 OK", ctype, bytes)
        }
        Err(_) => (
            "404 Not Found",
            "text/plain; charset=utf-8",
            b"404".to_vec(),
        ),
    }
}

/// Resolve a project-relative path, refusing anything that escapes the root.
fn resolve(root: &Path, rel: &str) -> Option<PathBuf> {
    // Absolute paths are not project-relative paths; refuse instead of silently
    // reinterpreting `/etc/passwd` as `<root>/etc/passwd`.
    if rel.starts_with('/') {
        return None;
    }
    let mut clean = PathBuf::new();
    for part in Path::new(rel).components() {
        match part {
            Component::Normal(p) => clean.push(p),
            Component::CurDir => {}
            _ => return None,
        }
    }
    let full = root.join(&clean);
    // Compare canonical parents so symlinks cannot walk out either. The file
    // itself may not exist yet (a save of a new file), so canonicalise the
    // deepest existing ancestor.
    let mut probe = full.clone();
    loop {
        if probe.exists() {
            let canon_root = root.canonicalize().ok()?;
            let canon_probe = probe.canonicalize().ok()?;
            if !canon_probe.starts_with(&canon_root) {
                return None;
            }
            break;
        }
        if !probe.pop() {
            return None;
        }
    }
    Some(full)
}

fn tree(root: &Path) -> Value {
    let mut out = Vec::new();
    for game in games(root) {
        let scripts = root.join("games").join(&game).join("scripts");
        let mut files = Vec::new();
        if let Ok(rd) = std::fs::read_dir(&scripts) {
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
                let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("?");
                files.push(json!({
                    "file": name,
                    "path": format!("games/{game}/scripts/{name}"),
                    "kind": ext,
                }));
            }
        }
        out.push(json!({ "game": game, "files": files }));
    }
    json!({ "ok": true, "games": out })
}

fn compile_game(root: &Path, game: &str, target: kiwi_script::Target) -> kiwi_script::Build {
    let dir = root.join("games").join(game).join("scripts");
    let mut files = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&dir) {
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
            if let Ok(src) = std::fs::read_to_string(&p) {
                let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("?");
                files.push((format!("games/{game}/scripts/{name}"), src));
            }
        }
    }
    kiwi_script::compile(&files, target)
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
                match u8::from_str_radix(hex, 16) {
                    Ok(b) => {
                        out.push(b);
                        i += 3;
                    }
                    Err(_) => {
                        out.push(bytes[i]);
                        i += 1;
                    }
                }
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_cannot_escape_the_project() {
        let root = std::env::temp_dir().join("kiwi-path-test");
        let _ = std::fs::create_dir_all(&root);
        assert!(resolve(&root, "../../etc/passwd").is_none());
        assert!(resolve(&root, "/etc/passwd").is_none());
        assert!(resolve(&root, "games/a/scripts/x.kiwi").is_some());
    }

    #[test]
    fn percent_decoding_round_trips_a_path() {
        assert_eq!(percent_decode("games%2Fa.kiwi"), "games/a.kiwi");
        assert_eq!(percent_decode("a+b"), "a b");
    }
}
