//! A JSON value laid out and coloured for a terminal (A14): keys, text, numbers, null.

use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span, Text};
use serde_json::Value;
use unicode_width::UnicodeWidthChar;

/// Indented, coloured JSON, one `Line` per row.
pub(crate) fn lines(value: &Value) -> Vec<Line<'static>> {
    let mut rows = Rows::default();
    write(&mut rows, value, 0);
    rows.finish()
}

/// Concatenates narration spans, preserving their colors across line breaks.
pub(crate) fn text(spans: Vec<Span<'static>>) -> Text<'static> {
    let mut lines = vec![Line::default()];
    for span in spans {
        for (index, part) in span.content.split('\n').enumerate() {
            if index > 0 {
                lines.push(Line::default());
            }
            lines
                .last_mut()
                .unwrap()
                .spans
                .push(Span::styled(part.to_owned(), span.style));
        }
    }
    Text::from(lines)
}

/// Breaks every line at `width` columns without losing text or span styles.
pub(crate) fn wrap(lines: Vec<Line<'static>>, width: u16) -> Vec<Line<'static>> {
    let width = usize::from(width.max(1));
    let mut wrapped = Vec::new();
    for line in lines {
        let mut current: Vec<Span<'static>> = Vec::new();
        let mut used = 0;
        for span in line.spans {
            let mut chunk = String::new();
            for character in span.content.chars() {
                let columns = character.width().unwrap_or(0);
                if used > 0 && used + columns > width {
                    if !chunk.is_empty() {
                        current.push(Span::styled(std::mem::take(&mut chunk), span.style));
                    }
                    wrapped.push(Line::from(std::mem::take(&mut current)));
                    used = 0;
                }
                chunk.push(character);
                used += columns;
            }
            if !chunk.is_empty() {
                current.push(Span::styled(chunk, span.style));
            }
        }
        wrapped.push(Line::from(current));
    }
    wrapped
}

#[derive(Default)]
struct Rows {
    done: Vec<Line<'static>>,
    current: Vec<Span<'static>>,
}

impl Rows {
    fn push(&mut self, text: impl Into<String>, style: Style) {
        self.current.push(Span::styled(text.into(), style));
    }

    fn line_break(&mut self, depth: usize) {
        self.done
            .push(Line::from(std::mem::take(&mut self.current)));
        self.current.push(Span::raw("  ".repeat(depth)));
    }

    fn finish(mut self) -> Vec<Line<'static>> {
        self.done.push(Line::from(self.current));
        self.done
    }
}

fn quoted(text: &str) -> String {
    serde_json::to_string(text).expect("a string is valid JSON")
}

fn write(rows: &mut Rows, value: &Value, depth: usize) {
    match value {
        Value::Null => rows.push("null", Style::new().add_modifier(Modifier::DIM)),
        Value::Bool(value) => rows.push(
            if *value { "true" } else { "false" },
            Style::new().fg(Color::Magenta),
        ),
        Value::Number(number) => rows.push(number.to_string(), Style::new().fg(Color::Yellow)),
        Value::String(text) => rows.push(quoted(text), Style::new().fg(Color::Green)),
        Value::Array(items) if items.is_empty() => rows.push("[]", Style::new()),
        Value::Array(items) => {
            rows.push("[", Style::new());
            for (index, item) in items.iter().enumerate() {
                rows.line_break(depth + 1);
                write(rows, item, depth + 1);
                if index + 1 < items.len() {
                    rows.push(",", Style::new());
                }
            }
            rows.line_break(depth);
            rows.push("]", Style::new());
        }
        Value::Object(members) if members.is_empty() => rows.push("{}", Style::new()),
        Value::Object(members) => {
            rows.push("{", Style::new());
            for (index, (name, value)) in members.iter().enumerate() {
                rows.line_break(depth + 1);
                rows.push(quoted(name), Style::new().fg(Color::Cyan));
                rows.push(": ", Style::new());
                write(rows, value, depth + 1);
                if index + 1 < members.len() {
                    rows.push(",", Style::new());
                }
            }
            rows.line_break(depth);
            rows.push("}", Style::new());
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_long_line_wraps_at_the_width_without_losing_text() {
        let lines = vec![Line::from(vec![
            Span::styled("abcd", Style::new().fg(Color::Red)),
            Span::raw("efghij"),
        ])];
        let wrapped = wrap(lines, 4);
        let text: Vec<_> = wrapped.iter().map(Line::to_string).collect();
        assert_eq!(text, ["abcd", "efgh", "ij"]);
        assert_eq!(wrapped[0].spans[0].style, Style::new().fg(Color::Red));
    }

    #[test]
    fn json_is_indented_and_coloured() {
        let rows = lines(&json!({ "a": 1, "b": ["x"], "c": null, "d": -2 }));
        let plain: Vec<String> = rows.iter().map(Line::to_string).collect();
        assert_eq!(
            plain,
            [
                "{",
                "  \"a\": 1,",
                "  \"b\": [",
                "    \"x\"",
                "  ],",
                "  \"c\": null,",
                "  \"d\": -2",
                "}"
            ]
        );
        assert_eq!(rows[1].spans[1].style, Style::new().fg(Color::Cyan));
        assert_eq!(rows[1].spans[3].style, Style::new().fg(Color::Yellow));
        assert_eq!(rows[3].spans[1].style, Style::new().fg(Color::Green));
    }
}
