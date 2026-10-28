//! The visual language the cards share (A85): a 256-colour palette, rows padded to the card's
//! width with a right-aligned part, and the selection margin.

use fava_primitives::RelayUrl;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};

// A card brings its own 256-colour palette, so it reads the same on a dark or a light terminal.
pub(crate) const BG: Color = Color::Indexed(236);
pub(crate) const BAR: Color = Color::Indexed(238);
pub(crate) const SELECTED: Color = Color::Indexed(240);
pub(crate) const FG: Color = Color::Indexed(253);
pub(crate) const DIM: Color = Color::Indexed(245);
pub(crate) const FAINT: Color = Color::Indexed(240);
pub(crate) const GREEN: Color = Color::Indexed(114);
pub(crate) const RED: Color = Color::Indexed(210);
pub(crate) const AMBER: Color = Color::Indexed(221);
pub(crate) const BLUE: Color = Color::Indexed(111);
pub(crate) const INK: Color = Color::Indexed(234);

/// A relay URL without its scheme or trailing slash.
pub(crate) fn host(relay: &RelayUrl) -> String {
    let url = relay.as_str();
    let url = url
        .strip_prefix("wss://")
        .or_else(|| url.strip_prefix("ws://"))
        .unwrap_or(url);
    url.trim_end_matches('/').to_owned()
}

pub(crate) fn short_id(id: &str) -> String {
    if id.len() > 16 {
        format!("{}…{}", &id[..8], &id[id.len() - 8..])
    } else {
        id.to_owned()
    }
}

fn spans_width(spans: &[Span<'_>]) -> usize {
    spans.iter().map(Span::width).sum()
}

/// Cuts `spans` to `width` columns, ending in `…` when anything was cut.
fn cut(spans: Vec<Span<'static>>, width: usize) -> Vec<Span<'static>> {
    if spans_width(&spans) <= width {
        return spans;
    }
    let mut kept = Vec::new();
    let mut used = 0;
    for span in spans {
        let mut text = String::new();
        for character in span.content.chars() {
            let columns = Span::raw(character.to_string()).width();
            if used + columns + 1 > width {
                text.push('…');
                kept.push(Span::styled(text, span.style));
                return kept;
            }
            text.push(character);
            used += columns;
        }
        kept.push(Span::styled(text, span.style));
    }
    kept
}

/// One card row: `left`, then `right` flush with the right edge, padded with `background`.
pub(crate) fn row(
    left: Vec<Span<'static>>,
    right: Vec<Span<'static>>,
    width: usize,
    background: Color,
) -> Line<'static> {
    let right_width = spans_width(&right);
    let mut spans = cut(
        left,
        width.saturating_sub(right_width + usize::from(right_width > 0)),
    );
    let gap = width.saturating_sub(spans_width(&spans) + right_width);
    spans.push(Span::raw(" ".repeat(gap)));
    spans.extend(right);
    Line::from(
        spans
            .into_iter()
            .map(|span| {
                let style = if span.style.bg.is_none() {
                    span.style.bg(background)
                } else {
                    span.style
                };
                let style = if style.fg.is_none() {
                    style.fg(FG)
                } else {
                    style
                };
                Span::styled(span.content, style)
            })
            .collect::<Vec<_>>(),
    )
}

pub(crate) fn blank(width: usize) -> Line<'static> {
    row(Vec::new(), Vec::new(), width, BG)
}

pub(crate) fn styled(text: impl Into<String>, color: Color) -> Span<'static> {
    Span::styled(text.into(), Style::new().fg(color))
}

pub(crate) fn bold(text: impl Into<String>, color: Color) -> Span<'static> {
    Span::styled(
        text.into(),
        Style::new().fg(color).add_modifier(Modifier::BOLD),
    )
}

/// A status badge: `word` in capitals, dark on `colour`.
pub(crate) fn badge(word: &str, colour: Color) -> Span<'static> {
    Span::styled(
        format!(" {} ", word.to_uppercase()),
        Style::new().fg(INK).bg(colour).add_modifier(Modifier::BOLD),
    )
}

pub(crate) fn pad(text: &str, width: usize) -> String {
    format!("{text:<width$}")
}

/// Which row is selected, for the selection's background and pointer.
#[derive(Clone, Copy)]
pub(crate) struct Selection(pub(crate) Option<usize>);

impl Selection {
    /// `plain`, or the selection's background on the selected row.
    pub(crate) fn background(self, index: usize, plain: Color) -> Color {
        if self.0 == Some(index) {
            SELECTED
        } else {
            plain
        }
    }

    /// The left margin `plain`; on the selected row the pointer takes the place of its last
    /// column, so nothing shifts.
    pub(crate) fn margin(self, index: usize, plain: &'static str) -> Span<'static> {
        if self.0 == Some(index) {
            bold(format!("{}▸", &plain[..plain.len() - 1]), FG)
        } else {
            Span::raw(plain)
        }
    }
}
