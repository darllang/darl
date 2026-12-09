//! Translation rule conformance for the format crates' tests, behind the
//! `conformance` feature: a format's rule table matches its implementation,
//! every rule has a case, valid cases translate to their expected JSON, and
//! rejected cases fail with their rule's code. Each format crate's rule
//! table is the Markdown table in its `docs/spec.md`.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value as JsonValue;

use crate::diagnostic::{Code, Diagnostic};
use crate::value::{Format, RuleId, Source, SourceId, SourceMap, Value, ValueKind};

// ========================================================================
// Constants
// ========================================================================

const EXPECTED_SUFFIX: &str = ".expected.json";
const SYNTAX_PREFIX: &str = "syntax-";
/// The first column of a rule table.
const ID_COLUMN: &str = "ID";
/// The header row and the row of dashes under it.
const TABLE_HEADER_ROWS: usize = 2;
/// The column saying what a rule produces.
const RESULT_COLUMN: usize = 2;
/// A result saying the rule leaves no value of its own, such as one that
/// drops what it matches.
const NO_VALUE_RESULT: &str = "nothing";

// ========================================================================
// Data Structures
// ========================================================================

/// A format's translation function: source text into the IR.
pub type ParseFn = fn(SourceId, &str) -> Result<Value, Diagnostic>;

/// One format's translation, its rule table, and the directory of its
/// cases; each format crate keeps the table in `docs/spec.md` and the
/// cases in `tests/cases`.
pub struct Suite {
    /// A rejected rule `n` reports code `code_base + n`.
    pub code_base: u16,
    /// The absolute path of the directory with the cases.
    pub directory: &'static str,
    pub extension: &'static str,
    pub format: Format,
    pub parse: ParseFn,
    pub rules: &'static [RuleId],
    pub syntax_code: Code,
    /// The absolute path of the rule table.
    pub table: &'static str,
    /// Rules whose cases need another translation, such as template mode,
    /// each with that translation.
    pub overrides: &'static [(RuleId, ParseFn)],
    /// The IR as plain JSON, which expected cases are written in.
    pub to_json: fn(&Value) -> JsonValue,
}

// ========================================================================
// Suite
// ========================================================================

impl Suite {
    /// The rules the table lists as implemented are exactly `rules`.
    pub fn assert_rule_table_matches(&self) {
        let implemented: BTreeSet<String> = self.rules.iter().map(ToString::to_string).collect();
        assert_eq!(
            self.implemented_table_rules(),
            implemented,
            "{}",
            self.directory
        );
    }

    /// Every implemented rule has at least one case named after it.
    pub fn assert_every_rule_has_a_case(&self) {
        let covered: BTreeSet<String> = self.cases().iter().filter_map(|p| case_rule(p)).collect();
        for rule in self.implemented_table_rules() {
            assert!(
                covered.contains(&rule),
                "rule {rule} has no case in {}",
                self.dir().display()
            );
        }
    }

    /// A case with an expected file translates to that JSON through its
    /// rule; a case without one fails with its rule's code.
    pub fn assert_cases_translate_or_fail(&self) {
        for path in self.cases() {
            let name = file_name(&path);
            let stem = name
                .trim_end_matches(&format!(".{}", self.extension))
                .to_owned();
            let expected_path = path.with_file_name(format!("{stem}{EXPECTED_SUFFIX}"));
            let result = self.translate(&path);
            if expected_path.exists() {
                let value = result.unwrap_or_else(|d| panic!("{name}: {}", d.message));
                let expected: JsonValue = serde_json::from_str(&read(&expected_path)).unwrap();
                assert_eq!((self.to_json)(&value), expected, "{name}");
                let mut rules = BTreeSet::new();
                collect_rules(&value, &mut rules);
                let rule = case_rule(&path).unwrap();
                assert!(
                    rules.contains(&rule) || self.rules_without_values().contains(&rule),
                    "{name}: no value was produced by rule {rule}"
                );
                continue;
            }
            let diagnostic = result.expect_err(&name);
            let expected_number = match case_rule(&path) {
                Some(rule) => self.code_base + rule[1..].parse::<u16>().unwrap(),
                None => self.syntax_code.number(),
            };
            assert_eq!(
                diagnostic.code.number(),
                expected_number,
                "{name}: {}",
                diagnostic.message
            );
        }
    }

