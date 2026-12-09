//! KDL's comments, found by a light scan of the text: `//` line comments,
//! `/* */` block comments, which nest, and `/-` slashdash comments, which
//! comment out a node, an argument, a property, or a children block.

use crate::value::Span;

use super::comments::comment_text;

// ========================================================================
// Constants
// ========================================================================

const LINE_COMMENT: &str = "//";
const BLOCK_OPEN: &str = "/*";
const BLOCK_CLOSE: &str = "*/";
const SLASHDASH: &str = "/-";
const MULTILINE_QUOTE: &str = "\"\"\"";
/// What a line inside a block comment may start with for decoration.
const BLOCK_DECORATION: char = '*';
/// Characters that end a bare KDL value or identifier.
const VALUE_END: &[char] = &[';', '{', '}', '(', ')', '=', '"', '\\', '/'];

// ========================================================================
// Data Structures
// ========================================================================

/// A comment, or a slashdashed node, with nothing else on its lines.
pub(super) struct OwnLineComment {
    /// One text per line it spans.
    pub(super) lines: Vec<String>,
    pub(super) span: Span,
}

/// What a node scan does at a children block that does not close on the
/// line it opens on.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Children {
    /// Steps over it, as for a slashdashed node.
    Skip,
    /// Stops before it, so the scan stays on the node's own line.
    Stop,
}

struct Scanner<'a> {
    /// Comments found on the way, each on one line of text.
    pieces: Vec<String>,
    pos: usize,
    text: &'a str,
}

// ========================================================================
// Entry Points
// ========================================================================

/// The comments and slashdashed nodes in `text` that stand on lines of
/// their own, in order.
pub(super) fn own_line_comments(text: &str) -> Vec<OwnLineComment> {
    let mut scanner = Scanner::new(text, 0);
    let mut found = Vec::new();
    loop {
        scanner.skip_separators();
        let Some(rest) = text.get(scanner.pos..).filter(|rest| !rest.is_empty()) else {
            return found;
        };
        let start = scanner.pos;
        let lines = if rest.starts_with(LINE_COMMENT) {
            Some(vec![scanner.line_comment()])
        } else if rest.starts_with(BLOCK_OPEN) {
            Some(block_lines(&scanner.block_comment()))
        } else if rest.starts_with(SLASHDASH) {
            scanner.pos += SLASHDASH.len();
            scanner.skip_blanks();
            scanner.skip_node(Children::Skip);
            if line_rest(text, scanner.pos)
                .trim_start()
                .starts_with(LINE_COMMENT)
            {
                scanner.pos += line_rest(text, scanner.pos).len();
            }
            Some(raw_lines(text, start, scanner.pos))
        } else {
            scanner.skip_node(Children::Stop);
            if scanner.peek() == Some('{') {
                scanner.pos += 1;
            }
            None
        };
        if let Some(lines) = lines
            && stands_alone(text, start, scanner.pos)
        {
            let span = Span::new(start, scanner.pos);
            found.push(OwnLineComment { lines, span });
        }
    }
}

/// The comments from `offset` to the end of its line, in order: line and
/// block comments, and slashdashed parts, through every node on the line.
pub(super) fn line_comments(text: &str, offset: usize) -> Vec<String> {
    let mut scanner = Scanner::new(text, offset);
    loop {
        scanner.skip_blanks();
        match scanner.peek() {
            None | Some('\n') => return scanner.pieces,
            Some(';' | '{' | '}') => scanner.pos += 1,
            Some(_) if scanner.rest().starts_with(SLASHDASH) => scanner.slashdash_node(),
            Some(_) => scanner.skip_node(Children::Stop),
        }
    }
}

// ========================================================================
// Scanner
// ========================================================================

impl<'a> Scanner<'a> {
    fn new(text: &'a str, pos: usize) -> Self {
        Self {
            pieces: Vec::new(),
            pos,
            text,
        }
    }

    fn rest(&self) -> &'a str {
        self.text.get(self.pos..).unwrap_or_default()
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn bump(&mut self) {
        self.pos += self.peek().map_or(0, char::len_utf8);
    }

    // --------------------------------------------------------------
    // Nodes
    // --------------------------------------------------------------

    /// Steps to the next node: past blanks, line breaks, `;`, and `}`.
    fn skip_separators(&mut self) {
        while let Some(c) = self.peek() {
            if !(c.is_whitespace() || c == ';' || c == '}') {
                return;
            }
            self.bump();
        }
    }

