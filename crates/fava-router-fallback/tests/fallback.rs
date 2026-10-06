//! Fallback covers what the routers before it left uncovered, for reads and publications.

use std::collections::BTreeSet;

use fava_router_app::AppRelays;
use fava_router_fallback::Fallback;
use fava_routing::{
    Destination, Route, RouteRequest, Router, RouterObservation, RouterWork, Routers, Routing,
};
use nostr::prelude::RelayUrl;
use nostr::prelude::{EventBuilder, Filter, FinalizeEvent, Keys, Kind, PublicKey, Tag, Tags};

fn relay(name: &str) -> RelayUrl {
    RelayUrl::parse(&format!("wss://{name}.example")).unwrap()
}
fn picks(route: &Route) -> BTreeSet<(RelayUrl, Vec<Filter>)> {
    route
        .snapshot()
        .destinations()
        .iter()
        .map(|destination| (destination.relay().clone(), destination.filters().to_vec()))
        .collect()
}
fn route(routers: Routers, request: RouteRequest) -> Route {
    let routing = Routing::new();
    routing.install(routers);
    routing.route(request)
}
fn read(filter: Filter) -> RouteRequest {
    RouteRequest::read([filter], [])
}

/// Covers some pubkeys on one relay, as an outbox router that knows their lists would.
struct Knows(RelayUrl, BTreeSet<PublicKey>);
struct KnowsWork(Vec<Destination>);
impl RouterWork for KnowsWork {
    fn routes(&self, _: &[Destination]) -> RouterObservation {
        RouterObservation {
            destinations: self.0.clone(),
            finished: true,
        }
    }
}
impl Router for Knows {
    fn open(&self, request: &RouteRequest) -> Box<dyn RouterWork> {
        let destination = match request {
            RouteRequest::Read(read) => Destination {
                relay: self.0.clone(),
                filters: read
                    .filters()
                    .iter()
                    .map(|filter| {
                        let mut narrow = filter.clone();
                        narrow.authors = Some(self.1.clone());
                        narrow
                    })
                    .collect(),
                covers: self.1.clone(),
            },
            RouteRequest::Publication(_) => Destination {
                relay: self.0.clone(),
                filters: Vec::new(),
                covers: self.1.clone(),
            },
        };
        Box::new(KnowsWork(vec![destination]))
    }
}

#[test]
fn fallback_reads_only_the_authors_nothing_earlier_covers() {
    let alice = Keys::generate().public_key();
    let bob = Keys::generate().public_key();
    let route = route(
        Routers::new()
            .with(Knows(relay("alice"), BTreeSet::from([alice])))
            .with(Fallback::new([relay("fallback")])),
        read(Filter::new().kind(Kind::TextNote).authors([alice, bob])),
    );
    assert_eq!(
        picks(&route),
        BTreeSet::from([
            (
                relay("alice"),
                vec![Filter::new().kind(Kind::TextNote).author(alice)]
            ),
            (
                relay("fallback"),
                vec![Filter::new().kind(Kind::TextNote).author(bob)]
            ),
        ])
    );
}

#[test]
fn a_limited_filter_goes_to_fallback_whole() {
    let alice = Keys::generate().public_key();
    let bob = Keys::generate().public_key();
    let limited = Filter::new()
        .kind(Kind::TextNote)
        .authors([alice, bob])
        .limit(5);
    let route = route(
        Routers::new()
            .with(Knows(relay("alice"), BTreeSet::from([alice])))
            .with(Fallback::new([relay("fallback")])),
        read(limited.clone()),
    );
    assert!(picks(&route).contains(&(relay("fallback"), vec![limited])));
}

#[test]
fn an_authorless_filter_goes_to_fallback_only_when_nothing_earlier_carries_it() {
    let global = Filter::new().kind(Kind::TextNote);
    let alone = route(
        Routers::new().with(Fallback::new([relay("fallback")])),
        read(global.clone()),
    );
    assert_eq!(
        picks(&alone),
        BTreeSet::from([(relay("fallback"), vec![global.clone()])])
    );
    let carried = route(
        Routers::new()
            .with(AppRelays::new([relay("app")]))
            .with(Fallback::new([relay("fallback")])),
        read(global.clone()),
    );
    assert_eq!(
        picks(&carried),
        BTreeSet::from([(relay("app"), vec![global])])
    );
}

#[test]
fn app_relays_cover_no_one_so_fallback_still_covers_authors() {
    let alice = Keys::generate().public_key();
    let filter = Filter::new().kind(Kind::TextNote).author(alice);
    let route = route(
        Routers::new()
            .with(AppRelays::new([relay("app")]))
            .with(Fallback::new([relay("fallback")])),
        read(filter.clone()),
    );
    assert_eq!(
        picks(&route),
        BTreeSet::from([
            (relay("app"), vec![filter.clone()]),
            (relay("fallback"), vec![filter]),
        ])
    );
}

#[test]
fn publication_fallback_covers_the_author_and_uncovered_recipients() {
    let alice_keys = Keys::generate();
    let alice = alice_keys.public_key();
    let bob = Keys::generate().public_key();
    let carol = Keys::generate().public_key();
    let tags = Tags::from_list(vec![
        Tag::parse(["p", bob.to_hex().as_str()]).unwrap(),
        Tag::parse(["p", carol.to_hex().as_str()]).unwrap(),
    ]);
    let event = EventBuilder::new(Kind::TextNote, "hi")
        .tags(tags)
        .finalize(&alice_keys)
        .unwrap();
    let covered = route(
        Routers::new()
            .with(Knows(relay("bob-inbox"), BTreeSet::from([bob])))
            .with(Fallback::new([relay("fallback")])),
        RouteRequest::publication(event.clone()),
    );
    assert_eq!(
        picks(&covered),
        BTreeSet::from([
            (relay("bob-inbox"), Vec::new()),
            (relay("fallback"), Vec::new()),
        ])
    );
    let everyone_known = route(
        Routers::new()
            .with(Knows(relay("inbox"), BTreeSet::from([alice, bob, carol])))
            .with(Fallback::new([relay("fallback")])),
        RouteRequest::publication(event),
    );
    assert_eq!(
        picks(&everyone_known),
        BTreeSet::from([(relay("inbox"), Vec::new())])
    );
}
