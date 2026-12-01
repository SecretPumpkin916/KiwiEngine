//! The v3 tree: Rust's shape, cut down to what a game needs.
//!
//! Three files share this tree. `.kiwi` uses the item forms (`use`, `struct`,
//! `const`, `fn`); `.kiwiwarp` and `.kiwistar` use [`Item::Graph`] and
//! [`Item::Timeline`] and fill them with the *same* expressions. That is the
//! whole design: one grammar, three dialects, no second parser to keep in sync.
//!
//! Every node carries a [`Span`], so a diagnostic can underline exactly the token
//! that is wrong, and [`Expr::render`] can put the source back together for the
//! editor's "write the node back to the file" feature.

use std::fmt::Write as _;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Span {
    pub line: usize,
    pub col: usize,
    pub len: usize,
}

impl Span {
    pub fn new(line: usize, col: usize, len: usize) -> Self {
        Self {
            line,
            col,
            len: len.max(1),
        }
    }
}

// ============================================================
// Items — what a file is made of
// ============================================================

#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Use(UseDecl),
    Struct(StructDecl),
    Enum(EnumDecl),
    Fn(FnDecl),
    Const(ConstDecl),
    Graph(GraphDecl),
    Timeline(TimelineDecl),
}

impl Item {
    pub fn span(&self) -> Span {
        match self {
            Item::Use(i) => i.span,
            Item::Struct(i) => i.span,
            Item::Enum(i) => i.span,
            Item::Fn(i) => i.span,
            Item::Const(i) => i.span,
            Item::Graph(i) => i.span,
            Item::Timeline(i) => i.span,
        }
    }

    pub fn attrs(&self) -> &[Attr] {
        match self {
            Item::Struct(i) => &i.attrs,
            Item::Fn(i) => &i.attrs,
            Item::Const(i) => &i.attrs,
            Item::Enum(i) => &i.attrs,
            _ => &[],
        }
    }
}

