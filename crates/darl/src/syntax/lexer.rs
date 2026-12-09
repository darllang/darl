//! Tokenizer: numbers, typed literals, and keywords are recognized here, so
//! the parser only sees structure.

use std::fmt::{self, Display, Formatter};
use std::mem;

use crate::value::{
    Hole, Span, Template, TemplatePart, ValueKind, is_ident_char, is_ident_start, parse_keyword,
};

use super::error::{SyntaxError, SyntaxErrorKind};
use super::literal::classify_word;

// ========================================================================
// Constants
// ========================================================================

const SCHEMA_DIRECTIVE: &str = "#:schema";
const VERSION_DIRECTIVE: &str = "#:darl";
const MULTILINE_QUOTE: &str = "\"\"\"";
const HOLE_OPEN: &str = "${";
const MAX_UNICODE_ESCAPE_DIGITS: usize = 6;
const HEX_RADIX: u32 = 16;
/// A byte order mark, which some editors write first and which is skipped.
pub(crate) const BYTE_ORDER_MARK: char = '\u{FEFF}';

// ========================================================================
// Data Structures
// ========================================================================

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Token {
    pub(crate) kind: TokenKind,
    pub(crate) span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum TokenKind {
    Colon,
    Comma,
    Eof,
    Ident(String),
    LBrace,
    LBracket,
    /// A scalar fully typed at lexing: number, boolean, null, or typed literal.
    Literal(ValueKind),
    Newline,
    RBrace,
    RBracket,
    SchemaDirective(String),
    String(String),
    /// An operator or punctuation mark; produced only in schema mode.
    Symbol(Symbol),
    /// A string literal containing at least one `${...}` hole.
    Template(Template),
    /// `#:darl <version>`, with the version text as written.
    VersionDirective(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Symbol {
    /// `&&`
    AndAnd,
    Arrow,
    At,
    /// `!`
    Bang,
    Dot,
    EqualEqual,
    /// `=~`: a pattern match.
    EqualTilde,
    Equals,
    Greater,
    GreaterEqual,
    LParen,
    Less,
    LessEqual,
    Minus,
    NotEqual,
    /// `||`
    OrOr,
    Percent,
    Pipe,
    Plus,
    Question,
    RParen,
    Slash,
    Star,
}

struct Lexer<'a> {
    /// Where each plain comment is written, `#` included.
    comments: Vec<Span>,
    pos: usize,
    src: &'a str,
}

/// Text and holes read from a string literal so far.
#[derive(Debug, Default)]
struct StringContent {
    parts: Vec<TemplatePart>,
    text: String,
}

// ========================================================================
// Entry Point
// ========================================================================

/// Splits `src` into tokens; the last token is always `Eof`.
pub(crate) fn tokenize(src: &str) -> Result<Vec<Token>, SyntaxError> {
    let mut lexer = Lexer::after_byte_order_mark(src);
    let mut tokens = Vec::new();
    loop {
        let token = lexer.lex_token()?;
        let is_eof = token.kind == TokenKind::Eof;
        tokens.push(token);
        if is_eof {
            return Ok(tokens);
        }
    }
}

/// Where each plain comment in `src` is written; directives are not comments.
pub(crate) fn comment_spans(src: &str) -> Result<Vec<Span>, SyntaxError> {
    let mut lexer = Lexer::after_byte_order_mark(src);
    while lexer.lex_token()?.kind != TokenKind::Eof {}
    Ok(lexer.comments)
}

// ========================================================================
// Lexer
// ========================================================================

impl<'a> Lexer<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            comments: Vec::new(),
            pos: 0,
            src,
        }
    }

    /// A lexer for a whole source, past a byte order mark if it starts with one.
    fn after_byte_order_mark(src: &'a str) -> Self {
        let mut lexer = Self::new(src);
        if src.starts_with(BYTE_ORDER_MARK) {
            lexer.pos = BYTE_ORDER_MARK.len_utf8();
        }
        lexer
    }

    // --------------------------------------------------------------
    // Dispatch
    // --------------------------------------------------------------

    fn lex_token(&mut self) -> Result<Token, SyntaxError> {
        self.skip_trivia();
        let start = self.pos;
        let Some(c) = self.peek() else {
            return Ok(Token::new(TokenKind::Eof, Span::new(start, start)));
        };
        let kind = match c {
            '\n' => self.bump_with(TokenKind::Newline),
            ',' => self.bump_with(TokenKind::Comma),
            '{' => self.bump_with(TokenKind::LBrace),
            '}' => self.bump_with(TokenKind::RBrace),
            '[' => self.bump_with(TokenKind::LBracket),
            ']' => self.bump_with(TokenKind::RBracket),
            ':' => self.bump_with(TokenKind::Colon),
            '"' if self.src[self.pos..].starts_with(MULTILINE_QUOTE) => self.lex_multiline_string(),
            '"' => self.lex_string(),
            'r' if self.is_at_raw_string() => self.lex_raw_string(),
            '$' if self.peek_second() == Some('{') => self
                .lex_hole()
                .map(|hole| TokenKind::Literal(ValueKind::Hole(hole))),
            '#' => self.lex_directive(),
            '+' | '-' if self.peek_second().is_some_and(|c| c.is_ascii_digit()) => {
                self.lex_literal_word()
            }
            c if c.is_ascii_digit() => self.lex_literal_word(),
            c if is_ident_start(c) => Ok(self.lex_ident()),
            c => self.lex_symbol(c),
        };
        let span = Span::new(start, self.pos.max(start + c.len_utf8()));
        kind.map(|kind| Token::new(kind, span))
            .map_err(|kind| SyntaxError::new(kind, span))
    }

    /// Skips blanks and plain comments; `#:schema` and `#:darl`
    /// directives are tokens.
    fn skip_trivia(&mut self) {
        while let Some(c) = self.peek() {
            match c {
                c if is_inline_blank(c) => self.bump(),
                '#' if !self.is_at_directive() => {
                    let start = self.pos;
                    self.skip_line();
                    self.comments.push(Span::new(start, self.pos));
                }
                _ => return,
            }
        }
    }

    // --------------------------------------------------------------
    // Token kinds
    // --------------------------------------------------------------

    /// Reads the longest operator at the cursor. Data files use them only in
    /// types, and their parser rejects the rest.
    fn lex_symbol(&mut self, c: char) -> Result<TokenKind, SyntaxErrorKind> {
        let rest = &self.src[self.pos..];
        let symbol = Symbol::ALL
            .into_iter()
            .filter(|symbol| rest.starts_with(symbol.text()))
            .max_by_key(|symbol| symbol.text().len());
        match symbol {
            Some(symbol) => {
                self.pos += symbol.text().len();
                Ok(TokenKind::Symbol(symbol))
            }
            None => Err(SyntaxErrorKind::UnexpectedChar(c)),
        }
    }

    fn lex_directive(&mut self) -> Result<TokenKind, SyntaxErrorKind> {
        let is_version = self.src[self.pos..].starts_with(VERSION_DIRECTIVE);
        self.pos += if is_version {
            VERSION_DIRECTIVE.len()
        } else {
            SCHEMA_DIRECTIVE.len()
        };
        let start = self.pos;
        self.skip_line();
        let argument = self.src[start..self.pos].trim().to_owned();
        if is_version {
            return Ok(TokenKind::VersionDirective(argument));
        }
        if argument.is_empty() {
            return Err(SyntaxErrorKind::EmptySchemaDirective);
        }
        Ok(TokenKind::SchemaDirective(argument))
    }

    fn lex_literal_word(&mut self) -> Result<TokenKind, SyntaxErrorKind> {
        let word = self.scan_while(is_literal_char);
        classify_word(word).map(TokenKind::Literal)
    }

    fn lex_ident(&mut self) -> TokenKind {
        let ident = self.scan_while(is_ident_char);
        parse_keyword(ident).map_or_else(|| TokenKind::Ident(ident.to_owned()), TokenKind::Literal)
    }

    fn lex_string(&mut self) -> Result<TokenKind, SyntaxErrorKind> {
        self.bump();
        let mut content = StringContent::default();
        loop {
            match self.peek() {
                None | Some('\n') => return Err(SyntaxErrorKind::UnterminatedString),
                Some('"') => {
                    self.bump();
                    return Ok(content.finish());
                }
                Some(_) => self.lex_string_char(&mut content)?,
            }
        }
    }

    /// Reads one character, escape, or hole of a string body.
    fn lex_string_char(&mut self, content: &mut StringContent) -> Result<(), SyntaxErrorKind> {
        match self.peek() {
            Some('\\') => content.text.push(self.lex_escape()?),
            Some('$') if self.peek_second() == Some('{') => content.push_hole(self.lex_hole()?),
            Some(c) => {
                self.bump();
                content.text.push(c);
            }
            None => {}
        }
        Ok(())
    }

    /// Reads `${...}` up to its closing `}`; a quoted path segment inside may
    /// itself contain `}`.
    fn lex_hole(&mut self) -> Result<Hole, SyntaxErrorKind> {
        let start = self.pos;
        self.pos += HOLE_OPEN.len();
        let body_start = self.pos;
        let mut is_in_quotes = false;
        loop {
            match self.peek() {
                None | Some('\n') => return Err(SyntaxErrorKind::UnterminatedHole),
                Some('}') if !is_in_quotes => break,
                Some('"') => is_in_quotes = !is_in_quotes,
                Some('\\') if is_in_quotes => self.bump(),
                Some(_) => {}
            }
            self.bump();
        }
        let body = &self.src[body_start..self.pos];
        self.bump();
        body.trim()
            .parse()
            .map_err(|_| SyntaxErrorKind::InvalidHole(self.src[start..self.pos].to_owned()))
    }

    /// Reads `"""` followed by a newline, lines of text, and a closing `"""`
    /// on its own line. The closing delimiter's indentation is removed from
    /// every line, and escapes are decoded after that.
    fn lex_multiline_string(&mut self) -> Result<TokenKind, SyntaxErrorKind> {
        self.pos += MULTILINE_QUOTE.len();
        self.scan_while(is_inline_blank);
        if self.peek() != Some('\n') {
            return Err(SyntaxErrorKind::MultilineStringStart);
        }
        self.bump();
        let mut lines = Vec::new();
        while self.peek().is_some() {
            let raw = self.scan_while(|c| c != '\n');
            let line = raw.strip_suffix('\r').unwrap_or(raw);
            let closing_indent = line
                .strip_suffix(MULTILINE_QUOTE)
                .filter(|indent| indent.chars().all(is_inline_blank));
            if let Some(indent) = closing_indent {
                let text = dedent_lines(&lines, indent)?;
                return decode_string_body(&text);
            }
            self.bump();
            lines.push(line);
        }
        Err(SyntaxErrorKind::UnterminatedString)
    }

    /// Reads `r"..."` or `r#"..."#` (any number of `#`): no escapes, one line.
    fn lex_raw_string(&mut self) -> Result<TokenKind, SyntaxErrorKind> {
        self.bump();
        let hashes = self.scan_while(|c| c == '#').len();
        self.bump();
        let closing = format!("\"{}", "#".repeat(hashes));
        let rest = &self.src[self.pos..];
        let end = rest
            .find(&closing)
            .filter(|&end| !rest[..end].contains('\n'))
            .ok_or(SyntaxErrorKind::UnterminatedString)?;
        let text = rest[..end].to_owned();
        self.pos += end + closing.len();
        Ok(TokenKind::String(text))
    }

    /// Reads `\n`, `\t`, `\r`, `\"`, `\\`, `\$`, or `\u{XXXX}` (one to six hex digits).
    fn lex_escape(&mut self) -> Result<char, SyntaxErrorKind> {
        let start = self.pos;
        self.bump();
        let escaped = match self.peek() {
            Some('n') => Some('\n'),
            Some('t') => Some('\t'),
            Some('r') => Some('\r'),
            Some('"') => Some('"'),
            Some('\\') => Some('\\'),
            Some('$') => Some('$'),
            Some('u') => self.lex_unicode_escape(),
            _ => None,
        };
        if !matches!(self.peek(), None | Some('\n')) {
            self.bump();
        }
        escaped.ok_or_else(|| SyntaxErrorKind::InvalidEscape(self.src[start..self.pos].to_owned()))
    }

    /// Leaves the cursor on the closing `}` so the caller consumes it.
    fn lex_unicode_escape(&mut self) -> Option<char> {
        self.bump();
        if self.peek() != Some('{') {
            return None;
        }
        self.bump();
        let digits = self.scan_while(|c| c.is_ascii_hexdigit());
        let is_valid_len = (1..=MAX_UNICODE_ESCAPE_DIGITS).contains(&digits.len());
        let code = u32::from_str_radix(digits, HEX_RADIX)
            .ok()
            .filter(|_| is_valid_len);
        if self.peek() != Some('}') {
            return None;
        }
        code.and_then(char::from_u32)
    }

    // --------------------------------------------------------------
    // Cursor
    // --------------------------------------------------------------

    fn peek(&self) -> Option<char> {
        self.src[self.pos..].chars().next()
    }

    fn peek_second(&self) -> Option<char> {
        self.src[self.pos..].chars().nth(1)
    }

    fn bump(&mut self) {
        if let Some(c) = self.peek() {
            self.pos += c.len_utf8();
        }
    }

    fn bump_with(&mut self, kind: TokenKind) -> Result<TokenKind, SyntaxErrorKind> {
        self.bump();
        Ok(kind)
    }

    fn scan_while(&mut self, accepts: impl Fn(char) -> bool) -> &'a str {
        let start = self.pos;
        while self.peek().is_some_and(&accepts) {
            self.bump();
        }
        &self.src[start..self.pos]
    }

    fn skip_line(&mut self) {
        self.scan_while(|c| c != '\n');
    }

    /// `r` starts a raw string only when quotes or hashes follow it directly.
    fn is_at_raw_string(&self) -> bool {
        self.src[self.pos..]
            .strip_prefix('r')
            .is_some_and(|after| after.trim_start_matches('#').starts_with('"'))
    }

    /// `#:schema` and `#:darl` count only when followed by whitespace or
    /// the end of input.
    fn is_at_directive(&self) -> bool {
        let rest = &self.src[self.pos..];
        [SCHEMA_DIRECTIVE, VERSION_DIRECTIVE]
            .into_iter()
            .any(|directive| {
                rest.strip_prefix(directive)
                    .is_some_and(|after| after.chars().next().is_none_or(char::is_whitespace))
            })
    }
}

