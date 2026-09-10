//! Bounded composed proof through Fava's pooled production WebSocket path.
//! No custom transport/authentication constructor or external relay is used.

use std::collections::BTreeSet;
use std::time::Duration;

use fava::Fava;
use fava_accounts::Accounts;
use fava_event_store_memory::MemoryEventStore;
use fava_events::{Events, RelayUrl};
use fava_publications::{MemoryPublicationStore, Publications};
use fava_queries::{InitialResponse, Query};
use fava_router_app::AppRelays;
use fava_router_fallback::Fallback;
use fava_router_outbox::Outbox;
use fava_routing::Routers;
use fava_subscriptions::Subscription;
use futures_util::{SinkExt, StreamExt};
use nostr::prelude::{
    Event, EventBuilder, EventId, Filter, FinalizeEvent, Keys, Kind, PublicKey, Tag, Timestamp,
};
use serde_json::{Value, json};
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::{WebSocketStream, accept_async, tungstenite::Message};

type App = Fava<MemoryPublicationStore, MemoryEventStore>;

struct Relay {
    listener: TcpListener,
    url: RelayUrl,
}

impl Relay {
    async fn bind() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap())
            .parse()
            .unwrap();
        Self { listener, url }
    }

    async fn accept(&self) -> Wire {
        let (stream, _) = self.listener.accept().await.unwrap();
        stream.set_nodelay(true).unwrap();
        Wire(accept_async(stream).await.unwrap())
    }

    async fn assert_no_other_connection(&self) {
        tokio::select! {
            biased;
            connection = self.listener.accept() => panic!("unexpected extra connection to {}: {:?}", self.url, connection),
            _ = std::future::ready(()) => {},
        }
    }
}

struct Wire(WebSocketStream<TcpStream>);

impl Wire {
    async fn frame(&mut self) -> Value {
        let message = self
            .0
            .next()
            .await
            .expect("socket ended before expected frame")
            .unwrap();
        let Message::Text(text) = message else {
            panic!("unexpected WebSocket frame: {message:?}");
        };
        serde_json::from_str(&text).unwrap()
    }

    async fn req(&mut self) -> (String, Vec<Filter>) {
        let frame = self.frame().await;
        let fields = frame.as_array().unwrap();
        assert_eq!(fields[0], "REQ", "unexpected protocol action: {frame}");
        let filters = fields[2..]
            .iter()
            .cloned()
            .map(|filter| serde_json::from_value(filter).unwrap())
            .collect();
        (fields[1].as_str().unwrap().to_owned(), filters)
    }

    async fn send(&mut self, frame: Value) {
        self.0
            .send(Message::Text(frame.to_string().into()))
            .await
            .unwrap();
    }

    async fn event(&mut self, id: &str, event: &Event) {
        self.send(json!(["EVENT", id, event])).await;
    }
    async fn eose(&mut self, id: &str) {
        self.send(json!(["EOSE", id])).await;
    }

    async fn closes(&mut self, expected: impl IntoIterator<Item = String>) {
        let mut expected = expected.into_iter().collect::<BTreeSet<_>>();
        while !expected.is_empty() {
            let frame = self.frame().await;
            assert_eq!(
                frame[0], "CLOSE",
                "released demand emitted unexpected work: {frame}"
            );
            assert!(
                expected.remove(frame[1].as_str().unwrap()),
                "unexpected/duplicate CLOSE: {frame}"
            );
        }
    }

    async fn closed(&mut self) {
        assert!(
            matches!(
                self.0.next().await,
                None | Some(Err(_)) | Some(Ok(Message::Close(_)))
            ),
            "final connection demand did not tear down socket"
        );
    }
}

fn profile_filter(author: PublicKey) -> Filter {
    Filter::new().kind(Kind::Metadata).author(author)
}

fn profile(keys: &Keys, time: u64, content: &str) -> Event {
    EventBuilder::new(Kind::Metadata, json!({ "name": content }).to_string())
        .custom_created_at(Timestamp::from_secs(time))
        .finalize(keys)
        .unwrap()
}

fn relay_list(keys: &Keys, time: u64, relay: &RelayUrl) -> Event {
    EventBuilder::new(Kind::RelayList, "")
        .custom_created_at(Timestamp::from_secs(time))
        .tag(Tag::parse(["r", relay.as_str(), "write"]).unwrap())
        .finalize(keys)
        .unwrap()
}

