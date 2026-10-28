//! The widget of a live `PublicationState` (A85): a card with a title bar and a status badge, the
//! event, a row per relay and a progress bar. The title bar and each relay row can be selected;
//! their actions are ordinary lines on the value's variable.

use fava_primitives::RelayUrl;
use fava_publications::{PublicationRecord, PublicationState, RelayAnswer};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget as _};

use crate::value::{Native, Value};
use crate::widget::{Action, Pulse, Row, Widget};

// The card brings its own 256-colour palette, so it reads the same on a dark or a light terminal.
const BG: Color = Color::Indexed(236);
const BAR: Color = Color::Indexed(238);
const SELECTED: Color = Color::Indexed(240);
const FG: Color = Color::Indexed(253);
const DIM: Color = Color::Indexed(245);
const FAINT: Color = Color::Indexed(240);
const GREEN: Color = Color::Indexed(114);
const RED: Color = Color::Indexed(210);
const AMBER: Color = Color::Indexed(221);
const BLUE: Color = Color::Indexed(111);
const INK: Color = Color::Indexed(234);

/// Rows above the relays: the title bar, a gap, the content, the signature and a gap.
const HEAD: usize = 5;
/// Rows below the relays: a gap, the progress bar and a gap.
const FOOT: usize = 3;

const SPINNER: [char; 10] = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];

/// The spinner's frame, one every 100 ms the card has been shown.
fn spinner(pulse: Pulse) -> char {
    let step = usize::try_from(pulse.elapsed().as_millis() / 100).unwrap_or(0);
    SPINNER[step % SPINNER.len()]
}

/// Draws a publication's progress.
pub(crate) struct Card;

/// Whether the publication needs nothing more from anyone.
fn finished(state: &PublicationState) -> bool {
    state.record.is_terminal() || state.signing_error.is_some()
}

/// How many target relays answered, and how many of those accepted, as fava-publications
/// counts them.
fn answered(record: &PublicationRecord) -> (usize, usize) {
    let answered = record.targets.len() - record.unanswered_relays().count();
    let accepted = record
        .targets
        .iter()
        .filter(|relay| {
            matches!(
                record.answers.get(*relay),
                Some(RelayAnswer::Accepted { .. })
            )
        })
        .count();
    (answered, accepted)
}

/// How the publication stands, in words and a colour.
fn status(state: &PublicationState) -> (&'static str, Color) {
    let record = &state.record;
    let (answered, accepted) = answered(record);
    if state.signing_error.is_some() {
        ("signing failed", RED)
    } else if record.stopped {
        ("stopped", AMBER)
    } else if record.event.sig.is_none() {
        ("awaiting signature", AMBER)
    } else if !record.is_terminal() {
        ("sending", BLUE)
    } else if accepted == answered {
        ("delivered", GREEN)
    } else if accepted == 0 {
        ("refused", RED)
    } else {
        ("partly delivered", AMBER)
    }
}

fn host(relay: &RelayUrl) -> String {
    let url = relay.as_str();
    let url = url
        .strip_prefix("wss://")
        .or_else(|| url.strip_prefix("ws://"))
        .unwrap_or(url);
    url.trim_end_matches('/').to_owned()
}

fn short_id(id: &str) -> String {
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
fn row(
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

fn blank(width: usize) -> Line<'static> {
    row(Vec::new(), Vec::new(), width, BG)
}

fn styled(text: impl Into<String>, color: Color) -> Span<'static> {
    Span::styled(text.into(), Style::new().fg(color))
}

fn bold(text: impl Into<String>, color: Color) -> Span<'static> {
    Span::styled(
        text.into(),
        Style::new().fg(color).add_modifier(Modifier::BOLD),
    )
}

fn pad(text: &str, width: usize) -> String {
    format!("{text:<width$}")
}

/// A relay's mark, word, colour and message, given whether the event is signed yet and whether
/// the publication was stopped. A stop leaves a destination without an answer unsettled
/// (publications A14), so a late answer can still replace "not sent".
fn relay_state(
    answer: Option<&RelayAnswer>,
    signed: bool,
    stopped: bool,
) -> (&'static str, &'static str, Color, &str) {
    match answer {
        Some(RelayAnswer::Accepted { message }) => ("●", "accepted", GREEN, message),
        Some(RelayAnswer::Refused { message }) => ("✕", "refused", RED, message),
        None if stopped => ("◌", "not sent · stopped", DIM, ""),
        None if signed => ("◌", "sending", BLUE, ""),
        None => ("◌", "waiting", DIM, ""),
    }
}

