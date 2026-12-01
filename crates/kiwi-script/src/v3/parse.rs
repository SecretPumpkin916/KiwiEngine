//! Parser: tokens in, [`File`] out, diagnostics as data.
//!
//! Recursive descent for items and statements, Pratt for expressions. Two rules
//! shape the error handling, same as everywhere in this crate:
//!
//! 1. **Never stop at the first error.** A missing `}` at the bottom of a file
//!    must not hide the typo at the top. Every recovery point is chosen so the
//!    parser can keep going.
//! 2. **Every error carries a span**, taken from the token that is actually
//!    wrong, so the editor underlines exactly it.
//!
//! Nothing here compares translated words. v3 is Rust, so `fn` is `fn`.

use crate::diag::{closest, Diagnostic};
use crate::v3::lex::{Tok, Token};
use crate::v3::syntax::*;

/// What a top-level item may start with, for "did you mean".
const ITEM_STARTERS: &[&str] = &["use", "struct", "enum", "fn", "const", "graph", "timeline"];

pub fn parse_file(src: &str) -> (File, Vec<Diagnostic>) {
    let (toks, mut errs) = crate::v3::lex::lex(src);
    let mut p = P {
        toks,
        i: 0,
        errs: Vec::new(),
        brace: 0,
        depth: 0,
    };
    let file = p.file();
    errs.extend(p.errs);
    errs.extend(check_spawns(&file));
    (file, errs)
}

struct P {
    toks: Vec<Token>,
    i: usize,
    errs: Vec<Diagnostic>,
    /// Brace nesting, so "the file ended before `}`" can say which one.
    brace: i32,
    /// Expression recursion depth, so a pathological input cannot blow the stack.
    depth: u32,
}

impl P {
    // ---------------------------------------------------------- token plumbing

    fn peek(&self) -> &Token {
        &self.toks[self.i.min(self.toks.len() - 1)]
    }

    fn eof(&self) -> bool {
        self.peek().tok == Tok::Eof
    }

    fn text(&self) -> String {
        self.peek().text.clone()
    }

    fn at(&self, s: &str) -> bool {
        !self.eof() && self.peek().text == s
    }

    fn at_word(&self, s: &str) -> bool {
        self.peek().tok == Tok::Word && self.peek().text == s
    }

    fn bump(&mut self) -> Token {
        let t = self.toks[self.i].clone();
        match t.text.as_str() {
            "{" if t.tok == Tok::Punct => self.brace += 1,
            "}" if t.tok == Tok::Punct => self.brace -= 1,
            _ => {}
        }
        if self.i + 1 < self.toks.len() {
            self.i += 1;
        }
        t
    }

    fn eat(&mut self, s: &str) -> bool {
        if self.at(s) {
            self.bump();
            true
        } else {
            false
        }
    }

    /// Consume `s` or report where it should have been.
    /// Consume the closing `}`, and remember where it was.
    ///
    /// The editor needs this one number to know where "inside this block" ends,
    /// so a new node or link can be inserted without re-parsing anything.
    fn closer(&mut self, why: &str) -> Span {
        if self.at("}") {
            let t = self.bump();
            Span::new(t.line, t.col, t.width())
        } else {
            let t = self.peek().clone();
            self.expect("}", why);
            Span::new(t.line, t.col, t.width())
        }
    }

    fn expect(&mut self, s: &str, why: &str) -> bool {
        if self.eat(s) {
            return true;
        }
        let here = self.peek().clone();
        let (line, col, len) = (here.line, here.col, here.width());
        let found = if self.eof() {
            "the file ends here".to_string()
        } else {
            format!("found `{}`", here.text)
        };
        let hint = if s == "{" || s == "}" {
            "a block is always written `{ … }`; nothing is indented"
        } else {
            "check the brackets around this line"
        };
        self.errs.push(
            Diagnostic::error("", line, col, len, format!("expected `{s}` {why}, {found}"))
                .hint(hint),
        );
        false
    }

    fn error_here(&mut self, msg: impl Into<String>) {
        let t = self.peek().clone();
        self.errs
            .push(Diagnostic::error("", t.line, t.col, t.width(), msg));
    }

    fn ident(&mut self, why: &str) -> Option<String> {
        if self.peek().tok == Tok::Word {
            return Some(self.bump().text);
        }
        let t = self.peek().clone();
        self.errs.push(
            Diagnostic::error(
                "",
                t.line,
                t.col,
                t.width(),
                format!("expected a name {why}, found `{}`", t.text),
            )
            .hint("names are plain words: `Player`, `speed`, `steer`"),
        );
        None
    }

    fn string(&mut self, why: &str) -> Option<String> {
        if self.peek().tok == Tok::Text {
            let t = self.bump();
            return Some(t.string_value().unwrap_or_default());
        }
        let t = self.peek().clone();
        self.errs.push(
            Diagnostic::error(
                "",
                t.line,
                t.col,
                t.width(),
                format!("expected text {why}, found `{}`", t.text),
            )
            .hint("text is in double quotes: \"Level 1\""),
        );
        None
    }

    fn number(&mut self) -> Option<f32> {
        if self.peek().tok == Tok::Number {
            let t = self.bump();
            return t.text.parse::<f32>().ok().or(Some(0.0));
        }
        let t = self.peek().clone();
        self.errs.push(
            Diagnostic::error(
                "",
                t.line,
                t.col,
                t.width(),
                format!("expected a number, found `{}`", t.text),
            )
            .hint("write `0.0` … `12.0`"),
        );
        None
    }

    // ------------------------------------------------------------- type sieve

    /// Read a type as raw text.
    ///
    /// Kiwi does not need a type *theory* yet — it needs the text, kept exactly,
    /// so the Rust backend can hand it straight back to `rustc`. Angle brackets
    /// are counted so `Query<&mut Transform>` does not stop at the comma inside.
    fn take_type(&mut self) -> String {
        let mut out = String::new();
        let mut angle = 0i32;
        let mut prev: Option<String> = None;
        loop {
            if self.eof() {
                break;
            }
            let t = self.peek().clone();
            if angle <= 0 && matches!(t.text.as_str(), "," | ")" | "{" | "=" | ";" | "}") {
                break;
            }
            if t.tok == Tok::Punct {
                match t.text.as_str() {
                    "<" => angle += 1,
                    ">" => angle -= 1,
                    _ => {}
                }
            }
            let piece = t.text.clone();
            let tight_before = matches!(
                piece.as_str(),
                ">" | "," | ")" | "]" | "::" | "?" | ";" | "<"
            );
            let tight_after = prev
                .as_deref()
                .is_some_and(|p| matches!(p, "&" | "::" | "<" | "(" | "[" | "!" | "*"));
            if !out.is_empty() && !tight_before && !tight_after {
                out.push(' ');
            }
            out.push_str(&piece);
            prev = Some(piece);
            self.bump();
        }
        out
    }

