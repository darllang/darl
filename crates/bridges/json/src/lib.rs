//! JSON (RFC 8259) both ways: JSON text into the IR under rules J1 to J10,
//! keeping every number exact and rejecting duplicate keys, and the IR back
//! out as plain JSON, in `write`. In template mode, `${...}` in strings are
//! holes (rule J10).
//!
//! The mapping rules are specified in `docs/spec.md`.

mod write;

use std::ops::RangeInclusive;

use darl_core::diagnostic::codes::{NESTING_TOO_DEEP, NUMBER_TOO_LONG};
use darl_core::diagnostic::{Code, Diagnostic, Label, Read};
use darl_core::value::limits::{MAX_NESTING_DEPTH, MAX_NUMBER_DIGITS};
use darl_core::value::{
    BigInt, Decimal, Format, Member, Object, Provenance, RuleId, SourceId, Span, Value, ValueKind,
    read_templates,
};
use indexmap::IndexMap;
use indexmap::map::Entry;

pub use self::write::{object_to_json, to_json, write_json};

// ========================================================================
// Constants
// ========================================================================

/// Rule J1: JSON object to Object.
pub const J1_OBJECT: RuleId = RuleId::new(Format::Json, 1);
/// Rule J2: JSON array to List.
pub const J2_ARRAY: RuleId = RuleId::new(Format::Json, 2);
/// Rule J3: JSON string to String; a schema may type it further.
pub const J3_STRING: RuleId = RuleId::new(Format::Json, 3);
/// Rule J4: Integer of any size to Int.
pub const J4_INTEGER: RuleId = RuleId::new(Format::Json, 4);
/// Rule J5: Number with a fraction or exponent to an exact Decimal.
pub const J5_DECIMAL: RuleId = RuleId::new(Format::Json, 5);
/// Rule J6: Exponent beyond 64 bits: rejected.
pub const J6_EXPONENT_OVERFLOW: RuleId = RuleId::new(Format::Json, 6);
/// Rule J7: `true` or `false` to Bool.
pub const J7_BOOLEAN: RuleId = RuleId::new(Format::Json, 7);
/// Rule J8: `null` to Null.
pub const J8_NULL: RuleId = RuleId::new(Format::Json, 8);
/// Rule J9: Duplicate key in one object: rejected.
pub const J9_DUPLICATE_KEY: RuleId = RuleId::new(Format::Json, 9);
/// Rule J10: string containing `${`, in template mode, to Hole or Template.
pub const J10_TEMPLATE: RuleId = RuleId::new(Format::Json, 10);

/// Every rule this front-end implements, checked against the rule table.
pub const RULES: [RuleId; 10] = [
    J1_OBJECT,
    J2_ARRAY,
    J3_STRING,
    J4_INTEGER,
    J5_DECIMAL,
    J6_EXPONENT_OVERFLOW,
    J7_BOOLEAN,
    J8_NULL,
    J9_DUPLICATE_KEY,
    J10_TEMPLATE,
];

/// Malformed JSON that no translation rule covers.
pub const SYNTAX_CODE: Code = Code::new(1100, "json-syntax");
/// Reported under rule J6.
pub const EXPONENT_OVERFLOW_CODE: Code = Code::new(1106, "json-exponent-overflow");
/// Reported under rule J9.
pub const DUPLICATE_KEY_CODE: Code = Code::new(1109, "json-duplicate-key");
/// Reported under rule J10, for a malformed hole.
pub const TEMPLATE_CODE: Code = Code::new(1110, "json-template");

/// Every code this crate reports, in order.
pub const CODES: &[Code] = &[
    SYNTAX_CODE,
    EXPONENT_OVERFLOW_CODE,
    DUPLICATE_KEY_CODE,
    TEMPLATE_CODE,
];

