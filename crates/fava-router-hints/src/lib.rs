//! Relay hints: relays named in the request, and relays where referenced events were seen.
use fava::{Fava, Request};
use fava_event_model::Source;
use fava_event_store::EventStore;
use fava_live::{Changes, Live};
use fava_publications::PublicationStore;
use fava_routing::{Destination, RouteRequest, Router, RouterWork};
use nostr::prelude::{EventId, Filter, RelayUrl};
use std::collections::BTreeSet;

/// Offers its configured relays, the relays a request names, and the relays
/// where the local cache has seen the events it references. It only reads the
/// local cache and covers no one specific.
pub struct RelayHints<P: PublicationStore, S: EventStore> {
    fava: Fava<P, S>,
    relays: BTreeSet<RelayUrl>,
}
impl<P: PublicationStore, S: EventStore> RelayHints<P, S> {
    pub fn new(fava: &Fava<P, S>, relays: impl IntoIterator<Item = RelayUrl>) -> Self {
        Self {
            fava: fava.clone(),
            relays: relays.into_iter().collect(),
        }
    }
}
impl<P: PublicationStore, S: EventStore> Router for RelayHints<P, S> {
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
        // A subscription on the local cache only: it asks no relay or router.
        let seen = (!ids.is_empty())
            .then(|| {
                self.fava
                    .subscribe(
                        Request::new([Filter::new().ids(ids)])
                            .only_from(Live::fixed(BTreeSet::new())),
                    )
                    .ok()
                    .map(|subscription| {
                        subscription.flat_map(|matched| {
                            matched
                                .sources()
                                .iter()
                                .filter_map(|source| match source {
                                    Source::Relay(relay) => Some(relay.clone()),
                                    Source::Local => None,
                                })
                                .collect::<Vec<_>>()
                        })
                    })
            })
            .flatten();
        Box::new(HintsWork {
            hints,
            filters,
            seen,
        })
    }
}
struct HintsWork {
    /// Configured and named relays, plus where referenced events were seen.
    hints: BTreeSet<RelayUrl>,
    filters: Vec<Filter>,
    seen: Option<Live<BTreeSet<RelayUrl>>>,
}
impl RouterWork for HintsWork {
    fn routes(&self, _: &[Destination]) -> Vec<Destination> {
        self.hints
            .iter()
            .cloned()
            .chain(
                self.seen
                    .iter()
                    .flat_map(|seen| seen.snapshot().iter().cloned().collect::<Vec<_>>()),
            )
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(|relay| Destination {
                relay,
                filters: self.filters.clone(),
                covers: BTreeSet::new(),
            })
            .collect()
    }
    fn changes(&self) -> Option<Changes> {
        self.seen.as_ref().map(Live::changes)
    }
}
