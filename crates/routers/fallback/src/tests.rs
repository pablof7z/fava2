use std::collections::BTreeSet;
use std::sync::Arc;

use crate::FallbackRouter;
use fava_event_builder::EventBuilder;
use fava_live::{Changes, Value};
use fava_primitives::{
    FilterSnapshot, KIND_COMMENT, KIND_CONTACT_LIST, KIND_TEXT_NOTE, PublicKey, RelayUrl,
    SingleLetterTag, Tag, Tags,
};
use fava_routing::{
    Destination, FavaRouting, Route, RouteRequest, Router, RouterObservation, RouterWork, Routers,
};
use fava_test_support::TestAccount;

fn relay(name: &str) -> RelayUrl {
    RelayUrl::parse(&format!("wss://{name}.example")).unwrap()
}

fn fallback(name: &str) -> FallbackRouter {
    FallbackRouter::new([relay(name)])
}

fn filter(authors: impl IntoIterator<Item = PublicKey>) -> FilterSnapshot {
    FilterSnapshot::new().kind(KIND_TEXT_NOTE).authors(authors)
}

fn destination(name: &str, authors: impl IntoIterator<Item = PublicKey> + Clone) -> Destination {
    Destination {
        relay: relay(name),
        filters: vec![filter(authors.clone())],
        covers: authors.into_iter().collect(),
    }
}

fn filters_on(route: &Route, relay: &RelayUrl) -> Vec<FilterSnapshot> {
    route
        .snapshot()
        .destinations()
        .iter()
        .find(|destination| destination.relay() == relay)
        .map(|destination| destination.filters().to_vec())
        .unwrap_or_default()
}

#[derive(Clone)]
struct Earlier(Arc<Value<Vec<Destination>>>);

impl Router for Earlier {
    fn open(&self, _: &RouteRequest) -> Box<dyn RouterWork> {
        Box::new(EarlierWork(Arc::clone(&self.0)))
    }
}

struct EarlierWork(Arc<Value<Vec<Destination>>>);

impl RouterWork for EarlierWork {
    fn routes(&self, _: &[Destination]) -> RouterObservation {
        RouterObservation {
            destinations: self.0.snapshot().as_ref().clone(),
            finished: true,
        }
    }

    fn changes(&self) -> Option<Changes> {
        Some(self.0.live().changes())
    }
}

struct FixedEarlier(Vec<Destination>);

impl Router for FixedEarlier {
    fn open(&self, _: &RouteRequest) -> Box<dyn RouterWork> {
        Box::new(FixedEarlierWork(self.0.clone()))
    }
}

struct FixedEarlierWork(Vec<Destination>);

impl RouterWork for FixedEarlierWork {
    fn routes(&self, _: &[Destination]) -> RouterObservation {
        RouterObservation {
            destinations: self.0.clone(),
            finished: true,
        }
    }
}

#[tokio::test]
async fn later_coverage_narrows_the_fallback_to_what_is_still_uncovered() {
    let alice = TestAccount::new("alice").public_key();
    let bob = TestAccount::new("bob").public_key();
    let earlier = Arc::new(Value::new(Vec::new()));
    let routing = FavaRouting::new();
    routing.install(
        Routers::new()
            .with(Earlier(Arc::clone(&earlier)))
            .with(fallback("fallback")),
    );

    let route = routing.route(RouteRequest::read([filter([alice, bob])]));
    assert_eq!(
        filters_on(&route, &relay("fallback")),
        vec![filter([alice, bob])]
    );

    let mut changes = route.live().changes();
    earlier.set(vec![destination("alice", [alice])]).unwrap();
    changes.changed().await.unwrap();

    assert!(filters_on(&route, &relay("fallback")).contains(&filter([bob])));
}

#[tokio::test]
async fn authorless_reads_only_go_to_fallback_when_no_earlier_destination_carries_them() {
    let filter = FilterSnapshot::new().kind(KIND_TEXT_NOTE);
    let routing = FavaRouting::new();
    routing.install(Routers::new().with(fallback("fallback")));
    let route = routing.route(RouteRequest::read([filter.clone()]));
    assert_eq!(filters_on(&route, &relay("fallback")), vec![filter.clone()]);

    let carried = FavaRouting::new();
    carried.install(
        Routers::new()
            .with(FixedEarlier(vec![Destination {
                relay: relay("app"),
                filters: vec![filter.clone()],
                covers: Default::default(),
            }]))
            .with(fallback("fallback")),
    );
    let route = carried.route(RouteRequest::read([filter]));
    assert!(
        route
            .snapshot()
            .destinations()
            .iter()
            .all(|destination| destination.relay() != &relay("fallback"))
    );
}

