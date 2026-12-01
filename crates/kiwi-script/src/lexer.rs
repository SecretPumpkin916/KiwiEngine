//! Lexer: one line of source into tokens that remember where they came from.
//!
//! Kiwi is line-oriented, so this lexes a single line at a time and reports
//! columns relative to that line. That is enough for squiggles, and it keeps the
//! parser small enough to read in one sitting.

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    /// A word: `player`, `场景`, `Player.speed` is three tokens.
    Word,
    Number,
    /// `"quoted"` or `「bracketed」`, stored without the quotes.
    Text,
    /// `#RRGGBB`
    Colour,
    Arrow,
    LParen,
    RParen,
    Comma,
    Dot,
    Equals,
    Plus,
    /// `×` or the letter `x` used between two sizes.
    Times,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub kind: Kind,
    pub text: String,
    /// 1-based column in characters.
    pub col: usize,
}

impl Token {
    pub fn is_word(&self, canonical: &str) -> bool {
        self.kind == Kind::Word && crate::vocab::canon(&self.text) == canonical
    }

    pub fn is(&self, kind: Kind) -> bool {
        self.kind == kind
    }
}

/// Lex one line. Comments (`//`) are dropped, but the `#` of a colour is not.
pub fn lex(line: &str) -> Vec<Token> {
    let chars: Vec<char> = line.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;

    while i < chars.len() {
        let c = chars[i];

        if c.is_whitespace() {
            i += 1;
            continue;
        }

        // comment: everything to the end of the line
        if c == '/' && chars.get(i + 1) == Some(&'/') {
            break;
        }

        let col = i + 1;

        // arrow, ASCII or glyph
        if c == '-' && chars.get(i + 1) == Some(&'>') {
            out.push(Token {
                kind: Kind::Arrow,
                text: "->".into(),
                col,
            });
            i += 2;
            continue;
        }
        if c == '→' {
            out.push(Token {
                kind: Kind::Arrow,
                text: "->".into(),
                col,
            });
            i += 1;
            continue;
        }

        // Arrow glyphs used as key names. `←` cannot be confused with the
        // separator because the separator is always the *last* arrow on a line.
        if let Some(name) = match c {
            '←' => Some("left"),
            '↑' => Some("up"),
            '↓' => Some("down"),
            _ => None,
        } {
            out.push(Token {
                kind: Kind::Word,
                text: name.into(),
                col,
            });
            i += 1;
            continue;
        }

        // colour: # followed by hex digits
        if c == '#' {
            let mut j = i + 1;
            while j < chars.len() && chars[j].is_ascii_hexdigit() {
                j += 1;
            }
            let text: String = chars[i + 1..j].iter().collect();
            out.push(Token {
                kind: Kind::Colour,
                text: format!("#{text}"),
                col,
            });
            i = j;
            continue;
        }

        // text literal
        if c == '"' || c == '「' {
            let close = if c == '"' { '"' } else { '」' };
            let mut j = i + 1;
            while j < chars.len() && chars[j] != close {
                j += 1;
            }
            let text: String = chars[i + 1..j].iter().collect();
            out.push(Token {
                kind: Kind::Text,
                text,
                col,
            });
            i = (j + 1).min(chars.len());
            continue;
        }

        if c.is_ascii_digit()
            || (c == '-'
                && chars
                    .get(i + 1)
                    .is_some_and(|n| n.is_ascii_digit() || *n == '.'))
        {
            let mut j = i + 1;
            while j < chars.len() && (chars[j].is_ascii_digit() || chars[j] == '.') {
                j += 1;
            }
            let text: String = chars[i..j].iter().collect();
            out.push(Token {
                kind: Kind::Number,
                text,
                col,
            });
            i = j;
            continue;
        }

        let punctuation = match c {
            '(' | '（' => Some(Kind::LParen),
            ')' | '）' => Some(Kind::RParen),
            ',' | '，' => Some(Kind::Comma),
            '.' => Some(Kind::Dot),
            '=' => Some(Kind::Equals),
            '+' => Some(Kind::Plus),
            '×' => Some(Kind::Times),
            _ => None,
        };
        if let Some(kind) = punctuation {
            out.push(Token {
                kind,
                text: c.to_string(),
                col,
            });
            i += 1;
            continue;
        }

        // A word. Letters, digits after the first char, underscore, and a
        // hyphen when it joins two letters (so `en-suelo` stays one word).
        if is_word_start(c) {
            let mut j = i + 1;
            while j < chars.len() {
                let d = chars[j];
                let joinable = is_word_char(d)
                    || (d == '-' && chars.get(j + 1).is_some_and(|n| n.is_alphabetic()));
                if !joinable {
                    break;
                }
                j += 1;
            }
            let text: String = chars[i..j].iter().collect();
            out.push(Token {
                kind: Kind::Word,
                text,
                col,
            });
            i = j;
            continue;
        }

        out.push(Token {
            kind: Kind::Unknown,
            text: c.to_string(),
            col,
        });
        i += 1;
    }

    out
}

fn is_word_start(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// A token stream for one line, with helpers the parser keeps needing.
pub struct Line {
    pub tokens: Vec<Token>,
    pub number: usize,
    pub text: String,
}

impl Line {
    pub fn new(number: usize, text: &str) -> Self {
        Self {
            tokens: lex(text),
            number,
            text: text.to_string(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.tokens.is_empty()
    }

    pub fn at(&self, i: usize) -> Option<&Token> {
        self.tokens.get(i)
    }

    /// Column to point at when a line runs out early: just past the last token.
    pub fn end_col(&self) -> usize {
        self.tokens
            .last()
            .map(|t| t.col + t.text.chars().count())
            .unwrap_or(1)
    }

    /// The original source of tokens `from..`, so error text can quote it.
    pub fn source_from(&self, from: usize) -> String {
        match self.tokens.get(from) {
            Some(t) => self
                .text
                .chars()
                .skip(t.col - 1)
                .collect::<String>()
                .trim_end()
                .to_string(),
            None => String::new(),
        }
    }

    /// The whole line, trimmed, for "you wrote `...`" messages.
    pub fn trimmed(&self) -> &str {
        self.text.trim()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colour_is_not_a_comment() {
        let t = lex("background #F2F5FB // the page");
        assert_eq!(t.len(), 2);
        assert_eq!(t[1].kind, Kind::Colour);
        assert_eq!(t[1].text, "#F2F5FB");
    }

    #[test]
    fn arrows_and_font_arrows_are_the_same_token() {
        assert_eq!(lex("a -> b")[1].kind, Kind::Arrow);
        assert_eq!(lex("a → b")[1].kind, Kind::Arrow);
    }

    #[test]
    fn letters_of_cjk_are_words() {
        let t = lex("东西 玩家 放 (1, 2)");
        assert_eq!(t[0].kind, Kind::Word);
        assert_eq!(t[0].text, "东西");
    }

    #[test]
    fn negative_numbers_stay_together() {
        let t = lex("Player.speed = -220");
        assert_eq!(t[4].kind, Kind::Number);
        assert_eq!(t[4].text, "-220");
    }

    #[test]
    fn columns_are_one_based_characters() {
        let t = lex("  thing");
        assert_eq!(t[0].col, 3);
    }

    #[test]
    fn hyphenated_words_survive() {
        let t = lex("when en-suelo -> jump");
        assert_eq!(t[1].text, "en-suelo");
    }
}