    // ------------------------------------------------------------------ items

    fn file(&mut self) -> File {
        let mut items = Vec::new();
        let mut attrs = Vec::new();
        while !self.eof() {
            // Only `#![…]` is the file's. A bare `#[…]` belongs to the item
            // below it, which is exactly the line Rust draws between the two.
            if self.at("#") && self.toks.get(self.i + 1).is_some_and(|t| t.text == "!") {
                let before = self.i;
                self.attrs(&mut attrs, true);
                if self.i != before {
                    continue;
                }
            }
            let before = self.i;
            if let Some(item) = self.item() {
                items.push(item);
            }
            if self.i == before {
                // No progress: say so once, then jump to the next thing that could
                // be an item. Reporting every token of a broken block is how one
                // typo becomes eight errors, and eight errors is how a compiler
                // teaches people to stop reading its output.
                let t = self.peek().clone();
                let near = closest(&t.text, ITEM_STARTERS.iter().copied());
                let mut d = Diagnostic::error(
                    "",
                    t.line,
                    t.col,
                    t.width(),
                    format!("`{}` cannot start a declaration", t.text),
                )
                .hint("a file is made of `use`, `struct`, `const`, `fn`, `spawn`, `graph`, `timeline`");
                if let Some(n) = near {
                    d = d.hint(format!("did you mean `{n}`?"));
                }
                self.errs.push(d);
                self.recover_item();
            }
        }
        if self.brace > 0 {
            self.errs.push(
                Diagnostic::error(
                    "",
                    self.peek().line,
                    self.peek().col,
                    1,
                    format!("{} block(s) never closed", self.brace),
                )
                .hint("each `{` needs its own `}`, even when the body is empty"),
            );
        }
        File { attrs, items }
    }

    /// Read `#[…]` attributes. A `#![…]` is a file attribute and goes to
    /// `file_level` instead, because Rust draws the same line.
    /// `inner_only` is the file-level call: it may take `#![…]` and must stop at
    /// a `#[…]`, because that one belongs to the item below it. Getting this
    /// wrong silently strips every attribute off the first item in a file.
    fn attrs(&mut self, file_level: &mut Vec<Attr>, inner_only: bool) -> Vec<Attr> {
        let mut out = Vec::new();
        while self.at("#") {
            let mark = self.i;
            let start = self.bump(); // `#`
            let is_inner = self.eat("!");
            if inner_only && !is_inner {
                self.i = mark;
                break;
            }
            if !self.expect("[", "after `#`") {
                continue;
            }
            let name = match self.ident("for the attribute") {
                Some(n) => n,
                None => {
                    self.skip_past("]");
                    continue;
                }
            };
            let mut args = Vec::new();
            if self.eat("(") {
                while !self.at(")") && !self.eof() {
                    // `name = value` or a bare value
                    let named = if self.peek().tok == Tok::Word
                        && self
                            .toks
                            .get(self.i + 1)
                            .is_some_and(|t| t.text == "=" || t.text == ":")
                    {
                        let n = self.bump().text;
                        self.bump(); // `=` or `:`
                        Some(n)
                    } else {
                        None
                    };
                    let value = match self.expr(0, true) {
                        Some(v) => v,
                        None => {
                            self.skip_past(")");
                            break;
                        }
                    };
                    args.push(AttrArg { name: named, value });
                    if !self.eat(",") {
                        break;
                    }
                }
                self.expect(")", "to close the attribute arguments");
            }
            self.expect("]", "to close the attribute");
            let attr = Attr {
                name,
                args,
                span: Span::new(start.line, start.col, 1),
            };
            if is_inner {
                file_level.push(attr);
            } else {
                out.push(attr);
            }
        }
        out
    }

    fn item(&mut self) -> Option<Item> {
        let mut stray = Vec::new();
        let attrs = self.attrs(&mut stray, false);
        for a in stray {
            self.errs.push(
                Diagnostic::error(
                    "",
                    a.span.line,
                    a.span.col,
                    2,
                    format!("`#![{}]` belongs at the top of the file", a.name),
                )
                .hint("file attributes go before any item: `#![scene(…)]`"),
            );
        }
        if self.eof() {
            return None;
        }
        let start = self.peek().clone();
        match self.text().as_str() {
            "use" => {
                self.bump();
                let mut path = String::new();
                while !self.at(";") && !self.eof() && !self.at("}") {
                    let t = self.bump();
                    match t.text.as_str() {
                        "::" | "{" | "}" | "," => {
                            path.push_str(&t.text);
                        }
                        _ => {
                            if !path.is_empty() && !path.ends_with("::") && !path.ends_with('{') {
                                path.push(' ');
                            }
                            path.push_str(&t.text);
                        }
                    }
                }
                self.eat(";");
                Some(Item::Use(UseDecl {
                    path,
                    span: Span::new(start.line, start.col, start.width()),
                }))
            }
            "struct" => self.struct_decl(attrs, start),
            "enum" => self.enum_decl(attrs, start),
            "fn" => self.fn_decl(attrs, start),
            "const" => self.const_decl(attrs, start),
            "spawn" => self.spawn_decl(start),
            "graph" => self.graph_decl(start),
            "timeline" => self.timeline_decl(start),
            _ => None,
        }
    }

