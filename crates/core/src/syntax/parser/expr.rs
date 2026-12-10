//! Predicate parser: the expression language of `where` clauses, with
//! chained comparisons expanded into `and`.

use crate::schema::{
    ApplyExpr, BinaryExpr, BinaryOp, CallExpr, EveryExpr, EveryStep, Expr, ExprKind, Function,
    QuantifiedExpr, Quantifier, Reference, ReferenceBase, UnaryExpr, UnaryOp,
};
use crate::value::{Infinity, Span, TypedValue, ValueKind};

use super::super::error::{SyntaxError, SyntaxErrorKind, WrongArgumentCount};
use super::super::lexer::{Symbol, TokenKind};
use super::{Parser, unexpected_token};

// ========================================================================
// Constants
// ========================================================================

const IT_KEYWORD: &str = "it";
/// Infinity, when written alone; `inf.x` is a reference.
const INF_NAME: &str = "inf";
const IN_KEYWORD: &str = "in";
const PARENT_KEYWORD: &str = "parent";
const ROOT_KEYWORD: &str = "root";

// ========================================================================
// Parser
// ========================================================================

impl Parser {
    /// Lowest precedence first: `==>` (right-associative), `||`, `&&`,
    /// comparisons (chainable) and `=~`, `+ -`, `* / %`, unary `-` and `!`.
    pub(super) fn parse_expr(&mut self) -> Result<Expr, SyntaxError> {
        let lhs = self.parse_or()?;
        if !self.eat_symbol(Symbol::Arrow) {
            return Ok(lhs);
        }
        let rhs = self.parse_nested(1, lhs.span, Self::parse_expr)?;
        Ok(binary(BinaryOp::Implies, lhs, rhs))
    }

    fn parse_or(&mut self) -> Result<Expr, SyntaxError> {
        let mut lhs = self.parse_and()?;
        while self.eat_symbol(Symbol::OrOr) {
            let rhs = self.parse_and()?;
            lhs = binary(BinaryOp::Or, lhs, rhs);
        }
        Ok(lhs)
    }

    fn parse_and(&mut self) -> Result<Expr, SyntaxError> {
        let mut lhs = self.parse_comparison()?;
        while self.eat_symbol(Symbol::AndAnd) {
            let rhs = self.parse_comparison()?;
            lhs = binary(BinaryOp::And, lhs, rhs);
        }
        Ok(lhs)
    }

    /// `a < b <= c` means `a < b && b <= c`; `a =~ "re"` does not chain.
    fn parse_comparison(&mut self) -> Result<Expr, SyntaxError> {
        let mut lhs = self.parse_sum()?;
        if self.eat_symbol(Symbol::EqualTilde) {
            let pattern = self.parse_sum()?;
            return Ok(binary(BinaryOp::Matches, lhs, pattern));
        }
        let mut chain: Option<Expr> = None;
        while let Some(op) = self.comparison_op() {
            self.bump();
            let rhs = self.parse_sum()?;
            let comparison = binary(op, lhs, rhs.clone());
            chain = Some(match chain {
                Some(previous) => binary(BinaryOp::And, previous, comparison),
                None => comparison,
            });
            lhs = rhs;
        }
        Ok(chain.unwrap_or(lhs))
    }

    fn comparison_op(&self) -> Option<BinaryOp> {
        let TokenKind::Symbol(symbol) = self.peek().kind else {
            return None;
        };
        match symbol {
            Symbol::EqualEqual => Some(BinaryOp::Eq),
            Symbol::Greater => Some(BinaryOp::Gt),
            Symbol::GreaterEqual => Some(BinaryOp::Ge),
            Symbol::Less => Some(BinaryOp::Lt),
            Symbol::LessEqual => Some(BinaryOp::Le),
            Symbol::NotEqual => Some(BinaryOp::Ne),
            Symbol::AndAnd
            | Symbol::Arrow
            | Symbol::At
            | Symbol::Bang
            | Symbol::Dot
            | Symbol::EqualTilde
            | Symbol::Equals
            | Symbol::LParen
            | Symbol::Minus
            | Symbol::OrOr
            | Symbol::Percent
            | Symbol::Pipe
            | Symbol::Plus
            | Symbol::Question
            | Symbol::RParen
            | Symbol::Slash
            | Symbol::Star => None,
        }
    }

