//! Relay hints: relays named in the request, and relays where referenced events were seen.
use fava::{Fava, Source, Watch};
use fava_event_store::EventStore;
use fava_live::Changes;
use fava_publications::PublicationStore;
use fava_routing::{Destination, RouteRequest, Router, RouterWork};
use nostr::prelude::{EventId, Filter, RelayUrl};
use std::collections::{BTreeMap, BTreeSet};
use std::marker::PhantomData;
use std::sync::{Arc, Mutex};

#[cfg(test)]
use std::sync::atomic::{AtomicUsize, Ordering};

/// Offers its configured relays, the relays a request names, and the relays
/// where the local cache has seen the events it references. It only reads the
/// local cache and covers no one specific.
pub struct RelayHints<P: PublicationStore, S: EventStore> {
    shared: Arc<Shared>,
    _owners: PhantomData<fn() -> (P, S)>,
}
struct Shared {
    relays: BTreeSet<RelayUrl>,
    watch: Watch,
    references: Mutex<References>,
    #[cfg(test)]
    refilters: AtomicUsize,
}
#[derive(Default)]
struct References {
    counts: BTreeMap<EventId, usize>,
    dirty: bool,
}
impl<P: PublicationStore, S: EventStore> RelayHints<P, S> {
    pub fn new(fava: &Fava<P, S>, relays: impl IntoIterator<Item = RelayUrl>) -> Self {
        Self {
            shared: Arc::new(Shared {
                relays: relays.into_iter().collect(),
                watch: fava
                    .watch(vec![])
                    .expect("an empty event-cache watch makes no query"),
                references: Mutex::new(References::default()),
                #[cfg(test)]
                refilters: AtomicUsize::new(0),
            }),
            _owners: PhantomData,
        }
    }
}
impl<P: PublicationStore, S: EventStore> Router for RelayHints<P, S> {
    fn open(&self, request: &RouteRequest) -> Box<dyn RouterWork> {
        let mut hints = self.shared.relays.clone();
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
        self.shared.open(&ids);
        Box::new(HintsWork {
            shared: Arc::clone(&self.shared),
            hints,
            filters,
            ids,
        })
    }
}

impl Shared {
    fn open(&self, ids: &BTreeSet<EventId>) {
        let mut references = self.references.lock().expect("hint references poisoned");
        let mut added = false;
        for id in ids {
            let count = references.counts.entry(*id).or_default();
            added |= *count == 0;
            *count += 1;
        }
        if added || references.dirty {
            self.refilter(&mut references);
        }
    }

    fn close(&self, ids: &BTreeSet<EventId>) {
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
        if removed || references.dirty {
            self.refilter(&mut references);
        }
    }

    fn refilter(&self, references: &mut References) {
        #[cfg(test)]
        self.refilters.fetch_add(1, Ordering::Relaxed);
        let filters = if references.counts.is_empty() {
            vec![]
        } else {
            vec![Filter::new().ids(references.counts.keys().copied())]
        };
        references.dirty = self.watch.refilter(filters).is_err();
    }
}

