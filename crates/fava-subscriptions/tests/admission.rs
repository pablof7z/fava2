//! Physical-acquisition witnesses for query-local admission, using public APIs.

use std::convert::Infallible;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use fava_accounts::Accounts;
use fava_event_store_memory::MemoryEventStore;
use fava_events::{
    EventStore, EventStoreDecision, EventStoreTransactionError, Events, EventsSnapshot, RelayUrl,
};
use fava_live::Value;
use fava_queries::{InitialResponse, Query};
use fava_relays::{
    BoxFuture, EventAcceptance, EventAcceptor, InboundFrame, OutboundFrame, Relays,
    channel_transport::ChannelTransport,
};
use fava_subscriptions::Subscriptions;
use nostr::prelude::{Event, EventBuilder, Filter, FinalizeEvent, Keys, Kind, PublicKey};
use tokio::sync::oneshot;

struct AcceptIntoEvents(Events<MemoryEventStore>);

impl EventAcceptor for AcceptIntoEvents {
    fn accept(&self, relay: RelayUrl, event: Event) -> BoxFuture<EventAcceptance> {
        let events = self.0.clone();
        Box::pin(async move {
            events.accept(event, Some(relay)).unwrap();
            EventAcceptance::Accepted
        })
    }
}

#[derive(Clone)]
struct Selection {
    relay: RelayUrl,
    author: PublicKey,
}

struct EvaluationGate {
    entered: Mutex<Option<oneshot::Sender<()>>>,
    released: Mutex<bool>,
    changed: Condvar,
}

impl EvaluationGate {
    fn new() -> (Arc<Self>, oneshot::Receiver<()>, ReleaseOnDrop) {
        let (entered, observed) = oneshot::channel();
        let gate = Arc::new(Self {
            entered: Mutex::new(Some(entered)),
            released: Mutex::new(false),
            changed: Condvar::new(),
        });
        (Arc::clone(&gate), observed, ReleaseOnDrop(gate))
    }

    fn hold_once(&self) {
        let entered = self.entered.lock().unwrap().take();
        if let Some(entered) = entered {
            entered.send(()).unwrap();
            let (released, _) = self
                .changed
                .wait_timeout_while(
                    self.released.lock().unwrap(),
                    Duration::from_secs(3),
                    |released| !*released,
                )
                .unwrap();
            assert!(*released, "held public query callback was never released");
        }
    }

    fn release(&self) {
        *self.released.lock().unwrap() = true;
        self.changed.notify_all();
    }
}

struct ReleaseOnDrop(Arc<EvaluationGate>);
impl Drop for ReleaseOnDrop {
    fn drop(&mut self) {
        self.0.release();
    }
}

type ReadObserver = Arc<dyn Fn() + Send + Sync>;

#[derive(Clone)]
struct ObservedStore {
    inner: MemoryEventStore,
    observer: Arc<Mutex<Option<ReadObserver>>>,
}

impl EventStore for ObservedStore {
    type Error = Infallible;

    fn read(&self) -> Result<EventsSnapshot, Self::Error> {
        let observer = self.observer.lock().unwrap().clone();
        if let Some(observer) = observer {
            observer();
        }
        self.inner.read()
    }

    fn transact<T>(
        &self,
        decide: impl FnOnce(&EventsSnapshot) -> EventStoreDecision<T>,
    ) -> Result<T, EventStoreTransactionError<Self::Error>> {
        self.inner.transact(decide)
    }
}

struct Accept;
impl EventAcceptor for Accept {
    fn accept(&self, _: RelayUrl, _: Event) -> BoxFuture<EventAcceptance> {
        Box::pin(async { EventAcceptance::Accepted })
    }
}