// ========================================================================
// StringContent
// ========================================================================

impl StringContent {
    fn push_hole(&mut self, hole: Hole) {
        self.parts
            .push(TemplatePart::Text(mem::take(&mut self.text)));
        self.parts.push(TemplatePart::Hole(hole));
    }

    /// A plain string when no hole was read, a template otherwise.
    fn finish(self) -> TokenKind {
        let Self { mut parts, text } = self;
        parts.push(TemplatePart::Text(text.clone()));
        Template::new(parts).map_or(TokenKind::String(text), TokenKind::Template)
    }
}

// ========================================================================
// Symbol
// ========================================================================

impl Symbol {
    const ALL: [Self; 23] = [
        Self::AndAnd,
        Self::Arrow,
        Self::At,
        Self::Bang,
        Self::Dot,
        Self::EqualEqual,
        Self::EqualTilde,
        Self::Equals,
        Self::Greater,
        Self::GreaterEqual,
        Self::LParen,
        Self::Less,
        Self::LessEqual,
        Self::Minus,
        Self::NotEqual,
        Self::OrOr,
        Self::Percent,
        Self::Pipe,
        Self::Plus,
        Self::Question,
        Self::RParen,
        Self::Slash,
        Self::Star,
    ];

    pub(crate) fn text(self) -> &'static str {
        match self {
            Self::AndAnd => "&&",
            Self::Arrow => "==>",
            Self::At => "@",
            Self::Bang => "!",
            Self::Dot => ".",
            Self::EqualEqual => "==",
            Self::EqualTilde => "=~",
            Self::Equals => "=",
            Self::Greater => ">",
            Self::GreaterEqual => ">=",
            Self::LParen => "(",
            Self::Less => "<",
            Self::LessEqual => "<=",
            Self::Minus => "-",
            Self::NotEqual => "!=",
            Self::OrOr => "||",
            Self::Percent => "%",
            Self::Pipe => "|",
            Self::Plus => "+",
            Self::Question => "?",
            Self::RParen => ")",
            Self::Slash => "/",
            Self::Star => "*",
        }
    }
}

