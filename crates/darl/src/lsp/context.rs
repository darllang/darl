//! Where the cursor is in a configuration, read from the text alone: the
//! keys of the objects around it, and the key its line writes. A file being
//! typed rarely parses, so this follows each format's nesting, braces for
//! Darl and JSON, headers for TOML, indentation for YAML, instead of
//! parsing the file.

use darl::value::Format;

// ========================================================================
// Constants
// ========================================================================

const COMMENT_MARK: char = '#';
const QUOTE: char = '"';
const ESCAPE: char = '\\';
const KEY_SEPARATOR: char = '.';
const LIST_ITEM_MARK: &str = "- ";
const YAML_DOCUMENT_MARK: &str = "---";
const TOML_ARRAY_TABLE: (&str, &str) = ("[[", "]]");
const TOML_TABLE: (&str, &str) = ("[", "]");
/// What a schema line writes before a type: a field's `:`, a declaration's
/// `=`, a union's `|`, a list's or map's `[`.
const TYPE_STARTS: [char; 4] = [':', '=', '|', '['];
const WHERE_KEYWORD: &str = "where";
const DEF_KEYWORD: &str = "def";

// ========================================================================
// Data Structures
// ========================================================================

/// One step from an object to a value inside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Step {
    /// Any item of a list.
    Item,
    Key(String),
}

/// What surrounds the cursor.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Context {
    /// The keys the cursor's line writes, as `a.b = 1` writes `a` and `b`;
    /// empty when the line writes no key yet.
    pub(super) key: Vec<Step>,
    /// The cursor is after the line's key and its separator, where its
    /// value goes; otherwise a key goes there.
    pub(super) in_value: bool,
    /// The object the cursor's line is in.
    pub(super) path: Vec<Step>,
}

/// An object or list a brace opened, with the steps it adds to the path.
struct Frame {
    list: bool,
    steps: Vec<Step>,
}

/// The key a line starts with, and where its value starts.
struct LineKey {
    /// The column where the key starts, after indentation and list marks.
    column: usize,
    /// The columns of the line's `- ` marks.
    items: Vec<usize>,
    steps: Vec<Step>,
    /// Where the value starts, just after the separator; `None` when the
    /// line has a key and no separator yet.
    value: Option<usize>,
}

// ========================================================================
// Entry Point
// ========================================================================

/// The context of byte `offset` in `text`, a configuration in `format`.
pub(super) fn context_at(text: &str, offset: usize, format: Format) -> Context {
    let line_start = text[..offset].rfind('\n').map_or(0, |newline| newline + 1);
    let line_end = text[offset..]
        .find('\n')
        .map_or(text.len(), |newline| offset + newline);
    let line = &text[line_start..line_end];
    let column = offset - line_start;
    let line_key = read_line_key(line, format);
    let path = match format {
        Format::Toml => toml_path(&text[..line_start]),
        Format::Yaml => yaml_path(&text[..line_start], line, column),
        Format::Darl | Format::Env | Format::Json | Format::Kdl => brace_path(&text[..line_start]),
    };
    let (key, in_value) = match line_key {
        Some(line_key) => {
            let in_value = line_key.value.is_some_and(|value| column >= value);
            (line_key.steps, in_value)
        }
        None => (Vec::new(), false),
    };
    Context {
        key,
        in_value,
        path,
    }
}

/// The name at byte `offset` of `text`, such as a type name in a schema.
pub(super) fn word_at(text: &str, offset: usize) -> Option<&str> {
    let start = text[..offset]
        .rfind(|c: char| !is_word_char(c))
        .map_or(0, |index| index + 1);
    let end = text[offset..]
        .find(|c: char| !is_word_char(c))
        .map_or(text.len(), |index| offset + index);
    (start < end).then(|| &text[start..end])
}

/// Whether byte `offset` of the schema `text` is where a type goes: after a
/// field's `:`, a declaration's `=`, or inside a type, and not in a `where`
/// clause or a definition.
pub(super) fn in_type_position(text: &str, offset: usize) -> bool {
    let line_start = text[..offset].rfind('\n').map_or(0, |newline| newline + 1);
    let before = &text[line_start..offset];
    let mut words = before.split_whitespace();
    let is_definition = words.next() == Some(DEF_KEYWORD);
    let in_predicate = before
        .split(|c: char| !is_word_char(c))
        .any(|word| word == WHERE_KEYWORD);
    !is_definition && !in_predicate && before.contains(TYPE_STARTS)
}