    fn skip_blanks(&mut self) {
        while self.peek().is_some_and(|c| c.is_whitespace() && c != '\n') {
            self.bump();
        }
    }

    /// Steps over one node up to its end: a line break, `;`, or the `}` of
    /// its parent. A `//` comment ends it too.
    fn skip_node(&mut self, children: Children) {
        while let Some(c) = self.peek() {
            match c {
                '\n' | ';' | '}' => return,
                '{' if children == Children::Skip => self.skip_block(),
                '{' if self.closes_on_line() => self.scan_block(),
                '{' => return,
                '\\' => {
                    self.bump();
                    self.skip_blanks();
                    if self.rest().starts_with(LINE_COMMENT) {
                        let comment = self.line_comment();
                        self.pieces.push(comment);
                    }
                    if self.peek() == Some('\n') {
                        self.bump();
                    }
                }
                '/' if self.rest().starts_with(LINE_COMMENT) => {
                    let comment = self.line_comment();
                    self.pieces.push(comment);
                    return;
                }
                '/' if self.rest().starts_with(BLOCK_OPEN) => {
                    let inner = self.block_comment();
                    self.pieces.push(block_lines(&inner).join(" "));
                }
                '/' if self.rest().starts_with(SLASHDASH) => self.slashdash_entry(),
                '"' | '#' => self.skip_string_or_word(),
                _ => self.bump(),
            }
        }
    }

    /// `/-node ...`, children and all, as one piece.
    fn slashdash_node(&mut self) {
        let start = self.pos;
        self.pos += SLASHDASH.len();
        self.skip_blanks();
        let mut inner = Scanner::new(self.text, self.pos);
        inner.skip_node(Children::Skip);
        self.pos = inner.pos;
        self.pieces.push(collapse(&self.text[start..self.pos]));
    }

    /// `/-value`, `/-key=value`, or `/-{ ... }`, as one piece.
    fn slashdash_entry(&mut self) {
        let start = self.pos;
        self.pos += SLASHDASH.len();
        self.skip_blanks();
        if self.peek() == Some('{') {
            self.skip_block();
        } else {
            self.skip_value();
            if self.peek() == Some('=') {
                self.bump();
                self.skip_value();
            }
        }
        self.pieces.push(collapse(&self.text[start..self.pos]));
    }

    /// A value or a key, with its `(type)` annotation.
    fn skip_value(&mut self) {
        if self.peek() == Some('(') {
            while self.peek().is_some_and(|c| c != ')' && c != '\n') {
                self.bump();
            }
            self.bump();
        }
        self.skip_string_or_word();
    }

    fn skip_string_or_word(&mut self) {
        let rest = self.rest();
        let hashes = rest.chars().take_while(|&c| c == '#').count();
        if rest[hashes..].starts_with('"') {
            self.skip_string(hashes);
            return;
        }
        self.pos += hashes;
        while self
            .peek()
            .is_some_and(|c| !c.is_whitespace() && !VALUE_END.contains(&c))
        {
            self.bump();
        }
    }

    /// A quoted, raw (`#"..."#`), or multi-line string.
    fn skip_string(&mut self, hashes: usize) {
        self.pos += hashes;
        let closing_hashes = "#".repeat(hashes);
        let (quote, is_escaped) = if self.rest().starts_with(MULTILINE_QUOTE) {
            (MULTILINE_QUOTE, hashes == 0)
        } else {
            ("\"", hashes == 0)
        };
        self.pos += quote.len();
        let closing = format!("{quote}{closing_hashes}");
        while !self.rest().is_empty() {
            if is_escaped && self.peek() == Some('\\') {
                self.bump();
                self.bump();
            } else if self.rest().starts_with(&closing) {
                self.pos += closing.len();
                return;
            } else {
                self.bump();
            }
        }
    }

    // --------------------------------------------------------------
    // Blocks and comments
    // --------------------------------------------------------------

    /// Whether the children block at the cursor closes on the same line.
    fn closes_on_line(&self) -> bool {
        let mut ahead = Scanner::new(self.text, self.pos);
        ahead.skip_block();
        !self.text[self.pos..ahead.pos].contains('\n')
    }

    /// Steps over a children block, comments and all.
    fn skip_block(&mut self) {
        let mut ahead = Scanner::new(self.text, self.pos);
        ahead.scan_block();
        self.pos = ahead.pos;
    }