    fn struct_decl(&mut self, attrs: Vec<Attr>, start: Token) -> Option<Item> {
        self.bump(); // struct
        let name = self.ident("for the struct")?;
        let mut fields = Vec::new();
        if self.expect("{", "to open the struct body") {
            while !self.at("}") && !self.eof() {
                if self.eat(",") {
                    continue;
                }
                let t = self.peek().clone();
                let fname = match self.ident("for the field") {
                    Some(n) => n,
                    None => {
                        self.skip_past("}");
                        break;
                    }
                };
                let ty = if self.eat(":") {
                    self.take_type()
                } else {
                    self.errs.push(
                        Diagnostic::error(
                            "",
                            t.line,
                            t.col,
                            t.width(),
                            format!("field `{fname}` needs a type"),
                        )
                        .hint("`speed: f32` — Rust structs always name their types"),
                    );
                    "()".to_string()
                };
                fields.push(Field {
                    name: fname,
                    ty,
                    span: Span::new(t.line, t.col, t.width()),
                });
                self.eat(",");
            }
            self.expect("}", "to close the struct body");
        }
        Some(Item::Struct(StructDecl {
            name,
            fields,
            attrs,
            span: Span::new(start.line, start.col, start.width()),
        }))
    }

    fn enum_decl(&mut self, attrs: Vec<Attr>, start: Token) -> Option<Item> {
        self.bump(); // enum
        let name = self.ident("for the enum")?;
        let mut variants = Vec::new();
        if self.expect("{", "to open the enum body") {
            while !self.at("}") && !self.eof() {
                if let Some(v) = self.ident("for the variant") {
                    variants.push(v);
                    // Payloads are allowed and read as a type, then ignored.
                    if self.eat("(") {
                        self.take_type();
                        self.eat(")");
                    }
                }
                self.eat(",");
            }
            self.expect("}", "to close the enum body");
        }
        Some(Item::Enum(EnumDecl {
            name,
            variants,
            attrs,
            span: Span::new(start.line, start.col, start.width()),
        }))
    }

    fn fn_decl(&mut self, attrs: Vec<Attr>, start: Token) -> Option<Item> {
        self.bump(); // fn
        let name = self.ident("for the function")?;

        // `<T>` or `<'a>` after the name is a generic list, which Kiwi does not have.
        // Say that, skip it, and carry on — the rest of the signature is usually fine.
        if self.at("<") {
            let open = self.peek().clone();
            self.errs.push(
                Diagnostic::error(
                    "",
                    open.line,
                    open.col,
                    1,
                    "`<…>` after a function name declares generic or lifetime parameters",
                )
                .hint(format!(
                    "Kiwi has neither; delete them: `fn {name}(time: Res<Time>)`"
                )),
            );
            let mut depth = 0i32;
            while !self.eof() {
                match self.text().as_str() {
                    "<" => depth += 1,
                    ">" => {
                        depth -= 1;
                        if depth <= 0 {
                            self.bump();
                            break;
                        }
                    }
                    _ => {}
                }
                self.bump();
            }
        }

        let mut params = Vec::new();
        if !self.expect("(", "to open the parameter list") {
            // The signature is beyond repair. Drop the whole item rather than let
            // the body be parsed as if it were a top-level declaration.
            self.recover_item();
            return None;
        }
        {
            while !self.at(")") && !self.eof() {
                let t = self.peek().clone();
                let mutable = self.at_word("mut");
                if mutable {
                    self.bump();
                }
                let pname = match self.ident("for the parameter") {
                    Some(n) => {
                        if mutable {
                            format!("mut {n}")
                        } else {
                            n
                        }
                    }
                    None => {
                        self.skip_past(")");
                        break;
                    }
                };
                // `_` marks a parameter we take but ignore.
                if self.at(":") {
                    self.bump();
                }
                let ty = self.take_type();
                params.push(Param {
                    name: pname,
                    ty: Some(ty).filter(|t| !t.is_empty()),
                    span: Span::new(t.line, t.col, t.width()),
                });
                if !self.eat(",") {
                    break;
                }
            }
            self.expect(")", "to close the parameter list");
        }
        let ret = if self.eat("->") {
            Some(self.take_type())
        } else {
            None
        };
        let body = self.block();
        Some(Item::Fn(FnDecl {
            name,
            params,
            ret,
            body,
            attrs,
            span: Span::new(start.line, start.col, start.width()),
        }))
    }

    fn const_decl(&mut self, attrs: Vec<Attr>, start: Token) -> Option<Item> {
        self.bump(); // const
        let name = self.ident("for the constant")?;
        let ty = if self.eat(":") {
            Some(self.take_type())
        } else {
            None
        };
        let value = if self.eat("=") {
            self.expr(0, false)?
        } else {
            self.errs.push(
                Diagnostic::error(
                    "",
                    start.line,
                    start.col,
                    start.width(),
                    format!("`{name}` has no value"),
                )
                .hint("`const PLAYER: Player = Player { … };`"),
            );
            Expr::Underscore(Span::new(start.line, start.col, 1))
        };
        self.expect(";", "to end the constant");
        Some(Item::Const(ConstDecl {
            name,
            ty,
            value,
            attrs,
            span: Span::new(start.line, start.col, start.width()),
        }))
    }

    /// `spawn Player at (100.0, 100.0) { speed: 220.0 }`
    fn spawn_decl(&mut self, start: Token) -> Option<Item> {
        self.bump(); // spawn
        let part = self.ident("for the thing being placed")?;
        let at = if self.at_word("at") {
            self.bump();
            self.expr(0, true)
        } else {
            None
        };
        let mut fields = Vec::new();
        if self.eat("{") {
            let (f, _base) = self.struct_body();
            fields = f;
        }
        self.eat(";");
        Some(Item::Spawn(SpawnDecl {
            part,
            at,
            fields,
            span: Span::new(start.line, start.col, start.width()),
        }))
    }

    // ------------------------------------------------------------ `.kiwiwarp`

