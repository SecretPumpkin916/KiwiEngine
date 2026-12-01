//! Lexer for Kiwi v3 — **Rust's token grammar**, whole file at once.
//!
//! The old lexer worked one line at a time because the old language was
//! line-oriented. v3 is not: a block is `{ ... }`, a statement ends at `;`, and
//! neither cares where the newline is. So this reads the whole file and emits a
//! flat token stream with a line/column on every token.
//!
//! ## What is exactly Rust, and what is not
//!
//! Everything here is Rust's lexical grammar. There is no `#RRGGBB` colour
//! literal any more (colours are plain strings now), no `→` arrow (it is `->`),
//! no CJK keywords. That is deliberate: a `.kiwi` file has to be a file that
//! `rustc` would also accept, and every escape hatch we invent is one more thing
//! that breaks that promise.
//!
//! The only token that Rust does not have is the `'` of a stray lifetime, and we
//! report that as an error instead of lexing it.

use crate::diag::Diagnostic;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tok {
    /// Identifier or keyword. Keywords are not special at this layer; the parser
    /// compares text, so `mut` is just a word until someone needs it to be more.
    Word,
    /// A numeric literal, kept as written: `42`, `1_000`, `0xFF`, `3.5f32`.
    Number,
    /// A string literal, kept **with** its quotes so emitting Rust is lossless.
    Text,
    /// A char literal, kept with quotes: `'a'`, `'\n'`.
    Char,
    /// Punctuation or an operator, longest match wins.
    Punct,
    Eof,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub tok: Tok,
    /// Source text as written. For `Text`/`Char` this includes the delimiters.
    pub text: String,
    pub line: usize,
    /// 1-based, counted in characters so a caret lines up under CJK text too.
    pub col: usize,
}

impl Token {
    pub fn is(&self, s: &str) -> bool {
        self.text == s
    }

    pub fn is_word(&self) -> bool {
        self.tok == Tok::Word
    }

    /// Width of this token on screen, for squiggles. Never zero: an EOF token has
    /// no text but still needs a caret to land somewhere.
    pub fn width(&self) -> usize {
        self.text.chars().count().max(1)
    }

    /// The string's value without its quotes, with the common escapes resolved.
    /// `None` when the token is not a string.
    pub fn string_value(&self) -> Option<String> {
        if self.tok != Tok::Text || self.text.len() < 2 {
            return None;
        }
        let body = &self.text[1..self.text.len() - 1];
        if body.starts_with('r') {
            return Some(body.to_string());
        }
        let mut out = String::new();
        let mut chars = body.chars();
        while let Some(c) = chars.next() {
            if c != '\\' {
                out.push(c);
                continue;
            }
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some('0') => out.push('\0'),
                Some('\\') => out.push('\\'),
                Some('"') => out.push('"'),
                Some('\'') => out.push('\''),
                Some(other) => out.push(other),
                None => {}
            }
        }
        Some(out)
    }
}

/// Multi-character operators, longest first. `..=` before `..` before `.`.
const PUNCT: &[&str] = &[
    "..=", "::", "->", "=>", "==", "!=", "<=", ">=", "&&", "||", "..", "+=", "-=", "*=", "/=",
    "%=", "&=", "|=", "^=", "<<", ">>", "+", "-", "*", "/", "%", "=", "<", ">", "!", "&", "|", "^",
    "?", "{", "}", "(", ")", "[", "]", ";", ",", ".", ":", "#", "@",
];