fn app(
    events: Events<MemoryEventStore>,
    routers: impl FnOnce(&fava_subscriptions::Subscriptions<MemoryEventStore>) -> Routers,
) -> App {
    let accounts = Accounts::new();
    let publications = Publications::new(
        MemoryPublicationStore::new(),
        accounts.clone(),
        events.clone(),
    )
    .unwrap();
    let fava = Fava::new(accounts, events, publications);
    fava.install_routers(routers(fava.subscriptions())).unwrap();
    fava
}

async fn has_event(subscription: &Subscription<Event>, id: EventId) {
    let mut changes = subscription.live().changes();
    while !subscription
        .snapshot()
        .accepted()
        .values()
        .iter()
        .any(|value| value.value().id == id)
    {
        changes
            .changed()
            .await
            .expect("subscription closed before expected accepted event");
    }
}

async fn initial_response(subscription: &Subscription<Event>) {
    let mut changes = subscription.live().changes();
    while !subscription
        .snapshot()
        .accepted()
        .sources()
        .iter()
        .any(|source| matches!(source.initial_response(), InitialResponse::Processed { .. }))
    {
        changes
            .changed()
            .await
            .expect("subscription closed before initial response");
    }
}

#[tokio::test]
async fn alice_bob_cached_then_routed_fallback_and_late_outbox_keep_independent_claims() {
    tokio::time::timeout(Duration::from_secs(8), async {
        // r1 is both Alice's outbox and the relay-list indexer. Two distinct
        // physical REQs must coexist on its one pooled production connection.
        let r1 = Relay::bind().await;
        let fallback = Relay::bind().await;
        let bob_relay = Relay::bind().await;
        let alice = Keys::generate();
        let bob = Keys::generate();
        let events = Events::new(MemoryEventStore::new()).unwrap();
        let cached = profile(&alice, 100, "cached Alice");
        events.accept(cached.clone(), None).unwrap();
        events
            .accept(relay_list(&alice, 100, &r1.url), None)
            .unwrap();
        let fava = app(events, |subscriptions| {
            Routers::new()
                .with(Outbox::new(subscriptions, [r1.url.clone()]))
                .fallback(Fallback::new([fallback.url.clone()]))
        });

        // Hold all WebSocket handshakes. Virtual time keeps initial compatible
        // admissions inside the same window even on a slow test host.
        tokio::time::pause();
        let subscription = fava
            .subscribe(Query::events([Filter::new()
                .kind(Kind::Metadata)
                .authors([alice.public_key(), bob.public_key()])]))
            .unwrap();
        let cached_level = subscription.snapshot();
        assert_eq!(cached_level.accepted().values().len(), 1);
        assert_eq!(cached_level.accepted().values()[0].value().id, cached.id);
        tokio::time::resume();

        let mut indexer = r1.accept().await;
        let first = indexer.req().await;
        let second = indexer.req().await;
        let metadata = vec![profile_filter(alice.public_key())];
        let lookup = vec![
            Filter::new()
                .kind(Kind::RelayList)
                .authors([alice.public_key(), bob.public_key()]),
        ];
        let (alice_req, lookup_req) = if first.1 == metadata {
            (first, second)
        } else {
            (second, first)
        };
        assert_eq!(alice_req.1, metadata);
        assert_eq!(
            lookup_req.1, lookup,
            "per-author support queries were not grouped at r1"
        );
        let alice_live = profile(&alice, 200, "Alice from r1");
        indexer.event(&alice_req.0, &alice_live).await;
        indexer.eose(&alice_req.0).await;
        has_event(&subscription, alice_live.id).await;
        // Positive application progress happened while relay-list EOSE was
        // withheld. Bob still has no ordinary initial response, hence no fallback.
        fallback.assert_no_other_connection().await;
        bob_relay.assert_no_other_connection().await;

        indexer.eose(&lookup_req.0).await;
        let mut fallback_wire = fallback.accept().await;
        let fallback_req = fallback_wire.req().await;
        assert_eq!(fallback_req.1, vec![profile_filter(bob.public_key())]);
        let bob_fallback = profile(&bob, 200, "Bob from fallback");
        fallback_wire.event(&fallback_req.0, &bob_fallback).await;
        fallback_wire.eose(&fallback_req.0).await;
        has_event(&subscription, bob_fallback.id).await;

        // The original 10002 provider stays live after EOSE. Its later Bob
        // event authorizes a new ordinary relay without removing fallback.
        indexer
            .event(&lookup_req.0, &relay_list(&bob, 300, &bob_relay.url))
            .await;
        let mut ordinary = bob_relay.accept().await;
        let ordinary_req = ordinary.req().await;
        assert_eq!(ordinary_req.1, vec![profile_filter(bob.public_key())]);
        let bob_ordinary = profile(&bob, 300, "Bob from ordinary relay");
        ordinary.event(&ordinary_req.0, &bob_ordinary).await;
        ordinary.eose(&ordinary_req.0).await;
        has_event(&subscription, bob_ordinary.id).await;
        let bob_still_fallback = profile(&bob, 400, "fallback demand remains live");
        fallback_wire
            .event(&fallback_req.0, &bob_still_fallback)
            .await;
        has_event(&subscription, bob_still_fallback.id).await;
        assert_eq!(subscription.snapshot().accepted().values().len(), 2);

        // Independent keepers distinguish REQ cleanup from zero-demand socket
        // teardown. They are the only new requests allowed from this point.
        let keeper_filter = Filter::new().kind(Kind::from(12345));
        let keep_indexer = fava.relay_read(r1.url.clone(), [keeper_filter.clone()]);
        let keep_fallback = fava.relay_read(fallback.url.clone(), [keeper_filter.clone()]);
        let keep_ordinary = fava.relay_read(bob_relay.url.clone(), [keeper_filter.clone()]);
        assert_eq!(indexer.req().await.1, vec![keeper_filter.clone()]);
        assert_eq!(fallback_wire.req().await.1, vec![keeper_filter.clone()]);
        assert_eq!(ordinary.req().await.1, vec![keeper_filter]);
        drop(subscription);
        indexer.closes([alice_req.0, lookup_req.0]).await;
        fallback_wire.closes([fallback_req.0]).await;
        ordinary.closes([ordinary_req.0]).await;
        r1.assert_no_other_connection().await;
        fallback.assert_no_other_connection().await;
        bob_relay.assert_no_other_connection().await;
        drop((keep_indexer, keep_fallback, keep_ordinary));
        fava.shutdown().await;
        indexer.closed().await;
        fallback_wire.closed().await;
        ordinary.closed().await;
        assert_eq!(cached_level.accepted().values()[0].value().id, cached.id);
    })
    .await
    .expect("composed Alice/Bob resource-demand flow did not complete");
}