    fn parse_sum(&mut self) -> Result<Expr, SyntaxError> {
        let mut lhs = self.parse_product()?;
        loop {
            let op = if self.eat_symbol(Symbol::Plus) {
                BinaryOp::Add
            } else if self.eat_symbol(Symbol::Minus) {
                BinaryOp::Sub
            } else {
                return Ok(lhs);
            };
            let rhs = self.parse_product()?;
            lhs = binary(op, lhs, rhs);
        }
    }

    fn parse_product(&mut self) -> Result<Expr, SyntaxError> {
        let mut lhs = self.parse_unary()?;
        loop {
            let op = if self.eat_symbol(Symbol::Star) {
                BinaryOp::Mul
            } else if self.eat_symbol(Symbol::Slash) {
                BinaryOp::Div
            } else if self.eat_symbol(Symbol::Percent) {
                BinaryOp::Rem
            } else {
                return Ok(lhs);
            };
            let rhs = self.parse_unary()?;
            lhs = binary(op, lhs, rhs);
        }
    }

    fn parse_unary(&mut self) -> Result<Expr, SyntaxError> {
        let start = self.peek().span;
        let op = if self.eat_symbol(Symbol::Minus) {
            UnaryOp::Neg
        } else if self.eat_symbol(Symbol::Bang) {
            UnaryOp::Not
        } else {
            return self.parse_atom();
        };
        let operand = self.parse_nested(1, start, Self::parse_unary)?;
        Ok(unary(op, start, operand))
    }

    fn parse_atom(&mut self) -> Result<Expr, SyntaxError> {
        let token = self.peek().clone();
        if let TokenKind::Ident(name) = &token.kind {
            self.bump();
            if name == IT_KEYWORD {
                let it = Expr::new(ExprKind::It, token.span);
                return self.parse_every(it);
            }
            if name == INF_NAME && self.peek().kind != TokenKind::Symbol(Symbol::Dot) {
                let infinity = ValueKind::Typed(TypedValue::Infinity(Infinity::Positive));
                return Ok(Expr::new(ExprKind::Literal(infinity), token.span));
            }
            if self.peek().kind == TokenKind::Symbol(Symbol::LParen) {
                return self.parse_call(name.clone(), token.span);
            }
            let reference = self.parse_reference(name.clone(), token.span)?;
            return self.parse_every(reference);
        }
        if self.eat_symbol(Symbol::LParen) {
            let inner = self.parse_nested(1, token.span, Self::parse_expr)?;
            self.expect(&TokenKind::Symbol(Symbol::RParen))?;
            return Ok(inner);
        }
        let literal = match &token.kind {
            TokenKind::Literal(ValueKind::Hole(_)) => None,
            TokenKind::Literal(kind) => Some(kind.clone()),
            TokenKind::String(text) => Some(ValueKind::String(text.clone())),
            TokenKind::Colon
            | TokenKind::Comma
            | TokenKind::Eof
            | TokenKind::Ident(_)
            | TokenKind::LBrace
            | TokenKind::LBracket
            | TokenKind::Newline
            | TokenKind::RBrace
            | TokenKind::RBracket
            | TokenKind::SchemaDirective(_)
            | TokenKind::VersionDirective(_)
            | TokenKind::Symbol(_)
            | TokenKind::Template(_) => None,
        };
        let Some(kind) = literal else {
            return Err(unexpected_token("an expression", &token));
        };
        self.bump();
        Ok(Expr::new(ExprKind::Literal(kind), token.span))
    }