/// The line that stops the publication `variable` holds.
pub(crate) fn stop_line(variable: &str) -> String {
    format!("$fava.default().stop_publication({variable}.record.id)")
}

/// The line that publishes the signed event `variable` holds again, to `relay` only, as a new
/// publication (publications A25), and reads it, so the new publication gets its own card.
pub(crate) fn retry_line(variable: &str, relay: &RelayUrl) -> String {
    format!(
        "$fava.default().publication($fava.scoped(fava::Scope::new().with_exclusive_relays([\"{relay}\"])).publish({variable}.record.event))"
    )
}

impl Card {
    /// The card as lines `width` columns wide, the selected row highlighted.
    fn lines(
        state: &PublicationState,
        pulse: Pulse,
        focus: Option<usize>,
        width: usize,
    ) -> Vec<Line<'static>> {
        let record = &state.record;
        let signed = record.event.sig.is_some();
        let (word, colour) = status(state);
        let background = |index: usize, plain: Color| {
            if focus == Some(index) {
                SELECTED
            } else {
                plain
            }
        };
        // The pointer takes the place of the margin's last column, so nothing shifts.
        let margin = |index: usize, plain: &'static str| {
            if focus == Some(index) {
                bold(format!("{}▸", &plain[..plain.len() - 1]), FG)
            } else {
                Span::raw(plain)
            }
        };
        let mark = if finished(state) {
            bold("✓", GREEN)
        } else {
            styled(spinner(pulse).to_string(), BLUE)
        };
        let seconds = format!("{:.1} s", pulse.elapsed().as_secs_f32());
        let mut lines = vec![row(
            vec![
                margin(0, " "),
                Span::styled(
                    format!(" {} ", word.to_uppercase()),
                    Style::new().fg(INK).bg(colour).add_modifier(Modifier::BOLD),
                ),
                Span::raw("  "),
                bold("Publication", FG),
                styled(format!("  kind {}", record.event.kind), DIM),
            ],
            vec![mark, Span::raw(" "), styled(seconds, DIM), Span::raw(" ")],
            width,
            background(0, BAR),
        )];
        lines.push(blank(width));
        lines.push(row(
            vec![
                Span::raw("  "),
                styled(format!("“{}”", record.event.content), FG),
            ],
            Vec::new(),
            width,
            BG,
        ));
        let signature = match (&state.signing_error, signed) {
            (Some(error), _) => styled(format!("✕ signing failed: {error}"), RED),
            (None, true) => styled("✓ signed", GREEN),
            (None, false) => styled("◔ waiting for a signer", AMBER),
        };
        lines.push(row(
            vec![
                Span::raw("  "),
                signature,
                styled("   event ", DIM),
                styled(short_id(&record.event.id.to_hex()), DIM),
            ],
            Vec::new(),
            width,
            BG,
        ));
        lines.push(blank(width));
        let column = record
            .targets
            .iter()
            .map(|relay| host(relay).chars().count())
            .max()
            .unwrap_or(0)
            + 3;
        for (index, relay) in record.targets.iter().enumerate() {
            let (symbol, word, colour, message) =
                relay_state(record.answers.get(relay), signed, record.stopped);
            let index = index + 1;
            lines.push(row(
                vec![
                    margin(index, "  "),
                    styled(symbol, colour),
                    Span::raw(" "),
                    styled(pad(&host(relay), column), FG),
                    bold(pad(word, 10), colour),
                    Span::raw(" "),
                    styled(message.to_owned(), DIM),
                ],
                Vec::new(),
                width,
                background(index, BG),
            ));
        }
        lines.push(blank(width));
        let total = record.targets.len().max(1);
        let bar = 24;
        let (answered_relays, accepted_relays) = answered(record);
        let accepted = bar * accepted_relays / total;
        let answered = bar * answered_relays / total;
        lines.push(row(
            vec![
                Span::raw("  "),
                styled("━".repeat(accepted), GREEN),
                styled("━".repeat(answered - accepted), RED),
                styled("━".repeat(bar - answered), FAINT),
                styled(
                    format!(
                        "  {} of {} relays answered{}",
                        answered_relays,
                        record.targets.len(),
                        if record.stopped { " · stopped" } else { "" }
                    ),
                    DIM,
                ),
            ],
            Vec::new(),
            width,
            BG,
        ));
        lines.push(blank(width));
        lines
    }
}

