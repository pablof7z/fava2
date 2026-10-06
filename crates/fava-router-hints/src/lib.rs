//! Relay hints: relays named in the request, and relays where referenced events were seen.
#![doc = include_str!("../README.md")]
use fava::{Fava, LiveFilter, Request, Scope, Source, Sources, Subscription, Update};
use fava_live::{Changes, Value};
use fava_routing::{Destination, RouteRequest, Router, RouterObservation, RouterWork};
use nostr::prelude::{EventId, Filter, RelayUrl, SingleLetterTag};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

/// Offers the relays a request names and the relays where the local cache has
/// seen the events it references. It only reads the local cache and covers no
/// one specific.
pub struct RelayHints {
    shared: Arc<Shared>,
}
struct Shared {
    watch: Subscription,
    ids: Value<BTreeSet<EventId>>,
    references: Mutex<References>,
}
#[derive(Default)]
struct References {
    counts: BTreeMap<EventId, usize>,
}
impl RelayHints {
    pub fn new(fava: &Fava) -> Self {
        let ids = Value::new(BTreeSet::new());
        let local = fava
            .scoped(Scope {
                account: Update::set(None),
                sources: Sources {
                    exclusive_relays: Update::set(None),
                    cache: Some(true),
                    ..Sources::default()
                },
            })
            .expect("the metadata router's local scope is valid");
        let watch = local
            .watch(Request::new([
                LiveFilter::from(Filter::new()).ids(ids.live())
            ]))
            .expect("the live referenced-event observation is valid");
        Self {
            shared: Arc::new(Shared {
                watch,
                ids,
                references: Mutex::new(References::default()),
            }),
        }
    }
}
impl Router for RelayHints {
    fn open(&self, request: &RouteRequest) -> Box<dyn RouterWork> {
        let mut hints = BTreeSet::new();
        let (ids, filters): (BTreeSet<EventId>, Vec<Filter>) = match request {
            RouteRequest::Read(read) => {
                hints.extend(
                    read.event_references()
                        .iter()
                        .flat_map(|reference| reference.relays.iter().cloned()),
                );
                (
                    read.filters().iter().flat_map(named_events).collect(),
                    read.filters().to_vec(),
                )
            }
            RouteRequest::Publication(publication) => (
                publication
                    .tags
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
        self.shared.open(&ids);
        Box::new(HintsWork {
            shared: Arc::clone(&self.shared),
            hints,
            filters,
            ids,
        })
    }
}

/// The events a read filter names: its `ids`, and its `#e` and `#q` values.
fn named_events(filter: &Filter) -> Vec<EventId> {
    filter
        .ids
        .iter()
        .flatten()
        .copied()
        .chain(
            [SingleLetterTag::LOWERCASE_E, SingleLetterTag::LOWERCASE_Q]
                .iter()
                .filter_map(|letter| filter.generic_tags.get(letter))
                .flatten()
                .filter_map(|value| EventId::parse(value).ok()),
        )
        .collect()
}

impl Shared {
    fn open(&self, ids: &BTreeSet<EventId>) {
        let next = {
            let mut references = self.references.lock().expect("hint references poisoned");
            let mut added = false;
            for id in ids {
                let count = references.counts.entry(*id).or_default();
                added |= *count == 0;
                *count += 1;
            }
            added.then(|| references.counts.keys().copied().collect())
        };
        if let Some(next) = next {
            self.ids
                .set(next)
                .expect("the hint router retains its ids producer");
        }
    }

    fn close(&self, ids: &BTreeSet<EventId>) {
        let next = {
            let mut references = self.references.lock().expect("hint references poisoned");
            let mut removed = false;
            for id in ids {
                let count = references
                    .counts
                    .get_mut(id)
                    .expect("an open hint route owns each reference");
                *count -= 1;
                if *count == 0 {
                    references.counts.remove(id);
                    removed = true;
                }
            }
            removed.then(|| references.counts.keys().copied().collect())
        };
        if let Some(next) = next {
            self.ids
                .set(next)
                .expect("the hint router retains its ids producer");
        }
    }
}

struct HintsWork {
    /// Named relays, plus where referenced events were seen.
    shared: Arc<Shared>,
    hints: BTreeSet<RelayUrl>,
    filters: Vec<Filter>,
    ids: BTreeSet<EventId>,
}
impl RouterWork for HintsWork {
    fn routes(&self, _: &[Destination]) -> RouterObservation {
        let current = self.shared.watch.live().snapshot();
        let destinations = self
            .hints
            .iter()
            .cloned()
            .chain(
                self.ids
                    .iter()
                    .filter_map(|id| current.events.get(id))
                    .flat_map(|record| record.sources())
                    .filter_map(|source| match source {
                        Source::Relay(relay) => Some(relay.clone()),
                        Source::Local => None,
                    }),
            )
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(|relay| Destination {
                relay,
                filters: self.filters.clone(),
                covers: BTreeSet::new(),
            })
            .collect();
        RouterObservation {
            destinations,
            finished: true,
        }
    }
    fn changes(&self) -> Option<Changes> {
        Some(self.shared.watch.live().changes())
    }
}

impl Drop for HintsWork {
    fn drop(&mut self) {
        self.shared.close(&self.ids);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fava::Stores;
    use fava_event_model::VerifiedEvent;
    use fava_event_store::EventStore;
    use fava_event_store_sqlite::SqliteEventStore;
    use fava_publications::MemoryUnpublishedQueue;
    use nostr::prelude::{Event, EventBuilder, FinalizeEvent, Keys, Kind};
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT_STORE: AtomicUsize = AtomicUsize::new(0);

    fn sqlite() -> SqliteEventStore {
        let path = std::env::temp_dir().join(format!(
            "fava-router-hints-unit-{}-{}.db",
            std::process::id(),
            NEXT_STORE.fetch_add(1, Ordering::Relaxed)
        ));
        SqliteEventStore::create(path, Default::default()).unwrap()
    }

    fn app<S: EventStore>(store: S) -> Fava {
        Fava::builder(Stores {
            event_cache: store,
            unpublished_queue: MemoryUnpublishedQueue::new(),
        })
        .build()
        .unwrap()
    }

    fn note(content: &str) -> Event {
        EventBuilder::new(Kind::TextNote, content)
            .finalize(&Keys::generate())
            .unwrap()
    }

    fn read(ids: impl IntoIterator<Item = EventId>) -> RouteRequest {
        RouteRequest::read([Filter::new().ids(ids)], [])
    }

    fn relays(work: &dyn RouterWork) -> BTreeSet<RelayUrl> {
        work.routes(&[])
            .destinations
            .into_iter()
            .map(|destination| destination.relay)
            .collect()
    }

    #[tokio::test]
    async fn one_observation_tracks_the_live_reference_set() {
        let first = note("first");
        let second = note("second");
        let first_relay = RelayUrl::parse("wss://first.example").unwrap();
        let second_relay = RelayUrl::parse("wss://second.example").unwrap();
        let store = sqlite();
        store
            .save(
                &[VerifiedEvent::new(first.clone()).unwrap()],
                &Source::Relay(first_relay.clone()),
            )
            .unwrap();
        store
            .save(
                &[VerifiedEvent::new(second.clone()).unwrap()],
                &Source::Relay(second_relay.clone()),
            )
            .unwrap();
        let fava = app(store);
        let router = RelayHints::new(&fava);
        assert_eq!(router.shared.ids.revision(), 0);

        let first_work = router.open(&read([first.id]));
        assert_eq!(router.shared.ids.revision(), 1);
        assert_eq!(relays(first_work.as_ref()), BTreeSet::from([first_relay]));
        let duplicate = router.open(&read([first.id]));
        assert_eq!(router.shared.ids.revision(), 1);
        let second_work = router.open(&read([second.id]));
        assert_eq!(router.shared.ids.revision(), 2);
        assert_eq!(relays(second_work.as_ref()), BTreeSet::from([second_relay]));

        drop(first_work);
        assert_eq!(router.shared.ids.revision(), 2);
        drop(duplicate);
        assert_eq!(router.shared.ids.revision(), 3);
        drop(second_work);
        assert_eq!(router.shared.ids.revision(), 4);
        assert!(router.shared.references.lock().unwrap().counts.is_empty());
        fava.shutdown().await;
    }

    #[tokio::test]
    async fn e_and_q_tag_values_route_like_ids() {
        let store = sqlite();
        let target = note("target");
        let quoted = note("quoted");
        let target_relay = RelayUrl::parse("wss://target.example").unwrap();
        let quoted_relay = RelayUrl::parse("wss://quoted.example").unwrap();
        for (event, relay) in [(&target, &target_relay), (&quoted, &quoted_relay)] {
            store
                .save(
                    &[VerifiedEvent::new(event.clone()).unwrap()],
                    &Source::Relay(relay.clone()),
                )
                .unwrap();
        }
        let fava = app(store);
        let router = RelayHints::new(&fava);

        let replies = router.open(&RouteRequest::read(
            [Filter::new().kind(Kind::TextNote).event(target.id)],
            [],
        ));
        assert_eq!(relays(replies.as_ref()), BTreeSet::from([target_relay]));
        let quotes = router.open(&RouteRequest::read(
            [Filter::new().custom_tag(SingleLetterTag::LOWERCASE_Q, quoted.id)],
            [],
        ));
        assert_eq!(relays(quotes.as_ref()), BTreeSet::from([quoted_relay]));
        drop((replies, quotes));
        assert!(router.shared.references.lock().unwrap().counts.is_empty());
        fava.shutdown().await;
    }

    #[tokio::test]
    async fn first_routes_reads_stored_sources_from_the_shared_watch() {
        let store = sqlite();
        let event = note("stored source");
        let relay = RelayUrl::parse("wss://stored.example").unwrap();
        store
            .save(
                &[VerifiedEvent::new(event.clone()).unwrap()],
                &Source::Relay(relay.clone()),
            )
            .unwrap();
        let fava = app(store);
        fava.apply(Scope {
            account: Update::set(Some(Keys::generate().public_key())),
            sources: Sources {
                exclusive_relays: Update::set(Some(BTreeSet::from([RelayUrl::parse(
                    "wss://hidden.example",
                )
                .unwrap()]))),
                cache: Some(false),
                ..Sources::default()
            },
        })
        .unwrap();
        let router = RelayHints::new(&fava);

        let work = router.open(&read([event.id]));
        assert_eq!(relays(work.as_ref()), BTreeSet::from([relay]));
        drop(work);
        fava.shutdown().await;
    }
}
