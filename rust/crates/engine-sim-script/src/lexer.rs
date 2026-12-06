//! Lexical analysis for `.mr` scripts.
//!
//! This is a faithful re-implementation of `piranha/flex-bison/scanner.l`. The
//! rules, their order and flex's longest-match semantics all matter: the
//! original scanner resolves `importx` to a label (not the `import` keyword)
//! and `1.5` to a float (not `1` followed by `.` `5`), and a hand written lexer
//! only reproduces that if it mimics maximal munch.

/// Token kinds. Byte-sized punctuation tokens keep the same spelling the
/// grammar uses ('(' , ')' , ...) so parser code reads the same as
/// `specification.y`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Import,
    As,
    Input,
    Output,
    Modify,
    Toggle,
    Alias,
    Inline,
    Auto,
    Node,
    Public,
    Private,
    Operator,
    Module,
    Decorator,
    Bool,
    Label,
    Int,
    Float,
    Str,
    LParen,
    RParen,
    LBracket,
    RBracket,
    LBrace,
    RBrace,
    Colon,
    Semi,
    Comma,
    Caret,
    Dot,
    Star,
    Slash,
    Plus,
    Minus,
    Eq,
    BuiltinPointer,
    NamespacePointer,
    /// `.` catch-all: the byte has no rule in `scanner.l`.
    Unrecognized,
    /// Numeric literal outside the supported finite normal range (port diagnostic).
    FloatOutOfRange,
    End,
}

/// Literal payload of a token, mirroring the `variant` semantic values used by
/// the bison parser.
#[derive(Clone, Debug, PartialEq)]
pub enum Literal {
    None,
    Int(i32),
    Float(f64),
    Bool(bool),
    Str(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Token {
    pub kind: Kind,
    /// Raw source text of the token (as `yytext` would hold it).
    pub text: String,
    pub literal: Literal,
    /// 1-based line of the first character.
    pub line: u32,
    /// 1-based column of the first character, tabs counted as four columns.
    pub col: u32,
}

impl Token {
    pub fn is(&self, kind: Kind) -> bool {
        self.kind == kind
    }
}

const KEYWORDS: &[(&str, Kind)] = &[
    ("import", Kind::Import),
    ("as", Kind::As),
    ("input", Kind::Input),
    ("output", Kind::Output),
    ("modify", Kind::Modify),
    ("toggle", Kind::Toggle),
    ("alias", Kind::Alias),
    ("inline", Kind::Inline),
    ("auto", Kind::Auto),
    ("node", Kind::Node),
    ("public", Kind::Public),
    ("private", Kind::Private),
    ("operator", Kind::Operator),
    ("module", Kind::Module),
    ("true", Kind::Bool),
    ("false", Kind::Bool),
];

fn is_label_start(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_'
}

fn is_label_char(c: u8) -> bool {
    is_label_start(c) || c.is_ascii_digit()
}

/// Byte-oriented scanner over one source file.
pub struct Scanner<'a> {
    src: &'a [u8],
    pos: usize,
    line: u32,
    col: u32,
}

impl<'a> Scanner<'a> {
    pub fn new(src: &'a str) -> Self {
        Scanner {
            src: src.as_bytes(),
            pos: 0,
            line: 1,
            col: 1,
        }
    }

    fn peek(&self) -> Option<u8> {
        self.src.get(self.pos).copied()
    }

    fn peek_at(&self, n: usize) -> Option<u8> {
        self.src.get(self.pos + n).copied()
    }

    /// Mirrors `Scanner::countChar`.
    ///
    /// A `\r` is deliberately not counted: it is always part of a line break,
    /// and the break itself is counted -- by the `\n` of a CRLF pair, or by the
    /// carriage return alone when a file uses classic-Mac endings.
    fn advance_cols(&mut self, c: u8) {
        if c == b'\n' {
            self.line += 1;
            self.col = 1;
        } else if c == b'\t' {
            self.col += 4;
        } else if c != b'\r' {
            self.col += 1;
        }
    }

    fn bump(&mut self) -> u8 {
        let c = self.src[self.pos];
        self.pos += 1;
        self.advance_cols(c);
        c
    }