#[tokio::test]
async fn limited_reads_narrow_to_uncovered_authors_preserving_limit() {
    let alice = TestAccount::new("alice").public_key();
    let bob = TestAccount::new("bob").public_key();
    let limited = filter([alice, bob]).limit(5);
    let earlier = vec![destination("alice", [alice])];
    let request = RouteRequest::read([limited]);
    let observation = fallback("fallback").open(&request).routes(&earlier);
    assert_eq!(
        observation.destinations,
        vec![Destination {
            relay: relay("fallback"),
            filters: vec![filter([bob]).limit(5)],
            covers: BTreeSet::from([bob]),
        }]
    );

    let routing = FavaRouting::new();
    routing.install(
        Routers::new()
            .with(FixedEarlier(earlier))
            .with(fallback("fallback")),
    );

    let route = routing.route(request);
    assert_eq!(
        filters_on(&route, &relay("fallback")),
        vec![filter([bob]).limit(5)]
    );
}

#[tokio::test]
async fn publications_go_to_fallback_only_while_author_or_recipient_is_uncovered() {
    let author = TestAccount::new("author").public_key();
    let recipient = TestAccount::new("recipient").public_key();
    let event = EventBuilder::new()
        .kind(KIND_TEXT_NOTE)
        .set_content("hello")
        .add_tags(Tags::from_list(vec![
            Tag::parse(["p", recipient.to_hex().as_str()]).unwrap(),
        ]))
        .finalize(author)
        .unwrap();

    let partially_covered = FavaRouting::new();
    partially_covered.install(
        Routers::new()
            .with(FixedEarlier(vec![destination("recipient", [recipient])]))
            .with(fallback("fallback")),
    );
    let partial = partially_covered.route(RouteRequest::publication(event.clone()));
    assert!(
        partial
            .snapshot()
            .destinations()
            .iter()
            .any(|destination| destination.relay() == &relay("fallback"))
    );

    let fully_covered = FavaRouting::new();
    fully_covered.install(
        Routers::new()
            .with(FixedEarlier(vec![destination(
                "known",
                [author, recipient],
            )]))
            .with(fallback("fallback")),
    );
    let full = fully_covered.route(RouteRequest::publication(event));
    assert!(
        full.snapshot()
            .destinations()
            .iter()
            .all(|destination| destination.relay() != &relay("fallback"))
    );
}

#[tokio::test]
async fn excluded_list_kinds_and_five_p_tag_publications_stay_off_fallback_when_author_is_covered()
{
    let author = TestAccount::new("author").public_key();
    let recipients: Vec<_> = (0..5)
        .map(|i| TestAccount::new(&format!("recipient-{i}")).public_key())
        .collect();

    let excluded = [
        EventBuilder::new()
            .kind(KIND_CONTACT_LIST)
            .add_tags(
                recipients[..2]
                    .iter()
                    .map(|key| Tag::parse(["p", key.to_hex().as_str()]).unwrap()),
            )
            .finalize(author)
            .unwrap(),
        EventBuilder::new()
            .kind(10_002)
            .add_tags(
                recipients[..2]
                    .iter()
                    .map(|key| Tag::parse(["p", key.to_hex().as_str()]).unwrap()),
            )
            .finalize(author)
            .unwrap(),
        EventBuilder::new()
            .kind(KIND_TEXT_NOTE)
            .add_tags(
                recipients
                    .iter()
                    .map(|key| Tag::parse(["p", key.to_hex().as_str()]).unwrap()),
            )
            .finalize(author)
            .unwrap(),
    ];

    for event in excluded {
        let routing = FavaRouting::new();
        routing.install(
            Routers::new()
                .with(FixedEarlier(vec![destination("author", [author])]))
                .with(fallback("fallback")),
        );
        let route = routing.route(RouteRequest::publication(event));
        assert!(
            route
                .snapshot()
                .destinations()
                .iter()
                .all(|destination| destination.relay() != &relay("fallback")),
            "fallback stays silent once author is covered"
        );
    }

    // 4 distinct p tags (< 5) still trigger fallback when recipients are uncovered.
    let four_p_tags = EventBuilder::new()
        .kind(KIND_TEXT_NOTE)
        .add_tags(
            recipients[..4]
                .iter()
                .map(|key| Tag::parse(["p", key.to_hex().as_str()]).unwrap()),
        )
        .finalize(author)
        .unwrap();
    let routing = FavaRouting::new();
    routing.install(
        Routers::new()
            .with(FixedEarlier(vec![destination("author", [author])]))
            .with(fallback("fallback")),
    );
    let route = routing.route(RouteRequest::publication(four_p_tags));
    assert!(
        route
            .snapshot()
            .destinations()
            .iter()
            .any(|destination| destination.relay() == &relay("fallback"))
    );
}