    fn graph_decl(&mut self, start: Token) -> Option<Item> {
        self.bump(); // graph
        let name = self.string("for the graph name")?;
        // `graph "Hop" for Player` — the part every node body acts on. Without
        // it the graph is a condition on the world and may not touch a thing.
        let subject = if self.at_word("for") {
            self.bump();
            self.ident("for the part the graph acts on")
        } else {
            None
        };
        let mut nodes = Vec::new();
        let mut links = Vec::new();
        let mut end = Span::new(start.line, start.col, start.width());
        if self.expect("{", "to open the graph") {
            while !self.at("}") && !self.eof() {
                let t = self.peek().clone();
                match t.text.as_str() {
                    "node" => {
                        self.bump();
                        if let Some(node) = self.node_decl(t) {
                            if nodes.iter().any(|n: &NodeDecl| n.id == node.id) {
                                self.errs.push(
                                    Diagnostic::error(
                                        "",
                                        node.span.line,
                                        node.span.col,
                                        node.id.chars().count(),
                                        format!("two nodes are called `{}`", node.id),
                                    )
                                    .hint("node ids are how links point, so they must be unique"),
                                );
                            }
                            nodes.push(node);
                        }
                    }
                    "link" => {
                        self.bump();
                        let from = self.ident("for the link's start")?;
                        if !self.expect("->", "between the two nodes a link joins") {
                            self.skip_past(";");
                            continue;
                        }
                        let to = self.ident("for the link's end")?;
                        self.expect(";", "after a link");
                        links.push(LinkDecl {
                            from,
                            to,
                            span: Span::new(t.line, t.col, t.width()),
                        });
                    }
                    "," => {
                        self.bump();
                    }
                    other => {
                        let mut d = Diagnostic::error(
                            "",
                            t.line,
                            t.col,
                            t.width(),
                            format!("a graph holds `node` and `link`, not `{other}`"),
                        )
                        .hint("`node gate when press(Space) @ (120.0, 80.0);`");
                        if let Some(n) = closest(other, ["node", "link"]) {
                            d = d.hint(format!("did you mean `{n}`?"));
                        }
                        self.errs.push(d);
                        self.skip_past(";");
                    }
                }
            }
            end = self.closer("to close the graph");
        }
        Some(Item::Graph(GraphDecl {
            name,
            subject,
            nodes,
            links,
            span: Span::new(start.line, start.col, start.width()),
            end,
        }))
    }

    fn node_decl(&mut self, start: Token) -> Option<NodeDecl> {
        let id = self.ident("for the node")?;
        let kind = if self.at_word("when") {
            self.bump();
            NodeKind::When
        } else if self.at_word("do") {
            self.bump();
            NodeKind::Do
        } else {
            let t = self.peek().clone();
            let mut d = Diagnostic::error(
                "",
                t.line,
                t.col,
                t.width(),
                "a node is either `when` or `do`",
            )
            .hint("`node gate when press(Space) @ (120.0, 80.0);`");
            if let Some(n) = closest(&t.text, ["when", "do"]) {
                d = d.hint(format!("did you mean `{n}`?"));
            }
            self.errs.push(d);
            self.skip_past(";");
            return None;
        };

        // A `do` node may hold a block, because "what happens" is usually more
        // than one statement. A `when` node is a condition, so it stays one
        // expression: `when { … }` would have no truth value to test.
        let body = if kind == NodeKind::Do && self.at("{") {
            NodeBody::Block(self.block())
        } else if kind == NodeKind::When && self.at("{") {
            let b = self.block();
            self.eat(";");
            self.errs.push(
                Diagnostic::error(
                    "",
                    b.span.line,
                    b.span.col,
                    b.span.len.max(1),
                    "a `when` node is a condition, so it is one expression",
                )
                .hint("`node gate when keys.pressed(Space) && self.on_ground`"),
            );
            return None;
        } else {
            let e = self.expr(0, true)?;
            NodeBody::Expr(e)
        };
        // `@ (x, y)` is canvas position, and only the editor reads it.
        let at = if self.eat("@") {
            if self.eat("(") {
                let x = self.number().unwrap_or(0.0);
                self.eat(",");
                let y = self.number().unwrap_or(0.0);
                self.expect(")", "to close the node position");
                Some((x, y))
            } else {
                let x = self.number().unwrap_or(0.0);
                let y = self.number().unwrap_or(0.0);
                Some((x, y))
            }
        } else {
            None
        };
        self.expect(";", "after a node");
        Some(NodeDecl {
            id,
            kind,
            body,
            at,
            span: Span::new(start.line, start.col, start.width()),
        })
    }

    // ---------------------------------------------------------- `.kiwistar`

    fn timeline_decl(&mut self, start: Token) -> Option<Item> {
        self.bump(); // timeline
        let name = self.string("for the timeline name")?;
        let mut length = 10.0f32;
        let mut spans = Vec::new();
        let mut end = Span::new(start.line, start.col, start.width());
        if self.expect("{", "to open the timeline") {
            while !self.at("}") && !self.eof() {
                let t = self.peek().clone();
                match t.text.as_str() {
                    "axis" => {
                        self.bump();
                        self.eat("=");
                        match self.expr(0, true) {
                            Some(Expr::Range { to, .. }) => {
                                if let Some(Expr::Number(n, _)) = to.as_deref() {
                                    length = n.parse().unwrap_or(length);
                                }
                            }
                            Some(other) => {
                                self.errs.push(
                                    Diagnostic::error(
                                        "",
                                        other.span().line,
                                        other.span().col,
                                        other.span().len,
                                        "the axis needs a range",
                                    )
                                    .hint("`axis 0.0 .. 12.0;`"),
                                );
                            }
                            None => {}
                        }
                        self.expect(";", "after the axis");
                    }
                    "span" => {
                        self.bump();
                        let range = self.expr(0, true);
                        let (from, to) = match &range {
                            Some(Expr::Range {
                                from: Some(f),
                                to: Some(t2),
                                ..
                            }) => (num_of(f).unwrap_or(0.0), num_of(t2).unwrap_or(0.0)),
                            _ => {
                                self.errs.push(
                                    Diagnostic::error(
                                        "",
                                        t.line,
                                        t.col,
                                        t.width(),
                                        "a span needs a start and an end",
                                    )
                                    .hint("`span 0.0 .. 4.0 { warp \"Jumping\"; }`"),
                                );
                                (0.0, 0.0)
                            }
                        };
                        let mut warp = String::new();
                        if self.expect("{", "to say what the span plays") {
                            while !self.at("}") && !self.eof() {
                                if self.at_word("warp") || self.at_word("uses") {
                                    self.bump();
                                    if let Some(w) = self.string("for the graph name") {
                                        warp = w;
                                    }
                                    self.expect(";", "after the graph name");
                                } else {
                                    let bad = self.peek().clone();
                                    self.errs.push(
                                        Diagnostic::error(
                                            "",
                                            bad.line,
                                            bad.col,
                                            bad.width(),
                                            "a span plays a graph",
                                        )
                                        .hint("`warp \"Jumping\";`"),
                                    );
                                    self.skip_past("}");
                                }
                            }
                            self.expect("}", "to close the span");
                        }
                        if to <= from {
                            self.errs.push(
                                Diagnostic::error(
                                    "",
                                    t.line,
                                    t.col,
                                    t.width(),
                                    format!("this span ends at {to} but starts at {from}"),
                                )
                                .hint(format!(
                                    "try `{} .. {}`",
                                    from,
                                    from + 1.0
                                )),
                            );
                        }
                        spans.push(SpanDecl {
                            from,
                            to,
                            warp,
                            span: Span::new(t.line, t.col, t.width()),
                        });
                    }
                    other => {
                        let mut d = Diagnostic::error(
                            "",
                            t.line,
                            t.col,
                            t.width(),
                            format!("a timeline holds `axis` and `span`, not `{other}`"),
                        )
                        .hint("`axis 0.0 .. 12.0;`");
                        if let Some(n) = closest(other, ["axis", "span"]) {
                            d = d.hint(format!("did you mean `{n}`?"));
                        }
                        self.errs.push(d);
                        self.skip_past(";");
                    }
                }
            }
            end = self.closer("to close the timeline");
        }
        Some(Item::Timeline(TimelineDecl {
            name,
            length,
            spans,
            span: Span::new(start.line, start.col, start.width()),
            end,
        }))
    }

