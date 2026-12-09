//! Line-aware insertion and removal in text: indentation read from the
//! line a span starts on, and whole lines taken out when an entry is alone
//! on them, its comments above with it.

use crate::value::Span;

// ========================================================================
// Functions
// ========================================================================

/// Where the line holding `offset` starts.
pub(crate) fn line_start(text: &str, offset: usize) -> usize {
    text[..offset].rfind('\n').map_or(0, |at| at + 1)
}

/// Where the line holding `offset` ends, after its newline if it has one.
pub(crate) fn line_end(text: &str, offset: usize) -> usize {
    text[offset..]
        .find('\n')
        .map_or(text.len(), |at| offset + at + 1)
}

/// The blanks the line holding `offset` starts with.
pub(crate) fn indent_at(text: &str, offset: usize) -> &str {
    let start = line_start(text, offset);
    let line = &text[start..];
    &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
}

/// `fragment` with every line after its first indented by `indent`, so a
/// value spread over lines lines up under the entry it is written in.
pub(crate) fn indented(fragment: &str, indent: &str) -> String {
    let mut lines = fragment.trim().lines();
    let mut out = lines.next().unwrap_or_default().to_string();
    for line in lines {
        out.push('\n');
        if !line.trim().is_empty() {
            out.push_str(indent);
        }
        out.push_str(line);
    }
    out
}

/// The text to take out to remove the entry at `entry`: its whole lines
/// and the comment lines just above it when it is alone on them, else the
/// entry and the comma beside it.
pub(crate) fn removal(text: &str, entry: Span) -> Span {
    let start = line_start(text, entry.start);
    let end = line_end(text, entry.end);
    let before = &text[start..entry.start];
    let after = text[entry.end..end].trim();
    let alone = before.trim().is_empty() && (after.is_empty() || after.starts_with('#'));
    if alone {
        return Span::new(comments_above(text, start), end);
    }
    let rest = &text[entry.end..];
    let gap = rest.len() - rest.trim_start_matches([' ', '\t']).len();
    if rest[gap..].starts_with(',') {
        let after_comma = &rest[gap + 1..];
        let blanks = after_comma.len() - after_comma.trim_start_matches([' ', '\t']).len();
        return Span::new(entry.start, entry.end + gap + 1 + blanks);
    }
    let lead = text[..entry.start].trim_end_matches([' ', '\t']);
    match lead.ends_with(',') {
        true => Span::new(lead.len() - 1, entry.end),
        false => entry,
    }
}

/// Where the comment lines directly above the line at `start` begin, no
/// blank line between them; `start` when there are none.
fn comments_above(text: &str, start: usize) -> usize {
    let mut top = start;
    while top > 0 {
        let above = line_start(text, top - 1);
        match text[above..top].trim_start().starts_with('#') {
            true => top = above,
            false => break,
        }
    }
    top
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// `text` with what `removal` takes for the span of `entry` taken out.
    fn removed(text: &str, entry: &str) -> String {
        let start = text.find(entry).expect("the entry is in the text");
        let span = removal(text, Span::new(start, start + entry.len()));
        format!("{}{}", &text[..span.start], &text[span.end..])
    }

    #[test]
    fn test_an_entry_alone_goes_with_its_lines_and_its_comments_above() {
        let text = "a: 1\n\n# about b\n# more\nb: 2 # tail\nc: 3\n";
        assert_eq!(removed(text, "b: 2"), "a: 1\n\nc: 3\n");
    }

    #[test]
    fn test_an_entry_sharing_its_line_goes_with_one_comma() {
        assert_eq!(removed("x: [1, 2, 3]", "2"), "x: [1, 3]");
        assert_eq!(removed("x: [1, 2, 3]", "3"), "x: [1, 2]");
        assert_eq!(removed("{ a: 1, b: 2 }", "a: 1"), "{ b: 2 }");
    }

    #[test]
    fn test_a_fragment_over_lines_lines_up_under_its_entry() {
        assert_eq!(indented("{\n  a: 1\n}", "    "), "{\n      a: 1\n    }");
    }
}
