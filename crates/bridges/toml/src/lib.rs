//! TOML front-end (TOML 1.1): translates TOML text into the IR under rules
//! T1 to T15. Floats and datetimes are read from their source text, so every
//! written digit survives; the parser's own `f64` and nanoseconds are not used.
//! In template mode, `${...}` in strings are holes (rule T14). The IR goes
//! back out as TOML in `write`.
//!
//! The mapping rules are specified in `docs/spec.md`.

mod write;

use std::ops::Range;
use std::str::FromStr;

use darl_core::diagnostic::codes::{NESTING_TOO_DEEP, NUMBER_TOO_LONG};
use darl_core::diagnostic::{Code, Diagnostic, Label, Read};
use darl_core::value::limits::{MAX_NESTING_DEPTH, MAX_NUMBER_DIGITS};
use darl_core::value::{
    BigInt, Date, DateTime, Decimal, Format, Infinity, Member, Object, Provenance, RuleId,
    SourceId, Span, Time, TypedValue, Value, ValueKind, read_templates,
};
use toml_edit::{ArrayOfTables, Document, InlineTable, Item, Table, Value as TomlValue};

pub use self::write::write_toml;

// ========================================================================
// Constants
// ========================================================================

/// Rule T1: table or inline table to Object.
pub const T1_TABLE: RuleId = RuleId::new(Format::Toml, 1);
/// Rule T2: dotted key to nested Object.
pub const T2_DOTTED_KEY: RuleId = RuleId::new(Format::Toml, 2);
/// Rule T3: array to List.
pub const T3_ARRAY: RuleId = RuleId::new(Format::Toml, 3);
/// Rule T4: array of tables to List of Object.
pub const T4_ARRAY_OF_TABLES: RuleId = RuleId::new(Format::Toml, 4);
/// Rule T5: string, any of the four forms, to String; a schema may type it further.
pub const T5_STRING: RuleId = RuleId::new(Format::Toml, 5);
/// Rule T6: integer, any radix, to Int.
pub const T6_INTEGER: RuleId = RuleId::new(Format::Toml, 6);
/// Rule T7: finite float to an exact Decimal, as written.
pub const T7_FLOAT: RuleId = RuleId::new(Format::Toml, 7);
/// Rule T8: `nan`: rejected.
pub const T8_NOT_A_NUMBER: RuleId = RuleId::new(Format::Toml, 8);
/// Rule T9: boolean to Bool.
pub const T9_BOOLEAN: RuleId = RuleId::new(Format::Toml, 9);
/// Rule T10: offset datetime to DateTime with its offset.
pub const T10_OFFSET_DATETIME: RuleId = RuleId::new(Format::Toml, 10);
/// Rule T11: local datetime to DateTime without an offset.
pub const T11_LOCAL_DATETIME: RuleId = RuleId::new(Format::Toml, 11);
/// Rule T12: local date to Date.
pub const T12_LOCAL_DATE: RuleId = RuleId::new(Format::Toml, 12);
/// Rule T13: local time to Time.
pub const T13_LOCAL_TIME: RuleId = RuleId::new(Format::Toml, 13);
/// Rule T14: string containing `${`, in template mode, to Hole or Template.
pub const T14_TEMPLATE: RuleId = RuleId::new(Format::Toml, 14);
/// Rule T15: `inf`, `+inf`, and `-inf` to Infinity.
pub const T15_INFINITY: RuleId = RuleId::new(Format::Toml, 15);

/// Every rule this front-end implements, checked against the rule table.
pub const RULES: [RuleId; 15] = [
    T1_TABLE,
    T2_DOTTED_KEY,
    T3_ARRAY,
    T4_ARRAY_OF_TABLES,
    T5_STRING,
    T6_INTEGER,
    T7_FLOAT,
    T8_NOT_A_NUMBER,
    T9_BOOLEAN,
    T10_OFFSET_DATETIME,
    T11_LOCAL_DATETIME,
    T12_LOCAL_DATE,
    T13_LOCAL_TIME,
    T14_TEMPLATE,
    T15_INFINITY,
];