// ========================================================================
// Token
// ========================================================================

impl Token {
    fn new(kind: TokenKind, span: Span) -> Self {
        Self { kind, span }
    }
}

// ========================================================================
// TokenKind
// ========================================================================

/// Describes a token the way a diagnostic names what it found.
impl Display for TokenKind {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Colon => f.write_str("`:`"),
            Self::Comma => f.write_str("`,`"),
            Self::Eof => f.write_str("end of input"),
            Self::Ident(name) => write!(f, "identifier `{name}`"),
            Self::LBrace => f.write_str("`{`"),
            Self::LBracket => f.write_str("`[`"),
            Self::Literal(_) => f.write_str("a literal"),
            Self::Newline => f.write_str("newline"),
            Self::RBrace => f.write_str("`}`"),
            Self::RBracket => f.write_str("`]`"),
            Self::SchemaDirective(_) => f.write_str("`#:schema` directive"),
            Self::VersionDirective(_) => f.write_str("`#:darl` directive"),
            Self::String(s) => write!(f, "string {s:?}"),
            Self::Symbol(symbol) => write!(f, "`{}`", symbol.text()),
            Self::Template(template) => write!(f, "string template \"{template}\""),
        }
    }
}

// ========================================================================
// String Helpers
// ========================================================================

/// Strips `indent` from each line; blank lines may be shorter than `indent`.
fn dedent_lines(lines: &[&str], indent: &str) -> Result<String, SyntaxErrorKind> {
    let dedented: Vec<&str> = lines
        .iter()
        .map(|line| match line.strip_prefix(indent) {
            Some(rest) => Ok(rest),
            None if line.chars().all(is_inline_blank) => Ok(""),
            None => Err(SyntaxErrorKind::MultilineStringIndent),
        })
        .collect::<Result<_, _>>()?;
    Ok(dedented.join("\n"))
}

