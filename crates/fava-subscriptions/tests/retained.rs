use std::collections::BTreeSet;
use std::convert::Infallible;
use std::future::Future;
use std::str::FromStr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Condvar, Mutex, mpsc};
use std::task::{Context, Poll, Waker};
use std::thread;
use std::time::Duration;

use fava_accounts::{Accounts, Signer, SignerAvailability, SignerError};
use fava_event_store_memory::MemoryEventStore;
use fava_events::{
    EventStore, EventStoreDecision, EventStoreTransactionError, Events, EventsSnapshot,
    ManualClock, RelayUrl,
};
use fava_publications::{MemoryPublicationStore, PublicationInput, Publications, WriteRelays};
use fava_queries::{
    InitialResponse, InitialResponseOutcome, Query, SourceFailure, SourceKind, ValueAssociation,
};
use fava_relays::{
    BoxFuture, EventAcceptance, EventAcceptor, InboundFrame, OutboundFrame, Relays,
    channel_transport::ChannelTransport,
};
use fava_subscriptions::Subscriptions;
use nostr::prelude::{
    Event, EventBuilder, EventId, Filter, FinalizeEvent, Keys, Kind, PublicKey, Tag, Timestamp,
    UnsignedEvent,
};

fn signed(keys: &Keys, builder: EventBuilder) -> Event {
    builder.finalize(keys).unwrap()
}

struct UnavailableSigner {
    public_key: PublicKey,
}

impl Signer for UnavailableSigner {
    fn public_key(&self) -> PublicKey {
        self.public_key
    }

    fn availability(&self) -> SignerAvailability {
        SignerAvailability::Unavailable
    }

    fn sign(&self, _: UnsignedEvent) -> Result<Event, SignerError> {
        Err(SignerError::new("unavailable signer must not be invoked"))
    }
}

#[derive(Clone)]
struct TrackedStore {
    inner: MemoryEventStore,
    lifetime: Arc<()>,
}

impl TrackedStore {
    fn new() -> Self {
        Self {
            inner: MemoryEventStore::new(),
            lifetime: Arc::new(()),
        }
    }
}

impl EventStore for TrackedStore {
    type Error = Infallible;

    fn read(&self) -> Result<EventsSnapshot, Self::Error> {
        self.inner.read()
    }

    fn transact<T>(
        &self,
        decide: impl FnOnce(&EventsSnapshot) -> EventStoreDecision<T>,
    ) -> Result<T, EventStoreTransactionError<Self::Error>> {
        self.inner.transact(decide)
    }
}

fn ids(state: &fava_subscriptions::SubscriptionState<Event>) -> BTreeSet<EventId> {
    state
        .accepted()
        .iter()
        .map(|value| value.value().id)
        .collect()
}

#[tokio::test]
async fn fixed_direct_and_projected_follows_react_to_replaceable_winner() {
    let relay: RelayUrl = "wss://owned.example".parse().unwrap();
    let clock = ManualClock::new(Timestamp::from_secs(100));
    let events = Events::with_clock(MemoryEventStore::new(), clock).unwrap();
    let subscriptions = Subscriptions::new(events.clone());
    let viewer = Keys::generate();
    let direct = Keys::generate();
    let old_follow = Keys::generate();
    let new_follow = Keys::generate();

    let direct_note = signed(
        &direct,
        EventBuilder::new(Kind::TextNote, "direct").custom_created_at(Timestamp::from_secs(1)),
    );
    let old_note = signed(
        &old_follow,
        EventBuilder::new(Kind::TextNote, "old").custom_created_at(Timestamp::from_secs(2)),
    );
    let new_note = signed(
        &new_follow,
        EventBuilder::new(Kind::TextNote, "new").custom_created_at(Timestamp::from_secs(3)),
    );
    for event in [&direct_note, &old_note, &new_note] {
        events.accept(event.clone(), Some(relay.clone())).unwrap();
    }
    let old_list = signed(
        &viewer,
        EventBuilder::new(Kind::ContactList, "")
            .tag(Tag::public_key(old_follow.public_key()))
            .custom_created_at(Timestamp::from_secs(10)),
    );
    events.accept(old_list, Some(relay.clone())).unwrap();

    let follows = Query::only_from(
        [Filter::new()
            .kind(Kind::ContactList)
            .author(viewer.public_key())],
        [relay.clone()],
    )
    .flat_map(|event| {
        event
            .tags
            .iter()
            .filter_map(|tag| {
                let row = tag.as_slice();
                (row.first().is_some_and(|name| name == "p"))
                    .then(|| row.get(1))
                    .flatten()
                    .and_then(|key| PublicKey::from_str(key).ok())
            })
            .collect::<Vec<_>>()
    });
    let notes = Query::only_from([Filter::new().kind(Kind::TextNote)], [relay.clone()])
        .authors([Query::fixed(direct.public_key()), follows]);
    let handle = subscriptions.subscribe(notes).unwrap();
    assert_eq!(
        ids(&handle.snapshot()),
        BTreeSet::from([direct_note.id, old_note.id])
    );

    let mut live = handle.live();
    let new_list = signed(
        &viewer,
        EventBuilder::new(Kind::ContactList, "")
            .tag(Tag::public_key(new_follow.public_key()))
            .custom_created_at(Timestamp::from_secs(11)),
    );
    events.accept(new_list, Some(relay)).unwrap();
    tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            live.changed().await.unwrap();
            if ids(&live.snapshot()) == BTreeSet::from([direct_note.id, new_note.id]) {
                break;
            }
        }
    })
    .await
    .unwrap();
    assert!(!ids(&live.snapshot()).contains(&old_note.id));
}