/// Malformed TOML that no translation rule covers.
pub const SYNTAX_CODE: Code = Code::new(1200, "toml-syntax");
/// Reported under rule T8.
pub const NOT_A_NUMBER_CODE: Code = Code::new(1208, "toml-not-a-number");
/// Reported under rule T14, for a malformed hole.
pub const TEMPLATE_CODE: Code = Code::new(1214, "toml-template");

/// Every code this crate reports, in order.
pub const CODES: &[Code] = &[SYNTAX_CODE, NOT_A_NUMBER_CODE, TEMPLATE_CODE];

const DATE_LEN: usize = 10;
const DATE_TIME_SEPARATOR: char = 'T';
const SECONDS_POSITION: usize = 5;
const ZERO_SECONDS: &str = ":00";
const NAN_WORD: &str = "nan";
const INFINITY_WORD: &str = "inf";
const NEGATIVE_SIGN: char = '-';

// ========================================================================
// Data Structures
// ========================================================================

struct Converter<'a> {
    depth: usize,
    /// Problems read past, each leaving a placeholder.
    problems: Vec<Diagnostic>,
    source: SourceId,
    text: &'a str,
}

// ========================================================================
// Entry Point
// ========================================================================

/// Like `parse_toml`, in template mode: `${NAME}` and `${root.path}` in strings
/// are holes and `$$` is a literal `$` (rule T14).
pub fn parse_toml_template(source: SourceId, text: &str) -> Result<Value, Diagnostic> {
    read_toml_template(source, text)?.into_strict()
}

/// Translates a TOML document; the first problem found is returned as a diagnostic.
pub fn parse_toml(source: SourceId, text: &str) -> Result<Value, Diagnostic> {
    read_toml(source, text)?.into_strict()
}

/// Like `read_toml`, in template mode (rule T14).
pub fn read_toml_template(source: SourceId, text: &str) -> Result<Read<Value>, Diagnostic> {
    let read = read_toml(source, text)?;
    let value = read_templates(&read.value, T14_TEMPLATE).map_err(|error| {
        Diagnostic::error(TEMPLATE_CODE, format!("invalid template string: {error}"))
            .with_label(Label::at(error.provenance))
    })?;
    Ok(read.map(|_| value))
}

/// Translates a TOML document, reading past the `nan` rule T8 rejects,
/// which leaves a placeholder. Only malformed TOML stops it.
pub fn read_toml(source: SourceId, text: &str) -> Result<Read<Value>, Diagnostic> {
    let document = Document::parse(text).map_err(|error| {
        let span = error.span().map_or(Span::default(), to_span);
        Diagnostic::error(SYNTAX_CODE, error.message().to_owned())
            .with_label(Label::new(source, span))
    })?;
    let mut converter = Converter {
        depth: 0,
        problems: Vec::new(),
        source,
        text,
    };
    let value = converter.convert_table(document.as_table(), Span::new(0, text.len()))?;
    Ok(Read {
        problems: converter.problems,
        value,
    })
}

// ========================================================================
// Converter
// ========================================================================

