//! Recursive-descent parser from tokens to a document, plus the schema
//! grammar (`schema`) and its predicate language (`expr`), which share the
//! data grammar's values and cursor.

mod expr;
mod schema;

use std::mem;

use indexmap::IndexMap;

use crate::schema::TypeDecl;
use crate::value::limits::MAX_NESTING_DEPTH;
use crate::value::{Annotated, Object, Provenance, SourceId, Span, Value, ValueKind};

use super::builder::{Label, ObjectBuilder};
use super::document::TypedEntry;
use super::document::{DARL_RULE, Document, SchemaRef};
use super::error::{SyntaxError, SyntaxErrorKind, UnexpectedToken};
use super::lexer::{Symbol, Token, TokenKind, tokenize};
use super::version::{CURRENT_VERSION, LanguageVersion};

pub use schema::{parse_predicate, parse_schema, parse_schema_file, parse_type};

use self::schema::{TYPE_KEYWORD, WHERE_KEYWORD};

// ========================================================================
// Constants
// ========================================================================

/// How a directive line starts, and a comment line.
const DIRECTIVE_PREFIX: &str = "#:";
const COMMENT_PREFIX: &str = "#";
/// Directive names Darl knows: `#:darl` and `#:schema`.
const KNOWN_DIRECTIVES: [&str; 2] = ["darl", "schema"];
/// The sign a symbol may start with, as in `-inf`.
pub(crate) const MINUS: char = '-';

// ========================================================================
// Data Structures
// ========================================================================

/// Where a run of items appears; decides its terminator and whether blocks
/// are allowed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ItemContext {
    BlockBody,
    Document,
    InlineObject,
}

/// A block ends at its `}`, so it needs no separator before the next item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ItemShape {
    Block,
    Entry,
}

/// Data files and schemas share one notation; schemas add declarations,
/// types, and predicates, which data files use only in typed entries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Data,
    Schema,
}

struct Parser {
    depth: usize,
    /// Whether the cursor is inside a typed entry's value, which its type
    /// already describes.
    in_typed_value: bool,
    /// How many lists enclose the cursor; types cannot be written inside one.
    list_depth: usize,
    mode: Mode,
    /// Keys and labels from the document's top to the item being read.
    path: Vec<String>,
    pos: usize,
    source: SourceId,
    tokens: Vec<Token>,
    /// Typed entries and `type` declarations in a data file.
    typed: Vec<TypedEntry>,
    types: IndexMap<String, TypeDecl>,
}

// ========================================================================
// Entry Point
// ========================================================================

/// Parses the Darl text of `source`; every value's provenance points into it.
pub fn parse(source: SourceId, text: &str) -> Result<Document, SyntaxError> {
    let document = Parser::new(source, tokenize(text)?, Mode::Data).parse_document()?;
    Ok(Document {
        span: Span::new(0, text.len()),
        warnings: unknown_directives(text),
        ..document
    })
}

/// `#:name` lines before the first item that are not directives Darl
/// knows; reported so new directives never collide with old comments.
pub(crate) fn unknown_directives(text: &str) -> Vec<SyntaxError> {
    let mut warnings = Vec::new();
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let start = offset;
        offset += line.len();
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some(rest) = trimmed.strip_prefix(DIRECTIVE_PREFIX) else {
            if trimmed.starts_with(COMMENT_PREFIX) {
                continue;
            }
            break;
        };
        let name: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect();
        if !name.is_empty() && !KNOWN_DIRECTIVES.contains(&name.as_str()) {
            let span = Span::new(start, start + line.trim_end().len());
            warnings.push(SyntaxError::new(
                SyntaxErrorKind::UnknownDirective(name),
                span,
            ));
        }
    }
    warnings
}

// ========================================================================
// Parser
// ========================================================================

impl Parser {
    fn new(source: SourceId, tokens: Vec<Token>, mode: Mode) -> Self {
        Self {
            depth: 0,
            in_typed_value: false,
            list_depth: 0,
            mode,
            path: Vec::new(),
            pos: 0,
            source,
            tokens: continued_lines(tokens),
            typed: Vec::new(),
            types: IndexMap::new(),
        }
    }