#[tokio::test]
async fn nip22_comment_uppercase_p_recipient_triggers_fallback_until_covered() {
    let author = TestAccount::new("author").public_key();
    let root = TestAccount::new("root").public_key();
    let parent = TestAccount::new("parent").public_key();
    let comment = EventBuilder::new()
        .kind(KIND_COMMENT)
        .set_content("nested comment")
        .add_tags([
            Tag::parse(["P", root.to_hex().as_str()]).unwrap(),
            Tag::parse(["p", parent.to_hex().as_str()]).unwrap(),
        ])
        .finalize(author)
        .unwrap();

    let missing_root = FavaRouting::new();
    missing_root.install(
        Routers::new()
            .with(FixedEarlier(vec![destination("known", [author, parent])]))
            .with(fallback("fallback")),
    );
    let route = missing_root.route(RouteRequest::publication(comment.clone()));
    assert!(
        route
            .snapshot()
            .destinations()
            .iter()
            .any(|destination| destination.relay() == &relay("fallback"))
    );

    let all_covered = FavaRouting::new();
    all_covered.install(
        Routers::new()
            .with(FixedEarlier(vec![destination(
                "known",
                [author, parent, root],
            )]))
            .with(fallback("fallback")),
    );
    let route = all_covered.route(RouteRequest::publication(comment));
    assert!(
        route
            .snapshot()
            .destinations()
            .iter()
            .all(|destination| destination.relay() != &relay("fallback"))
    );
}

#[tokio::test]
async fn an_added_relay_joins_an_open_route() {
    let alice = TestAccount::new("alice").public_key();
    let installed = FallbackRouter::new([]);
    let routing = FavaRouting::new();
    routing.install(Routers::new().with(installed.clone()));

    let route = routing.route(RouteRequest::read([filter([alice])]));
    assert!(route.snapshot().destinations().is_empty());
    assert!(installed.relays().snapshot().is_empty());

    let mut changes = route.live().changes();
    installed.add(relay("late"));
    changes.changed().await.unwrap();

    assert_eq!(filters_on(&route, &relay("late")), vec![filter([alice])]);
    assert_eq!(
        installed.relays().snapshot().as_ref(),
        &std::collections::BTreeSet::from([relay("late")])
    );
}

#[tokio::test]
async fn remove_affects_only_routes_opened_later() {
    let alice = TestAccount::new("alice").public_key();
    let installed = FallbackRouter::new([]);
    installed.set([relay("a"), relay("b")]);
    let routing = FavaRouting::new();
    routing.install(Routers::new().with(installed.clone()));

    let open = routing.route(RouteRequest::read([filter([alice])]));
    installed.remove(&relay("a"));
    let later = routing.route(RouteRequest::read([filter([alice])]));

    assert!(filters_on(&later, &relay("a")).is_empty());
    assert_eq!(filters_on(&later, &relay("b")), vec![filter([alice])]);
    assert_eq!(filters_on(&open, &relay("a")), vec![filter([alice])]);
}

