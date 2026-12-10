//! Byte offsets to editor positions and back. Editors count a line's
//! characters in UTF-16 code units, as the protocol's default encoding
//! does, while spans count bytes.

use lsp_types::{Position, Range};

// ========================================================================
// Conversions
// ========================================================================

/// The position of byte `offset` in `text`; an offset past the end, or
/// inside a character, counts up to the character it falls in.
pub(super) fn position_at(text: &str, offset: usize) -> Position {
    let before = &text[..floor_char_boundary(text, offset)];
    let line_start = before.rfind('\n').map_or(0, |newline| newline + 1);
    Position {
        line: count(before.matches('\n').count()),
        character: count(utf16_len(&before[line_start..])),
    }
}

/// The byte offset of `position` in `text`; a line past the end gives the
/// end, and a character past the line's end the line's end.
pub(super) fn offset_at(text: &str, position: Position) -> usize {
    let Some(line_start) = line_start(text, position.line) else {
        return text.len();
    };
    let line_end = text[line_start..]
        .find('\n')
        .map_or(text.len(), |newline| line_start + newline);
    let mut units = 0;
    for (index, c) in text[line_start..line_end].char_indices() {
        if units >= position.character as usize {
            return line_start + index;
        }
        units += c.len_utf16();
    }
    line_end
}

/// The range of bytes `start..end` in `text`.
pub(super) fn range_of(text: &str, start: usize, end: usize) -> Range {
    Range {
        start: position_at(text, start),
        end: position_at(text, end),
    }
}

/// The byte offset where line `line`, counted from 0, starts.
pub(super) fn line_start(text: &str, line: u32) -> Option<usize> {
    if line == 0 {
        return Some(0);
    }
    text.match_indices('\n')
        .nth(line as usize - 1)
        .map(|(newline, _)| newline + 1)
}

// ========================================================================
// Helpers
// ========================================================================

fn utf16_len(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

fn floor_char_boundary(text: &str, offset: usize) -> usize {
    let mut offset = offset.min(text.len());
    while !text.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn position(line: u32, character: u32) -> Position {
        Position { line, character }
    }

    #[test]
    fn test_position_at_counts_utf16_units_not_bytes() {
        // `é` is 2 bytes and 1 unit; `𝄞` is 4 bytes and 2 units.
        let text = "a: 1\nbé𝄞: 2\n";
        let colon = text.find(": 2").unwrap();
        assert_eq!(position_at(text, colon), position(1, 4));
        assert_eq!(position_at(text, text.len()), position(2, 0));
    }

    #[test]
    fn test_offset_at_inverts_position_at_and_clamps() {
        let text = "a: 1\nbé𝄞: 2\n";
        let colon = text.find(": 2").unwrap();
        assert_eq!(offset_at(text, position(1, 4)), colon);
        assert_eq!(offset_at(text, position(0, 99)), 4, "the line's end");
        assert_eq!(offset_at(text, position(9, 0)), text.len());
    }
}