#[tokio::test]
async fn replacement_deletion_and_zero_output_are_evaluated_from_events() {
    let events = Events::with_clock(
        MemoryEventStore::new(),
        ManualClock::new(Timestamp::from_secs(100)),
    )
    .unwrap();
    let subscriptions = Subscriptions::new(events.clone());
    let author = Keys::generate();
    let first = signed(
        &author,
        EventBuilder::new(Kind::Metadata, "first").custom_created_at(Timestamp::from_secs(1)),
    );
    let second = signed(
        &author,
        EventBuilder::new(Kind::Metadata, "second").custom_created_at(Timestamp::from_secs(2)),
    );
    events.accept(first.clone(), None).unwrap();
    let query = Query::from([Filter::new().kind(Kind::Metadata)], [])
        .filter_map(|event| (event.content == "second").then_some(event.id));
    let handle = subscriptions.subscribe(query).unwrap();
    assert!(handle.snapshot().accepted().values().is_empty());
    let mut live = handle.live();
    events.accept(second.clone(), None).unwrap();
    live.changed().await.unwrap();
    assert_eq!(handle.snapshot().accepted().values()[0].value(), &second.id);
    assert!(matches!(
        handle.snapshot().accepted().values()[0].associations()[0],
        ValueAssociation::Accepted { .. }
    ));

    let deletion = signed(
        &author,
        EventBuilder::new(Kind::EventDeletion, "")
            .tag(Tag::event(second.id))
            .custom_created_at(Timestamp::from_secs(3)),
    );
    events.accept(deletion, None).unwrap();
    live.changed().await.unwrap();
    assert!(handle.snapshot().accepted().values().is_empty());
}