const BYTE_ORDER_MARK: &str = "\u{feff}";
const HEX_RADIX: u32 = 16;
const UNICODE_ESCAPE_DIGITS: usize = 4;
const HIGH_SURROGATES: RangeInclusive<u32> = 0xD800..=0xDBFF;
const LOW_SURROGATES: RangeInclusive<u32> = 0xDC00..=0xDFFF;
const SURROGATE_BASE: u32 = 0x1_0000;
const SURROGATE_SHIFT: u32 = 10;
const FIRST_PRINTABLE: u8 = 0x20;

// ========================================================================
// Data Structures
// ========================================================================

struct Parser<'a> {
    depth: usize,
    pos: usize,
    /// Problems read past, each leaving the first value or a placeholder.
    problems: Vec<Diagnostic>,
    source: SourceId,
    text: &'a str,
}

// ========================================================================
// Entry Point
// ========================================================================

/// Like `parse_json`, in template mode: `${NAME}` and `${root.path}` in strings
/// are holes and `$$` is a literal `$` (rule J10).
pub fn parse_json_template(source: SourceId, text: &str) -> Result<Value, Diagnostic> {
    read_json_template(source, text)?.into_strict()
}

/// Translates a JSON document; the first problem found is returned as a diagnostic.
pub fn parse_json(source: SourceId, text: &str) -> Result<Value, Diagnostic> {
    read_json(source, text)?.into_strict()
}

/// Like `read_json`, in template mode (rule J10).
pub fn read_json_template(source: SourceId, text: &str) -> Result<Read<Value>, Diagnostic> {
    let read = read_json(source, text)?;
    let value = read_templates(&read.value, J10_TEMPLATE).map_err(|error| {
        Diagnostic::error(TEMPLATE_CODE, format!("invalid template string: {error}"))
            .with_label(Label::at(error.provenance))
    })?;
    Ok(read.map(|_| value))
}

/// Translates a JSON document, reading past the values rules J6 and J9
/// reject: a duplicate key keeps its first value, and an exponent too large
/// leaves a placeholder. Only malformed JSON stops it.
pub fn read_json(source: SourceId, text: &str) -> Result<Read<Value>, Diagnostic> {
    let mut parser = Parser::new(source, text);
    if text.starts_with(BYTE_ORDER_MARK) {
        parser.pos = BYTE_ORDER_MARK.len();
    }
    parser.skip_whitespace();
    let value = parser.parse_value()?;
    parser.skip_whitespace();
    if parser.pos < text.len() {
        return Err(parser.syntax_error_here("unexpected text after the JSON value"));
    }
    Ok(Read {
        problems: parser.problems,
        value,
    })
}

// ========================================================================
// Parser
// ========================================================================

impl<'a> Parser<'a> {
    fn new(source: SourceId, text: &'a str) -> Self {
        Self {
            depth: 0,
            pos: 0,
            problems: Vec::new(),
            source,
            text,
        }
    }

    // --------------------------------------------------------------
    // Values
    // --------------------------------------------------------------

    fn parse_value(&mut self) -> Result<Value, Diagnostic> {
        match self.peek() {
            Some(b'{') => self.parse_object(),
            Some(b'[') => self.parse_array(),
            Some(b'"') => {
                let (text, span) = self.parse_string()?;
                Ok(self.value(ValueKind::String(text), span, J3_STRING))
            }
            Some(b'-' | b'0'..=b'9') => self.parse_number(),
            Some(b't') => self.parse_keyword("true", ValueKind::Bool(true), J7_BOOLEAN),
            Some(b'f') => self.parse_keyword("false", ValueKind::Bool(false), J7_BOOLEAN),
            Some(b'n') => self.parse_keyword("null", ValueKind::Null, J8_NULL),
            Some(_) | None => Err(self.syntax_error_here("expected a JSON value")),
        }
    }