    fn dir(&self) -> PathBuf {
        PathBuf::from(self.directory)
    }

    /// Case files, excluding expected outputs.
    fn cases(&self) -> Vec<PathBuf> {
        let mut cases: Vec<PathBuf> = fs::read_dir(self.dir())
            .expect("suite directory exists")
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|ext| ext == self.extension))
            .filter(|path| !file_name(path).ends_with(EXPECTED_SUFFIX))
            .collect();
        cases.sort();
        cases
    }

    fn translate(&self, path: &Path) -> Result<Value, Diagnostic> {
        let text = read(path);
        let mut sources = SourceMap::new();
        let id = sources.add(Source::new(path.display().to_string(), self.format, &*text));
        let rule = case_rule(path);
        let parse = self
            .overrides
            .iter()
            .find(|(id, _)| rule == Some(id.to_string()))
            .map_or(self.parse, |(_, parse)| *parse);
        parse(id, &text)
    }

    /// Rule IDs whose result in the table is `nothing`.
    fn rules_without_values(&self) -> BTreeSet<String> {
        self.table_rules()
            .into_iter()
            .filter(|(_, result)| result.starts_with(NO_VALUE_RESULT))
            .map(|(id, _)| id)
            .collect()
    }

    /// Every rule ID in the table.
    fn implemented_table_rules(&self) -> BTreeSet<String> {
        self.table_rules().into_iter().map(|(id, _)| id).collect()
    }

    /// Each rule in the specification's table, with its result column: the
    /// rows of the first Markdown table whose first column is `ID`.
    fn table_rules(&self) -> Vec<(String, String)> {
        let text = read(Path::new(self.table));
        let cells = |line: &str| -> Vec<String> {
            line.trim()
                .trim_matches('|')
                .split('|')
                .map(|cell| cell.trim().to_owned())
                .collect()
        };
        let rows: Vec<Vec<String>> = text
            .lines()
            .skip_while(|line| cells(line).first().is_none_or(|first| first != ID_COLUMN))
            .take_while(|line| line.trim_start().starts_with('|'))
            .skip(TABLE_HEADER_ROWS)
            .map(cells)
            .collect();
        assert!(!rows.is_empty(), "{} has a rule table", self.table);
        rows.into_iter()
            .map(|row| {
                let result = row.get(RESULT_COLUMN).cloned().unwrap_or_default();
                (row[0].clone(), result)
            })
            .collect()
    }
}

// ========================================================================
// Helpers
// ========================================================================

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
}

fn file_name(path: &Path) -> String {
    path.file_name().unwrap().to_string_lossy().into_owned()
}

/// The rule ID a case is named after, such as `J9` for `J9-duplicate-key.json`.
fn case_rule(path: &Path) -> Option<String> {
    let name = file_name(path);
    (!name.starts_with(SYNTAX_PREFIX)).then(|| name.split('-').next().unwrap().to_owned())
}

fn collect_rules(value: &Value, rules: &mut BTreeSet<String>) {
    rules.insert(value.provenance.rule.to_string());
    if let ValueKind::List(items) = &value.kind {
        items.iter().for_each(|item| collect_rules(item, rules));
    } else if let ValueKind::Object(object) = &value.kind {
        for (_, member) in object.iter() {
            // A rule may produce a key, such as YAML's `200:` read as text.
            rules.insert(member.key_provenance.rule.to_string());
            collect_rules(&member.value, rules);
        }
    } else if let ValueKind::Annotated(annotated) = &value.kind {
        collect_rules(&annotated.value, rules);
    }
}