#[tokio::test]
async fn unsigned_pending_remains_public_without_entering_typed_callbacks() {
    let events = Events::with_clock(
        MemoryEventStore::new(),
        ManualClock::new(Timestamp::from_secs(100)),
    )
    .unwrap();
    let accounts = Accounts::new();
    let author = Keys::generate();
    accounts
        .add_signer(Arc::new(UnavailableSigner {
            public_key: author.public_key(),
        }))
        .unwrap();
    accounts.select_account(author.public_key()).unwrap();
    let publications = Publications::with_clock(
        MemoryPublicationStore::new(),
        accounts.clone(),
        events.clone(),
    )
    .unwrap();
    let subscriptions =
        Subscriptions::with_accounts_and_publications(events, accounts, publications.clone());
    let query =
        Query::from([Filter::new().kind(Kind::TextNote)], []).filter_map(|event| Some(event.id));
    let handle = subscriptions.subscribe(query.clone()).unwrap();
    let support = subscriptions.support(query).unwrap();
    let mut live = handle.live();
    publications
        .publish(PublicationInput::builder(
            EventBuilder::new(Kind::TextNote, "unsigned"),
            WriteRelays::to([]),
        ))
        .unwrap();
    tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            live.changed().await.unwrap();
            if live.snapshot().pending().len() == 1 {
                break;
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(live.snapshot().pending().len(), 1);
    assert!(live.snapshot().accepted().values().is_empty());
    assert!(!support.snapshot().failed());
    assert!(
        support.snapshot().result().values().is_empty(),
        "router discovery never sees pending publication data"
    );
}

#[tokio::test]
async fn independent_live_views_retain_one_node_and_latest_live_revision_wins() {
    let events = Events::new(MemoryEventStore::new()).unwrap();
    let subscriptions = Subscriptions::new(events);
    let input = fava_live::Value::new(1_u64);
    let query = Query::live(input.live()).flat_map(|value| [*value]);
    let handle = subscriptions.subscribe(query).unwrap();
    let mut first = handle.live();
    let mut second = handle.live();
    assert_eq!(subscriptions.active_nodes(), 1);
    drop(handle);
    input.set(2).unwrap();
    input.set(3).unwrap();
    first.changed().await.unwrap();
    second.changed().await.unwrap();
    tokio::time::timeout(Duration::from_secs(1), async {
        while *first.snapshot().accepted().values()[0].value() != 3 {
            first.changed().await.unwrap();
        }
    })
    .await
    .unwrap();
    assert_eq!(*second.snapshot().accepted().values()[0].value(), 3);
    let retained = first.snapshot();
    drop(first);
    drop(second);
    tokio::task::yield_now().await;
    assert_eq!(subscriptions.active_nodes(), 0);
    assert_eq!(*retained.accepted().values()[0].value(), 3);
}

#[tokio::test]
async fn concurrent_identical_subscribes_register_and_evaluate_once_without_registry_locking() {
    let events = Events::new(MemoryEventStore::new()).unwrap();
    let subscriptions = Subscriptions::new(events);
    let inspections = subscriptions.execution_clone();
    let evaluations = Arc::new(AtomicUsize::new(0));
    let evaluations_for_query = Arc::clone(&evaluations);
    let query = Query::fixed(7_u64).filter_map(move |value| {
        assert_eq!(inspections.active_nodes(), 1);
        evaluations_for_query.fetch_add(1, Ordering::SeqCst);
        Some(*value)
    });
    let start = Arc::new(Barrier::new(5));
    let retained = Arc::new(Barrier::new(5));
    let runtime = tokio::runtime::Handle::current();
    let threads: Vec<_> = (0..4)
        .map(|_| {
            let subscriptions = subscriptions.clone();
            let query = query.clone();
            let start = Arc::clone(&start);
            let retained = Arc::clone(&retained);
            let runtime = runtime.clone();
            thread::spawn(move || {
                let _runtime = runtime.enter();
                start.wait();
                let handle = subscriptions.subscribe(query).unwrap();
                retained.wait();
                handle
            })
        })
        .collect();
    start.wait();
    retained.wait();
    let handles: Vec<_> = threads
        .into_iter()
        .map(|thread| thread.join().unwrap())
        .collect();
    assert_eq!(evaluations.load(Ordering::SeqCst), 1);
    assert_eq!(subscriptions.active_nodes(), 1);
    assert!(
        handles
            .iter()
            .all(|handle| *handle.snapshot().accepted().values()[0].value() == 7)
    );
}

#[tokio::test]
async fn advanced_live_input_rejects_the_captured_stale_evaluation() {
    let events = Events::new(MemoryEventStore::new()).unwrap();
    let subscriptions = Subscriptions::new(events);
    let input = fava_live::Value::new(2_u64);
    let (entered_sender, entered_receiver) = mpsc::sync_channel(1);
    let entered_sender = Arc::new(Mutex::new(Some(entered_sender)));
    let release = Arc::new((Mutex::new(false), Condvar::new()));
    let callback_sender = Arc::clone(&entered_sender);
    let callback_release = Arc::clone(&release);
    let query = Query::live(input.live()).filter_map(move |value| {
        if *value == 2 {
            callback_sender
                .lock()
                .unwrap()
                .take()
                .unwrap()
                .send(())
                .unwrap();
            let (released, signal) = &*callback_release;
            let mut released = released.lock().unwrap();
            while !*released {
                released = signal.wait(released).unwrap();
            }
        }
        Some(*value)
    });
    let runtime = tokio::runtime::Handle::current();
    let subscriptions_for_thread = subscriptions.clone();
    let (handle_sender, handle_receiver) = mpsc::sync_channel(1);
    let subscriber = thread::spawn(move || {
        let _runtime = runtime.enter();
        handle_sender
            .send(subscriptions_for_thread.subscribe(query).unwrap())
            .unwrap();
    });
    entered_receiver
        .recv_timeout(Duration::from_secs(1))
        .unwrap();
    input.set(3).unwrap();
    {
        let (released, signal) = &*release;
        *released.lock().unwrap() = true;
        signal.notify_all();
    }
    let handle = handle_receiver
        .recv_timeout(Duration::from_secs(1))
        .unwrap();
    subscriber.join().unwrap();
    let observed = *handle.snapshot().accepted().values()[0].value();
    assert_eq!(observed, 3);
    assert_ne!(observed, 2, "stale captured input was published");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn newly_discovered_live_input_advanced_during_evaluation_is_retried() {
    let events = Events::new(MemoryEventStore::new()).unwrap();
    let subscriptions = Subscriptions::new(events);
    let selector = fava_live::Value::new(false);
    let first = fava_live::Value::new("first".to_owned());
    let second = fava_live::Value::new("old".to_owned());
    let first_query = Query::live(first.live());
    let (entered_sender, entered_receiver) = mpsc::sync_channel(1);
    let entered = Arc::new(Mutex::new(Some(entered_sender)));
    let release = Arc::new((Mutex::new(false), Condvar::new()));
    let observed_entered = Arc::clone(&entered);
    let observed_release = Arc::clone(&release);
    let second_query = Query::live(second.live()).filter_map(move |value| {
        if value == "old" {
            if let Some(entered) = observed_entered.lock().unwrap().take() {
                entered.send(()).unwrap();
            }
            let (released, signal) = &*observed_release;
            let mut released = released.lock().unwrap();
            while !*released {
                released = signal.wait(released).unwrap();
            }
        }
        Some(value.clone())
    });
    let query = Query::live(selector.live()).query_map(move |use_second| {
        if *use_second {
            second_query.clone()
        } else {
            first_query.clone()
        }
    });
    let subscription = subscriptions.subscribe(query).unwrap();
    let mut live = subscription.live();
    assert_eq!(live.snapshot().accepted().values()[0].value(), "first");

    selector.set(true).unwrap();
    tokio::task::spawn_blocking(move || entered_receiver.recv_timeout(Duration::from_secs(1)))
        .await
        .unwrap()
        .expect("newly discovered input entered its first evaluation");
    second.set("new".to_owned()).unwrap();
    let (released, signal) = &*release;
    *released.lock().unwrap() = true;
    signal.notify_all();

    tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            if live
                .snapshot()
                .accepted()
                .values()
                .iter()
                .any(|value| value.value() == "new")
            {
                break;
            }
            live.changed().await.unwrap();
        }
    })
    .await
    .expect("stale first evaluation retried without another external wake");
}

