//! Edits by path keep every comment and the layout around them.

use darl_core::syntax::edit::{EditError, push, remove, set};
use darl_core::value::Path;

// ========================================================================
// Helpers
// ========================================================================

/// A document with comments everywhere an edit could lose them.
const SETTINGS: &str = "\
#:darl 0.0
# Winter's settings.

# How big the text is.
font-size = 13 # points
theme = dark

lsp {
  # The Rust server.
  rust { command = [\"rust-analyzer\"] }
}
";

fn path(text: &str) -> Path {
    text.parse().expect("a valid path")
}

// ========================================================================
// Tests
// ========================================================================

#[test]
fn test_set_replaces_a_value_in_place_and_keeps_its_comments() {
    let edited = set(SETTINGS, &path("font-size"), "14").expect("set");
    assert_eq!(edited, SETTINGS.replace("font-size = 13", "font-size = 14"));
    let nested = set(SETTINGS, &path("lsp.rust.command"), r#"["ra", "--x"]"#).expect("set");
    assert_eq!(
        nested,
        SETTINGS.replace(
            r#"command = ["rust-analyzer"]"#,
            r#"command = ["ra", "--x"]"#
        )
    );
}

#[test]
fn test_set_adds_a_missing_entry_after_the_last_one_of_its_object() {
    let top = set(SETTINGS, &path("shell"), r#""/bin/zsh""#).expect("set");
    assert_eq!(top, format!("{SETTINGS}shell = \"/bin/zsh\"\n"));
    let inside = set(
        SETTINGS,
        &path("lsp.python"),
        r#"{ command = ["pyright"] }"#,
    )
    .expect("set");
    assert_eq!(
        inside,
        SETTINGS.replace(
            "  rust { command = [\"rust-analyzer\"] }\n",
            "  rust { command = [\"rust-analyzer\"] }\n  python { command = [\"pyright\"] }\n"
        )
    );
    let inline = set(SETTINGS, &path("lsp.rust.timeout"), "30s").expect("set");
    assert!(
        inline.contains(r#"rust { command = ["rust-analyzer"], timeout = 30s }"#),
        "{inline}"
    );
}

#[test]
fn test_set_writes_missing_objects_on_the_way_as_a_dotted_key() {
    let edited = set(SETTINGS, &path("cursor.blink.rate"), "500ms").expect("set");
    assert!(edited.ends_with("theme = dark\n\nlsp {\n  # The Rust server.\n  rust { command = [\"rust-analyzer\"] }\n}\ncursor.blink.rate = 500ms\n"), "{edited}");
}

#[test]
fn test_set_fills_an_empty_block_over_lines() {
    let edited = set(
        "a = 1\nlsp {}\n",
        &path("lsp.go"),
        "{ command = [\"gopls\"] }",
    )
    .expect("set");
    assert_eq!(edited, "a = 1\nlsp {\n  go { command = [\"gopls\"] }\n}\n");
}

#[test]
fn test_set_turns_a_block_into_an_entry_when_the_value_is_no_object() {
    let edited = set(SETTINGS, &path("lsp"), "null").expect("set");
    assert!(edited.contains("lsp = null\n"), "{edited}");
    assert!(
        edited.starts_with("#:darl 0.0\n# Winter's settings.\n"),
        "{edited}"
    );
}

#[test]
fn test_remove_takes_an_entry_with_its_lines_and_the_comments_above() {
    let edited = remove(SETTINGS, &path("font-size")).expect("remove");
    assert_eq!(
        edited,
        SETTINGS.replace("# How big the text is.\nfont-size = 13 # points\n", "")
    );
    let item = remove("keys = [a, b, c]\n", &path("keys[1]")).expect("remove");
    assert_eq!(item, "keys = [a, c]\n");
}

#[test]
fn test_push_adds_an_item_in_the_list_s_own_layout() {
    let lines = "bindings = [\n  # Save.\n  { command = save, keys = \"C-S-s\" }\n]\n";
    let pushed = push(
        lines,
        &path("bindings"),
        r#"{ command = quit, keys = "C-q" }"#,
    )
    .expect("push");
    assert_eq!(
        pushed,
        "bindings = [\n  # Save.\n  { command = save, keys = \"C-S-s\" }\n  { command = quit, keys = \"C-q\" }\n]\n"
    );
    let inline = push("keys = [a]\n", &path("keys"), "b").expect("push");
    assert_eq!(inline, "keys = [a, b]\n");
    let made = push("a = 1\n", &path("keys"), "b").expect("push");
    assert_eq!(made, "a = 1\nkeys = [b]\n");
}

#[test]
fn test_an_edit_that_cannot_be_made_leaves_an_error() {
    assert!(matches!(
        set(SETTINGS, &path("theme"), "{ oops"),
        Err(EditError::Fragment { .. })
    ));
    assert!(matches!(
        remove(SETTINGS, &path("nope")),
        Err(EditError::NotFound(_))
    ));
    assert!(matches!(
        push(SETTINGS, &path("theme"), "x"),
        Err(EditError::NotAList(_))
    ));
    assert!(matches!(
        set("a = [1]", &path("a[3]"), "2"),
        Err(EditError::NoItem(_))
    ));
    assert!(matches!(
        set("a = {", &path("a"), "1"),
        Err(EditError::Document(_))
    ));
}