    fn parse_object(&mut self) -> Result<Value, Diagnostic> {
        let start = self.pos;
        self.enter_nesting()?;
        self.pos += 1;
        let mut members: IndexMap<String, Member> = IndexMap::new();
        self.skip_whitespace();
        if self.peek() != Some(b'}') {
            loop {
                self.skip_whitespace();
                if self.peek() != Some(b'"') {
                    return Err(self.syntax_error_here("expected a string key"));
                }
                let (key, key_span) = self.parse_string()?;
                self.skip_whitespace();
                self.expect(b':', "expected `:` after the key")?;
                self.skip_whitespace();
                let value = self.parse_value()?;
                let key_provenance = Provenance::new(self.source, key_span, J1_OBJECT);
                self.insert_member(&mut members, key, key_provenance, value);
                self.skip_whitespace();
                if !self.parse_separator(b'}')? {
                    break;
                }
            }
        }
        self.expect(b'}', "expected `,` or `}`")?;
        self.depth -= 1;
        let object: Object = members.into_iter().collect();
        let span = Span::new(start, self.pos);
        Ok(self.value(ValueKind::Object(object), span, J1_OBJECT))
    }

    /// A key seen twice keeps its first value, and the second is reported.
    fn insert_member(
        &mut self,
        members: &mut IndexMap<String, Member>,
        key: String,
        key_provenance: Provenance,
        value: Value,
    ) {
        match members.entry(key) {
            Entry::Occupied(entry) => {
                let first = entry.get().key_provenance;
                let message = format!("duplicate key `{}`", entry.key());
                self.problems.push(
                    Diagnostic::error(DUPLICATE_KEY_CODE, message)
                        .with_label(Label::at(key_provenance).with_message("defined again here"))
                        .with_label(Label::at(first).with_message("first defined here"))
                        .with_note("rule J9: JSON readers disagree on which value wins"),
                );
            }
            Entry::Vacant(entry) => {
                entry.insert(Member::new(key_provenance, value));
            }
        }
    }

    fn parse_array(&mut self) -> Result<Value, Diagnostic> {
        let start = self.pos;
        self.enter_nesting()?;
        self.pos += 1;
        let mut items = Vec::new();
        self.skip_whitespace();
        if self.peek() != Some(b']') {
            loop {
                self.skip_whitespace();
                items.push(self.parse_value()?);
                self.skip_whitespace();
                if !self.parse_separator(b']')? {
                    break;
                }
            }
        }
        self.expect(b']', "expected `,` or `]`")?;
        self.depth -= 1;
        let span = Span::new(start, self.pos);
        Ok(self.value(ValueKind::List(items), span, J2_ARRAY))
    }

    /// Consumes a `,` and reports whether another element follows; a comma
    /// directly before `close` is a trailing comma, which JSON forbids.
    fn parse_separator(&mut self, close: u8) -> Result<bool, Diagnostic> {
        if self.peek() != Some(b',') {
            return Ok(false);
        }
        let comma = self.pos;
        self.pos += 1;
        self.skip_whitespace();
        if self.peek() == Some(close) {
            let span = Span::new(comma, comma + 1);
            return Err(self.syntax_error("trailing commas are not allowed in JSON", span));
        }
        Ok(true)
    }

    fn parse_keyword(
        &mut self,
        keyword: &str,
        kind: ValueKind,
        rule: RuleId,
    ) -> Result<Value, Diagnostic> {
        let start = self.pos;
        if !self.text[start..].starts_with(keyword) {
            return Err(self.syntax_error_here("expected a JSON value"));
        }
        self.pos += keyword.len();
        Ok(self.value(kind, Span::new(start, self.pos), rule))
    }

    // --------------------------------------------------------------
    // Numbers
    // --------------------------------------------------------------

