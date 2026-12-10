//! A JSON value laid out and coloured for a terminal (A14): keys, text, numbers, null.

use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span, Text};
use serde_json::Value;
use unicode_width::UnicodeWidthChar;

/// A detached styled text card. It contains no bindings, references or change sources.
#[derive(Clone)]
pub struct Card {
    text: Text<'static>,
}

impl Card {
    pub(crate) fn new(text: Text<'static>) -> Self {
        Self { text }
    }

    pub(crate) fn plain(&self) -> String {
        self.text.to_string()
    }

    /// The same themed layout is used in scrollback and by a retained presentation widget.
    pub(crate) fn lines(&self, width: u16) -> Vec<Line<'static>> {
        use crate::bindings::card::{BG, BLUE, FG, blank, row};

        let padding = if width > 4 { 2 } else { 0 };
        let content_width = width.saturating_sub(padding * 2).max(1);
        let mut text = self.text.lines.clone();
        if let Some(title) = text.first_mut() {
            for span in &mut title.spans {
                span.style = span.style.add_modifier(Modifier::BOLD);
                if span.style.fg.is_none() {
                    span.style = span.style.fg(BLUE);
                }
            }
        }
        let mut lines = vec![blank(usize::from(width))];
        for line in wrap(text, content_width) {
            let mut spans = vec![Span::raw(" ".repeat(usize::from(padding)))];
            spans.extend(line.spans.into_iter().map(|span| {
                let mut style = span.style.bg(BG);
                if style.fg.is_none() {
                    style = style.fg(FG);
                }
                Span::styled(span.content, style)
            }));
            lines.push(row(spans, Vec::new(), usize::from(width), BG));
        }
        lines.push(blank(usize::from(width)));
        lines
    }
}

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

/// An aligned list of names and their optional, script-authored descriptions.
pub(crate) fn command_help<'a>(
    heading: &str,
    commands: impl Iterator<Item = (&'a str, Option<&'a str>)> + Clone,
) -> Option<Text<'static>> {
    // Aliases are ASCII. Count the indent, slash and two-column gap as well.
    let description_column = commands.clone().map(|(alias, _)| alias.len()).max()? + 5;
    let name_style = Style::new().fg(Color::Reset).add_modifier(Modifier::BOLD);
    let description_style = Style::new().fg(crate::bindings::card::DIM);
    let mut lines = vec![Line::raw(heading.to_owned())];
    for (alias, description) in commands {
        let mut row = vec![
            Span::raw("  "),
            Span::styled(format!("/{alias}"), name_style),
        ];
        let mut description = description.unwrap_or_default().trim().lines();
        if let Some(first) = description.next() {
            row.push(Span::raw(" ".repeat(description_column - alias.len() - 3)));
            row.push(Span::styled(first.to_owned(), description_style));
        }
        lines.push(Line::from(row));
        for line in description {
            lines.push(Line::from(vec![
                Span::raw(" ".repeat(description_column)),
                Span::styled(line.to_owned(), description_style),
            ]));
        }
    }
    Some(Text::from(lines))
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
    fn command_help_wraps_descriptions_and_keeps_names_bright() {
        let help = command_help(
            "Client commands:",
            [("chat", Some("Open the room")), ("list", None)].into_iter(),
        )
        .unwrap();
        let name = &help.lines[1].spans[1];
        let description = &help.lines[1].spans[3];
        assert_eq!(name.content, "/chat");
        assert_eq!(name.style.fg, Some(Color::Reset));
        assert!(name.style.add_modifier.contains(Modifier::BOLD));
        assert_eq!(description.style.fg, Some(crate::bindings::card::DIM));
        assert!(!description.style.add_modifier.contains(Modifier::DIM));
        let style = description.style;
        assert_eq!(help.lines[2].to_string(), "  /list");

        let wrapped = wrap(help.lines, 10);
        assert!(wrapped.iter().all(|line| line.width() <= 10));
        let description = wrapped
            .iter()
            .flat_map(|line| &line.spans)
            .filter(|span| span.style == style)
            .map(|span| span.content.as_ref())
            .collect::<String>();
        assert_eq!(description, "Open the room");
    }

    #[test]
    fn presentation_cards_wrap_with_padding_background_and_heading() {
        let card = Card::new(text(vec![
            Span::raw("Heading\n"),
            Span::styled("abcdefghijk", Style::new().fg(Color::Cyan)),
        ]));
        let rows = card.lines(14);
        let plain: Vec<_> = rows.iter().map(Line::to_string).collect();
        assert_eq!(
            plain,
            [
                "              ",
                "  Heading     ",
                "  abcdefghij  ",
                "  k           ",
                "              "
            ]
        );
        assert!(rows[1].spans[1].style.add_modifier.contains(Modifier::BOLD));
        assert_eq!(rows[2].spans[1].style.fg, Some(Color::Cyan));
        assert!(
            rows.iter()
                .flat_map(|row| &row.spans)
                .all(|span| { span.style.bg == Some(crate::bindings::card::BG) })
        );
        assert_eq!(card.plain(), "Heading\nabcdefghijk");
    }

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