    // --------------------------------------------------------------
    // Items
    // --------------------------------------------------------------

    fn parse_document(&mut self) -> Result<Document, SyntaxError> {
        self.skip_newlines();
        let version = self.parse_version_directive()?;
        self.skip_newlines();
        let schema = self.parse_schema_directive();
        self.skip_newlines();
        let root = if self.is_value_root() {
            self.parse_value_root()?
        } else {
            let object = self.parse_items(ItemContext::Document)?;
            // Items denote an object that spans the whole text.
            let span = Span::new(0, self.peek().span.end);
            Value::new(ValueKind::Object(object), self.provenance(span))
        };
        let mut document = Document::new(self.source, Span::default(), root, schema);
        document.version = version;
        document.inline.entries = mem::take(&mut self.typed);
        document.inline.types = mem::take(&mut self.types);
        Ok(document)
    }

    /// `#:darl major.minor`, which must name a version this parser reads.
    pub(super) fn parse_version_directive(
        &mut self,
    ) -> Result<Option<LanguageVersion>, SyntaxError> {
        let TokenKind::VersionDirective(text) = &self.peek().kind else {
            return Ok(None);
        };
        let span = self.peek().span;
        let version: LanguageVersion = text
            .parse()
            .map_err(|()| SyntaxError::new(SyntaxErrorKind::InvalidVersion(text.clone()), span))?;
        if !version.is_supported() {
            let kind = SyntaxErrorKind::UnsupportedVersion(
                version.to_string(),
                CURRENT_VERSION.to_string(),
            );
            return Err(SyntaxError::new(kind, span));
        }
        self.bump();
        Ok(Some(version))
    }

    fn parse_schema_directive(&mut self) -> Option<SchemaRef> {
        let TokenKind::SchemaDirective(path) = &self.peek().kind else {
            return None;
        };
        let schema = SchemaRef::new(path.clone(), self.peek().span);
        self.bump();
        Some(schema)
    }

    /// Whether the document is one value, not items: it starts with a
    /// token no item starts with, or is a lone word or string. A first
    /// token followed by `:` starts an entry, so a bad key is reported as one.
    fn is_value_root(&self) -> bool {
        if self.tokens.get(self.pos + 1).map(|token| &token.kind) == Some(&TokenKind::Colon) {
            return false;
        }
        match &self.peek().kind {
            TokenKind::LBrace
            | TokenKind::LBracket
            | TokenKind::Literal(_)
            | TokenKind::Symbol(Symbol::At)
            | TokenKind::Template(_) => true,
            TokenKind::Ident(_) | TokenKind::String(_) => self.tokens[self.pos + 1..]
                .iter()
                .find(|token| token.kind != TokenKind::Newline)
                .is_some_and(|token| token.kind == TokenKind::Eof),
            TokenKind::Colon
            | TokenKind::Comma
            | TokenKind::Eof
            | TokenKind::Newline
            | TokenKind::RBrace
            | TokenKind::RBracket
            | TokenKind::SchemaDirective(_)
            | TokenKind::Symbol(_)
            | TokenKind::VersionDirective(_) => false,
        }
    }

    /// The document's single value, which nothing may follow.
    fn parse_value_root(&mut self) -> Result<Value, SyntaxError> {
        let value = self.parse_value()?;
        self.skip_newlines();
        if self.peek().kind != TokenKind::Eof {
            return Err(self.unexpected("the end of the document"));
        }
        Ok(value)
    }

    fn parse_items(&mut self, context: ItemContext) -> Result<Object, SyntaxError> {
        let mut builder = ObjectBuilder::default();
        loop {
            self.skip_newlines();
            if self.is_at_closing(context) {
                return Ok(builder.finish());
            }
            let shape = self.parse_item(context, &mut builder)?;
            self.expect_separator(context, shape)?;
        }
    }