struct HintsWork {
    /// Configured and named relays, plus where referenced events were seen.
    shared: Arc<Shared>,
    hints: BTreeSet<RelayUrl>,
    filters: Vec<Filter>,
    ids: BTreeSet<EventId>,
}
impl RouterWork for HintsWork {
    fn routes(&self, _: &[Destination]) -> Vec<Destination> {
        let current = self.shared.watch.current();
        self.hints
            .iter()
            .cloned()
            .chain(
                self.ids
                    .iter()
                    .filter_map(|id| current.get(id))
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
            .collect()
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
    use fava_accounts::Accounts;
    use fava_event_model::Delivery;
    use fava_event_store_sqlite::SqliteEventStore;
    use fava_events as event_streams;
    use fava_publications::{MemoryPublicationStore, Publications};
    use fava_routing::RoutedRead;
    use nostr::prelude::{Event, EventBuilder, FinalizeEvent, Keys, Kind};
    use std::io;
    use std::sync::atomic::AtomicBool;

    static NEXT_STORE: AtomicUsize = AtomicUsize::new(0);

    fn sqlite() -> SqliteEventStore {
        let path = std::env::temp_dir().join(format!(
            "fava-router-hints-unit-{}-{}.db",
            std::process::id(),
            NEXT_STORE.fetch_add(1, Ordering::Relaxed)
        ));
        SqliteEventStore::create(path, Default::default()).unwrap()
    }

    fn app<S: EventStore>(store: S) -> (Fava<MemoryPublicationStore, S>, event_streams::Events<S>) {
        let accounts = Accounts::new();
        let events = event_streams::Events::new(store);
        let publications = Publications::new(
            MemoryPublicationStore::new(),
            accounts.clone(),
            events.clone(),
        )
        .unwrap();
        (Fava::new(accounts, events.clone(), publications), events)
    }

    fn note(content: &str) -> Event {
        EventBuilder::new(Kind::TextNote, content)
            .finalize(&Keys::generate())
            .unwrap()
    }

    fn read(ids: impl IntoIterator<Item = EventId>) -> RouteRequest {
        RouteRequest::read([Filter::new().ids(ids)], &RoutedRead::default())
    }

    fn relays(work: &dyn RouterWork) -> BTreeSet<RelayUrl> {
        work.routes(&[])
            .into_iter()
            .map(|destination| destination.relay)
            .collect()
    }

    #[tokio::test]
    async fn shared_watch_refilters_once_for_reference_set_changes() {
        let (fava, _events) = app(sqlite());
        let router = RelayHints::new(&fava, []);
        let first = note("first");
        let second = note("second");
        let ids = [first.id, second.id];

        let one = router.open(&read(ids));
        assert_eq!(router.shared.refilters.load(Ordering::Relaxed), 1);
        let two = router.open(&read(ids));
        assert_eq!(router.shared.refilters.load(Ordering::Relaxed), 1);
        drop(one);
        assert_eq!(router.shared.refilters.load(Ordering::Relaxed), 1);
        drop(two);
        assert_eq!(router.shared.refilters.load(Ordering::Relaxed), 2);
        assert!(router.shared.references.lock().unwrap().counts.is_empty());

        router.shared.watch.drain();
        fava.accept(note("not watched")).unwrap();
        assert!(router.shared.watch.drain().changes.is_empty());
        fava.shutdown().await;
    }

    #[tokio::test]
    async fn first_routes_reads_stored_sources_from_the_shared_watch() {
        let store = sqlite();
        let event = note("stored source");
        let relay = RelayUrl::parse("wss://stored.example").unwrap();
        store
            .save(&[Delivery {
                event: Arc::new(event.clone()),
                source: Source::Relay(relay.clone()),
                searches: Default::default(),
            }])
            .unwrap();
        let (fava, _events) = app(store);
        let router = RelayHints::new(&fava, []);

        let work = router.open(&read([event.id]));
        assert_eq!(relays(work.as_ref()), BTreeSet::from([relay]));
        drop(work);
        fava.shutdown().await;
    }

    #[derive(Clone)]
    struct FailQueryStore {
        inner: SqliteEventStore,
        fail_next: Arc<AtomicBool>,
    }

    impl EventStore for FailQueryStore {
        type Error = io::Error;

        fn has_event_id(&self, id: &EventId) -> Result<bool, Self::Error> {
            self.inner.has_event_id(id).map_err(io::Error::other)
        }

        fn save(&self, deliveries: &[Delivery]) -> Result<(), Self::Error> {
            self.inner.save(deliveries).map_err(io::Error::other)
        }

        fn query(
            &self,
            filters: &[Filter],
            sources: Option<&BTreeSet<Source>>,
        ) -> Result<Vec<fava::EventRecord>, Self::Error> {
            if self.fail_next.swap(false, Ordering::AcqRel) {
                Err(io::Error::other("injected query failure"))
            } else {
                self.inner.query(filters, sources).map_err(io::Error::other)
            }
        }

        fn count(
            &self,
            filters: &[Filter],
            sources: Option<&BTreeSet<Source>>,
        ) -> Result<u64, Self::Error> {
            self.inner.count(filters, sources).map_err(io::Error::other)
        }
    }

    #[tokio::test]
    async fn failed_refilter_is_retried_with_every_open_reference() {
        let first = note("first retry");
        let second = note("second retry");
        let first_relay = RelayUrl::parse("wss://first.example").unwrap();
        let second_relay = RelayUrl::parse("wss://second.example").unwrap();
        let store = FailQueryStore {
            inner: sqlite(),
            fail_next: Arc::new(AtomicBool::new(false)),
        };
        store
            .save(&[
                Delivery {
                    event: Arc::new(first.clone()),
                    source: Source::Relay(first_relay.clone()),
                    searches: Default::default(),
                },
                Delivery {
                    event: Arc::new(second.clone()),
                    source: Source::Relay(second_relay.clone()),
                    searches: Default::default(),
                },
            ])
            .unwrap();
        let (fava, _events) = app(store.clone());
        let router = RelayHints::new(&fava, []);
        store.fail_next.store(true, Ordering::Release);

        let first_work = router.open(&read([first.id]));
        assert!(relays(first_work.as_ref()).is_empty());
        let second_work = router.open(&read([second.id]));
        assert_eq!(relays(first_work.as_ref()), BTreeSet::from([first_relay]));
        assert_eq!(relays(second_work.as_ref()), BTreeSet::from([second_relay]));
        assert_eq!(router.shared.refilters.load(Ordering::Relaxed), 2);

        drop((first_work, second_work));
        fava.shutdown().await;
    }
}