fn selected_query(input: &Value<Selection>, gate: Arc<EvaluationGate>) -> Query<Event> {
    Query::live(input.live()).query_map(move |selection| {
        // Query::live has captured this selection and its revision, but this
        // result has not yet returned to the query owner's admission boundary.
        gate.hold_once();
        Query::only_from(
            [Filter::new().kind(Kind::Metadata).author(selection.author)],
            [selection.relay.clone()],
        )
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn captured_live_input_is_rejected_before_obsolete_physical_acquisition() {
    tokio::time::timeout(Duration::from_secs(5), async {
        let obsolete: RelayUrl = "wss://obsolete.example".parse().unwrap();
        let current: RelayUrl = "wss://current.example".parse().unwrap();
        let alice = Keys::generate();
        let bob = Keys::generate();
        let input = Value::new(Selection {
            relay: obsolete,
            author: alice.public_key(),
        });
        let events = Events::new(MemoryEventStore::new()).unwrap();
        let (transport, mut fixture) = ChannelTransport::new();
        let relays = Relays::new(transport, Arc::new(AcceptIntoEvents(events.clone())));
        let subscriptions =
            Subscriptions::with_accounts_and_relays(events, Accounts::new(), relays.clone());
        let (gate, entered, _release) = EvaluationGate::new();
        let query = selected_query(&input, Arc::clone(&gate));
        let subscriber = subscriptions.clone();
        let evaluating = tokio::task::spawn_blocking(move || subscriber.subscribe(query).unwrap());
        entered.await.unwrap();
        assert!(subscriptions.read_demand().is_empty());
        assert!(fixture.connects.try_recv().is_err());
        input
            .set(Selection {
                relay: current.clone(),
                author: bob.public_key(),
            })
            .unwrap();
        gate.release();
        let subscription = evaluating.await.unwrap();
        let connect = fixture.connects.recv().await.unwrap();
        assert_eq!(
            connect.relay, current,
            "obsolete demand reached the transport"
        );
        let mut connection = connect.succeed();
        let write = connection.writes.recv().await.unwrap();
        let expected = Filter::new().kind(Kind::Metadata).author(bob.public_key());
        let subscription_id = match &write.frame {
            OutboundFrame::Req {
                subscription_id,
                filters,
            } => {
                assert_eq!(filters, std::slice::from_ref(&expected));
                subscription_id.clone()
            }
            other => panic!("expected current REQ, got {other:?}"),
        };
        write.complete();
        let accepted = EventBuilder::new(Kind::Metadata, r#"{"name":"current Bob"}"#)
            .finalize(&bob)
            .unwrap();
        connection
            .incoming
            .send(Ok(InboundFrame::Event {
                subscription_id: subscription_id.clone(),
                event: accepted.clone(),
            }))
            .await
            .unwrap();
        connection
            .incoming
            .send(Ok(InboundFrame::Eose { subscription_id }))
            .await
            .unwrap();
        let mut live = subscription.live();
        loop {
            let level = live.snapshot();
            if level
                .accepted()
                .values()
                .iter()
                .any(|value| value.value().id == accepted.id)
                && level.accepted().sources().iter().any(|source| {
                    matches!(source.initial_response(), InitialResponse::Processed { .. })
                })
            {
                break;
            }
            live.changed().await.unwrap();
        }
        let demand = subscriptions.read_demand();
        assert_eq!(demand.len(), 1);
        assert_eq!(demand[0].relay, current);
        assert_eq!(demand[0].filter, expected);
        drop((live, subscription));
        subscriptions.shutdown().await;
        relays.shutdown().await;
        connection.closed.await.unwrap();
        assert!(
            fixture.connects.try_recv().is_err(),
            "rejected candidate acquired a later connection"
        );
        assert!(
            connection.writes.try_recv().is_err(),
            "rejected candidate produced extra wire work"
        );
    })
    .await
    .expect("stale demand rejection did not progress to current physical acquisition");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn closed_query_generation_cannot_acquire_after_delayed_evaluation() {
    tokio::time::timeout(Duration::from_secs(5), async {
        let input = Value::new(Selection {
            relay: "wss://closed-query.example".parse().unwrap(),
            author: Keys::generate().public_key(),
        });
        let events = Events::new(MemoryEventStore::new()).unwrap();
        let (transport, mut fixture) = ChannelTransport::new();
        let relays = Relays::new(transport, Arc::new(AcceptIntoEvents(events.clone())));
        let subscriptions =
            Subscriptions::with_accounts_and_relays(events, Accounts::new(), relays.clone());
        let (gate, entered, _release) = EvaluationGate::new();
        let query = selected_query(&input, Arc::clone(&gate));
        let subscriber = subscriptions.clone();
        let evaluating = tokio::task::spawn_blocking(move || subscriber.subscribe(query).unwrap());
        entered.await.unwrap();
        let stopped = subscriptions.shutdown();
        gate.release();
        let subscription = evaluating.await.unwrap();
        stopped.await;
        assert!(subscription.live().is_closed());
        assert!(subscriptions.read_demand().is_empty());

        // This independently retained relay owner remains usable. Its admitted
        // probe is a positive transport barrier after the closed evaluation.
        let probe_relay: RelayUrl = "wss://probe.example".parse().unwrap();
        let probe = relays.read(probe_relay.clone(), [Filter::new().kind(Kind::TextNote)]);
        let connect = fixture.connects.recv().await.unwrap();
        assert_eq!(
            connect.relay, probe_relay,
            "closed query resurrected physical acquisition"
        );
        let mut connection = connect.succeed();
        let write = connection.writes.recv().await.unwrap();
        assert!(matches!(&write.frame, OutboundFrame::Req { filters, .. }
            if filters == &[Filter::new().kind(Kind::TextNote)]));
        write.complete();
        drop(probe);
        relays.shutdown().await;
        connection.closed.await.unwrap();
        assert!(fixture.connects.try_recv().is_err());
        assert!(subscriptions.read_demand().is_empty());
        assert!(subscription.live().is_closed());
    })
    .await
    .expect("closed generation restored physical demand after delayed evaluation");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn admitted_demand_is_owned_and_withdrawn_when_its_result_projection_is_discarded() {
    tokio::time::timeout(Duration::from_secs(5), async {
        let initial: RelayUrl = "wss://admitted.example".parse().unwrap();
        let current: RelayUrl = "wss://replacement.example".parse().unwrap();
        let alice = Keys::generate().public_key();
        let bob = Keys::generate().public_key();
        let input = Value::new(Selection {
            relay: initial.clone(),
            author: alice,
        });
        let observer = Arc::new(Mutex::new(None));
        let events = Events::new(ObservedStore {
            inner: MemoryEventStore::new(),
            observer: Arc::clone(&observer),
        })
        .unwrap();
        let (transport, mut fixture) = ChannelTransport::new();
        let relays = Relays::new(transport, Arc::new(Accept));
        let subscriptions = Arc::new(Subscriptions::with_accounts_and_relays(
            events,
            Accounts::new(),
            relays.clone(),
        ));
        let query = Query::live(input.live()).query_map(|selection| {
            Query::only_from(
                [Filter::new().kind(Kind::Metadata).author(selection.author)],
                [selection.relay.clone()],
            )
        });
        let (gate, entered, _release) = EvaluationGate::new();
        let observed_owner = Arc::downgrade(&subscriptions);
        let observed_relay = initial.clone();
        let observed_gate = Arc::clone(&gate);
        let subscriber = Arc::clone(&subscriptions);
        let evaluating = tokio::task::spawn_blocking(move || {
            let subscribing_thread = std::thread::current().id();
            *observer.lock().unwrap() = Some(Arc::new(move || {
                // Ignore background expiry/other evaluations. On this public
                // subscribe call, the first read after demand exists is the
                // post-acquisition freshness check, before result publication.
                if std::thread::current().id() == subscribing_thread
                    && observed_owner.upgrade().is_some_and(|owner| {
                        owner
                            .read_demand()
                            .iter()
                            .any(|demand| demand.relay == observed_relay)
                    })
                {
                    observed_gate.hold_once();
                }
            }));
            subscriber.subscribe(query).unwrap()
        });
        entered.await.unwrap();
        assert!(
            !evaluating.is_finished(),
            "result publication escaped the controlled store read"
        );
        let owned = subscriptions.read_demand();
        assert_eq!(owned.len(), 1);
        assert_eq!(owned[0].relay, initial);
        assert_eq!(
            owned[0].filter,
            Filter::new().kind(Kind::Metadata).author(alice)
        );
        assert!(
            !owned[0].contributors.is_empty(),
            "admitted requirement lost its logical owner"
        );
        let connect = fixture.connects.recv().await.unwrap();
        assert_eq!(connect.relay, initial);
        let mut old_connection = connect.succeed();
        let old_req = old_connection.writes.recv().await.unwrap();
        assert!(matches!(&old_req.frame, OutboundFrame::Req { filters, .. }
            if filters == &[Filter::new().kind(Kind::Metadata).author(alice)]));
        old_req.complete();

        // The initial demand was valid when admitted. This later input change
        // invalidates its still-unpublished projection; replacement must retire
        // its actual physical claim, not merely hide the old result.
        input
            .set(Selection {
                relay: current.clone(),
                author: bob,
            })
            .unwrap();
        assert!(
            subscriptions
                .read_demand()
                .iter()
                .any(|demand| demand.relay == initial)
        );
        assert!(matches!(
            old_connection.closed.try_recv(),
            Err(oneshot::error::TryRecvError::Empty)
        ));
        gate.release();
        let subscription = evaluating.await.unwrap();
        let connect = fixture.connects.recv().await.unwrap();
        assert_eq!(connect.relay, current);
        let mut connection = connect.succeed();
        let current_req = connection.writes.recv().await.unwrap();
        let current_id = match &current_req.frame {
            OutboundFrame::Req {
                subscription_id,
                filters,
            } => {
                assert_eq!(filters, &[Filter::new().kind(Kind::Metadata).author(bob)]);
                subscription_id.clone()
            }
            other => panic!("expected the replacement REQ, got {other:?}"),
        };
        current_req.complete();
        old_connection.closed.await.unwrap();
        assert!(
            old_connection.writes.try_recv().is_err(),
            "discarded projection restarted its old REQ"
        );
        connection
            .incoming
            .send(Ok(InboundFrame::Eose {
                subscription_id: current_id,
            }))
            .await
            .unwrap();
        let mut live = subscription.live();
        loop {
            let level = live.snapshot();
            if level.accepted().sources().iter().any(|source| {
                matches!(source.initial_response(), InitialResponse::Processed { .. })
            }) {
                assert!(
                    level
                        .sources()
                        .iter()
                        .all(|source| source.request().filters()
                            == [Filter::new().kind(Kind::Metadata).author(bob)])
                );
                break;
            }
            live.changed().await.unwrap();
        }
        let current_demand = subscriptions.read_demand();
        assert_eq!(current_demand.len(), 1);
        assert_eq!(current_demand[0].relay, current);
        drop((live, subscription));
        subscriptions.shutdown().await;
        relays.shutdown().await;
        connection.closed.await.unwrap();
        assert!(fixture.connects.try_recv().is_err());
        assert!(subscriptions.read_demand().is_empty());
    })
    .await
    .expect("discarded projection left independently admitted demand unowned or live");
}