    fn parse_item(
        &mut self,
        context: ItemContext,
        builder: &mut ObjectBuilder,
    ) -> Result<ItemShape, SyntaxError> {
        if self.is_type_declaration() {
            if context != ItemContext::Document {
                let kind = SyntaxErrorKind::DeclarationNotAtTop(TYPE_KEYWORD.to_owned());
                return Err(SyntaxError::new(kind, self.peek().span));
            }
            let mut types = mem::take(&mut self.types);
            let declared = self.parse_type_declaration(&mut types);
            self.types = types;
            declared?;
            return Ok(ItemShape::Entry);
        }
        let token = self.bump();
        let (key, is_ident) = match &token.kind {
            TokenKind::Ident(name) => (Label::new(name.clone(), self.provenance(token.span)), true),
            TokenKind::String(name) => {
                (Label::new(name.clone(), self.provenance(token.span)), false)
            }
            TokenKind::SchemaDirective(_) => {
                return Err(SyntaxError::new(
                    SyntaxErrorKind::MisplacedSchemaDirective,
                    token.span,
                ));
            }
            TokenKind::VersionDirective(_) => {
                return Err(SyntaxError::new(
                    SyntaxErrorKind::MisplacedVersionDirective,
                    token.span,
                ));
            }
            TokenKind::Literal(ValueKind::Hole(_)) | TokenKind::Template(_) => {
                return Err(SyntaxError::new(SyntaxErrorKind::HoleInKey, token.span));
            }
            TokenKind::Colon
            | TokenKind::Comma
            | TokenKind::Eof
            | TokenKind::LBrace
            | TokenKind::LBracket
            | TokenKind::Literal(_)
            | TokenKind::Newline
            | TokenKind::RBrace
            | TokenKind::RBracket
            | TokenKind::Symbol(_) => return Err(self.unexpected_at("a key", &token)),
        };
        let mut labels = Vec::new();
        let mut previous = token.span;
        while self.peek().kind == TokenKind::Symbol(Symbol::Dot) {
            let dot = self.bump().span;
            let next = self.peek().span;
            if dot.start != previous.end || next.start != dot.end {
                let gap = Span::new(previous.end, next.start);
                return Err(SyntaxError::new(SyntaxErrorKind::SpaceInPath, gap));
            }
            let label = self.parse_path_key()?;
            previous = label.provenance.span;
            labels.push(label);
        }
        if self.peek().kind == TokenKind::Colon {
            self.bump();
            let value = self.parse_entry_value(&key, &labels)?;
            builder.insert_at(key, labels, value)?;
            return Ok(ItemShape::Entry);
        }
        if !is_ident {
            return Err(self.unexpected("`:` or `.`"));
        }
        if self.peek().kind != TokenKind::LBrace {
            return Err(self.unexpected("`:`, `.`, or `{`"));
        }
        if context == ItemContext::InlineObject {
            return Err(SyntaxError::new(
                SyntaxErrorKind::BlockInInlineObject,
                key.provenance.span,
            ));
        }
        self.parse_block(key, labels, builder)?;
        Ok(ItemShape::Block)
    }

    /// The value of the entry at the path `key.labels`, typed or plain.
    fn parse_entry_value(&mut self, key: &Label, labels: &[Label]) -> Result<Value, SyntaxError> {
        let depth = self.path.len();
        let leaf = match labels.split_last() {
            Some((leaf, outer)) => {
                self.path.push(key.name.clone());
                self.path
                    .extend(outer.iter().map(|label| label.name.clone()));
                leaf
            }
            None => key,
        };
        let value = if self.is_typed_entry() {
            self.parse_typed_entry(leaf)
        } else {
            self.path.push(leaf.name.clone());
            self.parse_value()
        };
        self.path.truncate(depth);
        value
    }

    fn parse_block(
        &mut self,
        name: Label,
        labels: Vec<Label>,
        builder: &mut ObjectBuilder,
    ) -> Result<(), SyntaxError> {
        let open = self.expect(&TokenKind::LBrace)?;
        let levels = labels.len() + 1;
        let depth = self.path.len();
        self.path.push(name.name.clone());
        self.path
            .extend(labels.iter().map(|label| label.name.clone()));
        let body = self.parse_nested(levels, open, |parser| {
            parser.parse_items(ItemContext::BlockBody)
        });
        self.path.truncate(depth);
        let body = body?;
        let close = self.expect(&TokenKind::RBrace)?;
        builder.insert_at(
            name,
            labels,
            Value::new(ValueKind::Object(body), self.provenance(open.to(close))),
        )
    }