/// Decodes escapes and holes in already-dedented multi-line string text.
fn decode_string_body(text: &str) -> Result<TokenKind, SyntaxErrorKind> {
    let mut lexer = Lexer::new(text);
    let mut content = StringContent::default();
    while lexer.peek().is_some() {
        lexer.lex_string_char(&mut content)?;
    }
    Ok(content.finish())
}

// ========================================================================
// Character Classes
// ========================================================================

fn is_inline_blank(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\r')
}

/// Literal words take in `:`, `/`, and `.` so that an unquoted address, date,
/// or version is reported whole, with a hint to quote it.
fn is_literal_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ':' | '+' | '-' | '/' | '%')
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn lex_kinds(src: &str) -> Vec<TokenKind> {
        tokenize(src)
            .unwrap()
            .into_iter()
            .map(|token| token.kind)
            .collect()
    }

    fn lex_error(src: &str) -> SyntaxErrorKind {
        tokenize(src).unwrap_err().kind
    }

    #[test]
    fn test_tokenize_reads_quantities_and_asks_to_quote_typed_text() {
        let kinds = lex_kinds("cpu: 500m, share: 25%");
        assert!(matches!(&kinds[2], TokenKind::Literal(ValueKind::Quantity(q)) if q.unit() == "m"));
        assert!(matches!(&kinds[6], TokenKind::Literal(ValueKind::Quantity(q)) if q.unit() == "%"));
        let expected = SyntaxErrorKind::InvalidLiteral("2026-11-28T12:30:00Z".to_owned());
        assert_eq!(lex_error("at: 2026-11-28T12:30:00Z"), expected);
    }

    #[test]
    fn test_tokenize_skips_a_byte_order_mark() {
        let kinds = lex_kinds("\u{FEFF}# note\nx: 1");
        assert_eq!(kinds[0], TokenKind::Newline);
        assert_eq!(kinds[1], TokenKind::Ident("x".to_owned()));
    }

    #[test]
    fn test_tokenize_reads_keywords_but_not_yaml_booleans() {
        let kinds = lex_kinds("true yes null");
        assert_eq!(kinds[0], TokenKind::Literal(ValueKind::Bool(true)));
        assert_eq!(kinds[1], TokenKind::Ident("yes".to_owned()));
        assert_eq!(kinds[2], TokenKind::Literal(ValueKind::Null));
    }

    #[test]
    fn test_tokenize_separates_schema_directive_from_comments() {
        let kinds = lex_kinds("#:schema ./a.schema.darl\n# plain\n#:schemata note\n");
        assert_eq!(
            kinds[0],
            TokenKind::SchemaDirective("./a.schema.darl".to_owned())
        );
        assert_eq!(
            kinds[1..],
            [
                TokenKind::Newline,
                TokenKind::Newline,
                TokenKind::Newline,
                TokenKind::Eof
            ]
        );
        assert_eq!(
            lex_error("#:schema   \n"),
            SyntaxErrorKind::EmptySchemaDirective
        );
    }

    #[test]
    fn test_tokenize_decodes_string_escapes() {
        let kinds = lex_kinds(r#""tab\there \"q\" \u{1F600}\\""#);
        assert_eq!(
            kinds[0],
            TokenKind::String("tab\there \"q\" \u{1F600}\\".to_owned())
        );
    }

    #[test]
    fn test_tokenize_rejects_bad_strings() {
        assert_eq!(
            lex_error(r#""\q""#),
            SyntaxErrorKind::InvalidEscape(r"\q".to_owned())
        );
        assert_eq!(
            lex_error(r#""\u{110000}""#),
            SyntaxErrorKind::InvalidEscape(r"\u{110000}".to_owned())
        );
        assert_eq!(
            lex_error("\"open\nline\""),
            SyntaxErrorKind::UnterminatedString
        );
        assert_eq!(lex_error("\"open"), SyntaxErrorKind::UnterminatedString);
    }

    #[test]
    fn test_tokenize_dedents_multiline_string_by_closing_indent() {
        let src = "\"\"\"  \n    line one\n      indented\n\n    tab\\tend\n    \"\"\"";
        let expected = "line one\n  indented\n\ntab\tend";
        assert_eq!(lex_kinds(src)[0], TokenKind::String(expected.to_owned()));
        let crlf = "\"\"\"\r\n  a\r\n  b\r\n  \"\"\"";
        assert_eq!(lex_kinds(crlf)[0], TokenKind::String("a\nb".to_owned()));
    }

    #[test]
    fn test_tokenize_rejects_malformed_multiline_strings() {
        let start = lex_error("\"\"\"text\n\"\"\"");
        let indent = lex_error("\"\"\"\n  a\n b\n  \"\"\"");
        let open = lex_error("\"\"\"\n  a\n");
        let inline_close = lex_error("\"\"\"\n  a \"\"\"");
        assert_eq!(start, SyntaxErrorKind::MultilineStringStart);
        assert_eq!(indent, SyntaxErrorKind::MultilineStringIndent);
        assert_eq!(open, SyntaxErrorKind::UnterminatedString);
        assert_eq!(inline_close, SyntaxErrorKind::UnterminatedString);
    }

    #[test]
    fn test_tokenize_reads_raw_strings_without_escapes() {
        let kinds = lex_kinds(r##"r"C:\new" r#"say "hi""# r rx"##);
        assert_eq!(kinds[0], TokenKind::String(r"C:\new".to_owned()));
        assert_eq!(kinds[1], TokenKind::String(r#"say "hi""#.to_owned()));
        assert_eq!(kinds[2], TokenKind::Ident("r".to_owned()));
        assert_eq!(kinds[3], TokenKind::Ident("rx".to_owned()));
        assert_eq!(
            lex_error("r\"open\nline\""),
            SyntaxErrorKind::UnterminatedString
        );
    }

    #[test]
    fn test_tokenize_reads_whole_value_holes() {
        let kinds = lex_kinds(r#"${PORT} ${ db.host } ${root.server.route."/a}".port}"#);
        assert_eq!(
            kinds[0],
            TokenKind::Literal(ValueKind::Hole(Hole::External("PORT".parse().unwrap())))
        );
        assert_eq!(
            kinds[1],
            TokenKind::Literal(ValueKind::Hole(Hole::External("db.host".parse().unwrap())))
        );
        let TokenKind::Literal(ValueKind::Hole(reference)) = &kinds[2] else {
            panic!("expected hole, got {:?}", kinds[2]);
        };
        assert_eq!(reference.to_string(), r#"${root.server.route."/a}".port}"#);
    }

    #[test]
    fn test_tokenize_reads_holes_inside_strings_as_templates() {
        let kinds = lex_kinds(r#""http://${HOST}:${PORT}/v1" "cost \${5}" r"${raw}""#);
        let TokenKind::Template(template) = &kinds[0] else {
            panic!("expected template, got {:?}", kinds[0]);
        };
        let host = TemplatePart::Hole(Hole::External("HOST".parse().unwrap()));
        let port = TemplatePart::Hole(Hole::External("PORT".parse().unwrap()));
        let text = |s: &str| TemplatePart::Text(s.to_owned());
        assert_eq!(
            template.parts(),
            [text("http://"), host, text(":"), port, text("/v1")]
        );
        assert_eq!(kinds[1], TokenKind::String("cost ${5}".to_owned()));
        assert_eq!(kinds[2], TokenKind::String("${raw}".to_owned()));
    }

    #[test]
    fn test_tokenize_reads_holes_in_multiline_strings() {
        let TokenKind::Template(template) = &lex_kinds("\"\"\"\n  url: ${URL}\n  \"\"\"")[0] else {
            panic!("expected template");
        };
        assert_eq!(template.to_string(), "url: ${URL}");
    }

    #[test]
    fn test_tokenize_rejects_malformed_holes() {
        assert_eq!(lex_error("${PORT"), SyntaxErrorKind::UnterminatedHole);
        assert_eq!(lex_error("${PORT\n}"), SyntaxErrorKind::UnterminatedHole);
        assert_eq!(
            lex_error("${}"),
            SyntaxErrorKind::InvalidHole("${}".to_owned())
        );
        assert_eq!(
            lex_error("${1x}"),
            SyntaxErrorKind::InvalidHole("${1x}".to_owned())
        );
        assert_eq!(
            lex_error("\"${a b}\""),
            SyntaxErrorKind::InvalidHole("${a b}".to_owned())
        );
        assert_eq!(lex_error("$x"), SyntaxErrorKind::UnexpectedChar('$'));
    }

    #[test]
    fn test_tokenize_reads_operators() {
        let kinds: Vec<TokenKind> = tokenize("a ==> b == c = d <= -1 - x != y && !z || w =~ v")
            .unwrap()
            .into_iter()
            .map(|token| token.kind)
            .collect();
        let symbols: Vec<Symbol> = kinds
            .iter()
            .filter_map(|kind| match kind {
                TokenKind::Symbol(symbol) => Some(*symbol),
                _ => None,
            })
            .collect();
        let expected = [
            Symbol::Arrow,
            Symbol::EqualEqual,
            Symbol::Equals,
            Symbol::LessEqual,
            Symbol::Minus,
            Symbol::NotEqual,
            Symbol::AndAnd,
            Symbol::Bang,
            Symbol::OrOr,
            Symbol::EqualTilde,
        ];
        assert_eq!(symbols, expected);
        assert!(kinds.contains(&TokenKind::Literal(ValueKind::Int((-1).into()))));
        assert_eq!(lex_error("a ^ b"), SyntaxErrorKind::UnexpectedChar('^'));
    }

    #[test]
    fn test_tokenize_spans_cover_literal_text() {
        let tokens = tokenize("port: 8080").unwrap();
        assert_eq!(tokens[2].span, Span::new(6, 10));
    }
}