    /// `-? (0 | [1-9][0-9]*) (. [0-9]+)? ([eE] [+-]? [0-9]+)?`
    fn parse_number(&mut self) -> Result<Value, Diagnostic> {
        let start = self.pos;
        self.eat(b'-');
        match self.peek() {
            Some(b'0') => self.pos += 1,
            Some(b'1'..=b'9') => self.eat_digits(),
            Some(_) | None => return Err(self.syntax_error_here("expected a digit")),
        }
        let mut is_integer = true;
        if self.eat(b'.') {
            is_integer = false;
            self.expect_digits("expected a digit after `.`")?;
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            is_integer = false;
            self.pos += 1;
            if !self.eat(b'+') {
                self.eat(b'-');
            }
            self.expect_digits("expected a digit in the exponent")?;
        }
        let span = Span::new(start, self.pos);
        let text = &self.text[start..self.pos];
        if text.bytes().filter(u8::is_ascii_digit).count() > MAX_NUMBER_DIGITS {
            let message = format!("number has more than {MAX_NUMBER_DIGITS} digits");
            return Err(Diagnostic::error(NUMBER_TOO_LONG, message)
                .with_label(Label::new(self.source, span)));
        }
        if is_integer {
            let int: BigInt = text.parse().expect("the integer grammar was checked");
            return Ok(self.value(ValueKind::Int(int), span, J4_INTEGER));
        }
        match text.parse::<Decimal>() {
            Ok(decimal) => Ok(self.value(ValueKind::Decimal(decimal), span, J5_DECIMAL)),
            Err(_) => {
                self.problems.push(
                    Diagnostic::error(EXPONENT_OVERFLOW_CODE, "exponent is too large to represent")
                        .with_label(Label::new(self.source, span))
                        .with_note("rule J6: exponents must fit in 64 bits"),
                );
                let provenance = Provenance::new(self.source, span, J6_EXPONENT_OVERFLOW);
                Ok(Value::rejected(provenance))
            }
        }
    }

    fn eat_digits(&mut self) {
        while self.peek().is_some_and(|b| b.is_ascii_digit()) {
            self.pos += 1;
        }
    }

    fn expect_digits(&mut self, message: &str) -> Result<(), Diagnostic> {
        if !self.peek().is_some_and(|b| b.is_ascii_digit()) {
            return Err(self.syntax_error_here(message));
        }
        self.eat_digits();
        Ok(())
    }

    // --------------------------------------------------------------
    // Strings
    // --------------------------------------------------------------

    /// Returns the decoded text and the span including both quotes.
    fn parse_string(&mut self) -> Result<(String, Span), Diagnostic> {
        let start = self.pos;
        self.pos += 1;
        let mut text = String::new();
        let mut run_start = self.pos;
        loop {
            match self.peek() {
                None => {
                    let span = Span::new(start, self.pos);
                    return Err(self.syntax_error("unterminated string", span));
                }
                Some(b'"') => {
                    text.push_str(&self.text[run_start..self.pos]);
                    self.pos += 1;
                    return Ok((text, Span::new(start, self.pos)));
                }
                Some(b'\\') => {
                    text.push_str(&self.text[run_start..self.pos]);
                    text.push(self.parse_escape()?);
                    run_start = self.pos;
                }
                Some(byte) if byte < FIRST_PRINTABLE => {
                    let message = "control characters must be escaped in JSON strings";
                    return Err(self.syntax_error_here(message));
                }
                Some(_) => self.pos += 1,
            }
        }
    }

    fn parse_escape(&mut self) -> Result<char, Diagnostic> {
        let start = self.pos;
        self.pos += 1;
        let escaped = match self.peek() {
            Some(b'"') => '"',
            Some(b'\\') => '\\',
            Some(b'/') => '/',
            Some(b'b') => '\u{8}',
            Some(b'f') => '\u{c}',
            Some(b'n') => '\n',
            Some(b'r') => '\r',
            Some(b't') => '\t',
            Some(b'u') => return self.parse_unicode_escape(start),
            Some(_) | None => {
                // The span covers the whole character after `\`, which may be wide.
                let width = self.text[self.pos..]
                    .chars()
                    .next()
                    .map_or(0, char::len_utf8);
                let span = Span::new(start, self.pos + width);
                return Err(self.syntax_error("invalid escape sequence", span));
            }
        };
        self.pos += 1;
        Ok(escaped)
    }