    /// A key after a `.` in a path: an identifier or a string.
    fn parse_path_key(&mut self) -> Result<Label, SyntaxError> {
        let token = self.bump();
        match &token.kind {
            TokenKind::Ident(name) | TokenKind::String(name) => {
                Ok(Label::new(name.clone(), self.provenance(token.span)))
            }
            TokenKind::Literal(ValueKind::Hole(_)) | TokenKind::Template(_) => {
                Err(SyntaxError::new(SyntaxErrorKind::HoleInKey, token.span))
            }
            TokenKind::Colon
            | TokenKind::Comma
            | TokenKind::Eof
            | TokenKind::LBrace
            | TokenKind::LBracket
            | TokenKind::Literal(_)
            | TokenKind::Newline
            | TokenKind::RBrace
            | TokenKind::RBracket
            | TokenKind::SchemaDirective(_)
            | TokenKind::VersionDirective(_)
            | TokenKind::Symbol(_) => Err(self.unexpected_at("a key after `.`", &token)),
        }
    }

    fn expect_separator(
        &mut self,
        context: ItemContext,
        shape: ItemShape,
    ) -> Result<(), SyntaxError> {
        if matches!(self.peek().kind, TokenKind::Comma | TokenKind::Newline) {
            self.bump();
            return Ok(());
        }
        if shape == ItemShape::Block || self.is_at_closing(context) {
            return Ok(());
        }
        Err(self.unexpected("a newline or `,`"))
    }

    fn is_at_closing(&self, context: ItemContext) -> bool {
        let closing = match context {
            ItemContext::BlockBody | ItemContext::InlineObject => TokenKind::RBrace,
            ItemContext::Document => TokenKind::Eof,
        };
        self.peek().kind == closing
    }

    // --------------------------------------------------------------
    // Values
    // --------------------------------------------------------------

    fn parse_value(&mut self) -> Result<Value, SyntaxError> {
        let token = self.bump();
        let kind = match &token.kind {
            TokenKind::Literal(kind) => kind.clone(),
            TokenKind::String(text) => ValueKind::String(text.clone()),
            TokenKind::Ident(word) => ValueKind::Symbol(word.clone()),
            TokenKind::Template(template) => ValueKind::Template(template.clone()),
            TokenKind::Symbol(Symbol::Minus) => return self.parse_negative_symbol(&token),
            TokenKind::Symbol(Symbol::At) => return self.parse_annotated(&token),
            TokenKind::LBrace => return self.parse_inline_object(token.span),
            TokenKind::LBracket => return self.parse_list(token.span),
            TokenKind::Colon
            | TokenKind::Comma
            | TokenKind::Eof
            | TokenKind::Newline
            | TokenKind::RBrace
            | TokenKind::RBracket
            | TokenKind::SchemaDirective(_)
            | TokenKind::VersionDirective(_)
            | TokenKind::Symbol(_) => return Err(self.unexpected_at("a value", &token)),
        };
        Ok(Value::new(kind, self.provenance(token.span)))
    }

    /// `@Name value`: a value annotated for the program reading it. A value
    /// has at most one annotation.
    fn parse_annotated(&mut self, at: &Token) -> Result<Value, SyntaxError> {
        let name = self.parse_annotation_name(at)?;
        if self.peek().kind == TokenKind::Symbol(Symbol::At) {
            return Err(unexpected_token("a value", self.peek()));
        }
        let value = self.parse_value()?;
        let span = at.span.to(value.provenance.span);
        let annotated = Annotated {
            name,
            value: Box::new(value),
        };
        Ok(Value::new(
            ValueKind::Annotated(annotated),
            self.provenance(span),
        ))
    }

    /// The name of an annotation whose `@` is `at`, written directly after it.
    pub(super) fn parse_annotation_name(&mut self, at: &Token) -> Result<String, SyntaxError> {
        let next = self.peek().clone();
        match &next.kind {
            TokenKind::Ident(name) if next.span.start == at.span.end => {
                self.bump();
                Ok(name.clone())
            }
            _ => Err(self.unexpected_at("an annotation name", at)),
        }
    }

