//! Reading parsed documents into Rust types, and where each error points.

use std::collections::BTreeMap;

use darl_core::serde::from_value;
use darl_core::syntax::parse;
use darl_core::value::{Format, Source, SourceMap, Value};
use serde::Deserialize;

// ========================================================================
// Data Structures
// ========================================================================

#[derive(Debug, Deserialize, PartialEq)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
struct Settings {
    font_size: f32,
    scroll_margin: u8,
    theme: Theme,
    shell: Option<String>,
    #[serde(default)]
    todo_keywords: Vec<String>,
    lsp: BTreeMap<String, Server>,
}

#[derive(Debug, Deserialize, PartialEq)]
#[serde(rename_all = "kebab-case")]
enum Theme {
    Dark,
    Light,
}

#[derive(Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Server {
    command: Vec<String>,
    timeout: String,
}

#[derive(Debug, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Shape {
    Point,
    Circle { radius: u32 },
}

// ========================================================================
// Helpers
// ========================================================================

/// The root value of `text`, and the text, for locating errors.
fn root(text: &str) -> Value {
    let mut sources = SourceMap::new();
    let id = sources.add(Source::new("test.darl", Format::Darl, text));
    parse(id, text).expect("the text parses").into_value()
}

/// The text the error of reading `text` as a `T` points at.
fn blamed<T: for<'de> Deserialize<'de> + std::fmt::Debug>(text: &str) -> String {
    let value = root(text);
    let error = from_value::<T>(&value).expect_err("the text does not fit");
    let span = error.provenance().expect("a node is blamed").span;
    text[span.start..span.end].to_string()
}

// ========================================================================
// Tests
// ========================================================================

#[test]
fn test_a_document_reads_into_structs_maps_lists_and_enums() {
    let text = r#"
font-size = 12.5
scroll-margin = 5
theme = dark
lsp {
  rust { command = ["rust-analyzer"], timeout = 30s }
}
"#;
    let settings: Settings = from_value(&root(text)).expect("it fits");
    assert_eq!(
        settings,
        Settings {
            font_size: 12.5,
            scroll_margin: 5,
            theme: Theme::Dark,
            shell: None,
            todo_keywords: Vec::new(),
            lsp: BTreeMap::from([(
                "rust".to_string(),
                Server {
                    command: vec!["rust-analyzer".to_string()],
                    timeout: "30s".to_string(),
                }
            )]),
        }
    );
}

#[test]
fn test_a_decimal_beyond_f64_is_an_error_not_infinity_or_zero() {
    #[derive(Debug, Deserialize)]
    struct Number {
        n: f64,
    }
    let fits: Number = from_value(&root("n = 1.5e300")).expect("it fits");
    assert!((fits.n - 1.5e300).abs() < 1e285);
    for text in ["n = 1e999", "n = -1e999", "n = 1e-999"] {
        let error = from_value::<Number>(&root(text)).unwrap_err();
        assert!(
            error.to_string().contains("fits in 64 bits"),
            "{text}: {error}"
        );
    }
    let zero: Number = from_value(&root("n = 0.0e-999")).expect("zero is exact");
    assert_eq!(zero.n, 0.0);
}

#[test]
fn test_null_reads_as_none_and_a_string_as_some() {
    #[derive(Debug, Deserialize)]
    struct Shell {
        shell: Option<String>,
    }
    let none: Shell = from_value(&root("shell = null")).expect("it fits");
    let some: Shell = from_value(&root(r#"shell = "/bin/zsh""#)).expect("it fits");
    assert_eq!(
        (none.shell, some.shell.as_deref()),
        (None, Some("/bin/zsh"))
    );
}

#[test]
fn test_an_enum_reads_a_symbol_or_an_object_of_one_entry() {
    #[derive(Debug, Deserialize)]
    struct Shapes {
        shapes: Vec<Shape>,
    }
    let shapes: Shapes =
        from_value(&root("shapes = [point, { circle = { radius = 3 } }]")).expect("it fits");
    assert_eq!(shapes.shapes, [Shape::Point, Shape::Circle { radius: 3 }]);
}

#[test]
fn test_each_error_points_at_the_node_it_is_about() {
    let wrong_kind = "font-size = 1\nscroll-margin = \"five\"\ntheme = dark\nlsp {}";
    assert_eq!(blamed::<Settings>(wrong_kind), "\"five\"", "the value");
    let unknown = "font-size = 1\nscroll-margn = 5\ntheme = dark\nlsp {}";
    assert_eq!(blamed::<Settings>(unknown), "scroll-margn", "the key");
    let out_of_range = "font-size = 1\nscroll-margin = 300\ntheme = dark\nlsp {}";
    assert_eq!(blamed::<Settings>(out_of_range), "300", "the number");
    let bad_variant = "font-size = 1\nscroll-margin = 3\ntheme = dusk\nlsp {}";
    assert_eq!(blamed::<Settings>(bad_variant), "dusk", "the symbol");
    let nested = "font-size = 1\nscroll-margin = 3\ntheme = dark\nlsp { rust { command = [42], timeout = 1s } }";
    assert_eq!(blamed::<Settings>(nested), "42", "the item inside the list");
}

#[test]
fn test_a_missing_field_points_at_the_object_that_lacks_it() {
    let text = "font-size = 1\ntheme = dark\nlsp {}";
    let value = root(text);
    let error = from_value::<Settings>(&value).expect_err("scroll-margin is missing");
    assert!(
        error.message().contains("scroll-margin"),
        "{}",
        error.message()
    );
    let span = error.provenance().expect("the root is blamed").span;
    assert_eq!((span.start, span.end), (0, text.len()));
    assert_eq!(error.to_diagnostic().labels.len(), 1);
}