#[tokio::test]
async fn connected_five_ms_queries_share_pending_req_but_late_queries_never_rewrite_it() {
    tokio::time::timeout(Duration::from_secs(15), async {
        let relay = Relay::bind().await;
        let fava = app(Events::new(MemoryEventStore::new()).unwrap(), |_| {
            Routers::new().with(AppRelays::new([relay.url.clone()]))
        });
        let warm = fava
            .subscribe(Query::events([Filter::new().kind(Kind::TextNote)]))
            .unwrap();
        let mut wire = relay.accept().await;
        let warm_req = wire.req().await;
        wire.eose(&warm_req.0).await;
        initial_response(&warm).await;
        let alice = Keys::generate().public_key();
        let bob_keys = Keys::generate();
        let bob = bob_keys.public_key();
        let carol = Keys::generate().public_key();

        tokio::time::pause();
        let first = fava
            .subscribe(Query::events([profile_filter(alice)]))
            .unwrap();
        tokio::time::advance(Duration::from_millis(5)).await;
        let second = fava
            .subscribe(Query::events([profile_filter(bob)]))
            .unwrap();
        tokio::time::advance(Duration::from_millis(15)).await;
        tokio::time::resume();
        let grouped = wire.req().await;
        assert_eq!(
            grouped.1,
            vec![Filter::new().kind(Kind::Metadata).authors([alice, bob])]
        );
        wire.eose(&grouped.0).await;
        initial_response(&first).await;
        initial_response(&second).await;
        let first_source = first
            .snapshot()
            .accepted()
            .sources()
            .iter()
            .find_map(|source| match source.initial_response() {
                InitialResponse::Processed {
                    provider, filters, ..
                } => Some((*provider, filters.clone())),
                _ => None,
            })
            .unwrap();
        assert_eq!(&*first_source.1, grouped.1.as_slice());
        assert!(second.snapshot().accepted().sources().iter().any(|source| {
            matches!(source.initial_response(), InitialResponse::Processed { provider, filters, .. }
                if *provider == first_source.0 && filters.as_ref() == grouped.1.as_slice())
        }), "independent queries lost their shared physical response attribution");

        tokio::time::pause();
        tokio::time::advance(Duration::from_secs(5)).await;
        let late = fava
            .subscribe(Query::events([profile_filter(carol)]))
            .unwrap();
        tokio::time::advance(Duration::from_millis(20)).await;
        tokio::time::resume();
        let separate = wire.req().await;
        assert_eq!(
            separate.1,
            vec![profile_filter(carol)],
            "late demand rewrote an already-sent provider"
        );
        assert_ne!(separate.0, grouped.0);
        wire.eose(&separate.0).await;
        initial_response(&late).await;
        drop(first);
        // A new event must still traverse the original provider after Alice's
        // claim is gone. An early CLOSE cannot satisfy this positive witness.
        let bob_after_alice = profile(&bob_keys, 500, "Bob remains after Alice releases");
        wire.event(&grouped.0, &bob_after_alice).await;
        has_event(&second, bob_after_alice.id).await;
        drop(second);
        wire.closes([grouped.0]).await;
        drop(late);
        wire.closes([separate.0]).await;
        relay.assert_no_other_connection().await;
        drop(warm);
        fava.shutdown().await;
        wire.closed().await;
    })
    .await
    .expect("composed grouping/immutable-provider flow did not complete");
}