    /// A `-` written directly before an identifier is one symbol, such as
    /// `-inf`, which the type `Inf` reads as negative infinity.
    fn parse_negative_symbol(&mut self, minus: &Token) -> Result<Value, SyntaxError> {
        let next = self.peek().clone();
        match &next.kind {
            TokenKind::Ident(word) if next.span.start == minus.span.end => {
                self.bump();
                let kind = ValueKind::Symbol(format!("{MINUS}{word}"));
                Ok(Value::new(kind, self.provenance(minus.span.to(next.span))))
            }
            _ => Err(self.unexpected_at("a value", minus)),
        }
    }

    fn parse_inline_object(&mut self, open: Span) -> Result<Value, SyntaxError> {
        let object = self.parse_nested(1, open, |parser| {
            parser.parse_items(ItemContext::InlineObject)
        })?;
        let close = self.expect(&TokenKind::RBrace)?;
        Ok(Value::new(
            ValueKind::Object(object),
            self.provenance(open.to(close)),
        ))
    }

    fn parse_list(&mut self, open: Span) -> Result<Value, SyntaxError> {
        self.list_depth += 1;
        let items = self.parse_nested(1, open, |parser| parser.parse_list_items());
        self.list_depth -= 1;
        let items = items?;
        let close = self.expect(&TokenKind::RBracket)?;
        Ok(Value::new(
            ValueKind::List(items),
            self.provenance(open.to(close)),
        ))
    }

    fn parse_list_items(&mut self) -> Result<Vec<Value>, SyntaxError> {
        let mut items = Vec::new();
        loop {
            self.skip_newlines();
            if self.peek().kind == TokenKind::RBracket {
                break;
            }
            items.push(self.parse_value()?);
            if matches!(self.peek().kind, TokenKind::Comma | TokenKind::Newline) {
                self.bump();
            } else if self.peek().kind != TokenKind::RBracket {
                return Err(self.unexpected("`,`, a newline, or `]`"));
            }
        }
        Ok(items)
    }

    /// Runs `parse` `levels` deeper; `open` is the bracket blamed when the
    /// nesting limit is exceeded.
    fn parse_nested<T>(
        &mut self,
        levels: usize,
        open: Span,
        parse: impl FnOnce(&mut Self) -> Result<T, SyntaxError>,
    ) -> Result<T, SyntaxError> {
        if self.depth + levels > MAX_NESTING_DEPTH {
            let kind = SyntaxErrorKind::NestingTooDeep(MAX_NESTING_DEPTH);
            return Err(SyntaxError::new(kind, open));
        }
        self.depth += levels;
        let result = parse(self);
        self.depth -= levels;
        result
    }

    // --------------------------------------------------------------
    // Cursor
    // --------------------------------------------------------------

    /// The token stream always ends with an end-of-input token, so the
    /// cursor never runs past it.
    fn peek(&self) -> &Token {
        &self.tokens[self.pos]
    }

    fn bump(&mut self) -> Token {
        let token = self.peek().clone();
        if token.kind != TokenKind::Eof {
            self.pos += 1;
        }
        token
    }

    fn provenance(&self, span: Span) -> Provenance {
        Provenance::new(self.source, span, DARL_RULE)
    }

    fn expect(&mut self, kind: &TokenKind) -> Result<Span, SyntaxError> {
        if &self.peek().kind != kind {
            if let Some(error) = self.stray_symbol(self.peek()) {
                return Err(error);
            }
            return Err(unexpected_token_described(kind.to_string(), self.peek()));
        }
        Ok(self.bump().span)
    }

    fn skip_newlines(&mut self) {
        while self.peek().kind == TokenKind::Newline {
            self.bump();
        }
    }

    fn unexpected(&self, expected: &'static str) -> SyntaxError {
        self.unexpected_at(expected, self.peek())
    }

    /// In a data file, an operator outside a type is the character that
    /// starts it, as data files have always reported.
    fn unexpected_at(&self, expected: &'static str, token: &Token) -> SyntaxError {
        self.stray_symbol(token)
            .unwrap_or_else(|| unexpected_token(expected, token))
    }