#[tokio::test]
async fn final_owner_shutdown_closes_retained_unrouted_views_and_releases_store() {
    let store = TrackedStore::new();
    let store_lifetime = Arc::downgrade(&store.lifetime);
    let events = Events::new(store.clone()).unwrap();
    let subscriptions = Subscriptions::new(events.clone());
    let handle = subscriptions.subscribe(Query::fixed(11_u64)).unwrap();
    let mut live = handle.live();
    let retained_before_shutdown = live.snapshot();
    drop(handle);
    drop(store);
    drop(events);
    drop(subscriptions);
    tokio::time::timeout(Duration::from_secs(1), live.changed())
        .await
        .unwrap()
        .expect_err("final owner drop closes retained views");
    let final_snapshot = live.snapshot();
    assert_eq!(*retained_before_shutdown.accepted().values()[0].value(), 11);
    assert_eq!(*final_snapshot.accepted().values()[0].value(), 11);
    assert!(store_lifetime.upgrade().is_none());
}

#[test]
fn final_owner_drop_closes_typed_view_after_runtime_has_stopped() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let (subscriptions, live) = {
        let _entered = runtime.enter();
        let events = Events::new(MemoryEventStore::new()).unwrap();
        let subscriptions = Subscriptions::new(events);
        let handle = subscriptions.subscribe(Query::fixed(7_u64)).unwrap();
        let live = handle.live();
        assert_eq!(*live.snapshot().accepted().values()[0].value(), 7);
        (subscriptions, live)
    };

    drop(runtime);
    drop(subscriptions);

    assert!(live.is_closed());
    assert_eq!(*live.snapshot().accepted().values()[0].value(), 7);
}