    fn parse_call(&mut self, name: String, start: Span) -> Result<Expr, SyntaxError> {
        if let Some(quantifier) = Quantifier::from_name(&name) {
            return self.parse_quantified(quantifier, start);
        }
        self.expect(&TokenKind::Symbol(Symbol::LParen))?;
        let mut args = Vec::new();
        while self.peek().kind != TokenKind::Symbol(Symbol::RParen) {
            args.push(self.parse_nested(1, start, Self::parse_expr)?);
            if !matches!(self.peek().kind, TokenKind::Comma) {
                break;
            }
            self.bump();
        }
        let close = self.expect(&TokenKind::Symbol(Symbol::RParen))?;
        let span = start.to(close);
        // Any other name may be a definition, here or in an imported file;
        // schema validation reports one that is not.
        let Some(function) = Function::from_name(&name) else {
            return Ok(Expr::new(ExprKind::Apply(ApplyExpr { args, name }), span));
        };
        if args.len() != function.arity() {
            let count = WrongArgumentCount {
                expected: function.arity(),
                found: args.len(),
                function: name,
            };
            return Err(SyntaxError::new(
                SyntaxErrorKind::WrongArgumentCount(count),
                span,
            ));
        }
        Ok(Expr::new(ExprKind::Call(CallExpr { args, function }), span))
    }

    /// `all(x in xs: body)`: a name for each item, `in`, the items, `:`,
    /// and the body.
    fn parse_quantified(
        &mut self,
        quantifier: Quantifier,
        start: Span,
    ) -> Result<Expr, SyntaxError> {
        self.expect(&TokenKind::Symbol(Symbol::LParen))?;
        let var_token = self.bump();
        let var = match var_token.kind {
            TokenKind::Ident(var)
                if ![IT_KEYWORD, PARENT_KEYWORD, ROOT_KEYWORD].contains(&&*var) =>
            {
                var
            }
            _ => return Err(unexpected_token("a name for each item", &var_token)),
        };
        if !self.eat_keyword(IN_KEYWORD) {
            let found = self.peek().clone();
            return Err(unexpected_token("`in`", &found));
        }
        let items = self.parse_nested(1, start, Self::parse_expr)?;
        self.expect(&TokenKind::Colon)?;
        let body = self.parse_nested(1, start, Self::parse_expr)?;
        let close = self.expect(&TokenKind::Symbol(Symbol::RParen))?;
        let quantified = QuantifiedExpr {
            body: Box::new(body),
            items: Box::new(items),
            quantifier,
            var,
        };
        Ok(Expr::new(ExprKind::Quantified(quantified), start.to(close)))
    }

    /// `name`, `parent.name`, or `root.a.b`, with dots between segments.
    /// `base[*]` and the steps after it, when `[*]` follows; `base` alone
    /// otherwise.
    fn parse_every(&mut self, base: Expr) -> Result<Expr, SyntaxError> {
        if !self.at_every() {
            return Ok(base);
        }
        let mut span = base.span;
        let mut steps = Vec::new();
        loop {
            if self.at_every() {
                self.bump();
                self.bump();
                span = span.to(self.bump().span);
                steps.push(EveryStep::Each);
            } else if self.eat_symbol(Symbol::Dot) {
                let token = self.bump();
                let (TokenKind::Ident(field) | TokenKind::String(field)) = token.kind else {
                    return Err(unexpected_token("a field name after `.`", &token));
                };
                span = span.to(token.span);
                steps.push(EveryStep::Field(field));
            } else {
                break;
            }
        }
        steps.remove(0);
        let every = EveryExpr {
            base: Box::new(base),
            steps,
        };
        Ok(Expr::new(ExprKind::Every(every), span))
    }

    /// Whether the next tokens are `[*]`.
    fn at_every(&self) -> bool {
        matches!(
            self.tokens
                .get(self.pos..self.pos + 3)
                .map(|tokens| tokens.iter().map(|token| &token.kind).collect::<Vec<_>>())
                .as_deref(),
            Some([
                TokenKind::LBracket,
                TokenKind::Symbol(Symbol::Star),
                TokenKind::RBracket
            ])
        )
    }

    fn parse_reference(&mut self, first: String, start: Span) -> Result<Expr, SyntaxError> {
        let mut segments = vec![first];
        let mut span = start;
        while self.eat_symbol(Symbol::Dot) {
            let token = self.bump();
            let (TokenKind::Ident(segment) | TokenKind::String(segment)) = token.kind else {
                return Err(unexpected_token("a field name after `.`", &token));
            };
            segments.push(segment);
            span = span.to(token.span);
        }
        let (base, skip) = if segments[0] == ROOT_KEYWORD {
            (ReferenceBase::Root, 1)
        } else {
            let parents = segments.iter().take_while(|s| *s == PARENT_KEYWORD).count();
            (ReferenceBase::Record(parents), parents)
        };
        let fields = segments.split_off(skip);
        if fields.is_empty() {
            let found = self.peek().clone();
            return Err(unexpected_token("`.` and a field name", &found));
        }
        let reference = Reference { base, fields };
        Ok(Expr::new(ExprKind::Reference(reference), span))
    }
}

