//! The widget of a `Subscription` (A88), in the publication card's visual language: whether the
//! relays have caught up (EOSE), a row per relay the subscription asked something of, and the
//! events the REPL collected for it, newest first.
//!
//! A `Subscription`'s relay REQs close when its last holder drops, and a `Live` taken from it
//! (`requests()`) is a holder. So the screen does not hold the subscription: `kept`
//! gives it a [`Facts`], which reads the subscription through a `Weak` and takes only
//! short-lived `Live`s from it. Dropping the variable closes the REQs and ends the card;
//! [`Ending`] is how the card learns of it and keeps what the subscription last showed.

use std::any::Any;
use std::sync::{Arc, Mutex, Weak};

use fava::Subscription;
use fava_live::{Changes, Live, Value as Settable};
use fava_primitives::{Event, RelayUrl};
use fava_relay::ReqState;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Color;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget as _};

use crate::bindings::card::{
    AMBER, BAR, BG, DIM, FG, GREEN, RED, Selection, badge, blank, bold, count, event_rows, host,
    pad, row, styled,
};
use crate::bindings::relays::open_line;
use crate::collect::{Conversation, Heard};
use crate::value::{AppObject, Collected, Native, Value};
use crate::widget::{Action, Pulse, Row, Widget};

/// How many events the card lists; the rest are counted.
const RECENT: usize = 8;

/// One relay the subscription asked something of: a `RelayRequest` read at one moment.
#[derive(Clone)]
struct RelayLine {
    url: RelayUrl,
    connected: bool,
    connect_error: Option<String>,
    state: ReqState,
    eose: bool,
    /// The filters sent to this relay, as JSON.
    filters: String,
}

/// What a subscription showed at one moment.
#[derive(Clone)]
struct Snapshot {
    heard: Heard,
    relays: Vec<RelayLine>,
    events: Arc<[Arc<Event>]>,
}

/// Where the relays stand on catching up, from what the subscription's callbacks heard and what
/// each request's progress says.
enum Standing {
    /// A relay closed its request.
    Closed(RelayUrl, String),
    /// Every request has its EOSE.
    Received,
    /// No request is open and recent checks covered the relays.
    Skipped,
    /// No request is open.
    Idle,
    /// A request still waits for its EOSE.
    Waiting,
}

impl Snapshot {
    fn standing(&self) -> Standing {
        if let Some((relay, message)) = self.heard.closed.iter().next() {
            Standing::Closed(relay.clone(), message.clone())
        } else if self.relays.is_empty() {
            if self.heard.skipped.is_empty() {
                Standing::Idle
            } else {
                Standing::Skipped
            }
        } else if self.relays.iter().all(|line| line.eose) {
            Standing::Received
        } else {
            Standing::Waiting
        }
    }

    fn of(
        subscription: &Subscription,
        events: &Live<Arc<[Arc<Event>]>>,
        conversation: &Conversation,
    ) -> Self {
        let relays = subscription
            .requests()
            .snapshot()
            .iter()
            .map(|request| RelayLine {
                url: request.relay.url().clone(),
                connected: *request.relay.connected().snapshot(),
                connect_error: request
                    .relay
                    .connect_error()
                    .snapshot()
                    .as_ref()
                    .as_ref()
                    .map(ToString::to_string),
                state: request.progress.snapshot().state.clone(),
                eose: request.progress.snapshot().eose,
                filters: serde_json::to_string(&request.filters).expect("filters serialize"),
            })
            .collect();
        Self {
            heard: conversation.heard(),
            relays,
            events: events.snapshot().as_ref().clone(),
        }
    }

    fn empty() -> Self {
        Self {
            heard: Heard::default(),
            relays: Vec::new(),
            events: Arc::from([]),
        }
    }
}

/// Set when the subscription's variable drops: the card is over, with what it last showed.
pub(crate) struct Ending {
    dropped: Settable<bool>,
    last: Mutex<Option<Snapshot>>,
}

impl Ending {
    pub(crate) fn new() -> Self {
        Self {
            dropped: Settable::new(false),
            last: Mutex::new(None),
        }
    }

    /// The subscription is going away: keep what it shows and wake the card.
    pub(crate) fn finish(
        &self,
        subscription: &Subscription,
        events: &Live<Arc<[Arc<Event>]>>,
        conversation: &Conversation,
    ) {
        *self.last.lock().expect("subscription card poisoned") =
            Some(Snapshot::of(subscription, events, conversation));
        let _ = self.dropped.set(true);
        self.dropped.close();
    }
}