#[tokio::test]
async fn set_adds_to_open_routes_and_replaces_for_later_ones() {
    let alice = TestAccount::new("alice").public_key();
    let installed = FallbackRouter::new([]);
    installed.add(relay("a"));
    let routing = FavaRouting::new();
    routing.install(Routers::new().with(installed.clone()));

    let open = routing.route(RouteRequest::read([filter([alice])]));
    let mut changes = open.live().changes();
    installed.set([relay("b")]);
    changes.changed().await.unwrap();

    assert_eq!(filters_on(&open, &relay("b")), vec![filter([alice])]);
    assert_eq!(filters_on(&open, &relay("a")), vec![filter([alice])]);
    let later = routing.route(RouteRequest::read([filter([alice])]));
    assert!(filters_on(&later, &relay("a")).is_empty());
    assert_eq!(
        installed.relays().snapshot().as_ref(),
        &std::collections::BTreeSet::from([relay("b")])
    );
}

#[tokio::test]
async fn fallback_router_build_relays_apply_before_restored_publication_delivery_starts() {
    use std::collections::BTreeSet;
    use std::num::NonZeroUsize;

    use fava::Fava;
    use fava_event_store::EventStore;
    use fava_event_store_memory::MemoryStoreBackend;
    use fava_publications_store_json::JsonPublicationStore;
    use fava_relay_pools::FavaRelayPools;
    use fava_transport_mock::MockTransport;

    let dir = std::env::temp_dir().join(format!(
        "fava-fallback-pre-install-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    let make_cache = || {
        Arc::new(EventStore::new(MemoryStoreBackend::new(
            NonZeroUsize::new(1000).unwrap(),
        )))
    };

    let author = TestAccount::new("author");
    let note = author.note("restored to fallback", 1).await;

    struct PendingRouter;
    impl Router for PendingRouter {
        fn open(&self, _: &RouteRequest) -> Box<dyn RouterWork> {
            struct Work;
            impl RouterWork for Work {
                fn routes(&self, _: &[Destination]) -> RouterObservation {
                    RouterObservation {
                        destinations: Vec::new(),
                        finished: false,
                    }
                }
            }
            Box::new(Work)
        }
    }

    let initial = Fava::builder(
        JsonPublicationStore::new(&dir),
        make_cache(),
        FavaRelayPools::builder(Arc::new(MockTransport::new())),
    )
    .routers([fava::PreparedRouter::new(|_| PendingRouter)])
    .build()
    .unwrap();
    let id = initial.publish(note).start().unwrap();
    drop(initial);

    let transport = MockTransport::new();
    let restarted = Fava::builder(
        JsonPublicationStore::new(&dir),
        make_cache(),
        FavaRelayPools::builder(Arc::new(transport.clone())),
    )
    .routers([FallbackRouter::build([relay("fallback")])])
    .build()
    .unwrap();

    assert_eq!(
        restarted
            .router::<FallbackRouter>()
            .unwrap()
            .relays()
            .snapshot()
            .as_ref(),
        &BTreeSet::from([relay("fallback")])
    );

    let mut progress = restarted.publication(id).expect("restored publication");
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        while !progress
            .snapshot()
            .record
            .accepted_relays()
            .contains(&relay("fallback"))
        {
            progress.changed().await.unwrap();
        }
    })
    .await
    .expect("restored publication delivered to initial fallback relay");

    let _ = std::fs::remove_dir_all(&dir);
}

fn tagged_p_filter(pubkeys: impl IntoIterator<Item = PublicKey>) -> FilterSnapshot {
    FilterSnapshot::new().kind(KIND_TEXT_NOTE).pubkeys(pubkeys)
}

#[tokio::test]
async fn tagged_p_reads_stay_off_fallback_when_earlier_routers_cover_all_pubkeys_on_disjoint_relays()
 {
    let alice = TestAccount::new("alice").public_key();
    let bob = TestAccount::new("bob").public_key();
    let earlier = vec![
        Destination {
            relay: relay("alice-read"),
            filters: vec![tagged_p_filter([alice])],
            covers: BTreeSet::from([alice]),
        },
        Destination {
            relay: relay("bob-read"),
            filters: vec![tagged_p_filter([bob])],
            covers: BTreeSet::from([bob]),
        },
    ];
    let request = RouteRequest::read([tagged_p_filter([alice, bob])]);
    let work = fallback("fallback").open(&request);
    assert!(work.routes(&earlier).destinations.is_empty());

    let routing = FavaRouting::new();
    routing.install(
        Routers::new()
            .with(FixedEarlier(earlier))
            .with(fallback("fallback")),
    );
    let route = routing.route(request);
    assert!(
        route
            .snapshot()
            .destinations()
            .iter()
            .all(|destination| destination.relay() != &relay("fallback"))
    );
}

