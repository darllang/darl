//! Paths naming one location in a value tree, such as
//! `server.api.route."/users".methods[0]`, with one canonical text form.

use std::fmt::{self, Display, Formatter};
use std::str::FromStr;

use thiserror::Error;

use super::ident::{is_bare_key, is_ident_char, is_ident_start};

// ========================================================================
// Data Structures
// ========================================================================

/// A non-empty sequence of segments; the first segment is always a key.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Path(Vec<PathSegment>);

/// An object key or a zero-based list index.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum PathSegment {
    Index(usize),
    Key(String),
}

/// Text that does not follow the path grammar.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("invalid path `{0}`")]
pub struct InvalidPath(String);

// ========================================================================
// Path
// ========================================================================

impl Path {
    /// The path through `segments`; `None` when empty, which names no field,
    /// or when it starts with an index, which no path text can: see
    /// `path_text` for a location in a document that is a list.
    pub fn from_segments(segments: Vec<PathSegment>) -> Option<Self> {
        let starts_with_key = matches!(segments.first(), Some(PathSegment::Key(_)));
        starts_with_key.then_some(Self(segments))
    }

    /// Segments from the root down.
    pub fn segments(&self) -> &[PathSegment] {
        &self.0
    }
}

/// The text of the location `segments` names, with any leading indices
/// first, such as `[0].port` in a document that is a list; `None` for the
/// document itself.
pub fn path_text(segments: &[PathSegment]) -> Option<String> {
    let indices = segments
        .iter()
        .take_while(|segment| matches!(segment, PathSegment::Index(_)))
        .count();
    let leading: String = segments[..indices]
        .iter()
        .map(|segment| match segment {
            PathSegment::Index(index) => format!("[{index}]"),
            PathSegment::Key(_) => unreachable!("only the leading indices"),
        })
        .collect();
    match (
        Path::from_segments(segments[indices..].to_vec()),
        leading.is_empty(),
    ) {
        (Some(rest), true) => Some(rest.to_string()),
        (Some(rest), false) => Some(format!("{leading}.{rest}")),
        (None, false) => Some(leading),
        (None, true) => None,
    }
}

/// Quotes a key only when it is not a bare key; inside quotes only `"` and
/// `\` are escaped, matching what parsing accepts.
impl Display for Path {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        for (i, segment) in self.0.iter().enumerate() {
            match segment {
                PathSegment::Index(index) => write!(f, "[{index}]")?,
                PathSegment::Key(key) => {
                    if i > 0 {
                        f.write_str(".")?;
                    }
                    if is_bare_key(key) {
                        f.write_str(key)?;
                    } else {
                        write!(f, "\"{}\"", key.replace('\\', r"\\").replace('"', "\\\""))?;
                    }
                }
            }
        }
        Ok(())
    }
}

impl FromStr for Path {
    type Err = InvalidPath;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let invalid = || InvalidPath(s.to_owned());
        let mut segments = Vec::new();
        let mut rest = s;
        loop {
            let (key, after_key) = split_key(rest).ok_or_else(invalid)?;
            segments.push(PathSegment::Key(key));
            rest = after_key;
            while let Some(after_bracket) = rest.strip_prefix('[') {
                let (digits, after_index) = after_bracket.split_once(']').ok_or_else(invalid)?;
                segments.push(PathSegment::Index(parse_index(digits).ok_or_else(invalid)?));
                rest = after_index;
            }
            if rest.is_empty() {
                return Ok(Self(segments));
            }
            rest = rest.strip_prefix('.').ok_or_else(invalid)?;
        }
    }
}

/// Splits a leading identifier or quoted key from `s`.
fn split_key(s: &str) -> Option<(String, &str)> {
    let Some(quoted) = s.strip_prefix('"') else {
        let end = s.find(|c| !is_ident_char(c)).unwrap_or(s.len());
        let key = &s[..end];
        return key
            .starts_with(is_ident_start)
            .then(|| (key.to_owned(), &s[end..]));
    };
    let mut key = String::new();
    let mut chars = quoted.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '"' => return Some((key, &quoted[i + 1..])),
            '\\' => match chars.next() {
                Some((_, escaped @ ('"' | '\\'))) => key.push(escaped),
                _ => return None,
            },
            c => key.push(c),
        }
    }
    None
}

/// Accepts `0` or a digit run without a leading zero, so each index has one spelling.
fn parse_index(digits: &str) -> Option<usize> {
    let is_canonical = digits == "0" || !digits.starts_with('0');
    let is_digits = !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit());
    if is_canonical && is_digits {
        digits.parse().ok()
    } else {
        None
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_path_text_names_locations_under_a_top_level_list() {
        let key = |key: &str| PathSegment::Key(key.to_owned());
        let segments = [PathSegment::Index(0), key("db"), PathSegment::Index(2)];
        assert_eq!(path_text(&segments).as_deref(), Some("[0].db[2]"));
        assert_eq!(path_text(&[PathSegment::Index(1)]).as_deref(), Some("[1]"));
        assert_eq!(path_text(&[key("a b")]).as_deref(), Some("\"a b\""));
        assert_eq!(path_text(&[]), None);
    }

    #[test]
    fn test_path_parses_keys_quoted_keys_and_indexes() {
        let path: Path = r#"server.api.route."/users".methods[0][12]"#.parse().unwrap();
        let expected = [
            PathSegment::Key("server".to_owned()),
            PathSegment::Key("api".to_owned()),
            PathSegment::Key("route".to_owned()),
            PathSegment::Key("/users".to_owned()),
            PathSegment::Key("methods".to_owned()),
            PathSegment::Index(0),
            PathSegment::Index(12),
        ];
        assert_eq!(path.segments(), expected);
    }

    #[test]
    fn test_path_display_quotes_only_what_needs_quoting() {
        let src = r#"a."b c"."true"."say \"hi\""[3].d-e"#;
        let path: Path = src.parse().unwrap();
        assert_eq!(path.to_string(), src);
        let unquoted: Path = r#""plain".x"#.parse().unwrap();
        assert_eq!(unquoted.to_string(), "plain.x");
    }

    #[test]
    fn test_path_rejects_malformed_text() {
        let invalid = [
            "",
            ".a",
            "a.",
            "a..b",
            "[0]",
            "a[01]",
            "a[]",
            "a[x]",
            "a.1b",
            r#"a."open"#,
            "a b",
        ];
        for text in invalid {
            assert!(text.parse::<Path>().is_err(), "`{text}` should be rejected");
        }
    }
}