    // ------------------------------------------------------------- statements

    fn block(&mut self) -> Block {
        let start = self.peek().clone();
        let mut stmts = Vec::new();
        if !self.expect("{", "to open the block") {
            return Block {
                stmts,
                span: Span::new(start.line, start.col, start.width()),
            };
        }
        while !self.at("}") && !self.eof() {
            let before = self.i;
            if let Some(s) = self.stmt() {
                stmts.push(s);
            }
            if self.i == before {
                // Nothing was consumed. Complain about this token only, then move
                // on, so one bad line does not repeat itself forever.
                let t = self.peek().clone();
                self.errs.push(
                    Diagnostic::error("", t.line, t.col, t.width(), "this does not belong here")
                        .hint("statements end with `;`; blocks use `{ }`"),
                );
                self.skip_past(";");
                self.eat(";");
            }
        }
        self.close_block();
        Block {
            stmts,
            span: Span::new(start.line, start.col, start.width()),
        }
    }

    fn stmt(&mut self) -> Option<Stmt> {
        let t = self.peek().clone();
        if self.at(";") {
            self.bump();
            return None;
        }
        match t.text.as_str() {
            "let" => {
                self.bump();
                let mutable = self.at_word("mut");
                if mutable {
                    self.bump();
                }
                let name = self.pattern()?;
                let ty = if self.eat(":") {
                    Some(self.take_type())
                } else {
                    None
                };
                let init = if self.eat("=") {
                    self.expr(0, false)
                } else {
                    None
                };
                self.expect(";", "after a `let`");
                Some(Stmt::Let {
                    name,
                    mutable,
                    ty,
                    init,
                    span: Span::new(t.line, t.col, t.width()),
                })
            }
            "if" => Some(self.if_stmt()),
            "while" => {
                self.bump();
                let cond = self.expr(0, true)?;
                let body = self.block();
                Some(Stmt::While {
                    cond,
                    body,
                    span: Span::new(t.line, t.col, t.width()),
                })
            }
            "for" => {
                self.bump();
                let pat = self.pattern()?;
                if !self.at_word("in") {
                    self.error_here("a `for` loop needs `in`");
                } else {
                    self.bump();
                }
                let iter = self.expr(0, true)?;
                let body = self.block();
                Some(Stmt::For {
                    pat,
                    iter,
                    body,
                    span: Span::new(t.line, t.col, t.width()),
                })
            }
            "loop" => {
                self.bump();
                let body = self.block();
                Some(Stmt::Loop {
                    body,
                    span: Span::new(t.line, t.col, t.width()),
                })
            }
            "match" => {
                self.bump();
                let value = self.expr(0, true)?;
                let mut arms = Vec::new();
                if self.expect("{", "to open the match arms") {
                    while !self.at("}") && !self.eof() {
                        let pattern = self.arm_pattern();
                        if !self.expect("=>", "after a match pattern") {
                            self.skip_past(",");
                            self.eat(",");
                            continue;
                        }
                        match self.expr(0, false) {
                            Some(body) => arms.push(MatchArm { pattern, body }),
                            None => break,
                        }
                        self.eat(",");
                    }
                    self.close_block();
                }
                Some(Stmt::Match {
                    value,
                    arms,
                    span: Span::new(t.line, t.col, t.width()),
                })
            }
            "return" => {
                self.bump();
                let value = if self.at(";") || self.at("}") {
                    None
                } else {
                    self.expr(0, false)
                };
                self.eat(";");
                Some(Stmt::Return {
                    value,
                    span: Span::new(t.line, t.col, t.width()),
                })
            }
            "break" => {
                self.bump();
                self.eat(";");
                Some(Stmt::Break(Span::new(t.line, t.col, t.width())))
            }
            "continue" => {
                self.bump();
                self.eat(";");
                Some(Stmt::Continue(Span::new(t.line, t.col, t.width())))
            }
            "{" => Some(Stmt::Block(self.block())),
            _ => {
                let lhs = self.expr(0, false)?;
                // Assignment is a statement, not an expression, in Kiwi. Same as
                // Rust, where `x = 1` is `()` and therefore useless in an `if`.
                if matches!(self.text().as_str(), "=" | "+=" | "-=" | "*=" | "/=" | "%=") {
                    let op = self.bump().text;
                    let value = self.expr(0, false)?;
                    self.expect(";", "after an assignment");
                    return Some(Stmt::Assign {
                        target: lhs,
                        op,
                        value,
                        span: Span::new(t.line, t.col, t.width()),
                    });
                }
                self.eat(";");
                Some(Stmt::Expr(lhs))
            }
        }
    }

    fn if_stmt(&mut self) -> Stmt {
        let t = self.bump(); // if
        let cond = match self.expr(0, true) {
            Some(c) => c,
            None => Expr::Bool(true, Span::new(t.line, t.col, t.width())),
        };
        let then = self.block();
        let other = if self.at_word("else") {
            self.bump();
            if self.at_word("if") {
                Some(Box::new(self.if_stmt()))
            } else {
                Some(Box::new(Stmt::Block(self.block())))
            }
        } else {
            None
        };
        Stmt::If {
            cond,
            then,
            other,
            span: Span::new(t.line, t.col, t.width()),
        }
    }

