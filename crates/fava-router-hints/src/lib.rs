//! Relay hints: relays named in the request, and relays where referenced events were seen.
#![doc = include_str!("../README.md")]
use fava_event_model::Source;
use fava_event_store::EventStore;
use fava_routing::{Destination, RouteRequest, Router, RouterObservation, RouterWork};
use nostr::prelude::{EventId, Filter, RelayUrl, SingleLetterTag};
use std::collections::BTreeSet;
use std::sync::Arc;

/// Offers the relays a request names and the relays where the local cache has
/// seen the events it references. It only reads the local cache and covers no
/// one specific.
pub struct RelayHints {
    store: Arc<dyn EventStore>,
}
impl RelayHints {
    pub fn new(store: impl EventStore) -> Self {
        Self {
            store: Arc::new(store),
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
        if !ids.is_empty() {
            let records = self
                .store
                .query(&[Filter::new().ids(ids)], None)
                .expect("the referenced-event cache lookup succeeds");
            hints.extend(
                records
                    .iter()
                    .flat_map(|record| record.sources())
                    .filter_map(|source| match source {
                        Source::Relay(relay) => Some(relay.clone()),
                        Source::Local => None,
                    }),
            );
        }
        Box::new(HintsWork {
            destinations: hints
                .into_iter()
                .map(|relay| Destination {
                    relay,
                    filters: filters.clone(),
                    covers: BTreeSet::new(),
                })
                .collect(),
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

struct HintsWork {
    destinations: Vec<Destination>,
}
impl RouterWork for HintsWork {
    fn routes(&self, _: &[Destination]) -> RouterObservation {
        RouterObservation {
            destinations: self.destinations.clone(),
            finished: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use e2e_support::MemoryPublicationStore;
    use fava::{Fava, Scope, Sources, Stores, Update};
    use fava_event_model::VerifiedEvent;
    use fava_event_store::EventStore;
    use fava_event_store_sqlite::SqliteEventStore;
    use nostr::prelude::{Event, EventBuilder, FinalizeEvent, Keys, Kind, Tag, Timestamp};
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
            publication_store: MemoryPublicationStore::new(),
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

    #[test]
    fn publication_tag_hints_do_not_require_a_cached_parent() {
        let parent = note("missing parent");
        let hint = RelayUrl::parse("wss://hint.example").unwrap();
        let address_hint = RelayUrl::parse("wss://address.example").unwrap();
        let event = EventBuilder::new(Kind::TextNote, "reply")
            .tag(Tag::parse(["e", &parent.id.to_hex(), hint.as_str(), "reply"]).unwrap())
            .tag(Tag::parse(["a", "unparsed-address", address_hint.as_str()]).unwrap())
            .finalize(&Keys::generate())
            .unwrap();
        let router = RelayHints::new(sqlite());
        let work = router.open(&RouteRequest::publication(event));
        assert_eq!(relays(work.as_ref()), BTreeSet::from([hint, address_hint]));
        assert!(
            work.routes(&[])
                .destinations
                .iter()
                .all(|destination| destination.filters.is_empty() && destination.covers.is_empty())
        );
    }

    #[tokio::test]
    async fn routes_keep_the_original_lookup_including_missing_events() {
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
        let router = RelayHints::new(store.clone());

        let first_work = router.open(&read([first.id]));
        assert_eq!(
            relays(first_work.as_ref()),
            BTreeSet::from([first_relay.clone()])
        );
        let second_work = router.open(&read([second.id]));
        assert!(relays(second_work.as_ref()).is_empty());
        store
            .save(
                &[
                    VerifiedEvent::new(first.clone()).unwrap(),
                    VerifiedEvent::new(second.clone()).unwrap(),
                ],
                &Source::Relay(second_relay.clone()),
            )
            .unwrap();
        assert_eq!(
            relays(first_work.as_ref()),
            BTreeSet::from([first_relay.clone()])
        );
        assert!(relays(second_work.as_ref()).is_empty());
        assert!(first_work.changes().is_none());
        assert!(second_work.routes(&[]).finished);
        assert_eq!(
            relays(router.open(&read([first.id])).as_ref()),
            BTreeSet::from([first_relay, second_relay.clone()])
        );
        assert_eq!(
            relays(router.open(&read([second.id])).as_ref()),
            BTreeSet::from([second_relay])
        );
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
        let router = RelayHints::new(store);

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
    }

    #[tokio::test]
    async fn cached_parent_provenance_survives_a_pending_local_replacement() {
        let store = sqlite();
        let keys = Keys::generate();
        let parent = EventBuilder::new(Kind::Metadata, "old")
            .custom_created_at(Timestamp::from_secs(1))
            .finalize(&keys)
            .unwrap();
        let replacement = EventBuilder::new(Kind::Metadata, "new")
            .custom_created_at(Timestamp::from_secs(2))
            .finalize(&keys)
            .unwrap();
        let relay = RelayUrl::parse("wss://parent.example").unwrap();
        store
            .save(
                &[VerifiedEvent::new(parent.clone()).unwrap()],
                &Source::Relay(relay.clone()),
            )
            .unwrap();
        let fava = app(store.clone());
        let pending = fava.publish(replacement).unwrap();
        assert!(
            fava.query(&[Filter::new().id(parent.id)])
                .unwrap()
                .is_empty()
        );
        let router = RelayHints::new(store);
        assert_eq!(
            relays(router.open(&read([parent.id])).as_ref()),
            BTreeSet::from([relay])
        );
        drop(pending);
        fava.shutdown().await;
    }

    #[tokio::test]
    async fn stored_sources_are_independent_of_fava_scope() {
        let store = sqlite();
        let event = note("stored source");
        let relay = RelayUrl::parse("wss://stored.example").unwrap();
        store
            .save(
                &[VerifiedEvent::new(event.clone()).unwrap()],
                &Source::Relay(relay.clone()),
            )
            .unwrap();
        let fava = app(store.clone());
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
        });
        let router = RelayHints::new(store);

        let work = router.open(&read([event.id]));
        assert_eq!(relays(work.as_ref()), BTreeSet::from([relay]));
        drop(work);
        fava.shutdown().await;
    }
}
