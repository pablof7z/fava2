//! What the card remembers beyond the feed: the relays each event was seen on, from the callbacks
//! the REPL puts on the feed's subscriptions, and which events the card holds back as new.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use fava_feed::{RelayPaging, RelayStatus};
use fava_live::{Changes, Value};
use fava_primitives::{Event, EventId, RelayUrl, Timestamp};

/// The relays each event was seen on: every verified event the feed's requests received, heads
/// and pages alike, repeats included. A hook on the builder records it (`on_event_seen`).
pub(super) struct Seen {
    relays: Mutex<BTreeMap<EventId, BTreeSet<RelayUrl>>>,
    revision: Value<u64>,
}

impl Seen {
    pub(super) fn new() -> Arc<Self> {
        Arc::new(Self {
            relays: Mutex::default(),
            revision: Value::new(0),
        })
    }

    pub(super) fn record(&self, id: EventId, relay: &RelayUrl) {
        let added = self
            .relays
            .lock()
            .expect("feed provenance poisoned")
            .entry(id)
            .or_default()
            .insert(relay.clone());
        if added {
            let _ = self.revision.set(self.revision.snapshot().wrapping_add(1));
        }
    }

    pub(super) fn of(&self, id: &EventId) -> Vec<RelayUrl> {
        self.relays
            .lock()
            .expect("feed provenance poisoned")
            .get(id)
            .map(|relays| relays.iter().cloned().collect())
            .unwrap_or_default()
    }

    pub(super) fn changes(&self) -> Changes {
        self.revision.live().changes()
    }
}

/// Where the card's top was when the person last looked: events newer than it are held back.
#[derive(Default)]
pub(super) struct Held {
    settled: bool,
    top: Option<(Timestamp, EventId)>,
}

/// What the card shows of the list.
pub(super) struct Shown {
    pub(super) events: Vec<Arc<Event>>,
    /// Events newer than the card's top, held back.
    pub(super) pending: usize,
}

fn key(event: &Event) -> (Reverse<Timestamp>, EventId) {
    (Reverse(event.created_at), event.id)
}

impl Held {
    /// The list as the card shows it. The card follows the list until the first requests have
    /// been answered, then keeps its top where it was: arrivals newer than it are counted, not
    /// drawn, until [`reveal`](Self::reveal).
    pub(super) fn shown(&mut self, events: &[Arc<Event>], relays: &[RelayPaging]) -> Shown {
        let loading = relays
            .iter()
            .any(|row| row.status == RelayStatus::Loading && !row.head_answered);
        if !self.settled && !loading && relays.iter().any(|row| row.head_answered) {
            self.settled = true;
        }
        if self.settled && self.top.is_none() {
            self.top = events.first().map(|event| (event.created_at, event.id));
        }
        let Some((at, id)) = self.top else {
            return Shown {
                events: events.to_vec(),
                pending: 0,
            };
        };
        let cut = events
            .iter()
            .take_while(|event| key(event) < (Reverse(at), id))
            .count();
        Shown {
            events: events[cut..].to_vec(),
            pending: cut,
        }
    }

    /// Moves the top to the newest event: the held ones show.
    pub(super) fn reveal(&mut self, events: &[Arc<Event>]) {
        if self.settled {
            self.top = events.first().map(|event| (event.created_at, event.id));
        }
    }
}