#[test]
fn owner_drop_inside_running_query_does_not_deadlock_projection_release() {
    let (entered_sender, entered_receiver) = mpsc::channel();
    let (done_sender, done_receiver) = mpsc::channel();
    let (stop_sender, stop_receiver) = tokio::sync::oneshot::channel::<()>();
    let worker = thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async move {
            let events = Events::new(MemoryEventStore::new()).unwrap();
            let owner = Arc::new(Mutex::new(Some(Subscriptions::new(events))));
            let captured = Arc::clone(&owner);
            let input = fava_live::Value::new(0_u64);
            let query = Query::live(input.live()).filter_map(move |value| {
                if *value == 1 {
                    entered_sender.send(()).unwrap();
                    let final_owner = captured.lock().unwrap().take();
                    drop(final_owner);
                    done_sender.send(()).unwrap();
                }
                Some(*value)
            });
            let app = owner
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .subscribe(query)
                .unwrap();
            input.set(1).unwrap();
            let _ = stop_receiver.await;
            assert!(app.live().is_closed());
        });
    });

    entered_receiver
        .recv_timeout(Duration::from_secs(2))
        .expect("live recompute began");
    done_receiver
        .recv_timeout(Duration::from_secs(2))
        .expect("final-owner drop released the typed projection");
    stop_sender.send(()).unwrap();
    worker.join().unwrap();
}

#[tokio::test]
async fn search_and_empty_dynamic_authors_open_no_unrestricted_read() {
    let events = Events::new(MemoryEventStore::new()).unwrap();
    let subscriptions = Subscriptions::new(events);
    let search = subscriptions
        .subscribe(Query::events([Filter::new().search("needle")]))
        .unwrap();
    assert!(search.snapshot().accepted().values().is_empty());
    assert!(matches!(
        search.snapshot().accepted().sources()[0].failure(),
        Some(SourceFailure::UnsupportedNativeConstraint { field: "search" })
    ));
    let empty = Query::events([Filter::new()])
        .authors([Query::fixed(None::<PublicKey>).filter_map(|key| *key)]);
    let empty = subscriptions.subscribe(empty).unwrap();
    assert!(empty.snapshot().accepted().values().is_empty());
    assert!(subscriptions.read_demand().is_empty());
}

struct AcceptAll;
impl EventAcceptor for AcceptAll {
    fn accept(&self, _: RelayUrl, _: Event) -> BoxFuture<EventAcceptance> {
        Box::pin(async { EventAcceptance::Accepted })
    }
}

struct AcceptIntoEvents(Events<MemoryEventStore>);

impl EventAcceptor for AcceptIntoEvents {
    fn accept(&self, relay: RelayUrl, event: Event) -> BoxFuture<EventAcceptance> {
        let events = self.0.clone();
        Box::pin(async move {
            events.accept(event, Some(relay)).map_or_else(
                |error| EventAcceptance::Failed(format!("{error:?}")),
                |_| EventAcceptance::Accepted,
            )
        })
    }
}

struct RejectAll;
impl EventAcceptor for RejectAll {
    fn accept(&self, _: RelayUrl, _: Event) -> BoxFuture<EventAcceptance> {
        Box::pin(async { EventAcceptance::Failed("store offline".into()) })
    }
}

#[tokio::test]
async fn immediate_relay_snapshot_contains_an_honest_pending_source_level() {
    let relay: RelayUrl = "wss://pending.example".parse().unwrap();
    let events = Events::new(MemoryEventStore::new()).unwrap();
    let (transport, _fixture) = ChannelTransport::new();
    let subscriptions = Subscriptions::with_accounts_and_relays(
        events,
        Accounts::new(),
        Relays::new(transport, Arc::new(AcceptAll)),
    );
    let handle = subscriptions
        .subscribe(Query::only_from(
            [Filter::new().kind(Kind::TextNote)],
            [relay.clone()],
        ))
        .unwrap();
    let snapshot = handle.snapshot();
    assert!(snapshot.revision().get() > 0);
    assert!(snapshot.accepted().values().is_empty());
    let source = snapshot
        .accepted()
        .sources()
        .iter()
        .find(|source| {
            matches!(source.kind(), SourceKind::Relay { relay: source } if source == &relay)
        })
        .expect("initial relay source fact");
    assert!(matches!(
        source.initial_response(),
        InitialResponse::Pending
    ));
    assert!(source.is_unfinished());
    assert!(source.failure().is_none());
}