#[tokio::test]
async fn replacing_one_logical_query_preserves_another_consumers_shared_wire_req() {
    tokio::time::timeout(Duration::from_secs(8), async {
        let relay = Relay::bind().await;
        let fava = app(Events::new(MemoryEventStore::new()).unwrap(), |_| {
            Routers::new().with(AppRelays::new([relay.url.clone()]))
        });
        // Keep connection lifetime separate from each metadata REQ's lifetime.
        let keeper = fava.relay_read(relay.url.clone(), [Filter::new().kind(Kind::TextNote)]);
        let mut wire = relay.accept().await;
        let keeper_req = wire.req().await;
        assert_eq!(keeper_req.1, vec![Filter::new().kind(Kind::TextNote)]);
        let alice = Keys::generate();
        let bob = Keys::generate();
        let independent = fava
            .subscribe(Query::events([profile_filter(alice.public_key())]))
            .unwrap();
        let original = wire.req().await;
        assert_eq!(original.1, vec![profile_filter(alice.public_key())]);
        wire.eose(&original.0).await;
        initial_response(&independent).await;

        let selected = fava_live::Value::new(alice.public_key());
        let changing = fava
            .subscribe(
                Query::events([Filter::new().kind(Kind::Metadata)])
                    .authors([Query::live(selected.live())]),
            )
            .unwrap();
        initial_response(&changing).await;
        let route_id = changing
            .snapshot()
            .sources()
            .iter()
            .find_map(|source| source.route())
            .unwrap()
            .snapshot()
            .id();
        let first = profile(&alice, 100, "both consumers share Alice");
        wire.event(&original.0, &first).await;
        has_event(&independent, first.id).await;
        has_event(&changing, first.id).await;

        selected.set(bob.public_key()).unwrap();
        // This positive wire barrier also rejects a replay, rewrite, or CLOSE
        // of Alice's provider queued by attachment or logical replacement.
        let replacement = wire.req().await;
        assert_eq!(replacement.1, vec![profile_filter(bob.public_key())]);
        assert_ne!(replacement.0, original.0);
        let bob_event = profile(&bob, 200, "the replaced query now observes Bob");
        wire.event(&replacement.0, &bob_event).await;
        wire.eose(&replacement.0).await;
        has_event(&changing, bob_event.id).await;
        assert_eq!(changing.snapshot().accepted().values().len(), 1);
        assert_ne!(
            changing
                .snapshot()
                .sources()
                .iter()
                .find_map(|source| source.route())
                .unwrap()
                .snapshot()
                .id(),
            route_id,
            "a replacement request must not relabel the old immutable route"
        );
        let after_replace = profile(&alice, 300, "Alice survives the other query's replacement");
        wire.event(&original.0, &after_replace).await;
        has_event(&independent, after_replace.id).await;
        assert_eq!(
            changing.snapshot().accepted().values()[0].value().id,
            bob_event.id
        );

        drop(changing);
        wire.closes([replacement.0]).await;
        let after_release = profile(
            &alice,
            400,
            "Alice survives the other query's final release",
        );
        wire.event(&original.0, &after_release).await;
        has_event(&independent, after_release.id).await;
        drop(independent);
        wire.closes([original.0]).await;
        relay.assert_no_other_connection().await;
        drop(keeper);
        fava.shutdown().await;
        wire.closed().await;
    })
    .await
    .expect("logical replacement disrupted independently retained relay work");
}
