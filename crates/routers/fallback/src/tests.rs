use std::sync::Arc;

use crate::FallbackRouter;
use fava_event_builder::{Draft, EventBuilder};
use fava_live::{Changes, Value};
use fava_primitives::{
    FilterSnapshot, KIND_COMMENT, KIND_CONTACT_LIST, KIND_TEXT_NOTE, PublicKey, RelayUrl, Tag, Tags,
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
async fn limited_reads_stay_whole_when_only_some_authors_are_covered() {
    let alice = TestAccount::new("alice").public_key();
    let bob = TestAccount::new("bob").public_key();
    let limited = filter([alice, bob]).limit(5);
    let routing = FavaRouting::new();
    routing.install(
        Routers::new()
            .with(FixedEarlier(vec![destination("alice", [alice])]))
            .with(fallback("fallback")),
    );

    let route = routing.route(RouteRequest::read([limited.clone()]));
    assert_eq!(filters_on(&route, &relay("fallback")), vec![limited]);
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

    let initial = Fava::builder(
        JsonPublicationStore::new(&dir),
        make_cache(),
        FavaRelayPools::builder(Arc::new(MockTransport::new())),
    )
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