#[tokio::test]
async fn refusal_and_local_acceptance_failure_are_distinct_from_empty_success() {
    let relay: RelayUrl = "wss://relay.example".parse().unwrap();
    let events = Events::new(MemoryEventStore::new()).unwrap();
    let (transport, mut fixture) = ChannelTransport::new();
    let subscriptions = Subscriptions::with_accounts_and_relays(
        events,
        Accounts::new(),
        Relays::new(transport, Arc::new(RejectAll)),
    );
    let handle = subscriptions
        .subscribe(Query::only_from(
            [Filter::new().kind(Kind::TextNote)],
            [relay],
        ))
        .unwrap();
    let mut live = handle.live();
    let mut connection = fixture.connects.recv().await.unwrap().succeed();
    let write = connection.writes.recv().await.unwrap();
    let subscription_id = match &write.frame {
        OutboundFrame::Req {
            subscription_id, ..
        } => subscription_id.clone(),
        other => panic!("expected REQ, got {other:?}"),
    };
    write.complete();
    connection
        .incoming
        .send(Ok(InboundFrame::Event {
            subscription_id: subscription_id.clone(),
            event: signed(
                &Keys::generate(),
                EventBuilder::new(Kind::TextNote, "rejected"),
            ),
        }))
        .await
        .unwrap();
    connection
        .incoming
        .send(Ok(InboundFrame::Eose { subscription_id }))
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            live.changed().await.unwrap();
            if live.snapshot().accepted().sources().iter().any(|source| {
                matches!(
                    source.failure(),
                    Some(SourceFailure::LocalAcceptance { .. })
                ) && matches!(
                    source.initial_response(),
                    InitialResponse::Processed {
                        outcome: InitialResponseOutcome::AcceptanceFailed { .. },
                        ..
                    }
                )
            }) {
                break;
            }
        }
    })
    .await
    .unwrap();

    let events = Events::new(MemoryEventStore::new()).unwrap();
    let (transport, mut fixture) = ChannelTransport::new();
    let subscriptions = Subscriptions::with_accounts_and_relays(
        events.clone(),
        Accounts::new(),
        Relays::new(transport, Arc::new(AcceptAll)),
    );
    let relay: RelayUrl = "wss://refusal.example".parse().unwrap();
    let filter = Filter::new().kind(Kind::TextNote);
    let handle = subscriptions
        .subscribe(Query::only_from([filter.clone()], [relay.clone()]))
        .unwrap();
    let mut live = handle.live();
    let mut connection = fixture.connects.recv().await.unwrap().succeed();
    let write = connection.writes.recv().await.unwrap();
    let subscription_id = match &write.frame {
        OutboundFrame::Req {
            subscription_id, ..
        } => subscription_id.clone(),
        other => panic!("expected REQ, got {other:?}"),
    };
    write.complete();
    connection
        .incoming
        .send(Ok(InboundFrame::Closed {
            subscription_id: subscription_id.clone(),
            message: "blocked: policy".into(),
        }))
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            live.changed().await.unwrap();
            if live.snapshot().accepted().sources().iter().any(|source| {
                matches!(source.failure(), Some(SourceFailure::Refused { .. }))
                    && matches!(source.initial_response(), InitialResponse::Pending)
                    && !source.is_unfinished()
            }) {
                break;
            }
        }
    })
    .await
    .unwrap();
    tokio::time::timeout(Duration::from_secs(1), connection.closed)
        .await
        .expect("terminal refusal did not release its connection")
        .unwrap();

    let local_event = signed(
        &Keys::generate(),
        EventBuilder::new(Kind::TextNote, "unrelated local result wake"),
    );
    events
        .accept(local_event.clone(), Some(relay.clone()))
        .unwrap();
    tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            if ids(&live.snapshot()).contains(&local_event.id) {
                break;
            }
            live.changed().await.unwrap();
        }
    })
    .await
    .expect("local store wake did not reach the refused subscription");
    assert!(
        fixture.connects.try_recv().is_err(),
        "unchanged terminal demand reopened after an unrelated store wake"
    );

    let fresh = subscriptions
        .subscribe(Query::only_from([filter], [relay]).filter_map(|event| Some(event.clone())))
        .unwrap();
    let mut fresh_connection =
        tokio::time::timeout(Duration::from_secs(1), fixture.connects.recv())
            .await
            .expect("independently admitted demand did not connect")
            .unwrap()
            .succeed();
    let fresh_write = tokio::time::timeout(Duration::from_secs(1), fresh_connection.writes.recv())
        .await
        .expect("independently admitted demand did not write REQ")
        .unwrap();
    let fresh_subscription_id = match &fresh_write.frame {
        OutboundFrame::Req {
            subscription_id, ..
        } => subscription_id.clone(),
        other => panic!("expected fresh REQ, got {other:?}"),
    };
    assert_ne!(fresh_subscription_id, subscription_id);
    fresh_write.complete();
    fresh_connection
        .incoming
        .send(Ok(InboundFrame::Eose {
            subscription_id: fresh_subscription_id.clone(),
        }))
        .await
        .unwrap();
    let mut fresh_live = fresh.live();
    let fresh_provider =
        tokio::time::timeout(Duration::from_secs(1), async {
            loop {
                if let Some(provider) = fresh_live.snapshot().accepted().sources().iter().find_map(
                    |source| match source.initial_response() {
                        InitialResponse::Processed { provider, .. } => Some(*provider),
                        InitialResponse::NotApplicable | InitialResponse::Pending => None,
                    },
                ) {
                    break provider;
                }
                fresh_live.changed().await.unwrap();
            }
        })
        .await
        .expect("fresh provider did not retain processed EOSE");
    assert_eq!(fresh_subscription_id, format!("fava-{fresh_provider}"));
}

