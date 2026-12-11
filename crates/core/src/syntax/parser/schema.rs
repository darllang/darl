//! Schema parser: the data notation plus `type` and `def` declarations,
//! environment claims, and type expressions; `where` predicates are parsed
//! by `expr`.

use indexmap::IndexMap;
use indexmap::map::Entry;

use crate::schema::{
    AnnotatedType, BuiltinType, DefDecl, EnvName, Expr, Field, Function, Import, MapType,
    MeasureType, Quantifier, RecordType, RefinedType, Schema, SchemaVersion, TypeDecl, TypeExpr,
    TypeKind, type_of_default,
};
use crate::value::{BigInt, Decimal, Quantity, SourceId, Span, TypedKind, TypedValue, ValueKind};

use super::super::document::SchemaFile;
use super::super::error::{SyntaxError, SyntaxErrorKind};
use super::super::lexer::{Symbol, TokenKind, tokenize};
use super::{Mode, Parser, unexpected_token};

// ========================================================================
// Constants
// ========================================================================

const ENUM_KEYWORD: &str = "enum";
const ENV_ANNOTATION: &str = "env";
const ENV_PREFIX_KEYWORD: &str = "env_prefix";
const IMPORT_KEYWORD: &str = "import";
const VERSION_KEYWORD: &str = "version";
const DEF_KEYWORD: &str = "def";
pub(super) const TYPE_KEYWORD: &str = "type";
pub(super) const WHERE_KEYWORD: &str = "where";
const UNITS_KEYWORD: &str = "units";
const REST_DOTS: usize = 3;

// ========================================================================
// Data Structures
// ========================================================================

/// What only the top of a schema may declare.
#[derive(Default)]
struct TopLevel {
    defs: IndexMap<String, DefDecl>,
    imports: Vec<Import>,
    types: IndexMap<String, TypeDecl>,
    version: Option<SchemaVersion>,
}

// ========================================================================
// Entry Point
// ========================================================================

/// Parses the schema text of `source`.
pub fn parse_schema(source: SourceId, text: &str) -> Result<Schema, SyntaxError> {
    parse_schema_file(source, text).map(|file| file.schema)
}

/// Parses the schema text of `source`, keeping the version its header names.
pub fn parse_schema_file(source: SourceId, text: &str) -> Result<SchemaFile, SyntaxError> {
    let mut parser = Parser::new(source, tokenize(text)?, Mode::Schema);
    parser.skip_newlines();
    let version = parser.parse_version_directive()?;
    let mut top = TopLevel::default();
    let root = parser.parse_record_items(Some(&mut top))?;
    let mut schema = Schema::new(source);
    schema.defs = top.defs;
    schema.imports = top.imports;
    schema.root = root;
    schema.types = top.types;
    schema.version = top.version;
    Ok(SchemaFile { schema, version })
}

/// Parses `text` as one type, refined when `where <predicate>` follows,
/// such as `[User] where len(it) >= 1`.
pub fn parse_type(source: SourceId, text: &str) -> Result<TypeExpr, SyntaxError> {
    let mut parser = Parser::new(source, tokenize(text)?, Mode::Schema);
    parser.skip_newlines();
    let ty = parser.parse_refinable_type()?;
    parser.skip_newlines();
    parser.expect(&TokenKind::Eof)?;
    Ok(ty)
}

/// Parses `text` as one predicate, as a `where` clause holds, such as
/// `v1 >= 1 and v1 <= 16`; a printed residual reads back this way.
pub fn parse_predicate(source: SourceId, text: &str) -> Result<Expr, SyntaxError> {
    let mut parser = Parser::new(source, tokenize(text)?, Mode::Schema);
    parser.skip_newlines();
    let expr = parser.parse_expr()?;
    parser.skip_newlines();
    parser.expect(&TokenKind::Eof)?;
    Ok(expr)
}

// ========================================================================
// Parser
// ========================================================================

impl Parser {
    // --------------------------------------------------------------
    // Records
    // --------------------------------------------------------------

    /// Reads fields up to `}` or the end of input. `top` is present only at
    /// the top of the schema, the one place `type` and `def` declarations go.
    fn parse_record_items(
        &mut self,
        mut top: Option<&mut TopLevel>,
    ) -> Result<RecordType, SyntaxError> {
        let closing = if top.is_some() {
            TokenKind::Eof
        } else {
            TokenKind::RBrace
        };
        let mut record = RecordType::default();
        loop {
            self.skip_newlines();
            if self.peek().kind == closing {
                return Ok(record);
            }
            let ends_with_brace = self.parse_record_item(&mut record, top.as_deref_mut())?;
            if matches!(self.peek().kind, TokenKind::Comma | TokenKind::Newline) {
                self.bump();
            } else if !ends_with_brace && self.peek().kind != closing {
                return Err(self.unexpected("a newline or `,`"));
            }
        }
    }

