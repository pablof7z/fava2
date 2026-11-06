//! The widget of a started `LiveQuery`, a `ValueSubscription`: the values the set holds now (for a
//! sorted query in its order, each with how many events name it) and where the relay requests
//! that fill it stand. It is the card any started query gets; a card made for one kind of value,
//! such as [`TagMapWidget`](super::tag_map), draws its values its own way.
//!
//! A `ValueSubscription` closes its queries when its last holder drops, and a `Live` taken from
//! it is a holder. So the screen does not hold it: `kept` gives a [`Facts`] that reads it through
//! a weak handle and takes only short-lived `Live`s from it. Dropping the variable ends the card
//! with what it last showed.

use std::any::Any;
use std::sync::Mutex;

use fava_live::Changes;
use fava_primitives::RelayUrl;
use fava_relay::ReqState;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget as _};

use crate::bindings::card::{
    AMBER, BAR, BG, DIM, FG, GREEN, RED, Selection, badge, blank, bold, count, host, pad, row,
    styled,
};
use crate::query::{Started, WeakStarted};
use crate::value::{AppObject, Native, Value};
use crate::widget::{Action, Pulse, Row, Widget};

/// How many values the card lists; the rest are counted.
const SHOWN: usize = 12;

/// One relay request of the queries that fill the set, read at one moment.
#[derive(Clone)]
struct RelayLine {
    url: RelayUrl,
    state: ReqState,
    eose: bool,
}

/// What the started query showed at one moment.
#[derive(Clone, Default)]
struct Snapshot {
    entries: Vec<(String, Option<usize>)>,
    relays: Vec<RelayLine>,
}

impl Snapshot {
    fn of(started: &Started) -> Self {
        let relays = started
            .requests()
            .snapshot()
            .iter()
            .map(|request| {
                let progress = request.progress.snapshot();
                RelayLine {
                    url: request.relay.url().clone(),
                    state: progress.state.clone(),
                    eose: progress.eose,
                }
            })
            .collect();
        Self {
            entries: started.entries(),
            relays,
        }
    }

    /// Every request has its EOSE: the set holds what the relays had.
    fn caught_up(&self) -> bool {
        self.relays.iter().all(|line| line.eose)
    }
}

/// What the screen holds for a started query: no strong hold on it.
pub(crate) struct Facts {
    started: WeakStarted,
    last: Mutex<Snapshot>,
}

impl Facts {
    /// What the query shows now, or what it last showed once dropped.
    fn snapshot(&self) -> (Snapshot, bool) {
        let mut last = self.last.lock().expect("value subscription card poisoned");
        match self.started.upgrade() {
            Some(started) => {
                *last = Snapshot::of(&started);
                (last.clone(), false)
            }
            None => (last.clone(), true),
        }
    }
}

impl AppObject for Facts {
    fn type_name(&self) -> &'static str {
        "ValueSubscription"
    }

    fn render(&self) -> serde_json::Value {
        serde_json::json!("ValueSubscription")
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// Draws a started query.
pub(crate) struct ValueSubscriptionCard;

fn status(snapshot: &Snapshot, dropped: bool) -> (&'static str, ratatui::style::Color) {
    if dropped {
        ("dropped", DIM)
    } else if snapshot.relays.is_empty() {
        ("no relay requests", DIM)
    } else if snapshot.caught_up() {
        ("eose received", GREEN)
    } else {
        ("waiting for eose", AMBER)
    }
}

impl ValueSubscriptionCard {
    fn lines(
        snapshot: &Snapshot,
        dropped: bool,
        focus: Option<usize>,
        width: usize,
    ) -> Vec<Line<'static>> {
        let selection = Selection(focus);
        let (word, colour) = status(snapshot, dropped);
        let mut lines = vec![row(
            vec![
                selection.margin(0, " "),
                badge(word, colour),
                Span::raw("  "),
                bold("ValueSubscription", FG),
                styled(
                    format!("  {}", count(snapshot.relays.len(), "relay request")),
                    DIM,
                ),
            ],
            vec![
                styled(count(snapshot.entries.len(), "value"), DIM),
                Span::raw(" "),
            ],
            width,
            selection.background(0, BAR),
        )];
        lines.push(blank(width));
        for line in &snapshot.relays {
            let (mark, word, colour) = match &line.state {
                ReqState::Pending => ("◌", "pending", AMBER),
                ReqState::Active => ("●", "active", GREEN),
                ReqState::Closed(_) => ("✕", "closed", RED),
            };
            let mut left = vec![
                Span::raw("  "),
                styled(mark, colour),
                Span::raw(" "),
                styled(pad(&host(&line.url), 28), FG),
                bold(pad(word, 9), colour),
                if line.eose {
                    styled("EOSE ✓", GREEN)
                } else {
                    styled("no EOSE", DIM)
                },
            ];
            if let ReqState::Closed(message) = &line.state {
                left.push(styled(format!("  {message}"), RED));
            }
            lines.push(row(left, Vec::new(), width, BG));
        }
        if !snapshot.relays.is_empty() {
            lines.push(blank(width));
        }
        lines.push(row(vec![bold("  Values", FG)], Vec::new(), width, BG));
        if snapshot.entries.is_empty() {
            lines.push(row(vec![styled("  none yet", DIM)], Vec::new(), width, BG));
        }
        for (value, events) in snapshot.entries.iter().take(SHOWN) {
            let right = events.map_or_else(Vec::new, |events| {
                vec![styled(count(events, "event"), DIM), Span::raw(" ")]
            });
            lines.push(row(
                vec![styled(format!("  {value}"), FG)],
                right,
                width,
                BG,
            ));
        }
        if snapshot.entries.len() > SHOWN {
            lines.push(row(
                vec![styled(
                    format!("  … and {} more", snapshot.entries.len() - SHOWN),
                    DIM,
                )],
                Vec::new(),
                width,
                BG,
            ));
        }
        lines.push(blank(width));
        lines
    }
}