#[tokio::test]
async fn tagged_p_reads_narrow_to_uncovered_pubkeys_even_when_app_router_carries_whole_filter() {
    let alice = TestAccount::new("alice").public_key();
    let bob = TestAccount::new("bob").public_key();
    let whole = tagged_p_filter([alice, bob]);
    let earlier = vec![
        Destination {
            relay: relay("app"),
            filters: vec![whole.clone()],
            covers: BTreeSet::new(),
        },
        Destination {
            relay: relay("alice-read"),
            filters: vec![tagged_p_filter([alice])],
            covers: BTreeSet::from([alice]),
        },
    ];
    let request = RouteRequest::read([whole]);
    let observation = fallback("fallback").open(&request).routes(&earlier);
    assert_eq!(
        observation.destinations,
        vec![Destination {
            relay: relay("fallback"),
            filters: vec![tagged_p_filter([bob])],
            covers: BTreeSet::from([bob]),
        }]
    );

    let routing = FavaRouting::new();
    routing.install(
        Routers::new()
            .with(FixedEarlier(earlier))
            .with(fallback("fallback")),
    );
    let route = routing.route(request);
    assert_eq!(
        filters_on(&route, &relay("fallback")),
        vec![tagged_p_filter([bob])]
    );
}

#[tokio::test]
async fn tagged_p_reads_with_mixed_valid_and_invalid_values_narrow_to_uncovered_valid_pubkeys() {
    let alice = TestAccount::new("alice").public_key();
    let bob = TestAccount::new("bob").public_key();
    let mixed = FilterSnapshot::new().kind(KIND_TEXT_NOTE).custom_tags(
        SingleLetterTag::LOWERCASE_P,
        [alice.to_hex(), bob.to_hex(), "not-a-pubkey".to_owned()],
    );
    let earlier = vec![Destination {
        relay: relay("alice-read"),
        filters: vec![tagged_p_filter([alice])],
        covers: BTreeSet::from([alice]),
    }];
    let request = RouteRequest::read([mixed]);
    let observation = fallback("fallback").open(&request).routes(&earlier);
    assert_eq!(
        observation.destinations,
        vec![Destination {
            relay: relay("fallback"),
            filters: vec![tagged_p_filter([bob])],
            covers: BTreeSet::from([bob]),
        }]
    );
}

#[tokio::test]
async fn reads_with_both_authors_and_tagged_p_prioritize_authors_over_tagged_p() {
    let alice = TestAccount::new("alice").public_key();
    let bob = TestAccount::new("bob").public_key();
    let carol = TestAccount::new("carol").public_key();
    let both = filter([alice, bob]).pubkey(carol);
    let request = RouteRequest::read([both]);

    let partial_earlier = vec![destination("alice", [alice])];
    let partial = fallback("fallback").open(&request).routes(&partial_earlier);
    assert_eq!(
        partial.destinations,
        vec![Destination {
            relay: relay("fallback"),
            filters: vec![filter([bob]).pubkey(carol)],
            covers: BTreeSet::from([bob]),
        }]
    );

    let full_earlier = vec![destination("known", [alice, bob])];
    let full = fallback("fallback").open(&request).routes(&full_earlier);
    assert!(full.destinations.is_empty());
}

#[tokio::test]
async fn authorless_reads_with_malformed_or_empty_tagged_p_preserve_exact_filter_containment() {
    let malformed = FilterSnapshot::new()
        .kind(KIND_TEXT_NOTE)
        .custom_tag(SingleLetterTag::LOWERCASE_P, "not-a-pubkey");
    let empty_p = FilterSnapshot::new()
        .kind(KIND_TEXT_NOTE)
        .custom_tags(SingleLetterTag::LOWERCASE_P, Vec::<String>::new());

    for raw in [malformed, empty_p] {
        let request = RouteRequest::read([raw.clone()]);
        let uncovered = fallback("fallback").open(&request).routes(&[]);
        assert_eq!(
            uncovered.destinations,
            vec![Destination {
                relay: relay("fallback"),
                filters: vec![raw.clone()],
                covers: BTreeSet::new(),
            }]
        );

        let carried = fallback("fallback").open(&request).routes(&[Destination {
            relay: relay("app"),
            filters: vec![raw],
            covers: BTreeSet::new(),
        }]);
        assert!(carried.destinations.is_empty());
    }
}