/// What the screen holds for a subscription: no strong hold on it.
pub(crate) struct Facts {
    collected: Weak<Collected>,
    ending: Arc<Ending>,
    events: Live<Arc<[Arc<Event>]>>,
}

impl Facts {
    fn dropped(&self) -> bool {
        *self.ending.dropped.snapshot()
    }

    fn snapshot(&self) -> Snapshot {
        match self.collected.upgrade() {
            Some(collected) => Snapshot::of(
                &collected.subscription,
                &collected.events,
                &collected.conversation,
            ),
            None => self
                .ending
                .last
                .lock()
                .expect("subscription card poisoned")
                .clone()
                .unwrap_or_else(Snapshot::empty),
        }
    }
}

impl AppObject for Facts {
    fn type_name(&self) -> &'static str {
        "Subscription"
    }

    fn render(&self) -> serde_json::Value {
        serde_json::json!("Subscription")
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// Draws a subscription.
pub(crate) struct SubscriptionCard;

/// The badge: where the relays stand on catching up.
fn status(snapshot: &Snapshot, dropped: bool) -> (&'static str, Color) {
    if dropped {
        return ("dropped", DIM);
    }
    match snapshot.standing() {
        Standing::Closed(..) => ("closed by relay", RED),
        Standing::Received => ("eose received", GREEN),
        Standing::Skipped => ("recent check", GREEN),
        Standing::Idle => ("no relay requests", DIM),
        Standing::Waiting => ("waiting for eose", AMBER),
    }
}

impl SubscriptionCard {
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
                bold("Subscription", FG),
                styled(
                    format!("  {}", count(snapshot.relays.len(), "relay request")),
                    DIM,
                ),
            ],
            vec![
                styled(count(snapshot.events.len(), "event"), DIM),
                Span::raw(" "),
            ],
            width,
            selection.background(0, BAR),
        )];
        lines.push(blank(width));
        if let Standing::Closed(relay, message) = snapshot.standing() {
            lines.push(row(
                vec![styled(
                    format!("  ✕ {} closed its request: {message}", host(&relay)),
                    RED,
                )],
                Vec::new(),
                width,
                BG,
            ));
            lines.push(blank(width));
        }
        if snapshot.relays.is_empty() {
            let skipped = snapshot
                .heard
                .skipped
                .iter()
                .map(host)
                .collect::<Vec<_>>()
                .join(", ");
            lines.push(row(
                vec![styled(
                    if skipped.is_empty() {
                        "  no relay requests".to_owned()
                    } else {
                        format!("  no relay requests; recent checks cover {skipped}")
                    },
                    DIM,
                )],
                Vec::new(),
                width,
                BG,
            ));
        }
        let column = snapshot
            .relays
            .iter()
            .map(|line| host(&line.url).chars().count())
            .max()
            .unwrap_or(0)
            + 3;
        for (index, line) in snapshot.relays.iter().enumerate() {
            let index = index + 1;
            let (mark, word, colour) = match &line.state {
                ReqState::Pending => ("◌", "pending", AMBER),
                ReqState::Active => ("●", "active", GREEN),
                ReqState::Closed(_) => ("✕", "closed", RED),
            };
            let mut left = vec![
                selection.margin(index, "  "),
                styled(mark, colour),
                Span::raw(" "),
                styled(pad(&host(&line.url), column), FG),
                bold(pad(word, 9), colour),
            ];
            left.push(if line.eose {
                styled("EOSE ✓   ", GREEN)
            } else {
                styled("no EOSE  ", DIM)
            });
            match (&line.state, line.connected, &line.connect_error) {
                (ReqState::Closed(message), _, _) => {
                    left.push(styled(format!("{message}  "), RED));
                }
                (_, false, Some(error)) => left.push(styled(format!("{error}  "), RED)),
                (_, false, None) => left.push(styled("not connected  ", DIM)),
                _ => {}
            }
            left.push(styled(line.filters.clone(), DIM));
            lines.push(row(
                left,
                Vec::new(),
                width,
                selection.background(index, BG),
            ));
        }
        lines.push(blank(width));
        lines.extend(event_rows(&snapshot.events, RECENT, "newest first", width));
        lines.push(blank(width));
        lines
    }
}

impl Widget for SubscriptionCard {
    type State = Facts;