// ========================================================================
// Nesting
// ========================================================================

/// The path the braces before `before` leave open: Darl and JSON.
fn brace_path(before: &str) -> Vec<Step> {
    let mut frames: Vec<Frame> = Vec::new();
    // The key a `:` or `=` closed, and the word just read, which opens a
    // Darl block as `server {`.
    let mut pending: Option<String> = None;
    let mut word: Option<String> = None;
    let mut chars = before.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            COMMENT_MARK => {
                for c in chars.by_ref() {
                    if c == '\n' {
                        break;
                    }
                }
            }
            QUOTE => {
                let mut text = String::new();
                while let Some(c) = chars.next() {
                    match c {
                        ESCAPE => text.extend(chars.next()),
                        QUOTE => break,
                        _ => text.push(c),
                    }
                }
                read_word(&mut pending, &mut word, text);
            }
            ':' | '=' => pending = word.take(),
            '{' | '[' => {
                let in_list = frames.last().is_some_and(|frame| frame.list);
                let key = pending.take().or_else(|| word.take());
                let steps = match key {
                    _ if in_list => vec![Step::Item],
                    Some(key) => split_key(&key),
                    None => Vec::new(),
                };
                frames.push(Frame {
                    list: c == '[',
                    steps,
                });
            }
            '}' | ']' => {
                frames.pop();
                pending = None;
                word = None;
            }
            ',' => {
                pending = None;
                word = None;
            }
            c if c.is_whitespace() => {}
            _ => {
                let mut text = String::from(c);
                while let Some(&next) = chars.peek() {
                    if !is_word_char(next) {
                        break;
                    }
                    text.push(next);
                    chars.next();
                }
                read_word(&mut pending, &mut word, text);
            }
        }
    }
    frames.into_iter().flat_map(|frame| frame.steps).collect()
}

/// A word or string just read: the value of a pending key, which it
/// closes, or the next key.
fn read_word(pending: &mut Option<String>, word: &mut Option<String>, text: String) {
    if pending.take().is_some() {
        *word = None;
    } else {
        *word = Some(text);
    }
}

/// The path the last table header before `before` opens.
fn toml_path(before: &str) -> Vec<Step> {
    before
        .lines()
        .rev()
        .find_map(|line| {
            let line = line.trim();
            let (array, inner) = if let Some(inner) = enclosed(line, TOML_ARRAY_TABLE) {
                (true, inner)
            } else {
                (false, enclosed(line, TOML_TABLE)?)
            };
            let mut steps = split_key(inner);
            if array {
                steps.push(Step::Item);
            }
            Some(steps)
        })
        .unwrap_or_default()
}

/// The path the indentation above `before` opens around the cursor at
/// `column` on `line`.
fn yaml_path(before: &str, line: &str, column: usize) -> Vec<Step> {
    let mut reversed = Vec::new();
    let mut target = match read_line_key(line, Format::Yaml) {
        Some(own) => {
            reversed.extend(own.items.iter().map(|_| Step::Item));
            own.items.first().copied().unwrap_or(own.column)
        }
        None => column.min(indentation(line)),
    };
    for above in before.lines().rev() {
        if target == 0 || above.trim_start().starts_with(YAML_DOCUMENT_MARK) {
            break;
        }
        let Some(above) = read_line_key(above, Format::Yaml) else {
            continue;
        };
        if above.column >= target {
            // Inside this item's mapping, below its first key.
            if let Some(&item) = above.items.first().filter(|&&item| item < target) {
                reversed.extend(above.items.iter().map(|_| Step::Item));
                target = item;
            }
            continue;
        }
        reversed.extend(above.items.iter().map(|_| Step::Item));
        reversed.extend(above.steps.into_iter().rev());
        target = above.items.first().copied().unwrap_or(above.column);
    }
    reversed.reverse();
    reversed
}

// ========================================================================
// Lines
// ========================================================================