    /// A binding pattern, as written: `x`, `mut x`, `(a, b)`, `_`.
    fn pattern(&mut self) -> Option<String> {
        let mut prefix = String::new();
        if self.at_word("mut") {
            self.bump();
            prefix.push_str("mut ");
        }
        // Read the name *after* the `mut`; reading it before produced `mut mut`.
        let t = self.peek().clone();
        if self.eat("(") {
            let mut depth = 1;
            let mut out = String::from("(");
            while !self.eof() && depth > 0 {
                let tok = self.bump();
                match tok.text.as_str() {
                    "(" => depth += 1,
                    ")" => depth -= 1,
                    _ => {}
                }
                out.push_str(&tok.text);
            }
            return Some(out);
        }
        if t.tok == Tok::Word {
            self.bump();
            return Some(format!("{prefix}{}", t.text));
        }
        self.errs.push(
            Diagnostic::error("", t.line, t.col, t.width(), "expected a binding name")
                .hint("`let speed = 220.0;` or `let (a, b) = pair;`"),
        );
        None
    }

    /// Jump to the next token that could plausibly start an item.
    ///
    /// This is the difference between "one error per mistake" and "one error per
    /// token left in the broken block".
    fn recover_item(&mut self) {
        if self.eof() {
            return;
        }
        self.bump(); // never stop on the token we just complained about
        while !self.eof() {
            let t = self.peek().clone();
            let at_top = self.brace <= 0;
            if at_top
                && (t.text == "#"
                    || (t.tok == Tok::Word
                        && matches!(
                            t.text.as_str(),
                            "fn" | "struct"
                                | "enum"
                                | "const"
                                | "use"
                                | "graph"
                                | "timeline"
                                | "spawn"
                        )))
            {
                return;
            }
            self.bump();
        }
    }

    /// Close a block, but stay quiet when the file simply ended.
    ///
    /// The file-level check already reports "N blocks never closed" once, at the
    /// end of the file, which is the message that actually tells you where to
    /// look. Reporting it again at every unclosed `{` would bury it.
    fn close_block(&mut self) {
        if self.eat("}") || self.eof() {
            return;
        }
        self.expect("}", "to close the block");
    }

    /// A match pattern, read as text up to `=>`. Brackets are counted so
    /// `Some((a, b))` does not stop at the inner comma.
    fn arm_pattern(&mut self) -> String {
        let mut out = String::new();
        let mut depth = 0i32;
        while !self.eof() {
            let t = self.peek().clone();
            if depth <= 0 && t.text == "=>" {
                break;
            }
            match t.text.as_str() {
                "(" | "[" | "{" => depth += 1,
                ")" | "]" | "}" => {
                    if depth == 0 {
                        break;
                    }
                    depth -= 1;
                }
                "|" if depth <= 0 => {}
                _ => {}
            }
            let tight = matches!(t.text.as_str(), "," | ")" | "]" | "::" | ".");
            let prev_tight = out.ends_with("::") || out.ends_with('.');
            if !out.is_empty() && !tight && !prev_tight {
                out.push(' ');
            }
            out.push_str(&t.text);
            self.bump();
        }
        out
    }

    /// Skip forward to just past `s`, so one broken item does not eat the file.
    fn skip_past(&mut self, s: &str) {
        let mut depth = 0i32;
        while !self.eof() {
            let text = self.text();
            if text == s && depth <= 0 {
                self.bump();
                return;
            }
            match text.as_str() {
                "{" | "(" | "[" => depth += 1,
                "}" | ")" | "]" => {
                    depth -= 1;
                    if depth < 0 {
                        if s != "}" {
                            return;
                        }
                        self.bump();
                        return;
                    }
                }
                ";" if s != "}" && depth <= 0 => {
                    self.bump();
                    return;
                }
                _ => {}
            }
            self.bump();
        }
    }

    // ------------------------------------------------------------ expressions

    fn expr(&mut self, min_bp: u8, no_struct: bool) -> Option<Expr> {
        self.depth += 1;
        if self.depth > 96 {
            self.depth -= 1;
            self.error_here("this expression is nested too deeply");
            return None;
        }
        let mut lhs = self.unary(no_struct);
        while let Some(left) = lhs.take() {
            let (op, bp) = match self.binary_op() {
                Some(p) => p,
                None => {
                    lhs = Some(left);
                    break;
                }
            };
            if bp < min_bp {
                lhs = Some(left);
                break;
            }
            let op_tok = self.bump();
            if op == "as" {
                let ty = self.take_type();
                lhs = Some(Expr::Binary {
                    op,
                    lhs: Box::new(left),
                    rhs: Box::new(Expr::Path(
                        ty,
                        Span::new(op_tok.line, op_tok.col, op_tok.width()),
                    )),
                    span: Span::new(op_tok.line, op_tok.col, op_tok.width()),
                });
                continue;
            }
            if op == ".." || op == "..=" {
                let rhs =
                    if self.at(")") || self.at(";") || self.at("}") || self.at(",") || self.at("{")
                    {
                        None
                    } else {
                        self.expr(bp + 1, no_struct)
                    };
                let span = Span::new(op_tok.line, op_tok.col, op_tok.width());
                lhs = Some(Expr::Range {
                    from: Some(Box::new(left)),
                    to: rhs.map(Box::new),
                    inclusive: op == "..=",
                    span,
                });
                continue;
            }
            let rhs = self.expr(bp + 1, no_struct);
            let span = Span::new(op_tok.line, op_tok.col, op_tok.width());
            lhs = match rhs {
                Some(r) => Some(Expr::Binary {
                    op,
                    lhs: Box::new(left),
                    rhs: Box::new(r),
                    span,
                }),
                None => Some(left),
            };
        }
        self.depth -= 1;
        lhs
    }

    /// `(operator, binding power)`. Higher binds tighter.
    fn binary_op(&self) -> Option<(String, u8)> {
        if self.eof() {
            return None;
        }
        let t = self.peek();
        let s = t.text.as_str();
        let bp = match s {
            "||" => 1,
            "&&" => 2,
            "==" | "!=" | "<" | ">" | "<=" | ">=" => 3,
            ".." | "..=" => 4,
            "+" | "-" => 5,
            "*" | "/" | "%" => 6,
            "as" if t.tok == Tok::Word => 7,
            _ => return None,
        };
        Some((s.to_string(), bp))
    }