    /// Reads one field, record block, rest clause, or declaration, and
    /// reports whether it ended with `}`, which needs no separator after it.
    fn parse_record_item(
        &mut self,
        record: &mut RecordType,
        top: Option<&mut TopLevel>,
    ) -> Result<bool, SyntaxError> {
        let token = self.peek().clone();
        if self.is_keyword_with_string(VERSION_KEYWORD) {
            let Some(top) = top else {
                let kind = SyntaxErrorKind::DeclarationNotAtTop(VERSION_KEYWORD.to_owned());
                return Err(SyntaxError::new(kind, token.span));
            };
            self.bump();
            let version = self.bump();
            let TokenKind::String(text) = version.kind else {
                unreachable!("`is_keyword_with_string` saw the version");
            };
            if top.version.is_some() {
                let kind = SyntaxErrorKind::DuplicateKey(VERSION_KEYWORD.to_owned());
                return Err(SyntaxError::new(kind, token.span));
            }
            if TypedValue::parse(TypedKind::SemVer, &text).is_none() {
                let kind = SyntaxErrorKind::InvalidSchemaVersion(text);
                return Err(SyntaxError::new(kind, version.span));
            }
            top.version = Some(SchemaVersion {
                span: version.span,
                text,
            });
            return Ok(false);
        }
        if self.is_keyword_with_string(IMPORT_KEYWORD) {
            let Some(top) = top else {
                let kind = SyntaxErrorKind::DeclarationNotAtTop(IMPORT_KEYWORD.to_owned());
                return Err(SyntaxError::new(kind, token.span));
            };
            self.bump();
            let path = self.bump();
            let TokenKind::String(text) = path.kind else {
                unreachable!("`is_keyword_with_string` saw the path");
            };
            top.imports.push(Import {
                path: text,
                span: path.span,
            });
            return Ok(false);
        }
        if let Some(keyword) = self.declaration_keyword() {
            let Some(top) = top else {
                let kind = SyntaxErrorKind::DeclarationNotAtTop(keyword.to_owned());
                return Err(SyntaxError::new(kind, token.span));
            };
            if keyword == DEF_KEYWORD {
                self.parse_def_declaration(&mut top.defs)?;
            } else {
                self.parse_type_declaration(&mut top.types)?;
            }
            return Ok(false);
        }
        if token.kind == TokenKind::Symbol(Symbol::Dot) {
            self.parse_rest(record)?;
            return Ok(false);
        }
        if self.is_env_prefix() {
            self.parse_env_prefix(record)?;
            return Ok(false);
        }
        let (TokenKind::Ident(name) | TokenKind::String(name)) = &token.kind else {
            return Err(unexpected_token("a field name", &token));
        };
        let name = name.clone();
        self.bump();
        let is_block_optional = self.eat_symbol(Symbol::Question);
        let field = if self.peek().kind == TokenKind::LBrace {
            self.parse_record_block(token.span, is_block_optional)?
        } else if !is_block_optional && self.peek().kind == TokenKind::Colon {
            self.bump();
            self.parse_field_body(token.span)?
        } else if !is_block_optional && self.eat_symbol(Symbol::Equals) {
            self.parse_inferred_field(token.span)?
        } else {
            return Err(self.unexpected("`:`, `=`, or `{`"));
        };
        let ends_with_brace = self.pos > 0 && self.tokens[self.pos - 1].kind == TokenKind::RBrace;
        insert_unique(&mut record.fields, name, field, token.span)?;
        Ok(ends_with_brace)
    }