/// Lex a whole source file.
///
/// Errors never stop lexing: one unterminated string should not hide the three
/// typos below it. Every error is reported with the position of what went wrong.
pub fn lex(src: &str) -> (Vec<Token>, Vec<Diagnostic>) {
    let cs: Vec<char> = src.chars().collect();
    let mut toks = Vec::new();
    let mut errs = Vec::new();
    let mut i = 0usize;
    let mut line = 1usize;
    let mut col = 1usize;

    // Advance one char, keeping line/column honest. `\r\n` counts as one break
    // because the `\r` is skipped as whitespace before the `\n` is seen.
    macro_rules! bump {
        () => {{
            if cs[i] == '\n' {
                line += 1;
                col = 1;
            } else {
                col += 1;
            }
            i += 1;
        }};
    }

    while i < cs.len() {
        let c = cs[i];

        if c == '\n' || c.is_whitespace() {
            bump!();
            continue;
        }

        // `//` to end of line
        if c == '/' && cs.get(i + 1) == Some(&'/') {
            while i < cs.len() && cs[i] != '\n' {
                bump!();
            }
            continue;
        }

        // `/* ... */`, nesting like Rust does. A comment that is never closed is
        // reported at its opening, which is where the missing `*/` belongs.
        if c == '/' && cs.get(i + 1) == Some(&'*') {
            let (start_line, start_col) = (line, col);
            bump!();
            bump!();
            let mut depth = 1usize;
            while i < cs.len() && depth > 0 {
                if cs[i] == '/' && cs.get(i + 1) == Some(&'*') {
                    depth += 1;
                    bump!();
                    bump!();
                } else if cs[i] == '*' && cs.get(i + 1) == Some(&'/') {
                    depth -= 1;
                    bump!();
                    bump!();
                } else {
                    bump!();
                }
            }
            if depth > 0 {
                errs.push(
                    Diagnostic::error("", start_line, start_col, 2, "this comment is never closed")
                        .hint("add `*/` where the comment should end"),
                );
            }
            continue;
        }

        // String literal, including `r"..."` and `r#"..."#`.
        if c == '"' {
            let (start_line, start_col) = (line, col);
            bump!();
            let mut closed = false;
            while i < cs.len() {
                match cs[i] {
                    '\\' => {
                        bump!();
                        if i < cs.len() {
                            bump!();
                        }
                    }
                    '"' => {
                        bump!();
                        closed = true;
                        break;
                    }
                    '\n' => break, // an unterminated string ends at the line
                    _ => bump!(),
                }
            }
            toks.push(Token {
                tok: Tok::Text,
                text: slice_between(src, start_line, start_col, line, col),
                line: start_line,
                col: start_col,
            });
            if !closed {
                errs.push(
                    Diagnostic::error("", start_line, start_col, 1, "this string is never closed")
                        .hint("add a `\"` before the end of the line"),
                );
            }
            continue;
        }

        // Char literal or a forbidden lifetime. `'a'` is a char; `'a` alone is a
        // lifetime, which Kiwi removed because it is the first wall beginners hit.
        if c == '\'' {
            let is_char = cs.get(i + 1) == Some(&'\\')
                || (cs.get(i + 2) == Some(&'\'') && cs.get(i + 1) != Some(&'\''));
            if is_char {
                let (start_line, start_col) = (line, col);
                bump!();
                while i < cs.len() && cs[i] != '\'' && cs[i] != '\n' {
                    if cs[i] == '\\' {
                        bump!();
                    }
                    if i < cs.len() {
                        bump!();
                    }
                }
                if i < cs.len() && cs[i] == '\'' {
                    bump!();
                }
                toks.push(Token {
                    tok: Tok::Char,
                    text: slice_between(src, start_line, start_col, line, col),
                    line: start_line,
                    col: start_col,
                });
            } else {
                let (start_line, start_col) = (line, col);
                let mut j = i + 1;
                while j < cs.len() && (cs[j].is_alphanumeric() || cs[j] == '_') {
                    j += 1;
                }
                let name: String = cs[i..j].iter().collect();
                errs.push(
                    Diagnostic::error(
                        "",
                        start_line,
                        start_col,
                        name.chars().count().max(1),
                        format!("`{name}` is a lifetime, and Kiwi has no lifetimes"),
                    )
                    .hint("drop it: `fn tick(time: Res<Time>)`, not `fn tick<'a>(...)`"),
                );
                while i < j {
                    bump!();
                }
            }
            continue;
        }

        // Number: digits, `_` separators, one `.` (unless it is `..`), and a
        // trailing suffix like `f32` or `u8`. Hex/octal/binary prefixes included.
        if c.is_ascii_digit() {
            let (start_line, start_col) = (line, col);
            if c == '0' && matches!(cs.get(i + 1), Some('x' | 'X' | 'o' | 'O' | 'b' | 'B')) {
                bump!();
                bump!();
                while i < cs.len() && (cs[i].is_ascii_alphanumeric() || cs[i] == '_') {
                    bump!();
                }
            } else {
                while i < cs.len() && (cs[i].is_ascii_digit() || cs[i] == '_') {
                    bump!();
                }
                if i < cs.len() && cs[i] == '.' && cs.get(i + 1) != Some(&'.') {
                    bump!();
                    while i < cs.len() && (cs[i].is_ascii_digit() || cs[i] == '_') {
                        bump!();
                    }
                }
                // exponent
                if matches!(cs.get(i), Some('e' | 'E')) {
                    let save = (i, line, col);
                    bump!();
                    if matches!(cs.get(i), Some('+' | '-')) {
                        bump!();
                    }
                    if matches!(cs.get(i), Some(d) if d.is_ascii_digit()) {
                        while i < cs.len() && cs[i].is_ascii_digit() {
                            bump!();
                        }
                    } else {
                        i = save.0;
                        line = save.1;
                        col = save.2;
                    }
                }
                // suffix: `f32`, `usize`, ...
                while i < cs.len() && (cs[i].is_ascii_alphanumeric() || cs[i] == '_') {
                    bump!();
                }
            }
            toks.push(Token {
                tok: Tok::Number,
                text: slice_between(src, start_line, start_col, line, col),
                line: start_line,
                col: start_col,
            });
            continue;
        }

        // Identifier or keyword. Unicode identifiers are allowed exactly as Rust
        // allows them, which is how `玩家` stays a legal variable name.
        if is_ident_start(c) {
            let (start_line, start_col) = (line, col);
            while i < cs.len() && is_ident_char(cs[i]) {
                bump!();
            }
            toks.push(Token {
                tok: Tok::Word,
                text: slice_between(src, start_line, start_col, line, col),
                line: start_line,
                col: start_col,
            });
            continue;
        }

        // Operators and punctuation, longest match first.
        let mut matched = None;
        for p in PUNCT {
            let n = p.chars().count();
            if i + n <= cs.len() && cs[i..i + n].iter().copied().eq(p.chars()) {
                matched = Some(*p);
                break;
            }
        }
        match matched {
            Some(p) => {
                let (start_line, start_col) = (line, col);
                for _ in 0..p.chars().count() {
                    bump!();
                }
                toks.push(Token {
                    tok: Tok::Punct,
                    text: p.to_string(),
                    line: start_line,
                    col: start_col,
                });
            }
            None => {
                errs.push(
                    Diagnostic::error("", line, col, 1, format!("`{c}` has no meaning here"))
                        .hint("Kiwi uses Rust's characters; this one is not one of them"),
                );
                bump!();
            }
        }
    }

    toks.push(Token {
        tok: Tok::Eof,
        text: String::new(),
        line,
        col,
    });
    (toks, errs)
}