#[tokio::test]
async fn limited_tagged_p_reads_narrow_to_uncovered_pubkeys_preserving_limit() {
    let alice = TestAccount::new("alice").public_key();
    let bob = TestAccount::new("bob").public_key();
    let limited = tagged_p_filter([alice, bob]).limit(20);
    let earlier = vec![Destination {
        relay: relay("alice-read"),
        filters: vec![tagged_p_filter([alice]).limit(20)],
        covers: BTreeSet::from([alice]),
    }];
    let request = RouteRequest::read([limited]);
    let observation = fallback("fallback").open(&request).routes(&earlier);
    assert_eq!(
        observation.destinations,
        vec![Destination {
            relay: relay("fallback"),
            filters: vec![tagged_p_filter([bob]).limit(20)],
            covers: BTreeSet::from([bob]),
        }]
    );

    let routing = FavaRouting::new();
    routing.install(
        Routers::new()
            .with(FixedEarlier(earlier))
            .with(fallback("fallback")),
    );
    let route = routing.route(request);
    assert_eq!(
        filters_on(&route, &relay("fallback")),
        vec![tagged_p_filter([bob]).limit(20)]
    );
}

#[tokio::test]
async fn covering_one_filter_for_a_pubkey_does_not_suppress_fallback_for_distinct_filters() {
    let alice = TestAccount::new("alice").public_key();
    let notes = FilterSnapshot::new().kind(KIND_TEXT_NOTE).author(alice);
    let reactions = FilterSnapshot::new().kind(7).author(alice);
    let mentions = FilterSnapshot::new().kind(KIND_TEXT_NOTE).pubkey(alice);

    // An earlier router covers only Alice's kind-1 author notes (e.g. a NIP-65 write relay
    // without a read relay, or a router covering notes but not reactions).
    let earlier = vec![Destination {
        relay: relay("alice-write"),
        filters: vec![notes.clone()],
        covers: BTreeSet::from([alice]),
    }];

    let request = RouteRequest::read([notes, reactions.clone(), mentions.clone()]);
    let observation = fallback("fallback").open(&request).routes(&earlier);

    assert_eq!(
        observation.destinations,
        vec![
            Destination {
                relay: relay("fallback"),
                filters: vec![reactions.clone()],
                covers: BTreeSet::from([alice]),
            },
            Destination {
                relay: relay("fallback"),
                filters: vec![mentions.clone()],
                covers: BTreeSet::from([alice]),
            },
        ]
    );

    let routing = FavaRouting::new();
    routing.install(
        Routers::new()
            .with(FixedEarlier(earlier))
            .with(fallback("fallback")),
    );
    let route = routing.route(request);
    let fallback_filters = filters_on(&route, &relay("fallback"));
    assert_eq!(fallback_filters.len(), 2);
    assert!(fallback_filters.contains(&reactions));
    assert!(fallback_filters.contains(&mentions));
}

#[tokio::test]
async fn limited_broader_earlier_filter_does_not_suppress_narrower_requested_filter() {
    let alice = TestAccount::new("alice").public_key();
    let broader = FilterSnapshot::new()
        .kind(KIND_TEXT_NOTE)
        .author(alice)
        .limit(5);
    let tagged = FilterSnapshot::new()
        .kind(KIND_TEXT_NOTE)
        .author(alice)
        .hashtag("rust")
        .limit(5);
    let bounded_until = FilterSnapshot::new()
        .kind(KIND_TEXT_NOTE)
        .author(alice)
        .until(fava_primitives::Timestamp::from_secs(1_700_000_000))
        .limit(5);

    let earlier = vec![Destination {
        relay: relay("alice-write"),
        filters: vec![broader],
        covers: BTreeSet::from([alice]),
    }];

    let request = RouteRequest::read([tagged.clone(), bounded_until.clone()]);
    let observation = fallback("fallback").open(&request).routes(&earlier);
    assert_eq!(
        observation.destinations,
        vec![
            Destination {
                relay: relay("fallback"),
                filters: vec![tagged],
                covers: BTreeSet::from([alice]),
            },
            Destination {
                relay: relay("fallback"),
                filters: vec![bounded_until],
                covers: BTreeSet::from([alice]),
            },
        ]
    );
}