    /// `type` or `def` when one starts a declaration; followed by
    /// anything but a name, the word is a field name instead.
    fn declaration_keyword(&self) -> Option<&'static str> {
        let TokenKind::Ident(word) = &self.peek().kind else {
            return None;
        };
        let keyword = [DEF_KEYWORD, TYPE_KEYWORD]
            .into_iter()
            .find(|keyword| keyword == word)?;
        let next = self.tokens.get(self.pos + 1).map(|token| &token.kind);
        matches!(next, Some(TokenKind::Ident(_))).then_some(keyword)
    }

    pub(super) fn parse_type_declaration(
        &mut self,
        types: &mut IndexMap<String, TypeDecl>,
    ) -> Result<(), SyntaxError> {
        self.bump();
        let name_token = self.bump();
        let TokenKind::Ident(name) = name_token.kind else {
            return Err(unexpected_token("a type name", &name_token));
        };
        if BuiltinType::from_name(&name).is_some() {
            let kind = SyntaxErrorKind::BuiltinRedeclared(name);
            return Err(SyntaxError::new(kind, name_token.span));
        }
        self.expect(&TokenKind::Symbol(Symbol::Equals))?;
        let decl = TypeDecl {
            name_span: name_token.span,
            ty: self.parse_refinable_type()?,
        };
        insert_unique(types, name, decl, name_token.span)
    }

    /// `def name(a, b) = <expr>`.
    fn parse_def_declaration(
        &mut self,
        defs: &mut IndexMap<String, DefDecl>,
    ) -> Result<(), SyntaxError> {
        self.bump();
        let name_token = self.bump();
        let TokenKind::Ident(name) = name_token.kind else {
            return Err(unexpected_token("a definition name", &name_token));
        };
        if Function::from_name(&name).is_some() || Quantifier::from_name(&name).is_some() {
            let kind = SyntaxErrorKind::BuiltinRedeclared(name);
            return Err(SyntaxError::new(kind, name_token.span));
        }
        self.expect(&TokenKind::Symbol(Symbol::LParen))?;
        let mut params: Vec<String> = Vec::new();
        while self.peek().kind != TokenKind::Symbol(Symbol::RParen) {
            let param = self.bump();
            let TokenKind::Ident(param_name) = param.kind else {
                return Err(unexpected_token("a parameter name", &param));
            };
            if params.contains(&param_name) {
                let kind = SyntaxErrorKind::DuplicateKey(param_name);
                return Err(SyntaxError::new(kind, param.span));
            }
            params.push(param_name);
            if !matches!(self.peek().kind, TokenKind::Comma) {
                break;
            }
            self.bump();
        }
        self.expect(&TokenKind::Symbol(Symbol::RParen))?;
        self.expect(&TokenKind::Symbol(Symbol::Equals))?;
        let decl = DefDecl {
            body: self.parse_expr()?,
            name_span: name_token.span,
            params,
        };
        insert_unique(defs, name, decl, name_token.span)
    }

    /// A type, refined when `where <predicate>` follows.
    fn parse_refinable_type(&mut self) -> Result<TypeExpr, SyntaxError> {
        let ty = self.parse_type()?;
        if !self.eat_keyword(WHERE_KEYWORD) {
            return Ok(ty);
        }
        let predicate = self.parse_expr()?;
        let span = ty.span.to(predicate.span);
        let refined = RefinedType {
            base: Box::new(ty),
            predicate,
        };
        Ok(TypeExpr::new(TypeKind::Refined(refined), span))
    }

    /// `env_prefix` followed by a string; followed by `:` or `{`, the word
    /// is a field name instead.
    /// `import` or `version` followed by a string; followed by anything
    /// else, the word is a field name.
    fn is_keyword_with_string(&self, keyword: &str) -> bool {
        let is_keyword = self.peek().kind == TokenKind::Ident(keyword.to_owned());
        let next = self.tokens.get(self.pos + 1).map(|token| &token.kind);
        is_keyword && matches!(next, Some(TokenKind::String(_)))
    }

    fn is_env_prefix(&self) -> bool {
        let is_keyword = self.peek().kind == TokenKind::Ident(ENV_PREFIX_KEYWORD.to_owned());
        let next = self.tokens.get(self.pos + 1).map(|token| &token.kind);
        is_keyword && matches!(next, Some(TokenKind::String(_)))
    }

    fn parse_env_prefix(&mut self, record: &mut RecordType) -> Result<(), SyntaxError> {
        let keyword = self.bump();
        let token = self.bump();
        let TokenKind::String(name) = token.kind else {
            return Err(unexpected_token("a prefix string", &token));
        };
        if record.env_prefix.is_some() {
            let kind = SyntaxErrorKind::DuplicateKey(ENV_PREFIX_KEYWORD.to_owned());
            return Err(SyntaxError::new(kind, keyword.span));
        }
        record.env_prefix = Some(EnvName {
            name,
            span: token.span,
        });
        Ok(())
    }

    /// `...` allows any other key; `...: T` allows other keys of type `T`.
    fn parse_rest(&mut self, record: &mut RecordType) -> Result<(), SyntaxError> {
        let start = self.peek().span;
        let mut dots = start;
        for _ in 0..REST_DOTS {
            dots = Span::new(start.start, self.peek().span.end);
            self.expect(&TokenKind::Symbol(Symbol::Dot))?;
        }
        let rest = if self.peek().kind == TokenKind::Colon {
            self.bump();
            self.parse_type()?
        } else {
            TypeExpr::new(TypeKind::Builtin(BuiltinType::Any), dots)
        };
        if record.rest.is_some() {
            let kind = SyntaxErrorKind::DuplicateKey("...".to_owned());
            return Err(SyntaxError::new(kind, start));
        }
        record.rest = Some(Box::new(rest));
        Ok(())
    }

    /// The part of `name: <type> @env("NAME") = <default> where <predicate>`
    /// after `:`.
    fn parse_field_body(&mut self, name_span: Span) -> Result<Field, SyntaxError> {
        let ty = self.parse_type()?;
        let env = if self.eat_symbol(Symbol::At) {
            Some(self.parse_env_annotation()?)
        } else {
            None
        };
        let default = if self.eat_symbol(Symbol::Equals) {
            Some(self.parse_value()?)
        } else {
            None
        };
        if default.is_some() && ty.is_optional() {
            let kind = SyntaxErrorKind::DefaultOnOptionalField;
            return Err(SyntaxError::new(kind, name_span));
        }
        let predicate = if self.eat_keyword(WHERE_KEYWORD) {
            Some(self.parse_expr()?)
        } else {
            None
        };
        Ok(Field {
            default,
            env,
            name_span,
            predicate,
            ty,
            ty_inferred: false,
        })
    }

    /// The part of `name = <default> where <predicate>` after `=`: a field
    /// whose type is its default's.
    fn parse_inferred_field(&mut self, name_span: Span) -> Result<Field, SyntaxError> {
        let default = self.parse_value()?;
        let ty = type_of_default(&default).map_err(|reason| {
            let kind = SyntaxErrorKind::UninferableDefault(reason.to_owned());
            SyntaxError::new(kind, default.provenance.span)
        })?;
        let predicate = if self.eat_keyword(WHERE_KEYWORD) {
            Some(self.parse_expr()?)
        } else {
            None
        };
        Ok(Field {
            default: Some(default),
            env: None,
            name_span,
            predicate,
            ty,
            ty_inferred: true,
        })
    }

    /// `env("NAME")`, after the `@`.
    fn parse_env_annotation(&mut self) -> Result<EnvName, SyntaxError> {
        let token = self.bump();
        let TokenKind::Ident(annotation) = token.kind else {
            return Err(unexpected_token("an annotation name", &token));
        };
        if annotation != ENV_ANNOTATION {
            let kind = SyntaxErrorKind::UnknownAnnotation(annotation);
            return Err(SyntaxError::new(kind, token.span));
        }
        self.expect(&TokenKind::Symbol(Symbol::LParen))?;
        let name_token = self.bump();
        let TokenKind::String(name) = name_token.kind else {
            return Err(unexpected_token("a variable name string", &name_token));
        };
        self.expect(&TokenKind::Symbol(Symbol::RParen))?;
        Ok(EnvName {
            name,
            span: name_token.span,
        })
    }

    /// `name { ... }` or `name? { ... }`: a field whose type is a record.
    fn parse_record_block(
        &mut self,
        name_span: Span,
        is_optional: bool,
    ) -> Result<Field, SyntaxError> {
        let record = self.parse_record_type()?;
        let ty = if is_optional {
            let span = record.span;
            TypeExpr::new(TypeKind::Optional(Box::new(record)), span)
        } else {
            record
        };
        Ok(Field {
            default: None,
            env: None,
            name_span,
            predicate: None,
            ty,
            ty_inferred: false,
        })
    }

    fn parse_record_type(&mut self) -> Result<TypeExpr, SyntaxError> {
        let open = self.expect(&TokenKind::LBrace)?;
        let record = self.parse_nested(1, open, |parser| parser.parse_record_items(None))?;
        let close = self.expect(&TokenKind::RBrace)?;
        Ok(TypeExpr::new(TypeKind::Record(record), open.to(close)))
    }

    // --------------------------------------------------------------
    // Types
    // --------------------------------------------------------------

    /// `A | B | C`, where each alternative may end in `?`.
    pub(super) fn parse_type(&mut self) -> Result<TypeExpr, SyntaxError> {
        let first = self.parse_type_postfix()?;
        if self.peek().kind != TokenKind::Symbol(Symbol::Pipe) {
            return Ok(first);
        }
        let mut alternatives = vec![first];
        while self.eat_symbol(Symbol::Pipe) {
            alternatives.push(self.parse_type_postfix()?);
        }
        let span = alternatives[0]
            .span
            .to(alternatives[alternatives.len() - 1].span);
        Ok(TypeExpr::new(TypeKind::Union(alternatives), span))
    }

    /// `@Name T?`: an annotation binds tighter than `|` and looser than `?`.
    fn parse_type_postfix(&mut self) -> Result<TypeExpr, SyntaxError> {
        let mut ty = if self.peek().kind == TokenKind::Symbol(Symbol::At) {
            let at = self.bump();
            let name = self.parse_annotation_name(&at)?;
            let inner = self.parse_type_primary()?;
            let span = at.span.to(inner.span);
            let annotated = AnnotatedType {
                name,
                ty: Box::new(inner),
            };
            TypeExpr::new(TypeKind::Annotated(annotated), span)
        } else {
            self.parse_type_primary()?
        };
        while self.peek().kind == TokenKind::Symbol(Symbol::Question) {
            let span = ty.span.to(self.bump().span);
            ty = TypeExpr::new(TypeKind::Optional(Box::new(ty)), span);
        }
        Ok(ty)
    }

    fn parse_type_primary(&mut self) -> Result<TypeExpr, SyntaxError> {
        let token = self.peek().clone();
        if let TokenKind::Ident(name) = &token.kind {
            if name == ENUM_KEYWORD {
                return self.parse_enum();
            }
            self.bump();
            let builtin = BuiltinType::from_name(name);
            let is_measure = builtin == Some(BuiltinType::Typed(TypedKind::Measure));
            if is_measure && self.eat_keyword(UNITS_KEYWORD) {
                return self.parse_units(token.span);
            }
            let kind = builtin.map_or_else(|| TypeKind::Named(name.clone()), TypeKind::Builtin);
            return Ok(TypeExpr::new(kind, token.span));
        }
        if token.kind == TokenKind::LBracket {
            self.bump();
            let element = self.parse_nested(1, token.span, Self::parse_type)?;
            let close = self.expect(&TokenKind::RBracket)?;
            let kind = TypeKind::List(Box::new(element));
            return Ok(TypeExpr::new(kind, token.span.to(close)));
        }
        if token.kind == TokenKind::LBrace {
            return if self.is_map_type() {
                self.parse_map_type()
            } else {
                self.parse_record_type()
            };
        }
        if self.eat_symbol(Symbol::LParen) {
            let inner = self.parse_nested(1, token.span, Self::parse_type)?;
            self.expect(&TokenKind::Symbol(Symbol::RParen))?;
            return Ok(inner);
        }
        Err(unexpected_token("a type", &token))
    }

    fn is_map_type(&self) -> bool {
        let next = self.tokens.get(self.pos + 1).map(|token| &token.kind);
        next == Some(&TokenKind::LBracket)
    }

    /// `{[K]: V}`.
    fn parse_map_type(&mut self) -> Result<TypeExpr, SyntaxError> {
        let open = self.expect(&TokenKind::LBrace)?;
        self.expect(&TokenKind::LBracket)?;
        let key = self.parse_nested(1, open, Self::parse_type)?;
        self.expect(&TokenKind::RBracket)?;
        self.expect(&TokenKind::Colon)?;
        let value = self.parse_nested(1, open, Self::parse_type)?;
        let close = self.expect(&TokenKind::RBrace)?;
        let map = MapType {
            key: Box::new(key),
            value: Box::new(value),
        };
        Ok(TypeExpr::new(TypeKind::Map(map), open.to(close)))
    }

    /// `{ "" = 1, m = 0.001 }` after `Quantity units`: each unit and its factor.
    fn parse_units(&mut self, start: Span) -> Result<TypeExpr, SyntaxError> {
        self.expect(&TokenKind::LBrace)?;
        let mut units = IndexMap::new();
        loop {
            self.skip_newlines();
            let token = self.bump();
            if token.kind == TokenKind::RBrace {
                let span = start.to(token.span);
                return Ok(TypeExpr::new(
                    TypeKind::Measure(MeasureType { units }),
                    span,
                ));
            }
            let (TokenKind::Ident(unit) | TokenKind::String(unit)) = token.kind else {
                return Err(unexpected_token("a unit or `}`", &token));
            };
            if !unit.is_empty() && Quantity::new(1, unit.as_str()).is_none() {
                return Err(SyntaxError::new(
                    SyntaxErrorKind::InvalidUnit(unit),
                    token.span,
                ));
            }
            self.expect(&TokenKind::Symbol(Symbol::Equals))?;
            let factor_value = self.parse_value()?;
            let span = factor_value.provenance.span;
            let factor = match factor_value.kind {
                ValueKind::Int(int) if int > BigInt::ZERO => Decimal::new(int, 0),
                ValueKind::Decimal(decimal) if decimal.mantissa() > &BigInt::ZERO => decimal,
                _ => return Err(SyntaxError::new(SyntaxErrorKind::InvalidUnitFactor, span)),
            };
            insert_unique(&mut units, unit, factor, token.span)?;
            self.expect_list_separator()?;
        }
    }

    /// After an enum member or a unit: a comma or newline, or the closing `}`.
    fn expect_list_separator(&mut self) -> Result<(), SyntaxError> {
        match self.peek().kind {
            TokenKind::Comma | TokenKind::Newline => {
                self.bump();
                Ok(())
            }
            TokenKind::RBrace => Ok(()),
            _ => Err(self.unexpected("a newline, `,`, or `}`")),
        }
    }

    /// `enum { A, B }`, members separated by commas or newlines.
    fn parse_enum(&mut self) -> Result<TypeExpr, SyntaxError> {
        let start = self.bump().span;
        self.expect(&TokenKind::LBrace)?;
        let mut members = Vec::new();
        loop {
            self.skip_newlines();
            let token = self.bump();
            if token.kind == TokenKind::RBrace {
                let span = start.to(token.span);
                return Ok(TypeExpr::new(TypeKind::Enum(members), span));
            }
            // A member that is no identifier, such as `"1080p"`, is quoted.
            let (TokenKind::Ident(member) | TokenKind::String(member)) = token.kind else {
                return Err(unexpected_token("an enum member or `}`", &token));
            };
            if members.contains(&member) {
                return Err(SyntaxError::new(
                    SyntaxErrorKind::DuplicateKey(member),
                    token.span,
                ));
            }
            members.push(member);
            self.expect_list_separator()?;
        }
    }
}