impl Converter<'_> {
    // --------------------------------------------------------------
    // Tables and arrays
    // --------------------------------------------------------------

    fn convert_table(&mut self, table: &Table, span: Span) -> Result<Value, Diagnostic> {
        self.enter(span)?;
        let mut members = Vec::new();
        for (key, item) in table.iter() {
            let (key_node, _) = table.get_key_value(key).expect("iterated keys exist");
            let key_span = key_node.span().map_or(span, to_span);
            let Some(value) = self.convert_item(item, key_span)? else {
                continue;
            };
            let rule = value.provenance.rule;
            members.push((
                key.to_owned(),
                Member::new(self.provenance(key_span, rule), value),
            ));
        }
        self.depth -= 1;
        let rule = if table.is_dotted() {
            T2_DOTTED_KEY
        } else {
            T1_TABLE
        };
        Ok(self.value(ValueKind::Object(members.into_iter().collect()), span, rule))
    }

    fn convert_inline_table(
        &mut self,
        table: &InlineTable,
        span: Span,
    ) -> Result<Value, Diagnostic> {
        self.enter(span)?;
        let mut members = Vec::new();
        for (key, value) in table.iter() {
            let (key_node, _) = table.get_key_value(key).expect("iterated keys exist");
            let key_span = key_node.span().map_or(span, to_span);
            let value = self.convert_value(value, key_span)?;
            let rule = value.provenance.rule;
            members.push((
                key.to_owned(),
                Member::new(self.provenance(key_span, rule), value),
            ));
        }
        self.depth -= 1;
        let rule = if table.is_dotted() {
            T2_DOTTED_KEY
        } else {
            T1_TABLE
        };
        let object: Object = members.into_iter().collect();
        Ok(self.value(ValueKind::Object(object), span, rule))
    }

    /// `None` for the placeholder items TOML tables can hold.
    fn convert_item(&mut self, item: &Item, key_span: Span) -> Result<Option<Value>, Diagnostic> {
        let value = match item {
            Item::None => return Ok(None),
            Item::Value(value) => self.convert_value(value, key_span)?,
            Item::Table(table) => {
                let span = table.span().map_or(key_span, to_span);
                self.convert_table(table, span)?
            }
            Item::ArrayOfTables(tables) => self.convert_array_of_tables(tables, key_span)?,
        };
        Ok(Some(value))
    }

    fn convert_array_of_tables(
        &mut self,
        tables: &ArrayOfTables,
        key_span: Span,
    ) -> Result<Value, Diagnostic> {
        let span = tables.span().map_or(key_span, to_span);
        self.enter(span)?;
        let items = tables
            .iter()
            .map(|table| self.convert_table(table, table.span().map_or(span, to_span)))
            .collect::<Result<Vec<_>, _>>()?;
        self.depth -= 1;
        Ok(self.value(ValueKind::List(items), span, T4_ARRAY_OF_TABLES))
    }

    // --------------------------------------------------------------
    // Values
    // --------------------------------------------------------------

    fn convert_value(&mut self, value: &TomlValue, key_span: Span) -> Result<Value, Diagnostic> {
        let span = value.span().map_or(key_span, to_span);
        let raw = self.text.get(span.start..span.end).unwrap_or_default();
        match value {
            TomlValue::String(text) => {
                Ok(self.value(ValueKind::String(text.value().clone()), span, T5_STRING))
            }
            TomlValue::Integer(int) => {
                Ok(self.value(ValueKind::Int(BigInt::from(*int.value())), span, T6_INTEGER))
            }
            TomlValue::Float(_) => self.convert_float(raw, span),
            TomlValue::Boolean(b) => Ok(self.value(ValueKind::Bool(*b.value()), span, T9_BOOLEAN)),
            TomlValue::Datetime(datetime) => {
                let datetime = datetime.value();
                self.convert_datetime(
                    raw,
                    datetime.date.is_some(),
                    datetime.time.is_some(),
                    datetime.offset.is_some(),
                    span,
                )
            }
            TomlValue::Array(array) => {
                self.enter(span)?;
                let items = array
                    .iter()
                    .map(|item| self.convert_value(item, span))
                    .collect::<Result<Vec<_>, _>>()?;
                self.depth -= 1;
                Ok(self.value(ValueKind::List(items), span, T3_ARRAY))
            }
            TomlValue::InlineTable(table) => self.convert_inline_table(table, span),
        }
    }

    /// Reads the float's own text, so `0.1` and `1.50` stay exact.
    fn convert_float(&mut self, raw: &str, span: Span) -> Result<Value, Diagnostic> {
        let unsigned = raw.trim_start_matches(['+', '-']);
        if unsigned == INFINITY_WORD {
            let infinity = if raw.starts_with(NEGATIVE_SIGN) {
                Infinity::Negative
            } else {
                Infinity::Positive
            };
            let kind = ValueKind::Typed(TypedValue::Infinity(infinity));
            return Ok(self.value(kind, span, T15_INFINITY));
        }
        if unsigned == NAN_WORD {
            self.problems.push(
                Diagnostic::error(NOT_A_NUMBER_CODE, format!("`{raw}` has no Darl form"))
                    .with_label(Label::new(self.source, span))
                    .with_note(
                        "rule T8: NaN is neither ordered nor equal to itself, so it is rejected",
                    ),
            );
            return Ok(Value::rejected(self.provenance(span, T8_NOT_A_NUMBER)));
        }
        let digits = raw.replace('_', "");
        if digits.bytes().filter(u8::is_ascii_digit).count() > MAX_NUMBER_DIGITS {
            let message = format!("number has more than {MAX_NUMBER_DIGITS} digits");
            return Err(Diagnostic::error(NUMBER_TOO_LONG, message)
                .with_label(Label::new(self.source, span)));
        }
        let decimal = Decimal::from_str(&digits)
            .map_err(|_| self.syntax_error("cannot read this float exactly", span))?;
        Ok(self.value(ValueKind::Decimal(decimal), span, T7_FLOAT))
    }

    /// Reads the datetime's own text, keeping fractional digits and the offset
    /// spelling; only the separator, `z`, and omitted seconds are normalized.
    fn convert_datetime(
        &self,
        raw: &str,
        has_date: bool,
        has_time: bool,
        has_offset: bool,
        span: Span,
    ) -> Result<Value, Diagnostic> {
        let text = normalize_datetime(raw, has_date, has_time);
        let unreadable = || self.syntax_error("cannot read this datetime", span);
        let (kind, rule) = match (has_date, has_time) {
            (true, true) => {
                let datetime = DateTime::from_str(&text).map_err(|_| unreadable())?;
                let rule = if has_offset {
                    T10_OFFSET_DATETIME
                } else {
                    T11_LOCAL_DATETIME
                };
                (ValueKind::Typed(TypedValue::DateTime(datetime)), rule)
            }
            (true, false) => (
                ValueKind::Typed(TypedValue::Date(
                    Date::from_str(&text).map_err(|_| unreadable())?,
                )),
                T12_LOCAL_DATE,
            ),
            (false, true) => (
                ValueKind::Typed(TypedValue::Time(
                    Time::from_str(&text).map_err(|_| unreadable())?,
                )),
                T13_LOCAL_TIME,
            ),
            (false, false) => return Err(unreadable()),
        };
        Ok(self.value(kind, span, rule))
    }

    // --------------------------------------------------------------
    // Results
    // --------------------------------------------------------------

    fn enter(&mut self, span: Span) -> Result<(), Diagnostic> {
        if self.depth >= MAX_NESTING_DEPTH {
            let message = format!("nesting is deeper than {MAX_NESTING_DEPTH} levels");
            return Err(Diagnostic::error(NESTING_TOO_DEEP, message)
                .with_label(Label::new(self.source, span)));
        }
        self.depth += 1;
        Ok(())
    }

    fn provenance(&self, span: Span, rule: RuleId) -> Provenance {
        Provenance::new(self.source, span, rule)
    }

    fn value(&self, kind: ValueKind, span: Span, rule: RuleId) -> Value {
        Value::new(kind, self.provenance(span, rule))
    }

    fn syntax_error(&self, message: &str, span: Span) -> Diagnostic {
        Diagnostic::error(SYNTAX_CODE, message).with_label(Label::new(self.source, span))
    }
}