#[tokio::test]
async fn processed_eose_and_later_disconnect_remain_independent_source_facts() {
    let events = Events::new(MemoryEventStore::new()).unwrap();
    let accounts = Accounts::new();
    let (transport, mut fixture) = ChannelTransport::new();
    let relays = Relays::new(transport, Arc::new(AcceptAll));
    let subscriptions = Subscriptions::with_accounts_and_relays(events, accounts, relays);
    let relay: RelayUrl = "wss://relay.example".parse().unwrap();
    let handle = subscriptions
        .subscribe(Query::only_from(
            [Filter::new().kind(Kind::TextNote)],
            [relay],
        ))
        .unwrap();
    let mut live = handle.live();
    let mut connection = tokio::time::timeout(Duration::from_secs(1), fixture.connects.recv())
        .await
        .expect("subscription did not connect")
        .unwrap()
        .succeed();
    let write = tokio::time::timeout(Duration::from_secs(1), connection.writes.recv())
        .await
        .expect("subscription did not write REQ")
        .unwrap();
    let subscription_id = match &write.frame {
        OutboundFrame::Req {
            subscription_id, ..
        } => subscription_id.clone(),
        other => panic!("expected REQ, got {other:?}"),
    };
    write.complete();
    connection
        .incoming
        .send(Ok(InboundFrame::Eose { subscription_id }))
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            live.changed().await.unwrap();
            if live.snapshot().accepted().sources().iter().any(|source| {
                matches!(source.kind(), SourceKind::Relay { .. })
                    && matches!(source.initial_response(), InitialResponse::Processed { .. })
            }) {
                break;
            }
        }
    })
    .await
    .unwrap();
    connection
        .incoming
        .send(Err(fava_relays::TransportError::new("disconnected")))
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            live.changed().await.unwrap();
            if live.snapshot().accepted().sources().iter().any(|source| {
                matches!(source.initial_response(), InitialResponse::Processed { .. })
                    && source.interruption().is_some()
            }) {
                break;
            }
        }
    })
    .await
    .unwrap();
}

