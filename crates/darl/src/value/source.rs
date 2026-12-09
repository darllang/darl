//! Source texts and their formats, held once and referred to by handle, with
//! the line index that turns byte offsets into lines and columns.

use std::path::Path;
use std::{fs, io, iter};

// ========================================================================
// Constants
// ========================================================================

const JSON_EXTENSION: &str = "json";
const KDL_EXTENSION: &str = "kdl";
const TOML_EXTENSION: &str = "toml";
const DARL_EXTENSION: &str = "darl";
const YAML_EXTENSIONS: [&str; 2] = ["yaml", "yml"];

// ========================================================================
// Data Structures
// ========================================================================

/// Every source a configuration was built from; handles index into it.
#[derive(Debug, Clone, Default)]
pub struct SourceMap(Vec<Source>);

/// A handle to one source in a `SourceMap`; only valid for the map that issued it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SourceId(u32);

/// One source text, with its format and a line index built once.
#[derive(Debug, Clone)]
pub struct Source {
    format: Format,
    line_starts: Vec<usize>,
    name: String,
    text: String,
}

/// The formats a source can be written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Format {
    Env,
    Json,
    Kdl,
    Toml,
    Darl,
    Yaml,
}

/// A 1-based line and column; columns count Unicode characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LineColumn {
    pub column: usize,
    pub line: usize,
}

// ========================================================================
// Format
// ========================================================================

impl Format {
    /// The format a file extension names, such as `yml` for YAML; the
    /// environment has no files, so no extension names it.
    pub fn from_extension(extension: &str) -> Option<Self> {
        match extension {
            JSON_EXTENSION => Some(Self::Json),
            KDL_EXTENSION => Some(Self::Kdl),
            TOML_EXTENSION => Some(Self::Toml),
            DARL_EXTENSION => Some(Self::Darl),
            _ if YAML_EXTENSIONS.contains(&extension) => Some(Self::Yaml),
            _ => None,
        }
    }

    /// The letter that starts this format's translation rule IDs, as in `J5` or `N1`.
    pub fn rule_prefix(self) -> char {
        match self {
            Self::Env => 'E',
            Self::Json => 'J',
            Self::Kdl => 'K',
            Self::Toml => 'T',
            Self::Darl => 'N',
            Self::Yaml => 'Y',
        }
    }
}

// ========================================================================
// Source
// ========================================================================

impl Source {
    /// `name` is how diagnostics refer to the source, usually its file path.
    pub fn new(name: impl Into<String>, format: Format, text: impl Into<String>) -> Self {
        let text = text.into();
        let line_starts = iter::once(0)
            .chain(text.match_indices('\n').map(|(i, _)| i + 1))
            .collect();
        Self {
            format,
            line_starts,
            name: name.into(),
            text,
        }
    }

    /// The format the text is written in.
    pub fn format(&self) -> Format {
        self.format
    }

    /// How diagnostics refer to the source.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The full source text.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The text of a 1-based line, without its line break; empty past the end.
    pub fn line_text(&self, line: usize) -> &str {
        let Some(&start) = line.checked_sub(1).and_then(|i| self.line_starts.get(i)) else {
            return "";
        };
        let end = self
            .line_starts
            .get(line)
            .map_or(self.text.len(), |&next| next - 1);
        let text = &self.text[start..end];
        text.strip_suffix('\r').unwrap_or(text)
    }

    /// The line and column of a byte offset; offsets past the end clamp to it,
    /// and offsets inside a character count as that character.
    pub fn locate(&self, offset: usize) -> LineColumn {
        let offset = offset.min(self.text.len());
        let line_index = self.line_starts.partition_point(|&start| start <= offset) - 1;
        let line_start = self.line_starts[line_index];
        let prefix = &self.text.as_bytes()[line_start..offset];
        let column = prefix.iter().filter(|&&b| !is_utf8_continuation(b)).count() + 1;
        LineColumn {
            column,
            line: line_index + 1,
        }
    }
}

fn is_utf8_continuation(byte: u8) -> bool {
    byte & 0b1100_0000 == 0b1000_0000
}

// ========================================================================
// SourceMap
// ========================================================================

impl SourceMap {
    /// An empty map.
    pub fn new() -> Self {
        Self::default()
    }

    /// Stores a source and returns its handle.
    pub fn add(&mut self, source: Source) -> SourceId {
        let id = u32::try_from(self.0.len()).expect("fewer than 2^32 sources");
        self.0.push(source);
        SourceId(id)
    }

    /// Reads the file at `path` and stores it as `format`, named by its
    /// path; returns its handle and text.
    pub fn add_file(&mut self, path: &Path, format: Format) -> io::Result<(SourceId, String)> {
        let text = fs::read_to_string(path)?;
        let id = self.add(Source::new(path.display().to_string(), format, &*text));
        Ok((id, text))
    }

    /// Panics for a handle issued by a different map, which is a caller bug.
    pub fn get(&self, id: SourceId) -> &Source {
        &self.0[id.0 as usize]
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn locate(text: &str, offset: usize) -> (usize, usize) {
        let location = Source::new("test", Format::Darl, text).locate(offset);
        (location.line, location.column)
    }

    #[test]
    fn test_locate_counts_lines_and_characters() {
        let text = "a: 1\nbé: 2\n\nlast";
        assert_eq!(locate(text, 0), (1, 1));
        assert_eq!(locate(text, 3), (1, 4));
        assert_eq!(locate(text, 5), (2, 1));
        assert_eq!(locate(text, 8), (2, 3));
        assert_eq!(locate(text, 12), (3, 1));
        assert_eq!(locate(text, 13), (4, 1));
    }

    #[test]
    fn test_line_text_strips_line_breaks() {
        let source = Source::new("test", Format::Darl, "one\r\ntwo\n\nfour");
        assert_eq!(source.line_text(1), "one");
        assert_eq!(source.line_text(2), "two");
        assert_eq!(source.line_text(3), "");
        assert_eq!(source.line_text(4), "four");
        assert_eq!(source.line_text(0), "");
        assert_eq!(source.line_text(5), "");
    }

    #[test]
    fn test_locate_clamps_offsets_past_the_end() {
        assert_eq!(locate("ab\ncd", 99), (2, 3));
        assert_eq!(locate("", 0), (1, 1));
    }

    #[test]
    fn test_source_map_returns_each_source_by_handle() {
        let mut map = SourceMap::new();
        let first = map.add(Source::new("a.json", Format::Json, "{}"));
        let second = map.add(Source::new("b.toml", Format::Toml, "x = 1"));
        assert_eq!(map.get(first).name(), "a.json");
        assert_eq!(map.get(second).format(), Format::Toml);
    }
}