// ========================================================================
// Helpers
// ========================================================================

fn binary(op: BinaryOp, lhs: Expr, rhs: Expr) -> Expr {
    let span = lhs.span.to(rhs.span);
    let kind = ExprKind::Binary(BinaryExpr {
        lhs: Box::new(lhs),
        op,
        rhs: Box::new(rhs),
    });
    Expr::new(kind, span)
}

fn unary(op: UnaryOp, start: Span, operand: Expr) -> Expr {
    let span = start.to(operand.span);
    let kind = ExprKind::Unary(UnaryExpr {
        op,
        operand: Box::new(operand),
    });
    Expr::new(kind, span)
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use crate::schema::Schema;
    use crate::value::{Format, Source, SourceMap};

    use super::super::schema::parse_schema;
    use super::*;

    fn parse(text: &str) -> Result<Schema, SyntaxError> {
        let mut sources = SourceMap::new();
        let id = sources.add(Source::new("test.schema.darl", Format::Darl, text));
        parse_schema(id, text)
    }

    /// Writes an expression as fully parenthesized text, to check structure.
    fn show(expr: &Expr) -> String {
        match &expr.kind {
            ExprKind::Binary(binary) => {
                format!(
                    "({} {} {})",
                    show(&binary.lhs),
                    binary.op.text(),
                    show(&binary.rhs)
                )
            }
            ExprKind::Apply(apply) => {
                let args: Vec<String> = apply.args.iter().map(show).collect();
                format!("{}({})", apply.name, args.join(", "))
            }
            ExprKind::Call(call) => {
                let args: Vec<String> = call.args.iter().map(show).collect();
                format!("{}({})", call.function, args.join(", "))
            }
            ExprKind::It => IT_KEYWORD.to_owned(),
            ExprKind::Literal(kind) => format!("{kind:?}"),
            ExprKind::Quantified(quantified) => format!(
                "{}({} in {}: {})",
                quantified.quantifier.name(),
                quantified.var,
                show(&quantified.items),
                show(&quantified.body)
            ),
            ExprKind::Reference(reference) => format!("{:?}{:?}", reference.base, reference.fields),
            ExprKind::Every(every) => format!("{}[*]{:?}", show(&every.base), every.steps),
            ExprKind::Unary(unary) => format!("({:?} {})", unary.op, show(&unary.operand)),
        }
    }

    fn predicate(src: &str) -> String {
        let schema = parse(&format!("x: Int where {src}")).unwrap_or_else(|e| panic!("{src}: {e}"));
        show(schema.root.fields["x"].predicate.as_ref().unwrap())
    }

    #[test]
    fn test_parse_schema_applies_operator_precedence() {
        assert_eq!(
            predicate("a + b * c < d && !e ==> f || g"),
            "((((Record(0)[\"a\"] + (Record(0)[\"b\"] * Record(0)[\"c\"])) < Record(0)[\"d\"]) && (Not Record(0)[\"e\"])) ==> (Record(0)[\"f\"] || Record(0)[\"g\"]))"
        );
        assert_eq!(
            predicate("a ==> b ==> c"),
            "(Record(0)[\"a\"] ==> (Record(0)[\"b\"] ==> Record(0)[\"c\"]))"
        );
        assert_eq!(predicate("- -it"), "(Neg (Neg it))");
    }

    #[test]
    fn test_parse_schema_expands_chained_comparisons() {
        assert_eq!(
            predicate("1 <= it < 10"),
            "((Int(1) <= it) && (it < Int(10)))"
        );
    }

    #[test]
    fn test_parse_schema_reads_reference_bases() {
        assert_eq!(predicate("parent.parent.port"), "Record(2)[\"port\"]");
        assert_eq!(
            predicate("root.server.\"max-port\""),
            "Root[\"server\", \"max-port\"]"
        );
        assert!(parse("x: Int where parent").is_err());
    }
}