    /// Skips a `/* ... */` comment, mirroring `Scanner::comment` (an
    /// unterminated comment is a lexer error there; here it just runs to EOF
    /// and the resulting `End` token fails to parse).
    fn skip_block_comment(&mut self) {
        let mut prev = 0u8;
        while let Some(c) = self.peek() {
            self.bump();
            if c == b'/' && prev == b'*' {
                return;
            }
            prev = c;
        }
    }

    fn token(&mut self, kind: Kind, line: u32, col: u32, start: usize) -> Token {
        Token {
            kind,
            text: String::from_utf8_lossy(&self.src[start..self.pos]).into_owned(),
            literal: Literal::None,
            line,
            col,
        }
    }

    /// Reads the next token. Returns `Kind::End` at end of input, like
    /// `yyterminate()` does.
    pub fn next_token(&mut self) -> Token {
        loop {
            let Some(c) = self.peek() else {
                return Token {
                    kind: Kind::End,
                    text: String::new(),
                    literal: Literal::None,
                    line: self.line,
                    col: self.col,
                };
            };

            let start = self.pos;
            let line = self.line;
            let col = self.col;

            // [ \t\v\n\f] { }
            if matches!(c, b' ' | b'\t' | 0x0b | b'\n' | 0x0c) {
                self.bump();
                continue;
            }

            // `\r`, which the original does not accept and this port does.
            //
            // piranha's flex rule is `[ \t\v\n\f]` -- no carriage return -- so a
            // script saved by a Windows editor is a scanner error on its first
            // line in the original. That is a property of how the file was
            // written, not of the language, and Windows is a platform this port
            // has to run on, so both are accepted here: `\r\n` is one line
            // break, and a lone `\r` (classic Mac) is one too.
            //
            // This is the one place the port deliberately reads a file the
            // original rejects. Nothing that the original accepts changes
            // meaning, so no gate moves; see docs/next-steps.md §1.7.
            if c == b'\r' {
                self.bump();
                if self.peek() == Some(b'\n') {
                    self.bump();
                } else {
                    self.line += 1;
                    self.col = 1;
                }
                continue;
            }

            // "//"[^\n]* { }
            if c == b'/' && self.peek_at(1) == Some(b'/') {
                while let Some(c) = self.peek() {
                    if c == b'\n' {
                        break;
                    }
                    self.bump();
                }
                continue;
            }

            // "/*" { comment(); }
            if c == b'/' && self.peek_at(1) == Some(b'*') {
                self.bump();
                self.bump();
                self.skip_block_comment();
                continue;
            }

            // {L}({L}|{D})* -- also covers every keyword, because flex picks the
            // longest match and the keyword rules are all prefixes of it.
            if is_label_start(c) {
                while let Some(c) = self.peek() {
                    if is_label_char(c) {
                        self.bump();
                    } else {
                        break;
                    }
                }
                let text = String::from_utf8_lossy(&self.src[start..self.pos]).into_owned();

                if let Some(&(_, kind)) = KEYWORDS.iter().find(|(kw, _)| *kw == text) {
                    let literal = match kind {
                        Kind::Bool => Literal::Bool(text == "true"),
                        _ => Literal::None,
                    };
                    return Token {
                        kind,
                        text,
                        literal,
                        line,
                        col,
                    };
                }

                return Token {
                    kind: Kind::Label,
                    text,
                    literal: Literal::None,
                    line,
                    col,
                };
            }

            if c.is_ascii_digit() {
                // 0[xX]{H}+ -- flex's longest match means the hex rule wins
                // whenever at least one hex digit follows the prefix.
                if c == b'0'
                    && matches!(self.peek_at(1), Some(b'x') | Some(b'X'))
                    && self.peek_at(2).is_some_and(|c| c.is_ascii_hexdigit())
                {
                    self.bump();
                    self.bump();
                    while let Some(c) = self.peek() {
                        if c.is_ascii_hexdigit() {
                            self.bump();
                        } else {
                            break;
                        }
                    }
                    let text = String::from_utf8_lossy(&self.src[start..self.pos]).into_owned();
                    // `stoul(text, nullptr, 16)` parses in `unsigned long`,
                    // stores through `unsigned int` (the low 32 bits) and casts
                    // to `int` -- so the port has to parse at 64 bits and
                    // truncate, not fail at 32. Past u64::MAX the original's
                    // stoul throws `std::out_of_range`; nothing in piranha
                    // catches it (only `std::bad_alloc`, around scanner/parser
                    // construction), so the process dies via std::terminate.
                    // The port stays non-fatal and yields 0 -- deliberate,
                    // pinned in `int_literals_beyond_u64_yield_zero`.
                    let value = u64::from_str_radix(&text[2..], 16)
                        .map(|v| v as u32 as i32)
                        .unwrap_or(0);
                    return Token {
                        kind: Kind::Int,
                        text,
                        literal: Literal::Int(value),
                        line,
                        col,
                    };
                }

                let mut end = self.pos;
                while end < self.src.len() && self.src[end].is_ascii_digit() {
                    end += 1;
                }

                // {D}+"."{D}+ wins over {D}+ by longest match.
                if end + 1 < self.src.len()
                    && self.src[end] == b'.'
                    && self.src[end + 1].is_ascii_digit()
                {
                    let mut frac = end + 1;
                    while frac < self.src.len() && self.src[frac].is_ascii_digit() {
                        frac += 1;
                    }
                    while self.pos < frac {
                        self.bump();
                    }
                    let text = String::from_utf8_lossy(&self.src[start..self.pos]).into_owned();
                    // scanner.l calls std::stod: the reference probe throws
                    // out_of_range for overflow, subnormals and underflow to
                    // zero. Report a script error instead of aborting. A zero
                    // result is valid only if the source significand is zero.
                    let value = text.parse::<f64>().ok().filter(|value| {
                        value.is_normal()
                            || (*value == 0.0 && !text.bytes().any(|b| matches!(b, b'1'..=b'9')))
                    });
                    return Token {
                        kind: if value.is_some() {
                            Kind::Float
                        } else {
                            Kind::FloatOutOfRange
                        },
                        text,
                        literal: value.map(Literal::Float).unwrap_or(Literal::None),
                        line,
                        col,
                    };
                }

                while self.pos < end {
                    self.bump();
                }
                let text = String::from_utf8_lossy(&self.src[start..self.pos]).into_owned();
                // stoul(text, nullptr, 10): 64-bit parse, low-32 store, int
                // cast -- and the same deliberate 0 past u64::MAX as the hex
                // rule above.
                let value = text.parse::<u64>().map(|v| v as u32 as i32).unwrap_or(0);
                return Token {
                    kind: Kind::Int,
                    text,
                    literal: Literal::Int(value),
                    line,
                    col,
                };
            }

            // \"(\\.|[^\\\"\n])*\"
            if c == b'"' {
                self.bump();
                loop {
                    match self.peek() {
                        Some(b'"') => {
                            self.bump();
                            let text =
                                String::from_utf8_lossy(&self.src[start..self.pos]).into_owned();
                            // The scanner keeps the body verbatim: no escape
                            // processing at all.
                            let body = text[1..text.len() - 1].to_string();
                            return Token {
                                kind: Kind::Str,
                                text,
                                literal: Literal::Str(body),
                                line,
                                col,
                            };
                        }
                        Some(b'\\') => {
                            match self.peek_at(1) {
                                // `\\.` in flex: the escaped character may not
                                // be a newline.
                                Some(b'\n') | None => break,
                                Some(_) => {
                                    self.bump();
                                    self.bump();
                                }
                            }
                        }
                        Some(b'\n') | None => break,
                        Some(_) => {
                            self.bump();
                        }
                    }
                }

                // No closing quote: the `"` itself falls through to the
                // catch-all rule, which reports a single unrecognized byte.
                self.pos = start;
                self.line = line;
                self.col = col;
                self.bump();
                return self.token(Kind::Unrecognized, line, col, start);
            }

            // Two byte operators first: flex prefers the longest match, so
            // `=>` must not be lexed as `=` followed by `>`.
            if c == b'=' && self.peek_at(1) == Some(b'>') {
                self.bump();
                self.bump();
                return self.token(Kind::BuiltinPointer, line, col, start);
            }

            if c == b':' && self.peek_at(1) == Some(b':') {
                self.bump();
                self.bump();
                return self.token(Kind::NamespacePointer, line, col, start);
            }

            let (kind, len): (Kind, usize) = match c {
                b'(' => (Kind::LParen, 1),
                b')' => (Kind::RParen, 1),
                b'[' => (Kind::LBracket, 1),
                b']' => (Kind::RBracket, 1),
                b'{' => (Kind::LBrace, 1),
                b'}' => (Kind::RBrace, 1),
                b':' => (Kind::Colon, 1),
                b';' => (Kind::Semi, 1),
                b',' => (Kind::Comma, 1),
                b'^' => (Kind::Caret, 1),
                b'.' => (Kind::Dot, 1),
                b'*' => (Kind::Star, 1),
                b'/' => (Kind::Slash, 1),
                b'+' => (Kind::Plus, 1),
                b'-' => (Kind::Minus, 1),
                b'=' => (Kind::Eq, 1),
                b'@' => (Kind::Decorator, 1),
                // `.` catch-all rule: no rule in scanner.l matches this byte.
                _ => (Kind::Unrecognized, 1),
            };

            for _ in 0..len {
                self.bump();
            }

            return self.token(kind, line, col, start);
        }
    }
}

/// Tokenizes a whole source file.
pub fn tokenize(src: &str) -> Vec<Token> {
    let mut scanner = Scanner::new(src);
    let mut tokens = Vec::new();
    loop {
        let token = scanner.next_token();
        let end = token.kind == Kind::End;
        tokens.push(token);
        if end {
            return tokens;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `(kind, text, line, column)` for every token but `End`.
    fn shape(src: &str) -> Vec<(String, String, u32, u32)> {
        tokenize(src)
            .into_iter()
            .filter(|token| token.kind != Kind::End)
            .map(|token| {
                (
                    format!("{:?}", token.kind),
                    token.text,
                    token.line,
                    token.col,
                )
            })
            .collect()
    }

    /// The reason this exists: a Windows checkout, or a script written in a
    /// Windows editor, has `\r\n`. The original rejects it on the first line;
    /// the port treats it as a line break, and the tokens must not otherwise
    /// change -- including their positions, which the error gates compare.
    #[test]
    fn crlf_line_endings_lex_identically_to_lf() {
        let lf = "print 1\nb = 2\n// comment\nc = 3\n";
        let crlf = "print 1\r\nb = 2\r\n// comment\r\nc = 3\r\n";

        assert_eq!(shape(lf), shape(crlf));
        assert!(shape(crlf)
            .iter()
            .any(|(_, text, line, _)| text == "c" && *line == 4));
    }

    /// Classic-Mac endings: a lone `\r` is the line break, and it counts as one.
    #[test]
    fn a_lone_carriage_return_is_a_line_break() {
        let tokens = shape("a\rb\r\nc");
        let positions: Vec<(String, u32, u32)> = tokens
            .into_iter()
            .map(|(_, text, line, col)| (text, line, col))
            .collect();

        assert_eq!(
            positions,
            vec![
                ("a".to_string(), 1, 1),
                ("b".to_string(), 2, 1),
                ("c".to_string(), 3, 1),
            ]
        );
    }

    /// The scanner.l int rules run `stoul(yytext, nullptr, base)`, store the
    /// result through `unsigned int` and cast to `int`: a value in
    /// (2^32, 2^64] keeps its low 32 bits in two's complement instead of
    /// becoming 0. Probed against the rule body compiled standalone.
    #[test]
    fn int_literals_truncate_like_stoul_through_unsigned_int() {
        let cases = [
            ("4294967295", -1),
            ("4294967296", 0),
            ("4294967297", 1),
            ("5000000000", 705032704),
            ("0004294967297", 1),
            ("18446744073709551615", -1),
            ("0xFFFFFFFF", -1),
            ("0x100000000", 0),
            ("0x100000001", 1),
            ("0x1FFFFFFFF", -1),
            ("0xFFFFFFFFF", -1),
            ("0xFFFFFFFFFFFFFFFF", -1),
        ];
        for (text, expected) in cases {
            let tokens = tokenize(text);
            assert_eq!(tokens[0].literal, Literal::Int(expected), "literal {text}");
        }
    }

    /// Deliberate divergence, probed: past u64::MAX the original's `stoul`
    /// throws `std::out_of_range`, no catch site exists in piranha, and the
    /// process dies (`std::terminate` -> SIGABRT, exit 134). The port yields
    /// 0 and keeps running.
    #[test]
    fn int_literals_beyond_u64_yield_zero() {
        for text in [
            "18446744073709551616",
            "99999999999999999999999999",
            "0x10000000000000000",
        ] {
            let tokens = tokenize(text);
            assert_eq!(tokens[0].literal, Literal::Int(0), "literal {text}");
        }
    }
}