// ========================================================================
// Helpers
// ========================================================================

fn to_span(range: Range<usize>) -> Span {
    Span::new(range.start, range.end)
}

/// Rewrites TOML's datetime spellings into RFC 3339 as Darl reads it: a
/// space or `t` separator becomes `T`, `z` becomes `Z`, and a time without
/// seconds (TOML 1.1) gains `:00`.
fn normalize_datetime(raw: &str, has_date: bool, has_time: bool) -> String {
    let (date, time) = if has_date && raw.len() > DATE_LEN {
        (&raw[..DATE_LEN], &raw[DATE_LEN + 1..])
    } else if has_date {
        (raw, "")
    } else {
        ("", raw)
    };
    let mut time = time.replace('z', "Z");
    let has_seconds = time.as_bytes().get(SECONDS_POSITION) == Some(&b':');
    if has_time && !has_seconds && time.len() >= SECONDS_POSITION {
        time.insert_str(SECONDS_POSITION, ZERO_SECONDS);
    }
    match (has_date, has_time) {
        (true, true) => format!("{date}{DATE_TIME_SEPARATOR}{time}"),
        (true, false) => date.to_owned(),
        (false, true) | (false, false) => time,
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
        let id = sources.add(Source::new("test.toml", Format::Toml, text));
        parse_toml(id, text)
    }

    fn field<'v>(value: &'v Value, key: &str) -> &'v Value {
        let ValueKind::Object(object) = &value.kind else {
            panic!("expected an object");
        };
        &object
            .get(key)
            .unwrap_or_else(|| panic!("no `{key}`"))
            .value
    }

    #[test]
    fn test_parse_toml_keeps_floats_and_times_as_written() {
        let value = parse("a = 0.1\nb = 1.50\nc = 6.626e-34\nd = 1_000.5\nt = 07:32:00.500\ndt = 1979-05-27 07:32:00.123456789012z\n").unwrap();
        let shown = |key: &str| match &field(&value, key).kind {
            ValueKind::Decimal(d) => d.to_string(),
            ValueKind::Typed(typed) => typed.to_string(),
            other => panic!("unexpected {other:?}"),
        };
        assert_eq!(shown("a"), "0.1");
        assert_eq!(shown("b"), "1.50");
        assert_eq!(shown("c"), "6.626e-34");
        assert_eq!(shown("d"), "1000.5");
        assert_eq!(shown("t"), "07:32:00.500");
        assert_eq!(shown("dt"), "1979-05-27T07:32:00.123456789012Z");
        assert_eq!(field(&value, "dt").provenance.rule, T10_OFFSET_DATETIME);
    }

    #[test]
    fn test_parse_toml_tags_each_construct_with_its_rule() {
        let text = "x.y = 1\n[server]\nport = 0x1F90\n[[route]]\npath = \"/a\"\n[[route]]\npath = \"/b\"\n";
        let value = parse(text).unwrap();
        assert_eq!(field(&value, "x").provenance.rule, T2_DOTTED_KEY);
        let server = field(&value, "server");
        assert_eq!(server.provenance.rule, T1_TABLE);
        let port = field(server, "port");
        assert_eq!(port.kind, ValueKind::Int(8080.into()));
        assert_eq!(port.provenance.rule, T6_INTEGER);
        let routes = field(&value, "route");
        assert_eq!(routes.provenance.rule, T4_ARRAY_OF_TABLES);
        assert!(matches!(&routes.kind, ValueKind::List(items) if items.len() == 2));
    }

    #[test]
    fn test_parse_toml_points_keys_and_values_at_their_text() {
        let text = "[server]\nport = 8080\n";
        let value = parse(text).unwrap();
        let ValueKind::Object(server) = &field(&value, "server").kind else {
            panic!("server is a table");
        };
        let port = server.get("port").unwrap();
        let key = port.key_provenance.span;
        let val = port.value.provenance.span;
        assert_eq!(&text[key.start..key.end], "port");
        assert_eq!(&text[val.start..val.end], "8080");
    }

    #[test]
    fn test_parse_toml_rejects_nan_and_malformed_input() {
        for text in ["x = nan", "x = -nan", "x = +nan"] {
            assert_eq!(parse(text).unwrap_err().code, NOT_A_NUMBER_CODE, "{text}");
        }
        for text in [
            "x = ",
            "x = 1\nx = 2",
            "[a]\n[a]",
            "x = 0xG",
            "x = 1979-02-30",
        ] {
            assert_eq!(parse(text).unwrap_err().code, SYNTAX_CODE, "{text}");
        }
    }

    #[test]
    fn test_normalize_datetime_fills_in_toml_shorthand() {
        assert_eq!(
            normalize_datetime("1979-05-27 07:32", true, true),
            "1979-05-27T07:32:00"
        );
        assert_eq!(normalize_datetime("07:32", false, true), "07:32:00");
        assert_eq!(
            normalize_datetime("1979-05-27t07:32:00-00:00", true, true),
            "1979-05-27T07:32:00-00:00"
        );
        assert_eq!(normalize_datetime("1979-05-27", true, false), "1979-05-27");
    }
}