#[tokio::test(start_paused = true)]
async fn late_narrow_consumer_reports_the_retained_broad_provider_response() {
    let events = Events::new(MemoryEventStore::new()).unwrap();
    let (transport, mut fixture) = ChannelTransport::new();
    let relays = Relays::new(transport, Arc::new(AcceptIntoEvents(events.clone())));
    let subscriptions = Subscriptions::with_accounts_and_relays(events, Accounts::new(), relays);
    let relay: RelayUrl = "wss://provider.example".parse().unwrap();
    let alice = Keys::generate();
    let carol = Keys::generate();
    let alice_event = signed(
        &alice,
        EventBuilder::new(Kind::Metadata, "{\"name\":\"alice\"}"),
    );
    let carol_event = signed(
        &carol,
        EventBuilder::new(Kind::Metadata, "{\"name\":\"carol\"}"),
    );
    let broad_filter = Filter::new()
        .kind(Kind::Metadata)
        .authors([alice.public_key(), carol.public_key()]);
    let broad = subscriptions
        .subscribe(Query::only_from([broad_filter.clone()], [relay.clone()]))
        .unwrap();
    let mut connection = fixture.connects.recv().await.unwrap().succeed();
    tokio::time::advance(Duration::from_millis(20)).await;
    let write = connection.writes.recv().await.unwrap();
    let subscription_id = match &write.frame {
        OutboundFrame::Req {
            subscription_id,
            filters,
        } => {
            assert_eq!(filters, std::slice::from_ref(&broad_filter));
            subscription_id.clone()
        }
        other => panic!("expected provider REQ, got {other:?}"),
    };
    write.complete();
    for event in [alice_event.clone(), carol_event.clone()] {
        connection
            .incoming
            .send(Ok(InboundFrame::Event {
                subscription_id: subscription_id.clone(),
                event,
            }))
            .await
            .unwrap();
    }
    connection
        .incoming
        .send(Ok(InboundFrame::Eose { subscription_id }))
        .await
        .unwrap();
    let mut broad_live = broad.live();
    let (provider, provider_filters) = loop {
        if let Some(fact) = broad_live
            .snapshot()
            .accepted()
            .sources()
            .iter()
            .find_map(|source| match source.initial_response() {
                InitialResponse::Processed {
                    provider, filters, ..
                } => Some((*provider, Arc::clone(filters))),
                InitialResponse::NotApplicable | InitialResponse::Pending => None,
            })
        {
            break fact;
        }
        broad_live.changed().await.unwrap();
    };
    assert_eq!(&*provider_filters, std::slice::from_ref(&broad_filter));
    assert_eq!(
        ids(&broad.snapshot()),
        BTreeSet::from([alice_event.id, carol_event.id])
    );

    let narrow_filter = Filter::new()
        .kind(Kind::Metadata)
        .author(alice.public_key());
    let narrow = subscriptions
        .subscribe(Query::only_from([narrow_filter.clone()], [relay.clone()]))
        .unwrap();
    let mut narrow_live = narrow.live();
    loop {
        if narrow_live
            .snapshot()
            .accepted()
            .sources()
            .iter()
            .any(|source| {
                matches!(
                    source.initial_response(),
                    InitialResponse::Processed {
                        provider: observed,
                        filters,
                        ..
                    } if *observed == provider
                        && filters.as_ref() == std::slice::from_ref(&broad_filter)
                )
            })
        {
            break;
        }
        narrow_live.changed().await.unwrap();
    }
    assert_eq!(
        narrow.snapshot().sources()[0].request().filters(),
        &[narrow_filter]
    );
    let narrow_state = narrow.snapshot();
    assert_eq!(ids(&narrow_state), BTreeSet::from([alice_event.id]));
    let record = narrow_state.accepted().values()[0]
        .associations()
        .iter()
        .find_map(ValueAssociation::accepted_record)
        .expect("narrow accepted record keeps occurrence qualification");
    assert_eq!(record.occurrences(), &BTreeSet::from([relay]));
    assert!(
        connection.writes.try_recv().is_err(),
        "covering provider emitted a fresh logical REQ"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn shutdown_future_waits_for_an_aborted_query_task_to_finish_dropping() {
    let input = fava_live::Value::new("ready".to_owned());
    let (entered_sender, entered_receiver) = mpsc::sync_channel(1);
    let entered = Arc::new(Mutex::new(Some(entered_sender)));
    let release = Arc::new((Mutex::new(false), Condvar::new()));
    let observed_entered = Arc::clone(&entered);
    let observed_release = Arc::clone(&release);
    let query = Query::live(input.live()).filter_map(move |value| {
        if value == "block" {
            if let Some(entered) = observed_entered.lock().unwrap().take() {
                entered.send(()).unwrap();
            }
            let (released, signal) = &*observed_release;
            let mut released = released.lock().unwrap();
            while !*released {
                released = signal.wait(released).unwrap();
            }
        }
        Some(value.clone())
    });
    let events = Events::new(MemoryEventStore::new()).unwrap();
    let subscriptions = Subscriptions::new(events);
    let subscription = subscriptions.subscribe(query).unwrap();

    input.set("block".to_owned()).unwrap();
    tokio::task::spawn_blocking(move || entered_receiver.recv_timeout(Duration::from_secs(1)))
        .await
        .unwrap()
        .expect("owned query task entered controlled work");
    let shutdown = tokio::task::spawn_blocking(move || subscriptions.shutdown())
        .await
        .unwrap();
    let mut shutdown = std::pin::pin!(shutdown);
    assert!(subscription.live().is_closed());
    let mut context = Context::from_waker(Waker::noop());
    assert_eq!(shutdown.as_mut().poll(&mut context), Poll::Pending);

    let (released, signal) = &*release;
    *released.lock().unwrap() = true;
    signal.notify_all();
    tokio::time::timeout(Duration::from_secs(1), shutdown.as_mut())
        .await
        .expect("shutdown waited for the controlled task future destructor");
}