    fn unary(&mut self, no_struct: bool) -> Option<Expr> {
        let t = self.peek().clone();
        match t.text.as_str() {
            "-" | "!" => {
                self.bump();
                let rhs = self.expr(7, no_struct)?;
                Some(Expr::Unary {
                    op: t.text.clone(),
                    rhs: Box::new(rhs),
                    span: Span::new(t.line, t.col, t.width()),
                })
            }
            "&" => {
                self.bump();
                let mut op = String::from("&");
                if self.at_word("mut") {
                    self.bump();
                    op.push_str("mut ");
                }
                // `&mut x` and `&x` are how a system borrows; keep the `&` on
                // the operand so `&mut q` renders as written.
                let mut rhs = self.expr(7, no_struct)?;
                rhs = Expr::Unary {
                    op,
                    rhs: Box::new(rhs),
                    span: Span::new(t.line, t.col, t.width()),
                };
                Some(rhs)
            }
            "*" => {
                self.bump();
                let rhs = self.expr(7, no_struct)?;
                Some(Expr::Unary {
                    op: "*".into(),
                    rhs: Box::new(rhs),
                    span: Span::new(t.line, t.col, t.width()),
                })
            }
            ".." | "..=" => {
                self.bump();
                let to = if self.at(";") || self.at(")") || self.at("}") {
                    None
                } else {
                    self.expr(5, no_struct)
                };
                Some(Expr::Range {
                    from: None,
                    to: to.map(Box::new),
                    inclusive: t.text == "..=",
                    span: Span::new(t.line, t.col, t.width()),
                })
            }
            _ => self.postfix(no_struct),
        }
    }

    fn postfix(&mut self, no_struct: bool) -> Option<Expr> {
        let mut e = self.primary(no_struct)?;
        loop {
            let t = self.peek().clone();
            match t.text.as_str() {
                "(" if !self.at("((") => {
                    self.bump();
                    let args = self.args()?;
                    e = Expr::Call {
                        callee: Box::new(e),
                        args,
                        span: Span::new(t.line, t.col, t.width()),
                    };
                }
                "." => {
                    self.bump();
                    // `.0` on a tuple is a field too, so a digit is a legal name
                    // after the dot — but nothing else that is not a word.
                    let name = if self.peek().tok == Tok::Number {
                        self.bump().text
                    } else {
                        match self.ident("after `.`") {
                            Some(n) => n,
                            None => break,
                        }
                    };
                    if self.at("(") {
                        self.bump();
                        let args = self.args()?;
                        e = Expr::Method {
                            recv: Box::new(e),
                            name,
                            args,
                            span: Span::new(t.line, t.col, t.width()),
                        };
                    } else {
                        // `0.0` and `1.5` are one token, so a `.` here is always a
                        // field access on something that was parsed already.
                        e = Expr::Field {
                            recv: Box::new(e),
                            name,
                            span: Span::new(t.line, t.col, t.width()),
                        };
                    }
                }
                "[" => {
                    self.bump();
                    let index = self.expr(0, false)?;
                    self.expect("]", "to close the index");
                    e = Expr::Index {
                        recv: Box::new(e),
                        index: Box::new(index),
                        span: Span::new(t.line, t.col, t.width()),
                    };
                }
                "?" => {
                    self.bump();
                    e = Expr::Try(Box::new(e), Span::new(t.line, t.col, t.width()));
                }
                "!" => {
                    // `name!(…)`: a macro call. Only a path can be a macro, and
                    // only `(` or `[` can delimit one — a `{` body is a statement
                    // block in Kiwi, and pretending otherwise would hide errors.
                    let Expr::Path(path, _) = &e else { break };
                    let path = path.clone();
                    self.bump(); // `!`
                    let close = match self.text().as_str() {
                        "(" => "(",
                        "[" => "[",
                        other => {
                            let _ = other;
                            self.error_here(format!("`{path}!` needs `(` or `[` after it"));
                            break;
                        }
                    };
                    self.bump();
                    let args = self.args_until(if close == "(" { ")" } else { "]" })?;
                    e = Expr::Macro {
                        path,
                        args,
                        span: Span::new(t.line, t.col, t.width()),
                    };
                }
                "{" if !no_struct => {
                    // A path followed by `{` is a struct literal: `Square { w: 1.0 }`.
                    let Expr::Path(path, _) = &e else { break };
                    let path = path.clone();
                    self.bump();
                    let (fields, base) = self.struct_body();
                    e = Expr::StructLit {
                        path,
                        fields,
                        base,
                        span: Span::new(t.line, t.col, t.width()),
                    };
                }
                _ => break,
            }
        }
        Some(e)
    }

    fn args(&mut self) -> Option<Vec<Expr>> {
        self.args_until(")")
    }

    fn args_until(&mut self, close: &str) -> Option<Vec<Expr>> {
        let mut out = Vec::new();
        while !self.at(close) && !self.eof() {
            match self.expr(0, false) {
                Some(e) => out.push(e),
                None => {
                    self.skip_past(close);
                    return Some(out);
                }
            }
            if !self.eat(",") {
                break;
            }
        }
        self.expect(close, "to close the argument list");
        Some(out)
    }

    fn struct_body(&mut self) -> (Vec<(String, Expr)>, Option<Box<Expr>>) {
        let mut fields = Vec::new();
        let mut base = None;
        while !self.at("}") && !self.eof() {
            if self.eat("..") {
                base = self.expr(0, true).map(Box::new);
                break;
            }
            let name = match self.ident("for the field") {
                Some(n) => n,
                None => {
                    self.skip_past("}");
                    break;
                }
            };
            // `Player { speed }` is shorthand for `speed: speed`.
            if self.eat(":") {
                match self.expr(0, false) {
                    Some(v) => fields.push((name, v)),
                    None => {
                        self.skip_past("}");
                        break;
                    }
                }
            } else {
                let span = Span::new(self.peek().line, self.peek().col, 1);
                fields.push((name.clone(), Expr::Path(name, span)));
            }
            if !self.eat(",") {
                break;
            }
        }
        self.expect("}", "to close the value");
        (fields, base)
    }

