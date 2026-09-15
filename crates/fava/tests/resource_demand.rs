//! Bounded composed proof through Fava's pooled production WebSocket path.
//! No custom transport/authentication constructor or external relay is used.

use std::collections::BTreeSet;
use std::time::Duration;

use fava::{Fava, LiveFilter, Subscription};
use fava_accounts::Accounts;
use fava_event_model::{Delivery, Source};
use fava_event_store_sqlite::SqliteEventStore;
use fava_events::Events;
use fava_publications::{MemoryPublicationStore, Publications};
use fava_router_app::AppRelays;
use fava_router_fallback::Fallback;
use fava_router_outbox::Outbox;
use fava_routing::Routers;
use futures_util::{SinkExt, StreamExt};
use nostr::prelude::{
    Event, EventBuilder, EventId, Filter, FinalizeEvent, Keys, Kind, PublicKey, RelayUrl, Tag,
    Timestamp,
};
use serde_json::{Value, json};
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::{WebSocketStream, accept_async, tungstenite::Message};

type App = Fava<MemoryPublicationStore, SqliteEventStore>;

fn event_owner(name: &str) -> Events<SqliteEventStore> {
    let path = std::env::temp_dir().join(format!(
        "fava-resource-demand-{name}-{}.db",
        std::process::id()
    ));
    Events::new(SqliteEventStore::create(path, Default::default()).unwrap())
}

fn accept(events: &Events<SqliteEventStore>, event: Event) {
    events
        .accept(&[Delivery {
            event: std::sync::Arc::new(event),
            source: Source::Local,
            searches: Default::default(),
        }])
        .into_iter()
        .next()
        .unwrap()
        .unwrap();
}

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

fn app(events: Events<SqliteEventStore>, routers: impl FnOnce(&App) -> Routers) -> App {
    let accounts = Accounts::new();
    let publications = Publications::new(
        MemoryPublicationStore::new(),
        accounts.clone(),
        events.clone(),
    )
    .unwrap();
    Fava::new(accounts, events, publications).routers(routers)
}