    /// Reads `\uXXXX`, joining a surrogate pair into one character.
    fn parse_unicode_escape(&mut self, start: usize) -> Result<char, Diagnostic> {
        let high = self.parse_hex_code(start)?;
        let code = if HIGH_SURROGATES.contains(&high) {
            if !self.text[self.pos..].starts_with("\\u") {
                return Err(self.unpaired_surrogate(start));
            }
            self.pos += 1;
            let low = self.parse_hex_code(start)?;
            if !LOW_SURROGATES.contains(&low) {
                return Err(self.unpaired_surrogate(start));
            }
            SURROGATE_BASE
                + ((high - HIGH_SURROGATES.start()) << SURROGATE_SHIFT)
                + (low - LOW_SURROGATES.start())
        } else {
            high
        };
        char::from_u32(code).ok_or_else(|| self.unpaired_surrogate(start))
    }

    /// Reads the `uXXXX` after a backslash.
    fn parse_hex_code(&mut self, start: usize) -> Result<u32, Diagnostic> {
        self.pos += 1;
        let digits = self
            .text
            .get(self.pos..self.pos + UNICODE_ESCAPE_DIGITS)
            .filter(|digits| digits.bytes().all(|b| b.is_ascii_hexdigit()));
        let Some(digits) = digits else {
            let span = Span::new(start, self.pos);
            return Err(self.syntax_error("expected four hex digits after `\\u`", span));
        };
        self.pos += UNICODE_ESCAPE_DIGITS;
        Ok(u32::from_str_radix(digits, HEX_RADIX).expect("four hex digits were checked"))
    }

    fn unpaired_surrogate(&self, start: usize) -> Diagnostic {
        let span = Span::new(start, self.pos);
        self.syntax_error("unpaired UTF-16 surrogate in `\\u` escape", span)
    }

