//! Printing any IR gives Darl text that parses back to the value's
//! surface form: the same data, with kinds that have no literal as strings.

use darl_core::syntax::{PrintOptions, parse, print_document, surface_form};
use darl_core::value::{
    BigInt, Date, Decimal, Duration, DurationUnit, Format, Member, Object, Provenance, RuleId,
    Size, SizeUnit, Source, SourceMap, Span, Time, TypedValue, Value, ValueKind,
};
use proptest::prelude::*;

// ========================================================================
// Constants
// ========================================================================

/// Text with the characters that need care: quotes, backslashes, `${`,
/// line breaks, tabs, carriage returns, control characters, and non-ASCII.
const TEXT_PATTERN: &str = "[a-z0-9 \"\\\\$\\{\\}\\n\\t\\r\\u{1}é:/._-]{0,16}";
const DURATION_SUFFIXES: [&str; 7] = ["ns", "us", "ms", "s", "m", "h", "d"];
const SIZE_SUFFIXES: [&str; 9] = ["B", "kB", "KiB", "MB", "MiB", "GB", "GiB", "TB", "TiB"];
const MAX_DEPTH: u32 = 4;
const MAX_NODES: u32 = 48;
const MAX_BRANCHING: u32 = 6;

// ========================================================================
// Strategies
// ========================================================================

fn provenance() -> Provenance {
    let mut sources = SourceMap::new();
    let id = sources.add(Source::new("generated", Format::Darl, ""));
    Provenance::new(id, Span::default(), RuleId::new(Format::Darl, 1))
}

fn value(kind: ValueKind) -> Value {
    Value::new(kind, provenance())
}

fn typed(value: TypedValue) -> ValueKind {
    ValueKind::Typed(value)
}

fn scalar() -> impl Strategy<Value = ValueKind> {
    prop_oneof![
        any::<i64>().prop_map(|n| ValueKind::Int(BigInt::from(n))),
        "[1-9][0-9]{18,40}".prop_map(|digits| ValueKind::Int(digits.parse().unwrap())),
        (any::<i64>(), -20i64..20)
            .prop_map(|(m, e)| ValueKind::Decimal(Decimal::new(BigInt::from(m), e))),
        TEXT_PATTERN.prop_map(ValueKind::String),
        any::<bool>().prop_map(ValueKind::Bool),
        Just(ValueKind::Null),
        (
            0u64..1_000_000,
            prop::sample::select(&DURATION_SUFFIXES[..])
        )
            .prop_map(|(n, unit)| {
                typed(TypedValue::Duration(Duration::new(
                    n,
                    DurationUnit::from_suffix(unit).unwrap(),
                )))
            }),
        (0u64..1_000_000, prop::sample::select(&SIZE_SUFFIXES[..])).prop_map(|(n, unit)| {
            typed(TypedValue::Size(Size::new(
                n,
                SizeUnit::from_suffix(unit).unwrap(),
            )))
        }),
        (0u16..9999, 1u8..=12, 1u8..=28)
            .prop_map(|(y, m, d)| typed(TypedValue::Date(Date::new(y, m, d).unwrap()))),
        (
            0u8..24,
            0u8..60,
            0u8..60,
            proptest::option::of("[0-9]{1,12}")
        )
            .prop_map(|(h, m, s, f)| {
                typed(TypedValue::Time(Time::new(h, m, s, f.as_deref()).unwrap()))
            }),
        any::<u32>().prop_map(|bits| typed(TypedValue::Ipv4(bits.into()))),
        any::<u128>().prop_map(|bits| typed(TypedValue::Ipv6(bits.into()))),
        "[a-z]{1,5}(\\.[a-z]{1,5})?".prop_map(|name| ValueKind::Hole(name.parse().unwrap())),
    ]
}

fn tree() -> impl Strategy<Value = ValueKind> {
    scalar().prop_recursive(MAX_DEPTH, MAX_NODES, MAX_BRANCHING, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..4)
                .prop_map(|items| ValueKind::List(items.into_iter().map(value).collect())),
            prop::collection::vec((TEXT_PATTERN, inner), 0..4)
                .prop_map(|members| { ValueKind::Object(object(members)) }),
        ]
    })
}

fn object(members: Vec<(String, ValueKind)>) -> Object {
    members
        .into_iter()
        .map(|(key, kind)| (key, Member::new(provenance(), value(kind))))
        .collect()
}

// ========================================================================
// Tests
// ========================================================================

proptest! {
    #[test]
    fn test_print_then_parse_keeps_the_data(members in prop::collection::vec((TEXT_PATTERN, tree()), 0..6)) {
        let root = value(ValueKind::Object(object(members)));
        let printed = print_document(&root, &PrintOptions::default());
        let mut sources = SourceMap::new();
        let id = sources.add(Source::new("printed.darl", Format::Darl, &*printed));
        let reparsed = parse(id, &printed);
        prop_assert!(reparsed.is_ok(), "does not parse: {:?}\n{}", reparsed.err(), printed);
        prop_assert!(surface_form(&root).same_data(&reparsed.unwrap().into_value()), "data changed:\n{}", printed);
    }

    #[test]
    fn test_print_then_parse_keeps_any_root(kind in tree()) {
        let root = value(kind);
        let printed = print_document(&root, &PrintOptions::default());
        let mut sources = SourceMap::new();
        let id = sources.add(Source::new("printed.darl", Format::Darl, &*printed));
        let reparsed = parse(id, &printed);
        prop_assert!(reparsed.is_ok(), "does not parse: {:?}\n{}", reparsed.err(), printed);
        prop_assert!(surface_form(&root).same_data(&reparsed.unwrap().into_value()), "data changed:\n{}", printed);
    }
}
