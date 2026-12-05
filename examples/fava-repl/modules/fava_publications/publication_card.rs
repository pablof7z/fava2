//! The widget of a live `PublicationState` (A85): a card with a title bar and a status badge, the
//! event, a row per relay and a progress bar. The title bar and each relay row can be selected;
//! their actions are ordinary lines on the value's variable.

use fava_primitives::RelayUrl;
use fava_publications::{PublicationRecord, PublicationState, RelayAnswer};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Color;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget as _};

use super::finished;
use crate::bindings::card::{
    AMBER, BAR, BG, BLUE, DIM, FAINT, FG, GREEN, RED, Selection, badge, blank, bold, host, pad,
    row, short_id, styled,
};
use crate::value::{Native, Value};
use crate::widget::{Action, Pulse, Row, Widget};

/// Rows above the relays: the title bar, a gap, the content, the signature and a gap.
const HEAD: usize = 5;
/// Rows below the relays: a gap, the progress bar and a gap.
const FOOT: usize = 3;
const NO_RELAY_SELECTED: &str = "no relay selected";

const SPINNER: [char; 10] = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];

/// The spinner's frame, one every 100 ms the card has been shown.
fn spinner(pulse: Pulse) -> char {
    let step = usize::try_from(pulse.elapsed().as_millis() / 100).unwrap_or(0);
    SPINNER[step % SPINNER.len()]
}

/// Draws a publication's progress.
pub(crate) struct Card;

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

fn no_relay_selected(state: &PublicationState) -> bool {
    state.signing_error.is_none()
        && !state.record.stopped
        && state.record.routing_finished
        && state.record.targets.is_empty()
}

/// How the publication stands, in words and a colour.
fn status(state: &PublicationState) -> (&'static str, Color) {
    let record = &state.record;
    let (answered, accepted) = answered(record);
    if state.signing_error.is_some() {
        ("signing failed", RED)
    } else if record.stopped {
        ("stopped", AMBER)
    } else if no_relay_selected(state) {
        (NO_RELAY_SELECTED, RED)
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
    format!("$fava.stop_publication({variable}.record.id)")
}

/// The line that publishes the signed event `variable` holds again, to `relay` only, as a new
/// publication (publications A25), and reads it into `{variable}_retry`, so the new publication
/// gets a chip and a card of its own.
pub(crate) fn retry_line(variable: &str, relay: &RelayUrl) -> String {
    format!(
        "{variable}_retry = $fava.publication($fava.publish({variable}.record.event).only_on_relays([\"{relay}\"]).start())"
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
        let selection = Selection(focus);
        let background = |index: usize, plain| selection.background(index, plain);
        let margin = |index: usize, plain| selection.margin(index, plain);
        let missing_destination = no_relay_selected(state);
        let mark = if missing_destination {
            bold("✕", RED)
        } else if finished(state) {
            bold("✓", GREEN)
        } else {
            styled(spinner(pulse).to_string(), BLUE)
        };
        let seconds = format!("{:.1} s", pulse.elapsed().as_secs_f32());
        let mut lines = vec![row(
            vec![
                margin(0, " "),
                badge(word, colour),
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
        if missing_destination {
            lines.extend([blank(width), blank(width)]);
            return lines;
        }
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

    /// A glyph for how it stands and `answered/total` relays (`accepted/total` once it is
    /// over): a spinner while sending, `✎` awaiting a signature, `✓` delivered, `◑` partly
    /// delivered, `✕` refused or not signed, `■` stopped.
    fn chip(&self, state: &PublicationState, pulse: Pulse) -> Vec<Span<'static>> {
        let record = &state.record;
        let total = record.targets.len();
        let (answered, accepted) = answered(record);
        let (glyph, colour, count) = if state.signing_error.is_some() || no_relay_selected(state) {
            ("✕".to_owned(), RED, None)
        } else if record.event.sig.is_none() {
            ("✎".to_owned(), AMBER, None)
        } else if record.stopped {
            ("■".to_owned(), AMBER, Some(answered))
        } else if !record.is_terminal() {
            (spinner(pulse).to_string(), BLUE, Some(answered))
        } else if accepted == answered {
            ("✓".to_owned(), GREEN, Some(accepted))
        } else if accepted == 0 {
            ("✕".to_owned(), RED, Some(accepted))
        } else {
            ("◑".to_owned(), AMBER, Some(accepted))
        };
        let mut spans = vec![bold(glyph, colour)];
        if let Some(count) = count {
            spans.push(styled(format!(" {count}/{total}"), FG));
        }
        spans
    }

    fn height(&self, state: &PublicationState, _: usize, _: u16) -> u16 {
        u16::try_from(HEAD + state.record.targets.len() + FOOT).unwrap_or(u16::MAX)
    }

    fn draw(
        &self,
        state: &PublicationState,
        pulse: Pulse,
        _: usize,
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
        } else if no_relay_selected(state) {
            NO_RELAY_SELECTED.to_owned()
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
    use fava_test_support::TestAccount;
    use std::sync::Arc;
    use std::time::Duration;

    #[tokio::test]
    async fn a_publication_without_any_routed_relays_shows_a_failure() {
        let account = TestAccount::new("publication-without-relays");
        let mut state = PublicationState {
            record: PublicationRecord {
                id: serde_json::from_str("\"00000000000000000000000000000001\"").unwrap(),
                event: Arc::new(account.note("Profile update", 1).await),
                session: Some(account.public_key()),
                targets: Default::default(),
                answers: Default::default(),
                gave_up: Default::default(),
                routing_finished: false,
                stopped: false,
            },
            signing_error: None,
        };
        let pulse = Pulse::new(Duration::ZERO);
        assert_eq!(status(&state), ("sending", BLUE));

        state.record.routing_finished = true;
        assert_eq!(status(&state), ("no relay selected", RED));
        assert_eq!(Card.chip(&state, pulse), vec![bold("✕", RED)]);
        assert_eq!(Card.summary(&state), vec![Span::raw("no relay selected")]);
        let lines = Card::lines(&state, pulse, None, 90);
        assert!(
            lines[0].spans.iter().any(|span| {
                span.content == " NO RELAY SELECTED " && span.style.bg == Some(RED)
            })
        );
        assert!(
            lines
                .iter()
                .all(|line| !line.to_string().contains("0 of 0"))
        );

        state.record.stopped = true;
        assert_eq!(status(&state), ("stopped", AMBER));

        state.record.stopped = false;
        let relay = "ws://127.0.0.1:9".parse::<RelayUrl>().unwrap();
        state.record.targets.insert(relay.clone());
        assert_eq!(status(&state), ("sending", BLUE));
        state.record.answers.insert(
            relay.clone(),
            RelayAnswer::Refused {
                message: "no".into(),
            },
        );
        assert_eq!(status(&state), ("refused", RED));
        state.record.answers.insert(
            relay,
            RelayAnswer::Accepted {
                message: String::new(),
            },
        );
        assert_eq!(status(&state), ("delivered", GREEN));
    }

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
        assert_eq!(stop_line("$p"), "$fava.stop_publication($p.record.id)");
        let relay: RelayUrl = "ws://127.0.0.1:9".parse().unwrap();
        assert_eq!(
            retry_line("$p", &relay),
            "$p_retry = $fava.publication($fava.publish($p.record.event).only_on_relays([\"ws://127.0.0.1:9\"]).start())"
        );
    }
}