    fn primary(&mut self, no_struct: bool) -> Option<Expr> {
        let t = self.peek().clone();
        let span = Span::new(t.line, t.col, t.width());
        match t.tok {
            Tok::Number => {
                self.bump();
                Some(Expr::Number(t.text, span))
            }
            Tok::Text => {
                self.bump();
                Some(Expr::Text(t.text, span))
            }
            Tok::Char => {
                self.bump();
                Some(Expr::Char(t.text, span))
            }
            Tok::Punct => match t.text.as_str() {
                "(" => {
                    self.bump();
                    if self.eat(")") {
                        return Some(Expr::Tuple(Vec::new(), Span::new(t.line, t.col, t.width())));
                    }
                    let first = self.expr(0, false)?;
                    if self.eat(",") {
                        let mut items = vec![first];
                        while !self.at(")") && !self.eof() {
                            match self.expr(0, false) {
                                Some(e) => items.push(e),
                                None => break,
                            }
                            if !self.eat(",") {
                                break;
                            }
                        }
                        self.expect(")", "to close the tuple");
                        return Some(Expr::Tuple(items, Span::new(t.line, t.col, t.width())));
                    }
                    self.expect(")", "to close the group");
                    // A one-element group is just the value, not a tuple.
                    Some(first)
                }
                "[" => {
                    self.bump();
                    let mut items = Vec::new();
                    while !self.at("]") && !self.eof() {
                        match self.expr(0, false) {
                            Some(e) => items.push(e),
                            None => break,
                        }
                        if !self.eat(",") {
                            break;
                        }
                    }
                    self.expect("]", "to close the list");
                    Some(Expr::Array(items, Span::new(t.line, t.col, t.width())))
                }
                "{" => Some(Expr::Block(self.block())),
                "|" | "||" => {
                    let params = if t.text == "||" {
                        self.bump();
                        Vec::new()
                    } else {
                        self.bump();
                        let mut ps = Vec::new();
                        while !self.at("|") && !self.eof() {
                            if let Some(p) = self.ident("for the closure") {
                                ps.push(p);
                            }
                            if !self.eat(",") {
                                break;
                            }
                        }
                        self.expect("|", "to close the closure parameters");
                        ps
                    };
                    let body = self.expr(0, no_struct)?;
                    Some(Expr::Closure {
                        params,
                        body: Box::new(body),
                        span: Span::new(t.line, t.col, t.width()),
                    })
                }
                _ => {
                    self.error_here(format!("`{}` cannot start a value", t.text));
                    None
                }
            },
            Tok::Word => {
                // `true` / `false` / `_` are values, everything else is a path.
                if t.text == "true" || t.text == "false" {
                    self.bump();
                    return Some(Expr::Bool(
                        t.text == "true",
                        Span::new(t.line, t.col, t.width()),
                    ));
                }
                if t.text == "_" {
                    self.bump();
                    return Some(Expr::Underscore(Span::new(t.line, t.col, t.width())));
                }
                self.bump();
                let mut path = t.text.clone();
                while self.at("::") {
                    self.bump();
                    // turbofish `::<…>` is read and kept, so `Vec::<u8>::new()`
                    // comes back out unchanged.
                    if self.at("<") {
                        path.push_str("::");
                        path.push_str(&self.take_type());
                        break;
                    }
                    match self.ident("after `::`") {
                        Some(n) => {
                            path.push_str("::");
                            path.push_str(&n);
                        }
                        None => break,
                    }
                }
                Some(Expr::Path(path, Span::new(t.line, t.col, t.width())))
            }
            _ => {
                self.error_here("expected a value, but the file ends here");
                None
            }
        }
    }
}

fn num_of(e: &Expr) -> Option<f32> {
    match e {
        Expr::Number(n, _) => n.parse().ok(),
        Expr::Unary { op, rhs, .. } if op == "-" => num_of(rhs).map(|v| -v),
        _ => None,
    }
}

/// Check every `spawn` against the struct it names.
///
/// Sugar is only worth having if it is checked. `spawn Player { speeed: 1.0 }`
/// must fail exactly like `Player { speeed: 1.0 }` would — otherwise the short form
/// becomes the place typos hide.
///
/// When the struct is not in this file we say nothing: it may live in another one,
/// and a wrong guess is worse than a missed warning.
fn check_spawns(file: &File) -> Vec<Diagnostic> {
    let structs: Vec<&StructDecl> = file.structs().collect();
    let mut out = Vec::new();

    for spawn in file.spawns() {
        let Some(def) = structs.iter().find(|s| s.name == spawn.part) else {
            continue;
        };
        let names: Vec<&str> = def.fields.iter().map(|f| f.name.as_str()).collect();
        let list = || {
            if names.is_empty() {
                format!("`{}` has no fields", def.name)
            } else {
                format!("`{}` has: {}", def.name, names.join(", "))
            }
        };

        // `at (x, y)` needs somewhere to land.
        if let Some(at) = &spawn.at {
            if !names.contains(&"pos") {
                let span = at.span();
                out.push(
                    Diagnostic::error(
                        "",
                        span.line,
                        span.col,
                        span.len,
                        format!("`at` wants a `pos` field, and `{}` has none", def.name),
                    )
                    .hint(list()),
                );
            }
        }

        let mut seen: Vec<String> = Vec::new();
        for (name, value) in all_set_fields(spawn) {
            let span = value.span();
            if name == "pos" && spawn.at.is_some() && !names.contains(&"pos") {
                continue; // already reported above, once
            }
            if seen.contains(&name) {
                out.push(
                    Diagnostic::error(
                        "",
                        span.line,
                        span.col,
                        span.len,
                        format!("`{name}` is set twice"),
                    )
                    .hint("a struct field can hold one value; keep the last one"),
                );
                continue;
            }
            if !names.contains(&name.as_str()) {
                let near = closest(&name, names.iter().copied());
                let mut d = Diagnostic::error(
                    "",
                    span.line,
                    span.col,
                    span.len,
                    format!("`{}` has no field `{name}`", def.name),
                )
                .hint(list());
                if let Some(n) = near {
                    d = d.hint(format!("did you mean `{n}`?"));
                }
                out.push(d);
            }
            seen.push(name);
        }
    }
    out
}

/// The fields a spawn sets, `at` included under the name `pos`.
fn all_set_fields(spawn: &SpawnDecl) -> Vec<(String, &Expr)> {
    let mut out = Vec::new();
    if let Some(at) = &spawn.at {
        out.push(("pos".to_string(), at));
    }
    for (name, value) in &spawn.fields {
        out.push((name.clone(), value));
    }
    out
}