/// The key `line` starts with, if any. Comments and blank lines have none.
fn read_line_key(line: &str, format: Format) -> Option<LineKey> {
    let mut column = indentation(line);
    let mut items = Vec::new();
    if format == Format::Yaml {
        while line[column..].starts_with(LIST_ITEM_MARK) {
            items.push(column);
            column += LIST_ITEM_MARK.len();
            column += indentation(&line[column..]);
        }
    }
    let rest = &line[column..];
    let (key, after) = if let Some(quoted) = rest.strip_prefix(QUOTE) {
        let end = quoted.find(QUOTE)?;
        (
            vec![Step::Key(quoted[..end].to_owned())],
            &quoted[end + 1..],
        )
    } else {
        let end = rest
            .find(|c: char| !(is_word_char(c) || c == KEY_SEPARATOR))
            .unwrap_or(rest.len());
        if end == 0 {
            return None;
        }
        (split_key(&rest[..end]), &rest[end..])
    };
    let spaces = indentation(after);
    let separator_at = line.len() - after.len() + spaces;
    let value = match after[spaces..].chars().next() {
        Some(':' | '=') => Some(separator_at + 1),
        // A Darl block, as `server {`.
        Some('{') if format == Format::Darl => Some(separator_at + 1),
        _ => None,
    };
    Some(LineKey {
        column,
        items,
        steps: key,
        value,
    })
}

/// `a.b` as the steps `a`, `b`, with any quotes around each key removed.
fn split_key(key: &str) -> Vec<Step> {
    key.split(KEY_SEPARATOR)
        .map(|part| Step::Key(part.trim().trim_matches(QUOTE).to_owned()))
        .collect()
}

/// The text between `open` and `close` when `line` is just that.
fn enclosed<'a>(line: &'a str, (open, close): (&str, &str)) -> Option<&'a str> {
    line.strip_prefix(open)?.strip_suffix(close)
}

fn indentation(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

fn is_word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '-'
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// The context at `|` in `text`.
    fn at(text: &str, format: Format) -> Context {
        let offset = text.find('|').expect("the text marks the cursor");
        context_at(&text.replace('|', ""), offset, format)
    }

    fn keys(names: &[&str]) -> Vec<Step> {
        names
            .iter()
            .map(|name| Step::Key((*name).to_owned()))
            .collect()
    }

    #[test]
    fn test_in_type_position_after_a_type_start_and_before_where() {
        // `^` marks the cursor, since `|` is a union here.
        let at = |text: &str| {
            let offset = text.find('^').unwrap();
            in_type_position(&text.replace('^', ""), offset)
        };
        assert!(at("  port: ^"));
        assert!(at("type Port = Int | ^"));
        assert!(!at("  por^"), "a key goes here");
        assert!(!at("  port: Int where it > ^"), "a predicate goes here");
        assert!(!at("def even(n) = ^"));
    }

    #[test]
    fn test_word_at_finds_a_name_with_dashes_around_the_cursor() {
        let text = "port: K8s-Memory  ";
        assert_eq!(word_at(text, 8), Some("K8s-Memory"));
        assert_eq!(word_at(text, 17), None);
    }

    #[test]
    fn test_darl_path_follows_blocks_and_skips_strings_and_comments() {
        let text = "server {\n  # a { here\n  name: \"}\"\n  tls {\n    ver|\n  }\n}\n";
        let context = at(text, Format::Darl);
        assert_eq!(context.path, keys(&["server", "tls"]));
        assert_eq!(context.key, keys(&["ver"]));
        assert!(!context.in_value);
    }

    #[test]
    fn test_json_path_marks_list_items() {
        let text = "{\n  \"users\": [\n    {\n      \"role\": |\n";
        let context = at(text, Format::Json);
        let mut path = keys(&["users"]);
        path.push(Step::Item);
        assert_eq!(context.path, path);
        assert_eq!(context.key, keys(&["role"]));
        assert!(context.in_value);
    }

    #[test]
    fn test_yaml_path_follows_indentation_through_list_items() {
        let text = "server:\n  name: a\n  users:\n    - name: b\n      ro|\n";
        let context = at(text, Format::Yaml);
        let mut path = keys(&["server", "users"]);
        path.push(Step::Item);
        assert_eq!(context.path, path);
        assert_eq!(context.key, keys(&["ro"]));
    }

    #[test]
    fn test_yaml_path_on_a_blank_line_uses_the_cursor_column() {
        let text = "server:\n  name: a\n  |\nother: 1\n";
        assert_eq!(at(text, Format::Yaml).path, keys(&["server"]));
        let text = "server:\n  name: a\n|\n";
        assert_eq!(at(text, Format::Yaml).path, Vec::new());
    }

    #[test]
    fn test_toml_path_is_the_last_header_and_dotted_keys_split() {
        let text = "a = 1\n[[jobs]]\n[server.tls]\nmin.version = |\n";
        let context = at(text, Format::Toml);
        assert_eq!(context.path, keys(&["server", "tls"]));
        assert_eq!(context.key, keys(&["min", "version"]));
        assert!(context.in_value);
    }
}