    fn stray_symbol(&self, token: &Token) -> Option<SyntaxError> {
        let TokenKind::Symbol(symbol) = token.kind else {
            return None;
        };
        if self.mode != Mode::Data {
            return None;
        }
        let first = symbol.text().chars().next().expect("symbols have text");
        Some(SyntaxError::new(
            SyntaxErrorKind::UnexpectedChar(first),
            token.span,
        ))
    }

    // --------------------------------------------------------------
    // Types in data files
    // --------------------------------------------------------------

    /// `type Name = ...`; `type` followed by anything else is a key.
    fn is_type_declaration(&self) -> bool {
        let kinds: Vec<&TokenKind> = self.tokens[self.pos..]
            .iter()
            .take(3)
            .map(|t| &t.kind)
            .collect();
        matches!(
            kinds.as_slice(),
            [TokenKind::Ident(keyword), TokenKind::Ident(_), TokenKind::Symbol(Symbol::Equals)]
                if keyword == TYPE_KEYWORD
        )
    }

    /// Whether the entry's value is `<type> = <value>`: an `=` outside
    /// brackets before the entry ends, which no value contains.
    fn is_typed_entry(&self) -> bool {
        let mut depth = 0usize;
        for token in &self.tokens[self.pos..] {
            let kind = &token.kind;
            if matches!(kind, TokenKind::LBrace | TokenKind::LBracket) {
                depth += 1;
            } else if matches!(kind, TokenKind::RBrace | TokenKind::RBracket) {
                let Some(outer) = depth.checked_sub(1) else {
                    return false;
                };
                depth = outer;
            } else if *kind == TokenKind::Eof
                || (depth == 0 && matches!(kind, TokenKind::Comma | TokenKind::Newline))
            {
                return false;
            } else if depth == 0 && *kind == TokenKind::Symbol(Symbol::Equals) {
                return true;
            }
        }
        false
    }

    /// `<type> = <value> where <predicate>`, after the entry's `:`; the
    /// value goes into the data and the rest into the file's inline schema.
    fn parse_typed_entry(&mut self, key: &Label) -> Result<Value, SyntaxError> {
        if self.list_depth > 0 {
            return Err(SyntaxError::new(
                SyntaxErrorKind::TypeInList,
                key.provenance.span,
            ));
        }
        if self.in_typed_value {
            let kind = SyntaxErrorKind::TypeInTypedValue;
            return Err(SyntaxError::new(kind, key.provenance.span));
        }
        let ty = self.parse_type()?;
        self.expect(&TokenKind::Symbol(Symbol::Equals))?;
        self.path.push(key.name.clone());
        self.in_typed_value = true;
        let value = self.parse_value();
        self.in_typed_value = false;
        self.path.pop();
        let value = value?;
        let predicate = if self.eat_keyword(WHERE_KEYWORD) {
            Some(self.parse_expr()?)
        } else {
            None
        };
        let mut path = self.path.clone();
        path.push(key.name.clone());
        self.typed.push(TypedEntry {
            key: key.provenance,
            path,
            predicate,
            ty,
        });
        Ok(value)
    }

    fn eat_symbol(&mut self, symbol: Symbol) -> bool {
        let is_match = self.peek().kind == TokenKind::Symbol(symbol);
        if is_match {
            self.bump();
        }
        is_match
    }

    fn eat_keyword(&mut self, keyword: &str) -> bool {
        let is_match = matches!(&self.peek().kind, TokenKind::Ident(name) if name == keyword);
        if is_match {
            self.bump();
        }
        is_match
    }
}