    fn state(value: &Value) -> Option<&Facts> {
        match value {
            Value::Native(Native::App(object)) => object.as_any().downcast_ref::<Facts>(),
            _ => None,
        }
    }

    fn kept(&self, value: &Value) -> Option<Value> {
        let Value::Native(Native::Subscription(collected)) = value else {
            return None;
        };
        Some(Value::Native(Native::App(Arc::new(Facts {
            collected: Arc::downgrade(collected),
            ending: Arc::clone(&collected.ending),
            events: collected.events.clone(),
        }))))
    }

    /// Where the relays stand on catching up as a glyph, then the events collected as `↓N`:
    /// `◐` (turning) waiting for EOSE, `●` EOSE received, `✕` a relay closed its request, `○`
    /// no relay requests.
    fn chip(&self, facts: &Facts, pulse: Pulse) -> Vec<Span<'static>> {
        let snapshot = facts.snapshot();
        let (glyph, colour) = match snapshot.standing() {
            Standing::Closed(..) => ('✕', RED),
            Standing::Received | Standing::Skipped => ('●', GREEN),
            Standing::Idle => ('○', DIM),
            Standing::Waiting => {
                let turn = usize::try_from(pulse.elapsed().as_millis() / 250).unwrap_or(0);
                (['◐', '◓', '◑', '◒'][turn % 4], AMBER)
            }
        };
        vec![
            bold(glyph.to_string(), colour),
            styled(format!(" ↓{}", snapshot.events.len()), FG),
        ]
    }

    fn ends_when_dropped(&self) -> bool {
        true
    }

    fn height(&self, facts: &Facts, _: usize, width: u16) -> u16 {
        let lines = Self::lines(&facts.snapshot(), facts.dropped(), None, usize::from(width)).len();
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
        Paragraph::new(Self::lines(
            &facts.snapshot(),
            facts.dropped(),
            focus,
            usize::from(area.width),
        ))
        .render(area, buffer);
    }

    /// The title bar offers the operations fava has on a subscription (`close`, `stop`) and
    /// the language's `drop`; a relay row offers `o open`, which reads that relay from the
    /// pool for its own card.
    fn rows(&self, facts: &Facts, variable: &str) -> Vec<Row> {
        let hide = Action::new('x', "hide", format!("/hide {variable}"));
        let mut rows = vec![Row {
            actions: vec![
                Action::new('c', "close REQs", format!("{variable}.close()")),
                Action::new('s', "stop", format!("{variable}.stop()")),
                Action::new('d', "drop", format!("drop({variable})")),
                hide.clone(),
            ],
        }];
        rows.extend(facts.snapshot().relays.iter().map(|line| Row {
            actions: vec![
                Action::new('o', "open", open_line(&line.url, None)),
                hide.clone(),
            ],
        }));
        rows
    }

    fn done(&self, facts: &Facts) -> bool {
        facts.dropped()
    }

    fn summary(&self, facts: &Facts) -> Vec<Span<'static>> {
        let snapshot = facts.snapshot();
        let eose = match snapshot.standing() {
            Standing::Waiting => "waiting for EOSE".to_owned(),
            Standing::Received => "EOSE received".to_owned(),
            Standing::Skipped => "covered by recent checks".to_owned(),
            Standing::Idle => "no relay requests".to_owned(),
            Standing::Closed(relay, message) => {
                format!("{} closed its request ({message})", host(&relay))
            }
        };
        let state = if facts.dropped() { "dropped, " } else { "" };
        vec![Span::raw(format!(
            "{state}{}, {eose}, {}",
            count(snapshot.events.len(), "event"),
            count(snapshot.relays.len(), "relay request"),
        ))]
    }

    /// The events, the relay requests and each relay's connection, and the drop. The requests
    /// come from short-lived `Live`s: the cursors do not hold the subscription open.
    fn changes(&self, facts: &Facts) -> Vec<Changes> {
        let mut changes = vec![
            facts.events.changes(),
            facts.ending.dropped.live().changes(),
        ];
        if let Some(collected) = facts.collected.upgrade() {
            changes.push(collected.conversation.changes());
            let requests = collected.subscription.requests();
            changes.push(requests.changes());
            for request in requests.snapshot().iter() {
                changes.push(request.progress.changes());
                changes.push(request.relay.connected().changes());
                changes.push(request.relay.connect_error().changes());
            }
        }
        changes
    }
}
