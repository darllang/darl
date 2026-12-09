//! Holes: values supplied after parsing, either from outside the document
//! or by another location in it, and string templates that contain them.

use std::fmt::{self, Display, Formatter};
use std::str::FromStr;

use thiserror::Error;

use super::ident::is_identifier;
use super::path::Path;

// ========================================================================
// Constants
// ========================================================================

const NAME_SEPARATOR: char = '.';
/// Starts a reference hole: `${root.server.port}`.
const REFERENCE_PREFIX: &str = "root.";
/// First segments no external name may use: `root` starts references, and
/// `parent` is kept for references relative to the hole.
const RESERVED_BASES: [&str; 2] = ["parent", "root"];

// ========================================================================
// Data Structures
// ========================================================================

/// A value supplied after parsing.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Hole {
    /// Bound by a layer outside the document: env, parameters, or `--set`.
    External(HoleName),
    /// Bound to the value at another location in the same configuration.
    Reference(Path),
}

/// One or more identifiers joined by `.`, such as `db.host`, whose first is
/// not `root` or `parent`; valid by construction.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct HoleName(String);

/// A string with holes; text parts are never empty or adjacent, and at least
/// one part is a hole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Template(Vec<TemplatePart>);

/// One piece of a template: literal text or a hole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TemplatePart {
    Hole(Hole),
    Text(String),
}

/// Text that is neither a dotted name nor `root.` followed by a path.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("invalid hole `{0}`")]
pub struct InvalidHole(String);

// ========================================================================
// Hole
// ========================================================================

impl Hole {
    /// The text between `${` and `}`: `PORT`, `root.a.b`.
    pub fn body(&self) -> String {
        match self {
            Self::External(name) => name.to_string(),
            Self::Reference(path) => format!("{REFERENCE_PREFIX}{path}"),
        }
    }
}

impl Display for Hole {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "${{{}}}", self.body())
    }
}

/// Reads the text between `${` and `}`: a dotted name, or `root.` and a path.
impl FromStr for Hole {
    type Err = InvalidHole;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let invalid = || InvalidHole(s.to_owned());
        if let Some(path) = s.strip_prefix(REFERENCE_PREFIX) {
            return path.parse().map(Self::Reference).map_err(|_| invalid());
        }
        s.parse().map(Self::External).map_err(|_| invalid())
    }
}

// ========================================================================
// HoleName
// ========================================================================

impl HoleName {
    /// The name as written, dots included.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The identifiers between the dots, such as `db` and `host`.
    pub fn segments(&self) -> impl Iterator<Item = &str> {
        self.0.split(NAME_SEPARATOR)
    }
}

impl Display for HoleName {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for HoleName {
    type Err = InvalidHole;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let first = s.split(NAME_SEPARATOR).next().unwrap_or_default();
        if s.split(NAME_SEPARATOR).all(is_identifier) && !RESERVED_BASES.contains(&first) {
            Ok(Self(s.to_owned()))
        } else {
            Err(InvalidHole(s.to_owned()))
        }
    }
}

// ========================================================================
// Template
// ========================================================================

impl Template {
    /// Merges adjacent text and drops empty text; `None` when no hole is
    /// left, since the value is then a plain string.
    pub fn new(parts: impl IntoIterator<Item = TemplatePart>) -> Option<Self> {
        let mut merged: Vec<TemplatePart> = Vec::new();
        for part in parts {
            match part {
                TemplatePart::Hole(hole) => merged.push(TemplatePart::Hole(hole)),
                TemplatePart::Text(text) if text.is_empty() => {}
                TemplatePart::Text(text) => match merged.last_mut() {
                    Some(TemplatePart::Text(last)) => last.push_str(&text),
                    Some(TemplatePart::Hole(_)) | None => merged.push(TemplatePart::Text(text)),
                },
            }
        }
        let has_hole = merged
            .iter()
            .any(|part| matches!(part, TemplatePart::Hole(_)));
        has_hole.then_some(Self(merged))
    }

    /// Text and holes in source order.
    pub fn parts(&self) -> &[TemplatePart] {
        &self.0
    }
}

/// Template-mode text used in formats without Darl escapes: `$$` is a
/// literal `$`, so a `$` is doubled wherever it could start a hole.
impl Display for Template {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        for (i, part) in self.0.iter().enumerate() {
            match part {
                TemplatePart::Hole(hole) => write!(f, "{hole}")?,
                TemplatePart::Text(text) => {
                    let is_before_hole = matches!(self.0.get(i + 1), Some(TemplatePart::Hole(_)));
                    write_template_text(f, text, is_before_hole)?;
                }
            }
        }
        Ok(())
    }
}

fn write_template_text(f: &mut Formatter<'_>, text: &str, is_before_hole: bool) -> fmt::Result {
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let next = chars.peek().copied();
        let could_start_hole =
            matches!(next, Some('{' | '$')) || (next.is_none() && is_before_hole);
        if c == '$' && could_start_hole {
            f.write_str("$$")?;
        } else {
            write!(f, "{c}")?;
        }
    }
    Ok(())
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn external(name: &str) -> TemplatePart {
        TemplatePart::Hole(Hole::External(name.parse().unwrap()))
    }

    fn text(s: &str) -> TemplatePart {
        TemplatePart::Text(s.to_owned())
    }

    #[test]
    fn test_hole_parses_names_and_references() {
        let name: HoleName = "db.host".parse().unwrap();
        assert_eq!(name.as_str(), "db.host");
        assert!("a b".parse::<HoleName>().is_err());
        assert_eq!("db.host".parse(), Ok(Hole::External(name)));
        assert!(matches!("root_dir.x".parse(), Ok(Hole::External(_))));
        let reference: Hole = r#"root.server.route."/a".port"#.parse().unwrap();
        assert_eq!(reference.to_string(), r#"${root.server.route."/a".port}"#);
        for invalid in [
            "",
            "1x",
            "a..b",
            "a b",
            "root",
            "root.",
            "parent.x",
            "@server.port",
        ] {
            assert!(
                invalid.parse::<Hole>().is_err(),
                "`{invalid}` should be rejected"
            );
        }
    }

    #[test]
    fn test_template_new_merges_text_and_requires_a_hole() {
        let template =
            Template::new([text("a"), text(""), text("b"), external("X"), text("")]).unwrap();
        assert_eq!(template.parts(), [text("ab"), external("X")]);
        assert_eq!(Template::new([text("a"), text("b")]), None);
    }

    #[test]
    fn test_template_display_escapes_dollars_that_could_start_holes() {
        let template =
            Template::new([text("cost $5, ${raw}, $$, a$"), external("X"), text("$")]).unwrap();
        assert_eq!(template.to_string(), "cost $5, $${raw}, $$$, a$$${X}$");
    }
}