/// `tokens` without the line breaks that cannot end an item: those inside
/// parentheses, after a line ending in a binary operator, `where`, `:`,
/// `=`, or `|`, and before a line starting with a binary operator, `=`,
/// `|`, or `where`. A new line starts a new item wherever one can end.
fn continued_lines(tokens: Vec<Token>) -> Vec<Token> {
    let is_newline = |token: &Token| token.kind == TokenKind::Newline;
    let mut kept: Vec<Token> = Vec::with_capacity(tokens.len());
    let mut depth: usize = 0;
    for (index, token) in tokens.iter().enumerate() {
        if token.kind == TokenKind::Symbol(Symbol::LParen) {
            depth += 1;
        } else if token.kind == TokenKind::Symbol(Symbol::RParen) {
            depth = depth.saturating_sub(1);
        }
        if is_newline(token) {
            let before: Vec<&Token> = kept.iter().rev().take(2).collect();
            let mut after = tokens[index + 1..]
                .iter()
                .filter(|token| !is_newline(token));
            let (next, following) = (after.next(), after.next());
            let continues = depth > 0
                || before
                    .first()
                    .is_some_and(|last| ends_unfinished(last, before.get(1).copied()))
                || next.is_some_and(|next| starts_continuation(next, following));
            if continues {
                continue;
            }
        }
        kept.push(token.clone());
    }
    kept
}

/// Whether a line ending in `last`, after `previous`, leaves an item
/// unfinished. `where` counts only after a type, not as a value after `:`.
fn ends_unfinished(last: &Token, previous: Option<&Token>) -> bool {
    match &last.kind {
        TokenKind::Symbol(symbol) => is_binary_symbol(*symbol) || *symbol == Symbol::Equals,
        TokenKind::Colon => true,
        TokenKind::Ident(word) => {
            word == WHERE_KEYWORD
                && previous.is_none_or(|previous| previous.kind != TokenKind::Colon)
        }
        TokenKind::Comma
        | TokenKind::Eof
        | TokenKind::LBrace
        | TokenKind::LBracket
        | TokenKind::Literal(_)
        | TokenKind::Newline
        | TokenKind::RBrace
        | TokenKind::RBracket
        | TokenKind::SchemaDirective(_)
        | TokenKind::String(_)
        | TokenKind::Template(_)
        | TokenKind::VersionDirective(_) => false,
    }
}

/// Whether a line starting with `first`, then `second`, continues the one
/// before; `where` followed by `:` is a field named `where`.
fn starts_continuation(first: &Token, second: Option<&Token>) -> bool {
    match &first.kind {
        TokenKind::Symbol(symbol) => {
            let can_start_value = matches!(symbol, Symbol::Minus | Symbol::Plus | Symbol::Bang);
            (is_binary_symbol(*symbol) && !can_start_value) || *symbol == Symbol::Equals
        }
        TokenKind::Ident(word) => {
            word == WHERE_KEYWORD && second.is_none_or(|second| second.kind != TokenKind::Colon)
        }
        TokenKind::Colon
        | TokenKind::Comma
        | TokenKind::Eof
        | TokenKind::LBrace
        | TokenKind::LBracket
        | TokenKind::Literal(_)
        | TokenKind::Newline
        | TokenKind::RBrace
        | TokenKind::RBracket
        | TokenKind::SchemaDirective(_)
        | TokenKind::String(_)
        | TokenKind::Template(_)
        | TokenKind::VersionDirective(_) => false,
    }
}

/// The symbols that join two operands: in predicates, and `|` in types.
fn is_binary_symbol(symbol: Symbol) -> bool {
    match symbol {
        Symbol::AndAnd
        | Symbol::Arrow
        | Symbol::EqualEqual
        | Symbol::EqualTilde
        | Symbol::Greater
        | Symbol::GreaterEqual
        | Symbol::Less
        | Symbol::LessEqual
        | Symbol::Minus
        | Symbol::NotEqual
        | Symbol::OrOr
        | Symbol::Percent
        | Symbol::Pipe
        | Symbol::Plus
        | Symbol::Slash
        | Symbol::Star => true,
        Symbol::At
        | Symbol::Bang
        | Symbol::Dot
        | Symbol::Equals
        | Symbol::LParen
        | Symbol::Question
        | Symbol::RParen => false,
    }
}

fn unexpected_token(expected: &'static str, found: &Token) -> SyntaxError {
    unexpected_token_described(expected.to_owned(), found)
}

fn unexpected_token_described(expected: String, found: &Token) -> SyntaxError {
    let error = UnexpectedToken {
        expected,
        found: found.kind.to_string(),
    };
    SyntaxError::new(SyntaxErrorKind::UnexpectedToken(error), found.span)
}