    // --------------------------------------------------------------
    // Cursor
    // --------------------------------------------------------------

    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.pos).copied()
    }

    fn eat(&mut self, byte: u8) -> bool {
        let is_match = self.peek() == Some(byte);
        if is_match {
            self.pos += 1;
        }
        is_match
    }

    fn expect(&mut self, byte: u8, message: &str) -> Result<(), Diagnostic> {
        if self.eat(byte) {
            Ok(())
        } else {
            Err(self.syntax_error_here(message))
        }
    }

    fn skip_whitespace(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.pos += 1;
        }
    }

    fn enter_nesting(&mut self) -> Result<(), Diagnostic> {
        if self.depth >= MAX_NESTING_DEPTH {
            let message = format!("nesting is deeper than {MAX_NESTING_DEPTH} levels");
            let span = Span::new(self.pos, self.pos + 1);
            return Err(Diagnostic::error(NESTING_TOO_DEEP, message)
                .with_label(Label::new(self.source, span)));
        }
        self.depth += 1;
        Ok(())
    }

    // --------------------------------------------------------------
    // Results
    // --------------------------------------------------------------

    fn value(&self, kind: ValueKind, span: Span, rule: RuleId) -> Value {
        Value::new(kind, Provenance::new(self.source, span, rule))
    }

    fn syntax_error(&self, message: &str, span: Span) -> Diagnostic {
        Diagnostic::error(SYNTAX_CODE, message).with_label(Label::new(self.source, span))
    }

    /// Points at the character under the cursor, or the end of input.
    fn syntax_error_here(&self, message: &str) -> Diagnostic {
        let width = self.text[self.pos..]
            .chars()
            .next()
            .map_or(0, char::len_utf8);
        let found = self.text[self.pos..]
            .chars()
            .next()
            .map_or_else(|| "end of input".to_owned(), |c| format!("`{c}`"));
        self.syntax_error(
            &format!("{message}, found {found}"),
            Span::new(self.pos, self.pos + width),
        )
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use darl_core::value::{Source, SourceMap};

    use super::*;

    fn parse(text: &str) -> Result<Value, Diagnostic> {
        let mut sources = SourceMap::new();
        let id = sources.add(Source::new("test.json", Format::Json, text));
        parse_json(id, text)
    }

    #[test]
    fn test_parse_json_spans_a_wide_character_after_a_bad_escape_whole() {
        let text = "{\"a\": \"\\é\"}";
        let error = parse(text).unwrap_err();
        let span = error.labels[0].span;
        assert_eq!(&text[span.start..span.end], "\\é");
    }

    fn object(text: &str) -> Object {
        match parse(text).unwrap().kind {
            ValueKind::Object(object) => object,
            other => panic!("expected an object, got {other:?}"),
        }
    }

    #[test]
    fn test_parse_json_keeps_numbers_exact_and_tags_rules() {
        let object =
            object(r#"{"big": 123456789012345678901234567890, "tenth": 0.1, "e": -6.02E+23}"#);
        let big = &object.get("big").unwrap().value;
        assert_eq!(big.provenance.rule, J4_INTEGER);
        assert!(
            matches!(&big.kind, ValueKind::Int(n) if n.to_string() == "123456789012345678901234567890")
        );
        let tenth = &object.get("tenth").unwrap().value;
        assert_eq!(tenth.provenance.rule, J5_DECIMAL);
        assert!(matches!(&tenth.kind, ValueKind::Decimal(d) if d.to_string() == "0.1"));
        let e = &object.get("e").unwrap().value;
        assert!(matches!(&e.kind, ValueKind::Decimal(d) if d.to_string() == "-6.02e23"));
    }

    #[test]
    fn test_parse_json_reports_duplicate_keys_at_both_places() {
        let text = r#"{"port": 1, "port": 2}"#;
        let diagnostic = parse(text).unwrap_err();
        assert_eq!(diagnostic.code, DUPLICATE_KEY_CODE);
        let spans: Vec<&str> = diagnostic
            .labels
            .iter()
            .map(|label| &text[label.span.start..label.span.end])
            .collect();
        assert_eq!(spans, [r#""port""#, r#""port""#]);
        assert!(diagnostic.labels[0].span.start > diagnostic.labels[1].span.start);
    }

    #[test]
    fn test_parse_json_decodes_escapes_and_surrogate_pairs() {
        let object = object(r#"{"s": "a\"\\\/\né😀"}"#);
        let value = &object.get("s").unwrap().value;
        assert_eq!(
            value.kind,
            ValueKind::String("a\"\\/\né\u{1F600}".to_owned())
        );
        assert_eq!(value.provenance.rule, J3_STRING);
    }

    #[test]
    fn test_parse_json_rejects_malformed_input() {
        let invalid = [
            "",
            "{",
            r#"{"a" 1}"#,
            r#"{"a": 1,}"#,
            "[1, 2,]",
            "[1 2]",
            "01",
            "1.",
            ".5",
            "-",
            "1e",
            "+1",
            "tru",
            "NaN",
            r#""\x""#,
            r#""\ud83d""#,
            r#""\ude00""#,
            "\"tab\there\"",
            "\"open",
            "{a: 1}",
            "1 2",
        ];
        for text in invalid {
            let diagnostic = parse(text).expect_err(text);
            assert_eq!(
                diagnostic.code, SYNTAX_CODE,
                "`{text}`: {}",
                diagnostic.message
            );
        }
    }

    #[test]
    fn test_parse_json_enforces_limits() {
        let deep = "[".repeat(MAX_NESTING_DEPTH + 1);
        assert_eq!(parse(&deep).unwrap_err().code, NESTING_TOO_DEEP);
        let within = format!(
            "{}{}",
            "[".repeat(MAX_NESTING_DEPTH),
            "]".repeat(MAX_NESTING_DEPTH)
        );
        assert!(parse(&within).is_ok());
        let long = "1".repeat(MAX_NUMBER_DIGITS + 1);
        assert_eq!(parse(&long).unwrap_err().code, NUMBER_TOO_LONG);
        let huge_exponent = "1e99999999999999999999";
        assert_eq!(
            parse(huge_exponent).unwrap_err().code,
            EXPONENT_OVERFLOW_CODE
        );
    }

    #[test]
    fn test_parse_json_accepts_a_byte_order_mark_and_any_root() {
        assert!(matches!(
            parse("\u{feff} [] ").unwrap().kind,
            ValueKind::List(_)
        ));
        assert_eq!(parse("null").unwrap().kind, ValueKind::Null);
    }
}