    /// Reads the nodes of a children block, keeping their comments.
    fn scan_block(&mut self) {
        self.bump();
        loop {
            self.skip_blanks();
            match self.peek() {
                None => return,
                Some('}') => {
                    self.bump();
                    return;
                }
                Some('\n' | ';') => self.bump(),
                Some(_) if self.rest().starts_with(SLASHDASH) => self.slashdash_node(),
                Some(_) => self.skip_node(Children::Stop),
            }
            // A child that stopped at a block spanning lines steps into it.
            if self.peek() == Some('{') {
                self.scan_block();
            }
        }
    }

    /// `// text`, without the marker; the cursor stops at the line break.
    fn line_comment(&mut self) -> String {
        let rest = line_rest(self.text, self.pos);
        self.pos += rest.len();
        comment_text(&rest[LINE_COMMENT.len()..])
    }

    /// The text inside `/* ... */`, which may nest.
    fn block_comment(&mut self) -> String {
        self.pos += BLOCK_OPEN.len();
        let start = self.pos;
        let mut depth = 1;
        while !self.rest().is_empty() {
            if self.rest().starts_with(BLOCK_OPEN) {
                depth += 1;
                self.pos += BLOCK_OPEN.len();
            } else if self.rest().starts_with(BLOCK_CLOSE) {
                depth -= 1;
                self.pos += BLOCK_CLOSE.len();
                if depth == 0 {
                    return self.text[start..self.pos - BLOCK_CLOSE.len()].to_owned();
                }
            } else {
                self.bump();
            }
        }
        self.text[start..].to_owned()
    }
}

// ========================================================================
// Helpers
// ========================================================================

/// A block comment's text, one line per line, without `*` decoration or
/// empty first and last lines.
fn block_lines(inner: &str) -> Vec<String> {
    let mut lines: Vec<String> = inner
        .split('\n')
        .map(|line| {
            let line = line.trim();
            line.strip_prefix(BLOCK_DECORATION)
                .map_or(line, str::trim_start)
                .to_owned()
        })
        .collect();
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    let leading = lines.iter().take_while(|line| line.is_empty()).count();
    lines.drain(..leading);
    lines
}

/// The source text from `start` to `end`, one line per line, indented as
/// it was relative to the first.
fn raw_lines(text: &str, start: usize, end: usize) -> Vec<String> {
    let indent = start - line_start(text, start);
    text[start..end]
        .split('\n')
        .enumerate()
        .map(|(index, line)| {
            let line = if index == 0 {
                line
            } else {
                let blank = line.len() - line.trim_start().len();
                &line[blank.min(indent)..]
            };
            line.trim_end().to_owned()
        })
        .collect()
}

/// Whether only blanks share the lines of `start..end` with it.
fn stands_alone(text: &str, start: usize, end: usize) -> bool {
    text[line_start(text, start)..start].trim().is_empty() && line_rest(text, end).trim().is_empty()
}

/// Where the line holding `offset` starts.
pub(super) fn line_start(text: &str, offset: usize) -> usize {
    text[..offset].rfind('\n').map_or(0, |index| index + 1)
}

/// The text from `offset` to the end of its line.
fn line_rest(text: &str, offset: usize) -> &str {
    let rest = text.get(offset..).unwrap_or_default();
    &rest[..rest.find('\n').unwrap_or(rest.len())]
}

/// `text` with every run of whitespace made one space.
fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn own_lines(text: &str) -> Vec<Vec<String>> {
        own_line_comments(text)
            .into_iter()
            .map(|comment| comment.lines)
            .collect()
    }

    #[test]
    fn test_own_line_comments_finds_slashdashed_nodes_and_blocks() {
        let text = "\
/* one
 * two */
a 1
/-b \"x\" {
  c \"}\"
}
d { /-e 2; f 3 }
  // three
";
        assert_eq!(
            own_lines(text),
            [
                vec!["one", "two"],
                vec!["/-b \"x\" {", "  c \"}\"", "}"],
                vec!["three"],
            ]
        );
    }

    #[test]
    fn test_line_comments_reads_every_part_of_a_line() {
        let text =
            "node /* why */ 1 /-2 /-k=\"v w\" \"/* not */\" { x /* in */ 1 } // end\nnext 1\n";
        assert_eq!(
            line_comments(text, 0),
            ["why", "/-2", "/-k=\"v w\"", "in", "end"]
        );
        let text = "a 1; /-b 2 { c }\n";
        assert_eq!(line_comments(text, 0), ["/-b 2 { c }"]);
        let text = "parent { // opens\n  child 1\n}\n";
        assert_eq!(line_comments(text, 0), ["opens"]);
    }
}