impl Widget for ValueSubscriptionCard {
    type State = Facts;

    fn state(value: &Value) -> Option<&Facts> {
        match value {
            Value::Native(Native::App(object)) => object.as_any().downcast_ref::<Facts>(),
            _ => None,
        }
    }

    fn kept(&self, value: &Value) -> Option<Value> {
        let Value::Native(Native::ValueSubscription(started)) = value else {
            return None;
        };
        Some(Value::Native(Native::App(std::sync::Arc::new(Facts {
            started: started.downgrade(),
            last: Mutex::new(Snapshot::of(started)),
        }))))
    }

    /// Where the relay requests stand as a glyph, then the values as `{N}`: `◐` (turning)
    /// waiting for EOSE, `●` EOSE received, `○` no relay requests.
    fn chip(&self, facts: &Facts, pulse: Pulse) -> Vec<Span<'static>> {
        let (snapshot, _) = facts.snapshot();
        let (glyph, colour) = if snapshot.relays.is_empty() {
            ('○', DIM)
        } else if snapshot.caught_up() {
            ('●', GREEN)
        } else {
            let turn = usize::try_from(pulse.elapsed().as_millis() / 250).unwrap_or(0);
            (['◐', '◓', '◑', '◒'][turn % 4], AMBER)
        };
        vec![
            bold(glyph.to_string(), colour),
            styled(format!(" {{{}}}", snapshot.entries.len()), FG),
        ]
    }

    fn ends_when_dropped(&self) -> bool {
        true
    }

    fn height(&self, facts: &Facts, _: usize, width: u16) -> u16 {
        let (snapshot, dropped) = facts.snapshot();
        let lines = Self::lines(&snapshot, dropped, None, usize::from(width)).len();
        u16::try_from(lines).unwrap_or(u16::MAX)
    }

    fn draw(
        &self,
        facts: &Facts,
        _: Pulse,
        _: usize,
        focus: Option<usize>,
        area: Rect,
        buffer: &mut Buffer,
    ) {
        let (snapshot, dropped) = facts.snapshot();
        Paragraph::new(Self::lines(
            &snapshot,
            dropped,
            focus,
            usize::from(area.width),
        ))
        .render(area, buffer);
    }

    /// The title bar offers the operations fava has on a started query (`close`, `stop`) and
    /// the language's `drop`.
    fn rows(&self, _: &Facts, variable: &str) -> Vec<Row> {
        vec![Row {
            actions: vec![
                Action::new('c', "close REQs", format!("{variable}.close()")),
                Action::new('s', "stop", format!("{variable}.stop()")),
                Action::new('d', "drop", format!("drop({variable})")),
                Action::new('x', "hide", format!("/hide {variable}")),
            ],
        }]
    }

    fn done(&self, facts: &Facts) -> bool {
        facts.started.upgrade().is_none()
    }

    fn summary(&self, facts: &Facts) -> Vec<Span<'static>> {
        let (snapshot, dropped) = facts.snapshot();
        let state = if dropped { "dropped, " } else { "" };
        vec![Span::raw(format!(
            "{state}{}, {}",
            count(snapshot.entries.len(), "value"),
            count(snapshot.relays.len(), "relay request"),
        ))]
    }

    /// The values, the relay requests and their progress, from short-lived `Live`s: the cursors
    /// do not hold the query open. Its values close when it drops, which wakes the card.
    fn changes(&self, facts: &Facts) -> Vec<Changes> {
        let Some(started) = facts.started.upgrade() else {
            return Vec::new();
        };
        let mut changes = started.changes();
        let requests = started.requests();
        changes.push(requests.changes());
        for request in requests.snapshot().iter() {
            changes.push(request.progress.changes());
        }
        changes
    }
}