async fn has_event(subscription: &Subscription, id: EventId) {
    let results = subscription.live();
    while !results.snapshot().events.contains_key(&id) {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

async fn eose_from(subscription: &Subscription, relay: &RelayUrl) {
    let results = subscription.live();
    while !results
        .snapshot()
        .relays
        .get(relay)
        .is_some_and(|reply| reply.eose)
    {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

#[tokio::test]
async fn alice_bob_cached_then_routed_fallback_and_late_outbox_keep_independent_claims() {
    tokio::time::timeout(Duration::from_secs(8), async {
        // r1 is both Alice's outbox and the relay-list indexer. Two distinct
        // REQs coexist on its one pooled production connection.
        let r1 = Relay::bind().await;
        let fallback = Relay::bind().await;
        let bob_relay = Relay::bind().await;
        let alice = Keys::generate();
        let bob = Keys::generate();
        let events = event_owner("composed");
        let cached = profile(&alice, 100, "cached Alice");
        accept(&events, cached.clone());
        accept(&events, relay_list(&alice, 100, &r1.url));
        let fava = app(events, |fava| {
            Routers::new()
                .with(Outbox::new(fava, [r1.url.clone()]))
                .with(Fallback::new([fallback.url.clone()]))
        });

        let subscription = fava
            .subscribe(
                Filter::new()
                    .kind(Kind::Metadata)
                    .authors([alice.public_key(), bob.public_key()]),
            )
            .unwrap();
        let cached_level = subscription.live().snapshot();
        assert_eq!(
            cached_level.events.keys().copied().collect::<Vec<_>>(),
            [cached.id],
            "cached results come before any relay answers"
        );

        let mut indexer = r1.accept().await;
        let first = indexer.req().await;
        let second = indexer.req().await;
        let metadata = vec![profile_filter(alice.public_key())];
        let lookup = vec![
            Filter::new()
                .kind(Kind::RelayList)
                .authors([bob.public_key()]),
        ];
        let (alice_req, lookup_req) = if first.1 == metadata {
            (first, second)
        } else {
            (second, first)
        };
        assert_eq!(alice_req.1, metadata);
        assert_eq!(
            lookup_req.1, lookup,
            "only Bob, whose relay list is not cached, is looked up"
        );
        // Nothing covers Bob yet, so fallback covers him at once.
        let mut fallback_wire = fallback.accept().await;
        let fallback_req = fallback_wire.req().await;
        assert_eq!(fallback_req.1, vec![profile_filter(bob.public_key())]);
        let alice_live = profile(&alice, 200, "Alice from r1");
        indexer.event(&alice_req.0, &alice_live).await;
        indexer.eose(&alice_req.0).await;
        has_event(&subscription, alice_live.id).await;
        eose_from(&subscription, &r1.url).await;
        let bob_fallback = profile(&bob, 200, "Bob from fallback");
        fallback_wire.event(&fallback_req.0, &bob_fallback).await;
        fallback_wire.eose(&fallback_req.0).await;
        has_event(&subscription, bob_fallback.id).await;
        bob_relay.assert_no_other_connection().await;

        // The lookup stays live after EOSE. Bob's later list adds his own
        // relay without removing fallback.
        indexer.eose(&lookup_req.0).await;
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
        assert_eq!(subscription.live().snapshot().events.len(), 2);

        // Independent REQs separate closing REQs from closing sockets. They
        // are the only new requests allowed from this point.
        let keeper_filter = Filter::new().kind(Kind::from(12345));
        let keep_indexer = fava
            .relays()
            .relay(r1.url.clone())
            .req([keeper_filter.clone()]);
        let keep_fallback = fava
            .relays()
            .relay(fallback.url.clone())
            .req([keeper_filter.clone()]);
        let keep_ordinary = fava
            .relays()
            .relay(bob_relay.url.clone())
            .req([keeper_filter.clone()]);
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
        assert_eq!(
            cached_level.events.keys().copied().collect::<Vec<_>>(),
            [cached.id],
            "a results snapshot is immutable"
        );
    })
    .await
    .expect("composed Alice/Bob resource-demand flow did not complete");
}

#[tokio::test]
async fn subscriptions_with_the_same_filter_share_one_req_until_the_last_is_dropped() {
    tokio::time::timeout(Duration::from_secs(8), async {
        let relay = Relay::bind().await;
        let fava = app(event_owner("shared"), |_| {
            Routers::new().with(AppRelays::new([relay.url.clone()]))
        });
        let alice = Keys::generate();
        let first = fava.subscribe(profile_filter(alice.public_key())).unwrap();
        let mut wire = relay.accept().await;
        let shared = wire.req().await;
        assert_eq!(shared.1, vec![profile_filter(alice.public_key())]);
        let early = profile(&alice, 100, "sent before the second subscription");
        wire.event(&shared.0, &early).await;
        wire.eose(&shared.0).await;
        has_event(&first, early.id).await;
        eose_from(&first, &relay.url).await;

        // The second subscription joins the open REQ: it has the event the
        // relay already sent and that relay's EOSE, and nothing is asked again.
        let second = fava.subscribe(profile_filter(alice.public_key())).unwrap();
        has_event(&second, early.id).await;
        eose_from(&second, &relay.url).await;
        relay.assert_no_other_connection().await;

        drop(first);
        let later = profile(&alice, 200, "after the first subscription left");
        wire.event(&shared.0, &later).await;
        has_event(&second, later.id).await;
        // With nobody left on the relay, its socket closes; that ends the REQ.
        drop(second);
        wire.closed().await;
        fava.shutdown().await;
    })
    .await
    .expect("shared REQ flow did not complete");
}

#[tokio::test]
async fn changing_one_subscriptions_authors_preserves_another_subscriptions_req() {
    tokio::time::timeout(Duration::from_secs(8), async {
        let relay = Relay::bind().await;
        let fava = app(event_owner("changing"), |_| {
            Routers::new().with(AppRelays::new([relay.url.clone()]))
        });
        // Keep the connection's lifetime separate from each metadata REQ's.
        let keeper = fava
            .relays()
            .relay(relay.url.clone())
            .req([Filter::new().kind(Kind::TextNote)]);
        let mut wire = relay.accept().await;
        let keeper_req = wire.req().await;
        assert_eq!(keeper_req.1, vec![Filter::new().kind(Kind::TextNote)]);
        let alice = Keys::generate();
        let bob = Keys::generate();
        let independent = fava.subscribe(profile_filter(alice.public_key())).unwrap();
        let original = wire.req().await;
        assert_eq!(original.1, vec![profile_filter(alice.public_key())]);
        wire.eose(&original.0).await;
        eose_from(&independent, &relay.url).await;

        let selected = fava_live::Value::new(BTreeSet::from([alice.public_key()]));
        let changing = fava
            .subscribe(
                LiveFilter::from(Filter::new().kind(Kind::Metadata)).authors(selected.live()),
            )
            .unwrap();
        eose_from(&changing, &relay.url).await;
        let first = profile(&alice, 100, "both subscriptions share Alice");
        wire.event(&original.0, &first).await;
        has_event(&independent, first.id).await;
        has_event(&changing, first.id).await;

        selected.set(BTreeSet::from([bob.public_key()])).unwrap();
        // This positive wire barrier also rejects a replay, rewrite, or CLOSE
        // of Alice's REQ caused by the other subscription's change.
        let replacement = wire.req().await;
        assert_eq!(replacement.1, vec![profile_filter(bob.public_key())]);
        assert_ne!(replacement.0, original.0);
        let bob_event = profile(&bob, 200, "the changed subscription now shows Bob");
        wire.event(&replacement.0, &bob_event).await;
        wire.eose(&replacement.0).await;
        has_event(&changing, bob_event.id).await;
        assert_eq!(
            changing
                .live()
                .snapshot()
                .events
                .keys()
                .copied()
                .collect::<Vec<_>>(),
            [bob_event.id]
        );
        let after_change = profile(
            &alice,
            300,
            "Alice survives the other subscription's change",
        );
        wire.event(&original.0, &after_change).await;
        has_event(&independent, after_change.id).await;

        drop(changing);
        wire.closes([replacement.0]).await;
        let after_release = profile(
            &alice,
            400,
            "Alice survives the other subscription's release",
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
    .expect("changing one subscription disrupted another's REQ");
}