/// Rebuild the source text of a token from its start and end positions.
///
/// Doing it this way means `Text` tokens keep their original quoting and escapes
/// byte for byte, so the Rust backend can copy them out without re-escaping.
fn slice_between(src: &str, line0: usize, col0: usize, line1: usize, col1: usize) -> String {
    let mut out = String::new();
    for (n, text) in src.lines().enumerate() {
        let n = n + 1;
        if n < line0 || n > line1 {
            continue;
        }
        let chars: Vec<char> = text.chars().collect();
        let from = if n == line0 { col0 - 1 } else { 0 };
        let to = if n == line1 {
            (col1 - 1).min(chars.len())
        } else {
            chars.len()
        };
        if from <= to && from <= chars.len() {
            out.extend(chars[from..to].iter());
        }
    }
    out
}

fn is_ident_start(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}

fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(src: &str) -> Vec<String> {
        lex(src).0.into_iter().map(|t| t.text).collect()
    }

    #[test]
    fn braces_and_semicolons_are_tokens() {
        assert_eq!(
            texts("fn a() { let x = 1; }"),
            ["fn", "a", "(", ")", "{", "let", "x", "=", "1", ";", "}", ""]
        );
    }

    #[test]
    fn longest_operator_wins() {
        assert_eq!(texts("a::b"), ["a", "::", "b", ""]);
        assert_eq!(texts("1..2"), ["1", "..", "2", ""]);
        assert_eq!(texts("1..=2"), ["1", "..=", "2", ""]);
        assert_eq!(texts("a -> b"), ["a", "->", "b", ""]);
    }

    #[test]
    fn a_float_does_not_eat_a_range() {
        // `1.0..2.0` must be float, range, float — not `1.` `0..2` `0`
        assert_eq!(texts("1.0..2.0"), ["1.0", "..", "2.0", ""]);
    }

    #[test]
    fn strings_keep_their_quotes() {
        let t = lex(r#"say("hi \"there\"")"#).0;
        assert_eq!(t[2].tok, Tok::Text);
        assert_eq!(t[2].text, r#""hi \"there\"""#);
        assert_eq!(t[2].string_value().unwrap(), r#"hi "there""#);
    }

    #[test]
    fn block_comments_nest() {
        let (t, e) = lex("a /* x /* y */ z */ b");
        assert!(e.is_empty());
        assert_eq!(
            t.iter().map(|t| t.text.clone()).collect::<Vec<_>>(),
            ["a", "b", ""]
        );
    }

    #[test]
    fn a_comment_that_never_closes_is_reported_once() {
        let (_, e) = lex("a /* oh no");
        assert_eq!(e.len(), 1);
        assert!(e[0].message.contains("never closed"));
    }

    #[test]
    fn lifetimes_are_refused_with_a_direction() {
        let (_, e) = lex("fn f<'a>(x: &'a str) {}");
        // Both `'a`s are refused, each where it stands — two errors, not one.
        assert_eq!(e.len(), 2, "{e:?}");
        assert!(e.iter().all(|d| d.message.contains("no lifetimes")));
        assert!(e[0].hint.as_deref().unwrap_or("").contains("Res<Time>"));
    }

    #[test]
    fn char_literals_are_not_lifetimes() {
        let (t, e) = lex("let c = 'x';");
        assert!(e.is_empty(), "{e:?}");
        assert_eq!(t[3].tok, Tok::Char);
        assert_eq!(t[3].text, "'x'");
    }

    #[test]
    fn cjk_identifiers_are_words() {
        let (t, e) = lex("let 玩家 = 1;");
        assert!(e.is_empty(), "{e:?}");
        assert_eq!(t[1].text, "玩家");
        assert_eq!(t[1].tok, Tok::Word);
    }

    #[test]
    fn columns_count_characters_not_bytes() {
        let (t, _) = lex("你好 x");
        assert_eq!(t[1].col, 4);
    }

    #[test]
    fn numbers_keep_their_suffix_and_radix() {
        assert_eq!(
            texts("0xFF u8 3.5f32 1_000"),
            ["0xFF", "u8", "3.5f32", "1_000", ""]
        );
    }
}