impl Widget for Card {
    type State = PublicationState;

    fn state(value: &Value) -> Option<&PublicationState> {
        match value {
            Value::Native(Native::PublicationState(state)) => Some(state),
            _ => None,
        }
    }

    fn height(&self, state: &PublicationState, _: u16) -> u16 {
        u16::try_from(HEAD + state.record.targets.len() + FOOT).unwrap_or(u16::MAX)
    }

    fn draw(
        &self,
        state: &PublicationState,
        pulse: Pulse,
        focus: Option<usize>,
        area: Rect,
        buffer: &mut Buffer,
    ) {
        let lines = Self::lines(state, pulse, focus, usize::from(area.width));
        Paragraph::new(lines).render(area, buffer);
    }

    /// The title bar, then one row per relay. Stopping is offered while delivery goes on;
    /// retrying, on a relay that refused a signed event.
    fn rows(&self, state: &PublicationState, variable: &str) -> Vec<Row> {
        let record = &state.record;
        let stop = (!finished(state)).then(|| Action::new('s', "stop", stop_line(variable)));
        let signed = record.event.sig.is_some();
        let mut rows = vec![Row {
            actions: stop.clone().into_iter().collect(),
        }];
        for relay in &record.targets {
            let mut actions = Vec::new();
            if signed && matches!(record.answers.get(relay), Some(RelayAnswer::Refused { .. })) {
                actions.push(Action::new('r', "retry", retry_line(variable, relay)));
            }
            actions.extend(stop.clone());
            rows.push(Row { actions });
        }
        rows
    }

    fn done(&self, state: &PublicationState) -> bool {
        finished(state)
    }

    fn summary(&self, state: &PublicationState) -> Vec<Span<'static>> {
        let record = &state.record;
        let total = record.targets.len();
        let (answered, accepted) = answered(record);
        let text = if let Some(error) = &state.signing_error {
            format!("signing failed ({error})")
        } else if record.stopped {
            format!("stopped after {answered} of {total} relays answered")
        } else if record.event.sig.is_none() {
            "awaiting a signature".to_owned()
        } else if !record.is_terminal() {
            format!("sending, {answered} of {total} relays answered")
        } else {
            let refused: Vec<String> = record
                .answers
                .iter()
                .filter_map(|(relay, answer)| match answer {
                    RelayAnswer::Refused { message } if message.is_empty() => {
                        Some(format!("{} refused", host(relay)))
                    }
                    RelayAnswer::Refused { message } => {
                        Some(format!("{} refused: {message}", host(relay)))
                    }
                    RelayAnswer::Accepted { .. } => None,
                })
                .collect();
            let delivered = format!("delivered to {accepted} of {total} relays");
            if refused.is_empty() {
                delivered
            } else {
                format!("{delivered} ({})", refused.join("; "))
            }
        };
        vec![Span::raw(text)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stopped_destination_without_an_answer_is_not_sent_and_a_late_answer_still_counts() {
        let (_, word, _, _) = relay_state(None, true, true);
        assert_eq!(word, "not sent · stopped");
        assert_eq!(relay_state(None, true, false).1, "sending");
        let accepted = RelayAnswer::Accepted {
            message: String::new(),
        };
        assert_eq!(relay_state(Some(&accepted), true, true).1, "accepted");
        let refused = RelayAnswer::Refused {
            message: "no".to_owned(),
        };
        assert_eq!(relay_state(Some(&refused), true, true).1, "refused");
    }

    #[test]
    fn the_actions_are_lines_on_the_variable() {
        assert_eq!(
            stop_line("$p"),
            "$fava.default().stop_publication($p.record.id)"
        );
        let relay: RelayUrl = "ws://127.0.0.1:9".parse().unwrap();
        assert_eq!(
            retry_line("$p", &relay),
            "$fava.default().publication($fava.scoped(fava::Scope::new().with_exclusive_relays([\"ws://127.0.0.1:9\"])).publish($p.record.event))"
        );
    }
}
