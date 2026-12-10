//! Shared conformance suite: every valid case parses to its expected JSON,
//! and every invalid case is rejected.

use std::fs;
use std::path::{Path, PathBuf};

use darl_core::syntax::{Document, PrintOptions, SyntaxError, print_document};
use darl_core::value::{Format, Source, SourceMap};
use darl_json::to_json;
use serde_json::Value;

// ========================================================================
// Constants
// ========================================================================

const SUITE_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/cases");
const SOURCE_EXTENSION: &str = "darl";
const EXPECTED_EXTENSION: &str = "json";
const VALID_GROUP: &str = "valid";
const INVALID_GROUP: &str = "invalid";

// ========================================================================
// Helpers
// ========================================================================

fn list_cases(group: &str) -> Vec<PathBuf> {
    let dir = Path::new(SUITE_DIR).join(group);
    let mut cases: Vec<PathBuf> = fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", dir.display()))
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == SOURCE_EXTENSION))
        .collect();
    cases.sort();
    assert!(!cases.is_empty(), "no cases in {}", dir.display());
    cases
}

fn parse(path: &Path, text: &str) -> Result<Document, SyntaxError> {
    let mut sources = SourceMap::new();
    let id = sources.add(Source::new(path.display().to_string(), Format::Darl, text));
    darl_core::syntax::parse(id, text)
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
}

// ========================================================================
// Tests
// ========================================================================

#[test]
fn test_valid_cases_match_expected_json() {
    for path in list_cases(VALID_GROUP) {
        let document = parse(&path, &read(&path))
            .unwrap_or_else(|e| panic!("{}: {e} at {:?}", path.display(), e.span));
        let expected: Value = serde_json::from_str(&read(&path.with_extension(EXPECTED_EXTENSION)))
            .unwrap_or_else(|e| panic!("{}: bad expected JSON: {e}", path.display()));
        assert_eq!(to_json(&document.root), expected, "{}", path.display());
    }
}

#[test]
fn test_invalid_cases_are_rejected() {
    for path in list_cases(INVALID_GROUP) {
        let result = parse(&path, &read(&path));
        assert!(
            result.is_err(),
            "{} should be rejected, got {:?}",
            path.display(),
            result
        );
    }
}

#[test]
fn test_valid_cases_print_back_to_the_same_data() {
    for path in list_cases(VALID_GROUP) {
        let original = parse(&path, &read(&path)).unwrap();
        let printed = print_document(&original.root, &PrintOptions::default());
        let reparsed = parse(&path, &printed).unwrap_or_else(|e| {
            panic!(
                "{}: printed text does not parse: {e}\n{printed}",
                path.display()
            )
        });
        assert!(
            original
                .into_value()
                .same_data(&reparsed.clone().into_value()),
            "{}: data changed\n{printed}",
            path.display()
        );
        let reprinted = print_document(&reparsed.root, &PrintOptions::default());
        assert_eq!(
            reprinted,
            printed,
            "{}: printing is not idempotent",
            path.display()
        );
    }
}