/// `#[part]`, `#[rule("Steer")]`, `#[scene(name = "Level 1")]`.
///
/// Attributes are how Kiwi says the things Rust would need a macro for, without
/// inventing a macro system.
#[derive(Debug, Clone, PartialEq)]
pub struct Attr {
    pub name: String,
    /// Positional (`#[rule("Steer")]`) or named (`#[scene(name = "…")]`) args.
    pub args: Vec<AttrArg>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AttrArg {
    pub name: Option<String>,
    pub value: Expr,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UseDecl {
    /// The path as written, e.g. `kiwi::prelude::*`.
    pub path: String,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StructDecl {
    pub name: String,
    pub fields: Vec<Field>,
    pub attrs: Vec<Attr>,
    pub span: Span,
}

impl StructDecl {
    /// A struct marked `#[part]` becomes a Bevy `Component`. Everything else is a
    /// plain data struct that only exists to describe a thing.
    pub fn is_part(&self) -> bool {
        self.attrs.iter().any(|a| a.name == "part")
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    pub name: String,
    pub ty: String,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EnumDecl {
    pub name: String,
    pub variants: Vec<String>,
    pub attrs: Vec<Attr>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FnDecl {
    pub name: String,
    pub params: Vec<Param>,
    pub ret: Option<String>,
    pub body: Block,
    pub attrs: Vec<Attr>,
    pub span: Span,
}

impl FnDecl {
    /// `#[rule]` functions are the systems Bevy runs. A plain `fn` is a helper.
    pub fn rule_name(&self) -> Option<String> {
        let attr = self.attrs.iter().find(|a| a.name == "rule")?;
        match attr.args.first().map(|a| &a.value) {
            Some(Expr::Text(t, _)) => Some(t.trim_matches('"').to_string()),
            _ => Some(self.name.clone()),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Param {
    pub name: String,
    pub ty: Option<String>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ConstDecl {
    pub name: String,
    pub ty: Option<String>,
    pub value: Expr,
    pub attrs: Vec<Attr>,
    pub span: Span,
}

// ============================================================
// Statements
// ============================================================

#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    pub stmts: Vec<Stmt>,
    pub span: Span,
}

/// One `pattern => body` arm. The pattern stays text because Kiwi does not need
/// to reason about it yet — `rustc` will, one layer down.
#[derive(Debug, Clone, PartialEq)]
pub struct MatchArm {
    pub pattern: String,
    pub body: Expr,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Stmt {
    Let {
        name: String,
        mutable: bool,
        ty: Option<String>,
        init: Option<Expr>,
        span: Span,
    },
    /// `x = 1`, `x += 1`, `p.x = 1`. Same node for all of them; `op` says which.
    Assign {
        target: Expr,
        op: String,
        value: Expr,
        span: Span,
    },
    Expr(Expr),
    If {
        cond: Expr,
        then: Block,
        /// `else if` nests here, which is why it is a `Stmt` and not a `Block`.
        other: Option<Box<Stmt>>,
        span: Span,
    },
    While {
        cond: Expr,
        body: Block,
        span: Span,
    },
    For {
        /// The loop pattern, as written: `x`, `(a, b)`, `mut x`.
        pat: String,
        iter: Expr,
        body: Block,
        span: Span,
    },
    Loop {
        body: Block,
        span: Span,
    },
    Match {
        value: Expr,
        arms: Vec<MatchArm>,
        span: Span,
    },
    Return {
        value: Option<Expr>,
        span: Span,
    },
    Break(Span),
    Continue(Span),
    Block(Block),
}

impl Stmt {
    pub fn span(&self) -> Span {
        match self {
            Stmt::Let { span, .. }
            | Stmt::Assign { span, .. }
            | Stmt::If { span, .. }
            | Stmt::While { span, .. }
            | Stmt::For { span, .. }
            | Stmt::Loop { span, .. }
            | Stmt::Match { span, .. }
            | Stmt::Return { span, .. } => *span,
            Stmt::Expr(e) => e.span(),
            Stmt::Block(b) => b.span,
            Stmt::Break(s) | Stmt::Continue(s) => *s,
        }
    }
}

// ============================================================
// Expressions
// ============================================================

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    /// Kept as written, so `1.0f32` comes back out as `1.0f32`.
    Number(String, Span),
    Text(String, Span),
    Char(String, Span),
    Bool(bool, Span),
    /// `Keys`, `Player`, `kiwi::Square`.
    Path(String, Span),
    Unary {
        op: String,
        rhs: Box<Expr>,
        span: Span,
    },
    Binary {
        op: String,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
        span: Span,
    },
    Call {
        callee: Box<Expr>,
        args: Vec<Expr>,
        span: Span,
    },
    Method {
        recv: Box<Expr>,
        name: String,
        args: Vec<Expr>,
        span: Span,
    },
    Field {
        recv: Box<Expr>,
        name: String,
        span: Span,
    },
    Index {
        recv: Box<Expr>,
        index: Box<Expr>,
        span: Span,
    },
    Tuple(Vec<Expr>, Span),
    Array(Vec<Expr>, Span),
    /// `Square { w: 24.0, h: 24.0 }`, and `..base` when finishing another value.
    StructLit {
        path: String,
        fields: Vec<(String, Expr)>,
        base: Option<Box<Expr>>,
        span: Span,
    },
    Block(Block),
    Range {
        from: Option<Box<Expr>>,
        to: Option<Box<Expr>>,
        inclusive: bool,
        span: Span,
    },
    Closure {
        params: Vec<String>,
        body: Box<Expr>,
        span: Span,
    },
    Try(Box<Expr>, Span),
    /// `println!(…)`, `vec![…]`, `format!(…)`. Kept because a language that cannot
    /// call the standard macros cannot be used to write ordinary Rust.
    Macro {
        path: String,
        args: Vec<Expr>,
        span: Span,
    },
    /// `_` — the pattern that matches anything, and the "I know this is unused".
    Underscore(Span),
}

impl Expr {
    pub fn span(&self) -> Span {
        match self {
            Expr::Number(_, s)
            | Expr::Text(_, s)
            | Expr::Char(_, s)
            | Expr::Bool(_, s)
            | Expr::Path(_, s)
            | Expr::Tuple(_, s)
            | Expr::Array(_, s)
            | Expr::Underscore(s) => *s,
            Expr::Unary { span, .. }
            | Expr::Binary { span, .. }
            | Expr::Call { span, .. }
            | Expr::Method { span, .. }
            | Expr::Field { span, .. }
            | Expr::Index { span, .. }
            | Expr::StructLit { span, .. }
            | Expr::Range { span, .. }
            | Expr::Closure { span, .. }
            | Expr::Macro { span, .. }
            | Expr::Try(_, span) => *span,
            Expr::Block(b) => b.span,
        }
    }

    /// Put the expression back into source form.
    ///
    /// This is not pretty-printing for humans — it is the editor's write-back
    /// path for graph nodes, so it has to round-trip: parse, render, parse again
    /// and get the same tree. There is a test for that.
    pub fn render(&self) -> String {
        let mut out = String::new();
        self.write(&mut out);
        out
    }

    fn write(&self, out: &mut String) {
        match self {
            Expr::Number(t, _) | Expr::Text(t, _) | Expr::Char(t, _) => out.push_str(t),
            Expr::Bool(b, _) => out.push_str(if *b { "true" } else { "false" }),
            Expr::Path(p, _) => out.push_str(p),
            Expr::Underscore(_) => out.push('_'),
            Expr::Unary { op, rhs, .. } => {
                out.push_str(op);
                rhs.write(out);
            }
            Expr::Binary { op, lhs, rhs, .. } => {
                lhs.write(out);
                let _ = write!(out, " {op} ");
                rhs.write(out);
            }
            Expr::Call { callee, args, .. } => {
                callee.write(out);
                out.push('(');
                join(args, out);
                out.push(')');
            }
            Expr::Method {
                recv, name, args, ..
            } => {
                recv.write(out);
                let _ = write!(out, ".{name}(");
                join(args, out);
                out.push(')');
            }
            Expr::Field { recv, name, .. } => {
                recv.write(out);
                let _ = write!(out, ".{name}");
            }
            Expr::Index { recv, index, .. } => {
                recv.write(out);
                out.push('[');
                index.write(out);
                out.push(']');
            }
            Expr::Tuple(items, _) => {
                out.push('(');
                join(items, out);
                if items.len() == 1 {
                    out.push(',');
                }
                out.push(')');
            }
            Expr::Array(items, _) => {
                out.push('[');
                join(items, out);
                out.push(']');
            }
            Expr::StructLit {
                path, fields, base, ..
            } => {
                out.push_str(path);
                out.push_str(" { ");
                for (i, (name, value)) in fields.iter().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    let _ = write!(out, "{name}: ");
                    value.write(out);
                }
                if let Some(base) = base {
                    if !fields.is_empty() {
                        out.push_str(", ");
                    }
                    out.push_str("..");
                    base.write(out);
                }
                out.push_str(" }");
            }
            Expr::Block(b) => render_block(b, out),
            Expr::Range {
                from,
                to,
                inclusive,
                ..
            } => {
                if let Some(f) = from {
                    f.write(out);
                }
                out.push_str(if *inclusive { "..=" } else { ".." });
                if let Some(t) = to {
                    t.write(out);
                }
            }
            Expr::Closure { params, body, .. } => {
                out.push('|');
                out.push_str(&params.join(", "));
                out.push_str("| ");
                body.write(out);
            }
            Expr::Try(inner, _) => {
                inner.write(out);
                out.push('?');
            }
            Expr::Macro { path, args, .. } => {
                let _ = write!(out, "{path}!(");
                join(args, out);
                out.push(')');
            }
        }
    }
}

fn join(items: &[Expr], out: &mut String) {
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        item.write(out);
    }
}

fn render_block(b: &Block, out: &mut String) {
    out.push_str("{\n");
    for stmt in &b.stmts {
        out.push_str("    ");
        render_stmt(stmt, out);
        out.push('\n');
    }
    out.push('}');
}

pub fn render_stmt(stmt: &Stmt, out: &mut String) {
    match stmt {
        Stmt::Let {
            name,
            mutable,
            ty,
            init,
            ..
        } => {
            out.push_str("let ");
            if *mutable {
                out.push_str("mut ");
            }
            out.push_str(name);
            if let Some(ty) = ty {
                let _ = write!(out, ": {ty}");
            }
            if let Some(init) = init {
                out.push_str(" = ");
                init.write(out);
            }
            out.push(';');
        }
        Stmt::Assign {
            target, op, value, ..
        } => {
            target.write(out);
            let _ = write!(out, " {op} ");
            value.write(out);
            out.push(';');
        }
        Stmt::Expr(e) => {
            e.write(out);
            out.push(';');
        }
        Stmt::If {
            cond, then, other, ..
        } => {
            out.push_str("if ");
            cond.write(out);
            out.push(' ');
            render_block(then, out);
            if let Some(other) = other {
                out.push_str(" else ");
                let nested_block = matches!(**other, Stmt::If { .. });
                render_stmt(other, out);
                if nested_block {
                    // `else if` already ends without a semicolon
                }
            }
        }
        Stmt::While { cond, body, .. } => {
            out.push_str("while ");
            cond.write(out);
            out.push(' ');
            render_block(body, out);
        }
        Stmt::For {
            pat, iter, body, ..
        } => {
            let _ = write!(out, "for {pat} in ");
            iter.write(out);
            out.push(' ');
            render_block(body, out);
        }
        Stmt::Loop { body, .. } => {
            out.push_str("loop ");
            render_block(body, out);
        }
        Stmt::Match { value, arms, .. } => {
            out.push_str("match ");
            value.write(out);
            out.push_str(" {\n");
            for arm in arms {
                let _ = write!(out, "    {} => ", arm.pattern);
                arm.body.write(out);
                out.push_str(",\n");
            }
            out.push('}');
        }
        Stmt::Return { value, .. } => {
            out.push_str("return");
            if let Some(v) = value {
                out.push(' ');
                v.write(out);
            }
            out.push(';');
        }
        Stmt::Break(_) => out.push_str("break;"),
        Stmt::Continue(_) => out.push_str("continue;"),
        Stmt::Block(b) => render_block(b, out),
    }
}

// ============================================================
// Graphs — `.kiwiwarp`
// ============================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    /// Fires when its expression is true.
    When,
    /// Runs its expression when reached.
    Do,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NodeDecl {
    pub id: String,
    pub kind: NodeKind,
    /// `press(Space)` or `Player.jump(520.0)` — a real expression, not a string,
    /// so the editor gets completion and the compiler gets type checking later.
    pub body: Expr,
    /// Canvas position. Only the editor reads it; the compiler ignores it.
    pub at: Option<(f32, f32)>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LinkDecl {
    pub from: String,
    pub to: String,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GraphDecl {
    pub name: String,
    pub nodes: Vec<NodeDecl>,
    pub links: Vec<LinkDecl>,
    pub span: Span,
}

impl GraphDecl {
    pub fn node(&self, id: &str) -> Option<&NodeDecl> {
        self.nodes.iter().find(|n| n.id == id)
    }

    /// Nodes reachable from the gate through links, in link order. This is what
    /// the compiler turns into one rule; the editor does not have to know.
    pub fn reachable(&self) -> Vec<&NodeDecl> {
        let mut out: Vec<&NodeDecl> = Vec::new();
        for link in &self.links {
            if let Some(node) = self.node(&link.to) {
                if !out.iter().any(|n| n.id == node.id) {
                    out.push(node);
                }
            }
        }
        out
    }

    pub fn gate(&self) -> Option<&NodeDecl> {
        self.nodes.iter().find(|n| n.kind == NodeKind::When)
    }

    pub fn link_count(&self) -> usize {
        self.links.len()
    }
}

// ============================================================
// Timelines — `.kiwistar`
// ============================================================

#[derive(Debug, Clone, PartialEq)]
pub struct SpanDecl {
    pub from: f32,
    pub to: f32,
    /// The graph this slice plays.
    pub warp: String,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TimelineDecl {
    pub name: String,
    pub length: f32,
    pub spans: Vec<SpanDecl>,
    pub span: Span,
}

// ============================================================
// A whole file
// ============================================================

#[derive(Debug, Clone, PartialEq, Default)]
pub struct File {
    /// `#![scene(…)]` — attributes on the file itself.
    ///
    /// Rust spells a file-level attribute with `#![…]` and an item-level one
    /// with `#[…]`, so Kiwi inherits both without inventing syntax. The scene
    /// lives here because "which level is this" is a property of the file, not of
    /// any one function.
    pub attrs: Vec<Attr>,
    pub items: Vec<Item>,
}

impl File {
    pub fn structs(&self) -> impl Iterator<Item = &StructDecl> {
        self.items.iter().filter_map(|i| match i {
            Item::Struct(s) => Some(s),
            _ => None,
        })
    }

    pub fn fns(&self) -> impl Iterator<Item = &FnDecl> {
        self.items.iter().filter_map(|i| match i {
            Item::Fn(f) => Some(f),
            _ => None,
        })
    }

    /// The `#![scene(…)]` attribute, if the file declares one.
    pub fn scene(&self) -> Option<&Attr> {
        self.attrs.iter().find(|a| a.name == "scene")
    }

    pub fn graphs(&self) -> impl Iterator<Item = &GraphDecl> {
        self.items.iter().filter_map(|i| match i {
            Item::Graph(g) => Some(g),
            _ => None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_puts_a_method_chain_back_together() {
        let e = Expr::Method {
            recv: Box::new(Expr::Path("Player".into(), Span::default())),
            name: "jump".into(),
            args: vec![Expr::Number("520.0".into(), Span::default())],
            span: Span::default(),
        };
        assert_eq!(e.render(), "Player.jump(520.0)");
    }

    #[test]
    fn render_keeps_a_one_element_tuple_a_tuple() {
        let e = Expr::Tuple(
            vec![Expr::Number("1".into(), Span::default())],
            Span::default(),
        );
        assert_eq!(e.render(), "(1,)");
    }
}
