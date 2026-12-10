//! Human-readable rendering in the style of `rustc`: a header, then each
//! label as the source line with carets under the span.

use std::fmt::Write;

use crate::value::{Source, SourceMap};

use super::model::{Diagnostic, Label};

// ========================================================================
// Rendering
// ========================================================================

/// Renders `diagnostic` against the sources its labels point into.
pub fn render_human(diagnostic: &Diagnostic, sources: &SourceMap) -> String {
    let mut out = format!(
        "{}[{} {}]: {}\n",
        diagnostic.severity,
        diagnostic.code,
        diagnostic.code.name(),
        diagnostic.message
    );
    let gutter = diagnostic
        .labels
        .iter()
        .map(|label| {
            let source = sources.get(label.source);
            source.locate(label.span.start).line.to_string().len()
        })
        .max()
        .unwrap_or(1);
    for label in &diagnostic.labels {
        render_label(&mut out, label, sources.get(label.source), gutter);
    }
    for note in &diagnostic.notes {
        let _ = writeln!(out, "{:gutter$} = note: {note}", "");
    }
    out
}

fn render_label(out: &mut String, label: &Label, source: &Source, gutter: usize) {
    let start = source.locate(label.span.start);
    let end = source.locate(label.span.end);
    let line_text = source.line_text(start.line);
    let _ = writeln!(
        out,
        "{:gutter$}--> {}:{}:{}",
        "",
        source.name(),
        start.line,
        start.column
    );
    let _ = writeln!(out, "{:gutter$} |", "");
    let _ = writeln!(out, "{:>gutter$} | {line_text}", start.line);
    let prefix: String = line_text
        .chars()
        .take(start.column - 1)
        .map(|c| if c == '\t' { '\t' } else { ' ' })
        .collect();
    let line_width = line_text.chars().count() + 1;
    let end_column = if end.line == start.line {
        end.column
    } else {
        line_width
    };
    let carets = "^".repeat(end_column.saturating_sub(start.column).max(1));
    let message = label
        .message
        .as_deref()
        .map(|m| format!(" {m}"))
        .unwrap_or_default();
    let _ = writeln!(out, "{:gutter$} | {prefix}{carets}{message}", "");
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use crate::value::{Format, Span};

    use super::super::model::Code;
    use super::*;

    fn render(text: &str, span: Span) -> String {
        let mut sources = SourceMap::new();
        let id = sources.add(Source::new("config.json", Format::Json, text));
        let diagnostic = Diagnostic::error(
            Code::new(2001, "constraint-violated"),
            "constraint violated",
        )
        .with_label(Label::new(id, span).with_message("must be at most 65535"))
        .with_note("from `port: Int where 1 <= it <= 65535`");
        render_human(&diagnostic, &sources)
    }

    #[test]
    fn test_render_human_points_carets_at_the_span() {
        let text = "{\n  \"port\": 70000\n}\n";
        let start = text.find("70000").unwrap();
        let expected = "\
error[DRL2001 constraint-violated]: constraint violated
 --> config.json:2:11
  |
2 |   \"port\": 70000
  |           ^^^^^ must be at most 65535
  = note: from `port: Int where 1 <= it <= 65535`
";
        assert_eq!(render(text, Span::new(start, start + 5)), expected);
    }

    #[test]
    fn test_render_human_keeps_tabs_and_wide_characters_aligned() {
        let text = "\té: 70000";
        let start = text.find("70000").unwrap();
        let rendered = render(text, Span::new(start, start + 5));
        assert!(
            rendered.contains("1 | \té: 70000\n  | \t   ^^^^^"),
            "{rendered}"
        );
    }

    #[test]
    fn test_render_human_marks_empty_and_multiline_spans() {
        let empty = render("abc", Span::new(3, 3));
        assert!(empty.contains("  |    ^ must"), "{empty}");
        let multiline = render("ab\ncd", Span::new(1, 4));
        assert!(multiline.contains("1 | ab\n  |  ^ must"), "{multiline}");
    }
}
