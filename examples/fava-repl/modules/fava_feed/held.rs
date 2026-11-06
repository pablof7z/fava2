//! What the card remembers beyond the feed: which events it holds back as new.

use std::cmp::Reverse;
use std::sync::Arc;

use fava_feed::{RelayPaging, RelayStatus};
use fava_primitives::{Event, EventId, Timestamp};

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
