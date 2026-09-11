//! Relay hints: relays named in the request, and relays where referenced events were seen.
use fava::Fava;
use fava_events::{Change, Clock, EventStore, Events, RelayUrl, SystemClock, Watch};
use fava_live::Changes;
use fava_publications::PublicationStore;
use fava_routing::{Destination, RouteRequest, Router, RouterWork};
use nostr::prelude::{EventId, Filter};
use std::collections::BTreeSet;
use std::sync::Mutex;

/// Offers its configured relays, the relays a request names, and the relays
/// where the local cache has seen the events it references. It only reads the
/// local cache and covers no one specific.
pub struct RelayHints<S: EventStore, C: Clock = SystemClock> {
    events: Events<S, C>,
    relays: BTreeSet<RelayUrl>,
}
impl<S: EventStore, C: Clock> RelayHints<S, C> {
    pub fn new<P: PublicationStore>(
        fava: &Fava<P, S, C>,
        relays: impl IntoIterator<Item = RelayUrl>,
    ) -> Self {
        Self {
            events: fava.events().clone(),
            relays: relays.into_iter().collect(),
        }
    }
}
impl<S: EventStore, C: Clock> Router for RelayHints<S, C> {
    fn open(&self, request: &RouteRequest) -> Box<dyn RouterWork> {
        let mut hints = self.relays.clone();
        let (ids, filters): (BTreeSet<EventId>, Vec<Filter>) = match request {
            RouteRequest::Read(read) => {
                hints.extend(
                    read.event_references()
                        .iter()
                        .flat_map(|reference| reference.relays.iter().cloned()),
                );
                (
                    read.filters()
                        .iter()
                        .flat_map(|filter| filter.ids.iter().flatten().copied())
                        .collect(),
                    read.filters().to_vec(),
                )
            }
            RouteRequest::Publication(publication) => (
                publication
                    .tags()
                    .iter()
                    .filter_map(|tag| {
                        let values = tag.as_slice();
                        if matches!(values.first().map(String::as_str), Some("e" | "a"))
                            && let Some(relay) =
                                values.get(2).and_then(|relay| RelayUrl::parse(relay).ok())
                        {
                            hints.insert(relay);
                        }
                        (values.first().map(String::as_str) == Some("e"))
                            .then(|| values.get(1).and_then(|id| EventId::parse(id).ok()))
                            .flatten()
                    })
                    .collect(),
                Vec::new(),
            ),
        };
        // A watch on the local cache only: it asks no relay.
        let seen = (!ids.is_empty())
            .then(|| self.events.watch(vec![Filter::new().ids(ids)]).ok())
            .flatten();
        if let Some(watch) = &seen {
            hints.extend(
                watch
                    .current()
                    .iter()
                    .flat_map(|record| record.occurrences().iter().cloned()),
            );
        }
        Box::new(HintsWork {
            hints: Mutex::new(hints),
            filters,
            seen,
        })
    }
}
struct HintsWork {
    /// Configured and named relays, plus where referenced events were seen.
    hints: Mutex<BTreeSet<RelayUrl>>,
    filters: Vec<Filter>,
    seen: Option<Watch>,
}
impl RouterWork for HintsWork {
    fn routes(&self, _: &[Destination]) -> Vec<Destination> {
        let mut hints = self.hints.lock().expect("hints poisoned");
        for change in self.seen.iter().flat_map(Watch::drain) {
            if let Change::Added(record) = change {
                hints.extend(record.occurrences().iter().cloned());
            }
        }
        hints
            .clone()
            .into_iter()
            .map(|relay| Destination {
                relay,
                filters: self.filters.clone(),
                covers: BTreeSet::new(),
            })
            .collect()
    }
    fn changes(&self) -> Option<Changes> {
        self.seen.as_ref().map(Watch::changes)
    }
}