// ========================================================================
// Helpers
// ========================================================================

fn insert_unique<T>(
    map: &mut IndexMap<String, T>,
    name: String,
    item: T,
    span: Span,
) -> Result<(), SyntaxError> {
    match map.entry(name) {
        Entry::Occupied(entry) => {
            let kind = SyntaxErrorKind::DuplicateKey(entry.key().clone());
            Err(SyntaxError::new(kind, span))
        }
        Entry::Vacant(entry) => {
            entry.insert(item);
            Ok(())
        }
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use crate::schema::ExprKind;
    use crate::value::{Format, Source, SourceMap};

    use super::super::super::error::UnexpectedToken;
    use super::*;

    fn parse(text: &str) -> Result<Schema, SyntaxError> {
        let mut sources = SourceMap::new();
        let id = sources.add(Source::new("test.schema.darl", Format::Darl, text));
        parse_schema(id, text)
    }

    #[test]
    fn test_parse_schema_reads_the_design_example() {
        let src = r#"
type Port = Int where 1 <= it <= 65535
type Method = enum { GET, POST, PUT, DELETE }

server {
  host: IPv4 | String
  port: Port
  tls: Bool = false
  cert: String? where tls ==> present(it)
  timeout: Duration where it > 0s
  route: {[String]: Route}
  limits? { rps: Int, ... }
}

type Route = {
  handler: Ident
  methods: [Method] where len(it) >= 1
}
"#;
        let schema = parse(src).unwrap();
        assert_eq!(
            schema.types.keys().collect::<Vec<_>>(),
            ["Port", "Method", "Route"]
        );
        assert!(matches!(schema.types["Port"].ty.kind, TypeKind::Refined(_)));
        let TypeKind::Record(server) = &schema.root.fields["server"].ty.kind else {
            panic!("server is a record block");
        };
        assert!(
            matches!(server.fields["host"].ty.kind, TypeKind::Union(ref alts) if alts.len() == 2)
        );
        assert!(server.fields["tls"].default.is_some());
        assert!(server.fields["cert"].ty.is_optional());
        assert!(matches!(server.fields["route"].ty.kind, TypeKind::Map(_)));
        let TypeKind::Optional(limits) = &server.fields["limits"].ty.kind else {
            panic!("limits? is optional");
        };
        let TypeKind::Record(limits) = &limits.kind else {
            panic!("limits is a record");
        };
        assert!(limits.rest.is_some());
    }

    #[test]
    fn test_parse_schema_rejects_malformed_schemas() {
        let cases = [
            (
                "def len(x) = x > 0",
                SyntaxErrorKind::BuiltinRedeclared("len".to_owned()),
            ),
            (
                "def all(x) = x > 0",
                SyntaxErrorKind::BuiltinRedeclared("all".to_owned()),
            ),
            (
                "def f(n, n) = n > 0",
                SyntaxErrorKind::DuplicateKey("n".to_owned()),
            ),
            (
                "def f(n) = n > 0\ndef f(m) = m > 0",
                SyntaxErrorKind::DuplicateKey("f".to_owned()),
            ),
            (
                "x { def f(n) = n > 0 }",
                SyntaxErrorKind::DeclarationNotAtTop("def".to_owned()),
            ),
            (
                "x { type Inner = Int }",
                SyntaxErrorKind::DeclarationNotAtTop("type".to_owned()),
            ),
            (
                "x { import \"./a.schema.darl\" }",
                SyntaxErrorKind::DeclarationNotAtTop("import".to_owned()),
            ),
            (
                "x: enum { a, b, a }",
                SyntaxErrorKind::DuplicateKey("a".to_owned()),
            ),
            (
                "x: enum { a b }",
                SyntaxErrorKind::UnexpectedToken(UnexpectedToken {
                    expected: "a newline, `,`, or `}`".to_owned(),
                    found: "identifier `b`".to_owned(),
                }),
            ),
            (
                "version \"1.2\"",
                SyntaxErrorKind::InvalidSchemaVersion("1.2".to_owned()),
            ),
            (
                "x: [Int] where all(it in it: true)",
                SyntaxErrorKind::UnexpectedToken(UnexpectedToken {
                    expected: "a name for each item".to_owned(),
                    found: "identifier `it`".to_owned(),
                }),
            ),
            ("x: Int? = 1", SyntaxErrorKind::DefaultOnOptionalField),
            (
                "type Int = String",
                SyntaxErrorKind::BuiltinRedeclared("Int".to_owned()),
            ),
            (
                "x: Int\nx: String",
                SyntaxErrorKind::DuplicateKey("x".to_owned()),
            ),
            (
                "type A = Int\ntype A = Int",
                SyntaxErrorKind::DuplicateKey("A".to_owned()),
            ),
        ];
        for (src, expected) in cases {
            assert_eq!(parse(src).unwrap_err().kind, expected, "`{src}`");
        }
        let arity = parse("x: Int where len(it, it) > 0").unwrap_err().kind;
        assert!(matches!(arity, SyntaxErrorKind::WrongArgumentCount(_)));
        for invalid in [
            "x: Int? y: Int",
            "x: { a: Int }? y: Int",
            "x Int",
            "x = ",
            "x: [Int",
            "x: {[String] Int}",
            "x: Int where",
            "x: Int where (it",
        ] {
            assert!(parse(invalid).is_err(), "`{invalid}` should be rejected");
        }
    }

    #[test]
    fn test_parse_schema_reads_quantity_units() {
        let schema =
            parse("type Cpu = Quantity units { \"\" = 1, m = 0.001 }\nshare: Quantity").unwrap();
        let TypeKind::Measure(cpu) = &schema.types["Cpu"].ty.kind else {
            panic!("Cpu is a quantity type");
        };
        assert_eq!(cpu.units.keys().collect::<Vec<_>>(), ["", "m"]);
        assert_eq!(cpu.units["m"].to_string(), "0.001");
        let share = &schema.root.fields["share"].ty.kind;
        assert_eq!(
            *share,
            TypeKind::Builtin(BuiltinType::Typed(TypedKind::Measure))
        );
        let cases = [
            (
                "type T = Quantity units { \"m s\" = 1 }",
                SyntaxErrorKind::InvalidUnit("m s".to_owned()),
            ),
            (
                "type T = Quantity units { m = 0 }",
                SyntaxErrorKind::InvalidUnitFactor,
            ),
            (
                "type T = Quantity units { m = -1 }",
                SyntaxErrorKind::InvalidUnitFactor,
            ),
            (
                "type T = Quantity units { m = 1, m = 2 }",
                SyntaxErrorKind::DuplicateKey("m".to_owned()),
            ),
        ];
        for (src, expected) in cases {
            assert_eq!(parse(src).unwrap_err().kind, expected, "`{src}`");
        }
    }

    #[test]
    fn test_parse_schema_reads_environment_claims() {
        let src = "nccl {\n  env_prefix \"NCCL_\"\n  debug: String\n}\nport: Int @env(\"PORT\") = 80\nenv_prefix: Int";
        let schema = parse(src).unwrap();
        assert_eq!(
            schema.root.fields["port"].env.as_ref().unwrap().name,
            "PORT"
        );
        assert!(schema.root.fields["port"].default.is_some());
        let TypeKind::Record(nccl) = &schema.root.fields["nccl"].ty.kind else {
            panic!("nccl is a record block");
        };
        assert_eq!(nccl.env_prefix.as_ref().unwrap().name, "NCCL_");
        assert!(schema.root.fields.contains_key("env_prefix"));
        assert_eq!(
            parse("x: Int @envv(\"X\")").unwrap_err().kind,
            SyntaxErrorKind::UnknownAnnotation("envv".to_owned())
        );
    }

    #[test]
    fn test_parse_schema_continues_lines_inside_parentheses() {
        let schema = parse(
            "ports: [Int] where all(p in it:\n  p > 1024\n  && p < 49152)\nx: (Int |\n  String)\n",
        )
        .unwrap();
        assert!(schema.root.fields["ports"].predicate.is_some());
        assert!(matches!(
            schema.root.fields["x"].ty.kind,
            TypeKind::Union(_)
        ));
    }

    #[test]
    fn test_parse_schema_continues_lines_that_cannot_end() {
        let text = "\
port: Int where 1 <= it &&
  it <= 65535
level: Int where it >= 0
  && it < 10
type Mode =
  enum { fast, safe }
type Id = Int
  | String
pick: Mode
  where it == \"fast\"
";
        let schema = parse(text).unwrap();
        assert!(schema.root.fields["port"].predicate.is_some());
        assert!(schema.root.fields["level"].predicate.is_some());
        assert!(schema.root.fields["pick"].predicate.is_some());
        assert!(matches!(schema.types["Mode"].ty.kind, TypeKind::Enum(_)));
        assert!(matches!(schema.types["Id"].ty.kind, TypeKind::Union(_)));
    }

    #[test]
    fn test_parse_schema_keeps_lines_apart_where_an_item_can_end() {
        let schema =
            parse("x: Int?\ny: Int\nwhere: Bool\nand: Int\nor: Int where it > and").unwrap();
        let names: Vec<&str> = schema.root.fields.keys().map(String::as_str).collect();
        assert_eq!(names, ["x", "y", "where", "and", "or"]);
    }

    #[test]
    fn test_parse_schema_reads_quoted_enum_members() {
        let schema = parse("res: enum { \"1080p\", \"720p\", fast, \"true\" }").unwrap();
        let TypeKind::Enum(members) = &schema.root.fields["res"].ty.kind else {
            panic!("an enum");
        };
        assert_eq!(members, &["1080p", "720p", "fast", "true"]);
    }

    #[test]
    fn test_parse_schema_reads_imports_and_fields_named_import() {
        let schema = parse("import \"./net.schema.darl\"\nimport: String\n").unwrap();
        let paths: Vec<&str> = schema.imports.iter().map(|import| &*import.path).collect();
        assert_eq!(paths, ["./net.schema.darl"]);
        assert!(schema.root.fields.contains_key("import"));
    }

    #[test]
    fn test_parse_schema_reads_definitions_and_their_calls() {
        let schema =
            parse("def fits(part, whole) = whole % part == 0\nx: Int where fits(it, 8)").unwrap();
        assert_eq!(schema.defs["fits"].params, ["part", "whole"]);
        let predicate = schema.root.fields["x"].predicate.as_ref().unwrap();
        let ExprKind::Apply(apply) = &predicate.kind else {
            panic!("a call of a definition: {predicate:?}");
        };
        assert_eq!((apply.name.as_str(), apply.args.len()), ("fits", 2));
        let schema = parse("def: Bool\ndef_x = 1").unwrap();
        assert!(schema.root.fields.contains_key("def") && schema.defs.is_empty());
    }

    #[test]
    fn test_parse_schema_allows_fields_named_type_and_param() {
        let schema = parse("type: String\nparam: Int\nkind: enum { a, b }").unwrap();
        assert!(schema.root.fields.contains_key("type"));
        assert!(schema.root.fields.contains_key("param"));
        assert!(
            matches!(schema.root.fields["kind"].ty.kind, TypeKind::Enum(ref m) if m.len() == 2)
        );
    }

    fn field_type(text: &str) -> TypeKind {
        let schema = parse(text).unwrap_or_else(|e| panic!("`{text}`: {e}"));
        schema.root.fields["x"].ty.kind.clone()
    }

    fn builtin(builtin: BuiltinType) -> TypeKind {
        TypeKind::Builtin(builtin)
    }

    #[test]
    fn test_parse_schema_infers_a_type_from_each_literal_kind() {
        let cases = [
            ("x = 3", builtin(BuiltinType::Int)),
            ("x = 0.5", builtin(BuiltinType::Decimal)),
            ("x = false", builtin(BuiltinType::Bool)),
            ("x = \"api\"", builtin(BuiltinType::String)),
            ("x = 30s", builtin(BuiltinType::Typed(TypedKind::Duration))),
            ("x = 512MiB", builtin(BuiltinType::Typed(TypedKind::Size))),
            ("x = 500m", builtin(BuiltinType::Typed(TypedKind::Duration))),
            ("x = 25%", builtin(BuiltinType::Typed(TypedKind::Measure))),
        ];
        for (text, expected) in cases {
            assert_eq!(field_type(text), expected, "`{text}`");
        }
        let TypeKind::List(element) = field_type("x = [\"a\", \"b\"]") else {
            panic!("a list default gives a list type");
        };
        assert_eq!(element.kind, builtin(BuiltinType::String));
        let TypeKind::Record(record) = field_type("x = { rps = 10, burst = [1] }") else {
            panic!("an object default gives a record type");
        };
        assert_eq!(record.fields.keys().collect::<Vec<_>>(), ["rps", "burst"]);
    }

    #[test]
    fn test_parse_schema_keeps_the_default_and_predicate_of_an_untyped_field() {
        let schema = parse("x = 3 where it >= 0").unwrap();
        let field = &schema.root.fields["x"];
        assert!(field.default.is_some() && field.predicate.is_some());
    }

    #[test]
    fn test_parse_schema_rejects_defaults_without_one_type() {
        for text in [
            "x = []",
            "x = null",
            "x = [1, \"a\"]",
            "x = ${PORT}",
            "x = [[], [1]]",
        ] {
            let error = parse(text).unwrap_err();
            assert!(
                matches!(error.kind, SyntaxErrorKind::UninferableDefault(_)),
                "`{text}`: {error}"
            );
        }
    }
}
