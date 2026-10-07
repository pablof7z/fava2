use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use fava_event_model::VerifiedEvent;
use fava_event_store::{EventStore, EventStoreError};
use fava_event_store_sqlite::SqliteEventStore;
use fava_events::{Change, Events, Source};
use nostr::prelude::{
    Event, EventBuilder, EventId, Filter, FinalizeEvent, Keys, Kind, PublicKey, RelayUrl,
    Timestamp,
};
use serde_json::json;
use tokio::sync::oneshot;

use crate::channel_transport::{ChannelConnection, ChannelTransport, Control};
use crate::{
    AuthenticationChallenge, AuthenticationDecision, AuthenticationDecisionFuture,
    AuthenticationPolicy, AuthenticationSigner, BoxFuture, Count, InboundFrame,
    OutboundFrame, Relay, RelayConnection, ReqPhase, ReqState, Sent,
};

const BOUND: Duration = Duration::from_secs(2);
static NEXT_PATH: AtomicU64 = AtomicU64::new(0);

fn event_store() -> (SqliteEventStore, PathBuf) {
    let path = std::env::temp_dir().join(format!(
        "fava-relay-{}-{}.db",
        std::process::id(),
        NEXT_PATH.fetch_add(1, Ordering::Relaxed)
    ));
    cleanup(&path);
    let store = SqliteEventStore::create(&path, Default::default()).unwrap();
    (store, path)
}

fn cleanup(path: &Path) {
    let _ = fs::remove_file(path);
    for suffix in ["-wal", "-shm"] {
        let mut value = OsString::from(path.as_os_str());
        value.push(suffix);
        let _ = fs::remove_file(PathBuf::from(value));
    }
}

fn stored(events: &Events, id: EventId) -> Option<fava_events::EventRecord> {
    events
        .watch(vec![Filter::new().id(id)])
        .unwrap()
        .1
        .into_iter()
        .find(|record| record.event().id == id)
}

fn url() -> RelayUrl {
    RelayUrl::parse("wss://relay.example").unwrap()
}

fn note(keys: &Keys, content: &str) -> Event {
    EventBuilder::new(Kind::TextNote, content)
        .finalize(keys)
        .unwrap()
}

struct Harness {
    control: Control,
    relay: Relay,
    events: Events,
    event_path: PathBuf,
}

impl Drop for Harness {
    fn drop(&mut self) {
        cleanup(&self.event_path);
    }
}

fn harness() -> Harness {
    let (transport, control) = ChannelTransport::new();
    let (store, event_path) = event_store();
    let events = Events::new(store);
    let relay = Relay::new(url(), transport, events.clone());
    Harness {
        control,
        relay,
        events,
        event_path,
    }
}

#[derive(Clone)]
struct RecordingStore {
    store: SqliteEventStore,
    state: Arc<Mutex<RecordingState>>,
    released: Arc<Condvar>,
    gated: Vec<usize>,
}

struct RecordingState {
    calls: Vec<Vec<EventId>>,
    released: Vec<usize>,
}

impl RecordingStore {
    fn new(store: SqliteEventStore, gated: Vec<usize>) -> Self {
        Self {
            store,
            state: Arc::new(Mutex::new(RecordingState {
                calls: Vec::new(),
                released: Vec::new(),
            })),
            released: Arc::new(Condvar::new()),
            gated,
        }
    }

    fn calls(&self) -> Vec<Vec<EventId>> {
        self.state
            .lock()
            .expect("recording acceptor poisoned")
            .calls
            .clone()
    }

    fn release(&self, call: usize) {
        let mut state = self.state.lock().expect("recording acceptor poisoned");
        state.released.push(call);
        self.released.notify_all();
    }
}

impl EventStore for RecordingStore {
    fn has_event_id(&self, id: &EventId) -> Result<bool, EventStoreError> {
        self.store.has_event_id(id)
    }

    fn save(&self, events: &[VerifiedEvent], source: &Source) -> Result<(), EventStoreError> {
        let mut state = self.state.lock().expect("recording acceptor poisoned");
        let call = state.calls.len();
        state
            .calls
            .push(events.iter().map(|event| event.event().id).collect());
        while self.gated.contains(&call) && !state.released.contains(&call) {
            state = self
                .released
                .wait(state)
                .expect("recording acceptor gate poisoned");
        }
        drop(state);
        self.store.save(events, source)
    }

    fn query(
        &self,
        filters: &[Filter],
        sources: Option<&BTreeSet<fava_events::Source>>,
    ) -> Result<Vec<fava_events::EventRecord>, EventStoreError> {
        self.store.query(filters, sources)
    }

    fn count(
        &self,
        filters: &[Filter],
        sources: Option<&BTreeSet<fava_events::Source>>,
    ) -> Result<u64, EventStoreError> {
        self.store.count(filters, sources)
    }
}

fn recording_harness(gated: Vec<usize>) -> (Harness, RecordingStore) {
    let (transport, control) = ChannelTransport::new();
    let (store, event_path) = event_store();
    let recorder = RecordingStore::new(store, gated);
    let events = Events::new(recorder.clone());
    let relay = Relay::new(url(), transport, events.clone());
    (
        Harness {
            control,
            relay,
            events,
            event_path,
        },
        recorder,
    )
}

fn accepting_events() -> Events {
    Events::new(
        SqliteEventStore::<fava_event_model::SystemClock>::create(":memory:", Default::default())
            .unwrap(),
    )
}

struct Policy(Option<PublicKey>);

impl AuthenticationPolicy for Policy {
    fn decide(&self, challenge: AuthenticationChallenge) -> AuthenticationDecisionFuture {
        let decision = match (self.0, challenge.required_account) {
            (_, Some(required)) => AuthenticationDecision::Authenticate { account: required },
            (Some(account), None) => AuthenticationDecision::Authenticate { account },
            (None, None) => AuthenticationDecision::Decline,
        };
        Box::pin(async move { decision })
    }
}

/// Holds one authentication decision until its test releases it.
struct PendingPolicy(Mutex<Option<oneshot::Receiver<AuthenticationDecision>>>);

impl AuthenticationPolicy for PendingPolicy {
    fn decide(&self, _: AuthenticationChallenge) -> AuthenticationDecisionFuture {
        let decision = self
            .0
            .lock()
            .expect("pending policy poisoned")
            .take()
            .expect("pending policy asked more than once");
        Box::pin(async move { decision.await.expect("pending policy result dropped") })
    }
}

/// Signs AUTH for any key it holds; fails for others.
struct Signer(Vec<Keys>);

impl AuthenticationSigner for Signer {
    fn sign(
        &self,
        account: PublicKey,
        builder: EventBuilder,
    ) -> BoxFuture<Result<Event, String>> {
        let keys = self
            .0
            .iter()
            .find(|keys| keys.public_key() == account)
            .cloned();
        Box::pin(async move {
            let keys = keys.ok_or("no key for this account")?;
            builder.finalize(&keys).map_err(|error| error.to_string())
        })
    }
}

/// Holds one signing result until its test releases it.
struct PendingSigner(Mutex<Option<oneshot::Receiver<Result<Event, String>>>>);

impl AuthenticationSigner for PendingSigner {
    fn sign(&self, _: PublicKey, _: EventBuilder) -> BoxFuture<Result<Event, String>> {
        let result = self
            .0
            .lock()
            .expect("pending signer poisoned")
            .take()
            .expect("pending signer asked more than once");
        Box::pin(async move { result.await.expect("pending signer result dropped") })
    }
}

fn authenticating(policy: Option<PublicKey>, keys: Vec<Keys>) -> (Control, Relay) {
    let (transport, control) = ChannelTransport::new();
    let relay = Relay::with_authentication(
        url(),
        transport,
        accepting_events(),
        Arc::new(Policy(policy)),
        Arc::new(Signer(keys)),
    );
    (control, relay)
}

struct DemandingRelay {
    relay: Relay,
    _connection: RelayConnection,
}

impl Deref for DemandingRelay {
    type Target = Relay;

    fn deref(&self) -> &Self::Target {
        &self.relay
    }
}

fn demanding(relay: Relay) -> DemandingRelay {
    let connection = relay.connect();
    DemandingRelay {
        relay,
        _connection: connection,
    }
}

async fn connect(control: &mut Control) -> ChannelConnection {
    tokio::time::timeout(BOUND, control.connects.recv())
        .await
        .expect("no connect")
        .expect("transport closed")
        .succeed()
}

/// The next frame fava writes, with its write completed.
async fn written(connection: &mut ChannelConnection) -> OutboundFrame {
    let write = tokio::time::timeout(BOUND, connection.writes.recv())
        .await
        .expect("nothing written")
        .expect("connection closed");
    let frame = write.frame.clone();
    write.complete();
    frame
}

async fn nothing_written(connection: &mut ChannelConnection) {
    assert!(
        tokio::time::timeout(Duration::from_millis(100), connection.writes.recv())
            .await
            .is_err(),
        "an unexpected frame was written"
    );
}

async fn nothing_yielded(req: &crate::Req) {
    let mut live = req.state();
    assert!(
        tokio::time::timeout(Duration::from_millis(100), live.changed())
            .await
            .is_err(),
        "the REQ's state changed"
    );
}

async fn send(connection: &ChannelConnection, frame: InboundFrame) {
    connection.incoming.send(Ok(frame)).await.unwrap();
}

fn req_of(frame: OutboundFrame) -> (String, Vec<Filter>) {
    match frame {
        OutboundFrame::Req {
            subscription_id,
            filters,
        } => (subscription_id, filters),
        other => panic!("expected REQ, got {other:?}"),
    }
}

fn pending() -> ReqState {
    ReqState {
        phase: ReqPhase::Pending,
        eosed: false,
    }
}

fn active() -> ReqState {
    ReqState {
        phase: ReqPhase::Active,
        eosed: false,
    }
}

fn eosed() -> ReqState {
    ReqState {
        phase: ReqPhase::Active,
        eosed: true,
    }
}

fn closed(message: &str) -> ReqState {
    ReqState {
        phase: ReqPhase::Closed(message.into()),
        eosed: false,
    }
}

/// Waits (bounded) for a REQ's state to become `eosed` or `Closed` and reads
/// the relay's answer.
async fn answered_within(req: &crate::Req, bound: Duration) -> ReqState {
    let mut live = req.state();
    tokio::time::timeout(bound, async {
        loop {
            let value = (*live.snapshot()).clone();
            if value.eosed || matches!(value.phase, ReqPhase::Closed(_)) {
                return value;
            }
            if live.changed().await.is_err() {
                return (*live.snapshot()).clone();
            }
        }
    })
    .await
    .expect("REQ's state never answered")
}

async fn answered(req: &crate::Req) -> ReqState {
    answered_within(req, BOUND).await
}

async fn wait_for(mut check: impl FnMut() -> bool) {
    tokio::time::timeout(BOUND, async {
        while !check() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("condition never held");
}

#[tokio::test]
async fn invalid_events_are_counted_and_the_relay_is_kept() {
    let mut h = harness();
    let relay = demanding(h.relay.clone());
    let mut connection = connect(&mut h.control).await;
    let _req = relay.req([Filter::new().kind(Kind::TextNote)]);
    let invalid_events = relay.invalid_events();
    assert_eq!(*invalid_events.snapshot(), 0);
    let (sub, _) = req_of(written(&mut connection).await);
    let keys = Keys::generate();
    let good = note(&keys, "good");
    let bad_signature = Event::new(
        good.id,
        good.pubkey,
        good.created_at,
        good.kind,
        good.tags.clone(),
        good.content.clone(),
        nostr::prelude::Signature::from_byte_array([0; 64]),
    );
    let bad_id = Event::new(
        EventId::from_byte_array([1; 32]),
        good.pubkey,
        good.created_at,
        good.kind,
        good.tags.clone(),
        good.content.clone(),
        good.sig,
    );
    for event in [bad_signature, bad_id, good.clone()] {
        send(
            &connection,
            InboundFrame::Event {
                subscription_id: sub.clone(),
                event,
            },
        )
        .await;
    }
    wait_for(|| *invalid_events.snapshot() == 2).await;
    wait_for(|| stored(&h.events, good.id).is_some()).await;
    assert!(*relay.connected().snapshot());
}

#[tokio::test]
async fn events_are_in_the_cache_when_eose_is_yielded() {
    let mut h = harness();
    let relay = demanding(h.relay.clone());
    let mut connection = connect(&mut h.control).await;
    let req = relay.req([Filter::new().kind(Kind::TextNote)]);
    let (sub, _) = req_of(written(&mut connection).await);
    let alice = Keys::generate();
    let (a, b) = (note(&alice, "a"), note(&alice, "b"));
    for event in [&a, &b] {
        send(
            &connection,
            InboundFrame::Event {
                subscription_id: sub.clone(),
                event: event.clone(),
            },
        )
        .await;
    }
    send(
        &connection,
        InboundFrame::Eose {
            subscription_id: sub,
        },
    )
    .await;

    assert_eq!(answered(&req).await, eosed());
    for event in [&a, &b] {
        let stored = stored(&h.events, event.id).unwrap();
        assert!(
            stored
                .sources()
                .contains(&fava_events::Source::Relay(url()))
        );
    }
}

#[tokio::test]
async fn queued_events_are_accepted_in_one_following_batch() {
    let (mut h, acceptor) = recording_harness(vec![0]);
    let relay = demanding(h.relay.clone());
    let mut connection = connect(&mut h.control).await;
    let req = relay.req([Filter::new().kind(Kind::TextNote)]);
    let (sub, _) = req_of(written(&mut connection).await);
    let keys = Keys::generate();
    let events: Vec<_> = (1..=10)
        .map(|number| note(&keys, &number.to_string()))
        .collect();

    send(
        &connection,
        InboundFrame::Event {
            subscription_id: sub.clone(),
            event: events[0].clone(),
        },
    )
    .await;
    wait_for(|| acceptor.calls().len() == 1).await;
    for event in &events[1..] {
        send(
            &connection,
            InboundFrame::Event {
                subscription_id: sub.clone(),
                event: event.clone(),
            },
        )
        .await;
    }
    send(
        &connection,
        InboundFrame::Eose {
            subscription_id: sub,
        },
    )
    .await;
    acceptor.release(0);

    assert_eq!(answered(&req).await, eosed());
    assert_eq!(
        acceptor.calls(),
        vec![
            vec![events[0].id],
            events[1..].iter().map(|event| event.id).collect()
        ]
    );
    for event in events {
        assert!(stored(&h.events, event.id).is_some());
    }
}

#[tokio::test]
async fn an_accept_batch_never_straddles_eose() {
    let (mut h, acceptor) = recording_harness(Vec::new());
    let relay = demanding(h.relay.clone());
    let mut connection = connect(&mut h.control).await;
    let req = relay.req([Filter::new().kind(Kind::TextNote)]);
    let (sub, _) = req_of(written(&mut connection).await);
    let keys = Keys::generate();
    let events: Vec<_> = (1..=10)
        .map(|number| note(&keys, &number.to_string()))
        .collect();

    for event in &events[..5] {
        send(
            &connection,
            InboundFrame::Event {
                subscription_id: sub.clone(),
                event: event.clone(),
            },
        )
        .await;
    }
    send(
        &connection,
        InboundFrame::Eose {
            subscription_id: sub.clone(),
        },
    )
    .await;
    for event in &events[5..] {
        send(
            &connection,
            InboundFrame::Event {
                subscription_id: sub.clone(),
                event: event.clone(),
            },
        )
        .await;
    }

    assert_eq!(answered(&req).await, eosed());
    wait_for(|| acceptor.calls().iter().map(Vec::len).sum::<usize>() == 10).await;
    let first: Vec<_> = events[..5].iter().map(|event| event.id).collect();
    let second: Vec<_> = events[5..].iter().map(|event| event.id).collect();
    for call in acceptor.calls() {
        assert!(
            call.iter().all(|id| first.contains(id)) || call.iter().all(|id| second.contains(id)),
            "an acceptance call straddled EOSE: {call:?}"
        );
    }
    for event in &events[..5] {
        assert!(stored(&h.events, event.id).is_some());
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_batch_head_is_delivered_before_the_next_batch_finishes() {
    let (mut h, acceptor) = recording_harness(vec![0, 1]);
    let relay = demanding(h.relay.clone());
    let mut connection = connect(&mut h.control).await;
    let req = relay.req([Filter::new().kind(Kind::TextNote)]);
    let (sub, _) = req_of(written(&mut connection).await);
    let keys = Keys::generate();
    let events: Vec<_> = (0..1_000)
        .map(|number| note(&keys, &number.to_string()))
        .collect();
    let (watch, _) = h
        .events
        .watch(vec![Filter::new().id(events[0].id)])
        .unwrap();

    send(
        &connection,
        InboundFrame::Event {
            subscription_id: sub.clone(),
            event: events[0].clone(),
        },
    )
    .await;
    wait_for(|| acceptor.calls().len() == 1).await;
    for event in &events[1..] {
        send(
            &connection,
            InboundFrame::Event {
                subscription_id: sub.clone(),
                event: event.clone(),
            },
        )
        .await;
    }
    send(
        &connection,
        InboundFrame::Eose {
            subscription_id: sub,
        },
    )
    .await;

    acceptor.release(0);
    wait_for(|| acceptor.calls().len() >= 2).await;
    let drained = watch.drain();
    assert_eq!(
        drained.current.keys().copied().collect::<Vec<_>>(),
        [events[0].id]
    );
    assert!(
        acceptor
            .calls()
            .iter()
            .all(|call| call.len() <= crate::relay::MAX_BATCH)
    );
    assert!(acceptor.calls()[1].contains(&events[30].id));
    assert_eq!(
        drained
            .changes
            .into_iter()
            .map(|change| match change {
                Change::Added(record) => record.event().id,
                Change::Removed(id) => id,
            })
            .collect::<Vec<_>>(),
        [events[0].id]
    );

    acceptor.release(1);
    assert_eq!(
        answered_within(&req, Duration::from_secs(10)).await,
        eosed()
    );
    assert_eq!(acceptor.calls().iter().map(Vec::len).sum::<usize>(), 1_000);
    assert!(
        acceptor
            .calls()
            .iter()
            .all(|call| call.len() <= crate::relay::MAX_BATCH)
    );
}

#[tokio::test]
async fn every_event_the_relay_sends_reaches_the_cache_and_the_req_yields_nothing() {
    let mut h = harness();
    let relay = demanding(h.relay.clone());
    let mut connection = connect(&mut h.control).await;
    let req = relay.req([Filter::new().kind(Kind::Metadata)]);
    let (sub, _) = req_of(written(&mut connection).await);
    let stray = note(&Keys::generate(), "not a profile");
    send(
        &connection,
        InboundFrame::Event {
            subscription_id: sub.clone(),
            event: stray.clone(),
        },
    )
    .await;
    send(
        &connection,
        InboundFrame::Eose {
            subscription_id: sub,
        },
    )
    .await;
    assert_eq!(answered(&req).await, eosed());
    assert!(stored(&h.events, stray.id).is_some());
}

#[tokio::test]
async fn a_restricted_close_ends_the_req_with_the_message() {
    let mut h = harness();
    let relay = demanding(h.relay.clone());
    let mut connection = connect(&mut h.control).await;
    let req = relay.req([Filter::new().kind(Kind::TextNote)]);
    let (sub, _) = req_of(written(&mut connection).await);
    send(
        &connection,
        InboundFrame::Closed {
            subscription_id: sub,
            message: "restricted: members only".into(),
        },
    )
    .await;
    assert_eq!(answered(&req).await, closed("restricted: members only"));
    assert!(req.state().is_closed());
}

#[tokio::test]
async fn auth_required_is_answered_inside_and_the_req_is_sent_again() {
    let reader = Keys::generate();
    let (mut control, context) = authenticating(Some(reader.public_key()), vec![reader.clone()]);
    let relay = demanding(context.clone());
    let mut connection = connect(&mut control).await;
    let req = relay.req([Filter::new().kind(Kind::TextNote)]);
    let (sub, filters) = req_of(written(&mut connection).await);
    send(
        &connection,
        InboundFrame::Auth {
            challenge: "c1".into(),
        },
    )
    .await;
    send(
        &connection,
        InboundFrame::Closed {
            subscription_id: sub.clone(),
            message: "auth-required: members only".into(),
        },
    )
    .await;
    let OutboundFrame::Auth { event: auth } = written(&mut connection).await else {
        panic!("expected AUTH");
    };
    assert_eq!(auth.pubkey, reader.public_key());
    send(
        &connection,
        InboundFrame::Ok {
            event_id: auth.id,
            accepted: true,
            message: None,
        },
    )
    .await;
    assert_eq!(
        req_of(written(&mut connection).await),
        (sub.clone(), filters)
    );
    send(
        &connection,
        InboundFrame::Eose {
            subscription_id: sub,
        },
    )
    .await;
    assert_eq!(answered(&req).await, eosed());
}

#[tokio::test]
async fn a_challenge_is_answered_when_the_policy_agrees_and_open_reqs_are_asked_again() {
    let reader = Keys::generate();
    let (mut control, context) = authenticating(Some(reader.public_key()), vec![reader.clone()]);
    let relay = demanding(context.clone());
    let mut connection = connect(&mut control).await;
    let req = relay.req([Filter::new().kind(Kind::TextNote)]);
    let (sub, filters) = req_of(written(&mut connection).await);
    // The relay answers without refusing, but may have left events out.
    send(
        &connection,
        InboundFrame::Eose {
            subscription_id: sub.clone(),
        },
    )
    .await;
    assert_eq!(answered(&req).await, eosed());
    send(
        &connection,
        InboundFrame::Auth {
            challenge: "c5".into(),
        },
    )
    .await;
    let OutboundFrame::Auth { event: auth } = written(&mut connection).await else {
        panic!("expected AUTH for the challenge");
    };
    assert_eq!(auth.pubkey, reader.public_key());
    send(
        &connection,
        InboundFrame::Ok {
            event_id: auth.id,
            accepted: true,
            message: None,
        },
    )
    .await;
    assert_eq!(
        req_of(written(&mut connection).await),
        (sub.clone(), filters),
        "the open REQ is asked again as the authenticated account"
    );
    drop(req);
}

#[tokio::test]
async fn a_reconnect_sends_the_req_again_and_yields_a_new_eose() {
    let mut h = harness();
    let relay = demanding(h.relay.clone());
    let mut connection = connect(&mut h.control).await;
    let req = relay.req([Filter::new().kind(Kind::TextNote)]);
    let (sub, filters) = req_of(written(&mut connection).await);
    let event = note(&Keys::generate(), "hello");
    send(
        &connection,
        InboundFrame::Event {
            subscription_id: sub.clone(),
            event: event.clone(),
        },
    )
    .await;
    send(
        &connection,
        InboundFrame::Eose {
            subscription_id: sub,
        },
    )
    .await;
    assert_eq!(answered(&req).await, eosed());
    assert!(stored(&h.events, event.id).is_some());

    drop(connection);
    let mut connection = connect(&mut h.control).await;
    let (sub, again) = req_of(written(&mut connection).await);
    assert_eq!(again, filters);
    send(
        &connection,
        InboundFrame::Event {
            subscription_id: sub.clone(),
            event: event.clone(),
        },
    )
    .await;
    send(
        &connection,
        InboundFrame::Eose {
            subscription_id: sub,
        },
    )
    .await;
    assert_eq!(answered(&req).await, eosed());
    assert!(stored(&h.events, event.id).is_some());
}

#[tokio::test]
async fn joining_an_answered_subscription_yields_eose_at_once() {
    let mut h = harness();
    let relay = demanding(h.relay.clone());
    let mut connection = connect(&mut h.control).await;
    let filter = Filter::new().kind(Kind::TextNote);
    let first = relay.req([filter.clone()]);
    let (sub, _) = req_of(written(&mut connection).await);
    let event = note(&Keys::generate(), "early");
    send(
        &connection,
        InboundFrame::Event {
            subscription_id: sub.clone(),
            event: event.clone(),
        },
    )
    .await;
    send(
        &connection,
        InboundFrame::Eose {
            subscription_id: sub.clone(),
        },
    )
    .await;
    assert_eq!(answered(&first).await, eosed());
    assert!(stored(&h.events, event.id).is_some());

    let late = relay.req([filter]);
    nothing_written(&mut connection).await;
    assert_eq!(answered(&late).await, eosed());
}

#[tokio::test]
async fn a_growing_req_asks_only_for_what_it_adds() {
    let mut h = harness();
    let relay = demanding(h.relay.clone());
    let mut connection = connect(&mut h.control).await;
    let keys = Keys::generate();
    let (a, b, c) = (note(&keys, "a"), note(&keys, "b"), note(&keys, "c"));
    let first = relay.req([Filter::new().ids([a.id, b.id])]);
    let (sub, _) = req_of(written(&mut connection).await);
    for event in [&a, &b] {
        send(
            &connection,
            InboundFrame::Event {
                subscription_id: sub.clone(),
                event: event.clone(),
            },
        )
        .await;
    }
    send(
        &connection,
        InboundFrame::Eose {
            subscription_id: sub,
        },
    )
    .await;
    assert_eq!(answered(&first).await, eosed());
    assert!(stored(&h.events, a.id).is_some());
    assert!(stored(&h.events, b.id).is_some());

    let grown = relay.req([Filter::new().ids([a.id, b.id, c.id])]);
    drop(first);
    let (added, filters) = req_of(written(&mut connection).await);
    assert_eq!(filters, [Filter::new().id(c.id)]);
    send(
        &connection,
        InboundFrame::Event {
            subscription_id: added.clone(),
            event: c.clone(),
        },
    )
    .await;
    send(
        &connection,
        InboundFrame::Eose {
            subscription_id: added,
        },
    )
    .await;
    assert_eq!(answered(&grown).await, eosed());
    assert!(stored(&h.events, c.id).is_some());
}

#[tokio::test]
async fn fifty_additions_ask_only_for_each_added_author() {
    let mut h = harness();
    let relay = demanding(h.relay.clone());
    let mut connection = connect(&mut h.control).await;
    let authors: Vec<Keys> = (0..51).map(|_| Keys::generate()).collect();
    let mut reqs = Vec::new();
    let mut notes = Vec::new();

    for (index, author) in authors.iter().enumerate() {
        let requested = if index == 0 {
            Filter::new()
                .kind(Kind::TextNote)
                .author(author.public_key())
        } else {
            Filter::new()
                .kind(Kind::TextNote)
                .authors([authors[index - 1].public_key(), author.public_key()])
        };
        reqs.push(relay.req([requested]));

        let (subscription_id, filters) = req_of(written(&mut connection).await);
        assert_eq!(
            filters,
            [Filter::new()
                .kind(Kind::TextNote)
                .author(author.public_key())],
            "addition {index} asked for more than its new author"
        );
        assert!(filters[0].since.is_none(), "fava invented a since value");

        let event = note(author, &format!("note {index}"));
        send(
            &connection,
            InboundFrame::Event {
                subscription_id: subscription_id.clone(),
                event: event.clone(),
            },
        )
        .await;
        send(&connection, InboundFrame::Eose { subscription_id }).await;

        assert_eq!(answered(reqs.last().unwrap()).await, eosed());
        notes.push(event);
    }

    nothing_written(&mut connection).await;
    for event in &notes {
        assert!(
            stored(&h.events, event.id).is_some(),
            "event {} was not accepted into the cache",
            event.id
        );
    }
    nothing_yielded(reqs.last().unwrap()).await;
}

#[tokio::test]
async fn a_notice_or_unknown_message_leaves_the_connection_and_reqs_open() {
    let mut h = harness();
    let relay = demanding(h.relay.clone());
    let mut connection = connect(&mut h.control).await;
    let mut notices = relay.notices();
    let _req = relay.req([Filter::new().kind(Kind::TextNote)]);
    let (sub, _) = req_of(written(&mut connection).await);
    send(
        &connection,
        InboundFrame::Notice {
            message: "rate limited".into(),
        },
    )
    .await;
    assert_eq!(
        tokio::time::timeout(BOUND, notices.next()).await.unwrap(),
        Some("rate limited".into())
    );
    assert_eq!(crate::decode(r#"["NEG-MSG","n1","ab"]"#).unwrap(), None);
    let event = note(&Keys::generate(), "still here");
    send(
        &connection,
        InboundFrame::Event {
            subscription_id: sub,
            event: event.clone(),
        },
    )
    .await;
    wait_for(|| stored(&h.events, event.id).is_some()).await;
    assert!(*relay.connected().snapshot());
}

#[tokio::test]
async fn explicit_connection_or_req_is_the_demand() {
    let mut h = harness();
    let relay = demanding(h.relay.clone());
    let mut connection = connect(&mut h.control).await;
    let connected = relay.connected();
    wait_for(|| *connected.snapshot()).await;

    let req = relay.req([Filter::new().kind(Kind::TextNote)]);
    let (sub, _) = req_of(written(&mut connection).await);
    drop(relay);
    let event = note(&Keys::generate(), "kept");
    send(
        &connection,
        InboundFrame::Event {
            subscription_id: sub,
            event: event.clone(),
        },
    )
    .await;
    wait_for(|| stored(&h.events, event.id).is_some()).await;
    assert!(
        connection.closed.try_recv().is_err(),
        "closed while a REQ was held"
    );

    drop(req);
    tokio::time::timeout(BOUND, &mut connection.closed)
        .await
        .expect("connection not closed after the last user left")
        .ok();
}

#[tokio::test]
async fn an_event_is_offered_once_however_many_reqs_hold_its_subscription() {
    let (mut h, recorder) = recording_harness(Vec::new());
    let relay = demanding(h.relay.clone());
    let mut connection = connect(&mut h.control).await;
    let filter = Filter::new().kind(Kind::TextNote);
    let reqs: Vec<_> = (0..1_000).map(|_| relay.req([filter.clone()])).collect();
    let (sub, _) = req_of(written(&mut connection).await);
    nothing_written(&mut connection).await;

    send(
        &connection,
        InboundFrame::Event {
            subscription_id: sub,
            event: note(&Keys::generate(), "once"),
        },
    )
    .await;
    wait_for(|| recorder.calls().iter().map(Vec::len).sum::<usize>() == 1).await;
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert_eq!(recorder.calls().iter().map(Vec::len).sum::<usize>(), 1);
    assert_eq!(reqs.len(), 1_000);
}

#[tokio::test]
async fn an_eose_from_a_dropped_connection_is_not_yielded() {
    let (mut h, recorder) = recording_harness(vec![0]);
    let relay = demanding(h.relay.clone());
    let mut connection = connect(&mut h.control).await;
    let req = relay.req([Filter::new().kind(Kind::TextNote)]);
    let (sub, filters) = req_of(written(&mut connection).await);
    let event = note(&Keys::generate(), "before the drop");
    send(
        &connection,
        InboundFrame::Event {
            subscription_id: sub.clone(),
            event: event.clone(),
        },
    )
    .await;
    send(
        &connection,
        InboundFrame::Eose {
            subscription_id: sub.clone(),
        },
    )
    .await;
    wait_for(|| {
        recorder
            .calls()
            .iter()
            .flatten()
            .copied()
            .collect::<Vec<_>>()
            == [event.id]
    })
    .await;

    drop(connection);
    let mut connection = connect(&mut h.control).await;
    assert_eq!(
        req_of(written(&mut connection).await),
        (sub.clone(), filters)
    );
    recorder.release(0);
    nothing_yielded(&req).await;
    assert_eq!(
        recorder
            .calls()
            .iter()
            .flatten()
            .copied()
            .collect::<Vec<_>>(),
        [event.id]
    );

    send(
        &connection,
        InboundFrame::Eose {
            subscription_id: sub,
        },
    )
    .await;
    assert_eq!(answered(&req).await, eosed());
}

#[tokio::test]
async fn an_eose_handled_while_reconnecting_is_not_yielded() {
    let (mut h, recorder) = recording_harness(vec![0]);
    let relay = demanding(h.relay.clone());
    let mut connection = connect(&mut h.control).await;
    let req = relay.req([Filter::new().kind(Kind::TextNote)]);
    let (sub, filters) = req_of(written(&mut connection).await);
    let event = note(&Keys::generate(), "during backoff");
    send(
        &connection,
        InboundFrame::Event {
            subscription_id: sub.clone(),
            event: event.clone(),
        },
    )
    .await;
    send(
        &connection,
        InboundFrame::Eose {
            subscription_id: sub.clone(),
        },
    )
    .await;
    wait_for(|| {
        recorder
            .calls()
            .iter()
            .flatten()
            .copied()
            .collect::<Vec<_>>()
            == [event.id]
    })
    .await;

    drop(connection);
    // The drop's own Pending transition is unrelated to what this
    // assertion proves; settle past it before checking nothing else changes.
    wait_for(|| *req.state().snapshot() == pending()).await;
    recorder.release(0);
    nothing_yielded(&req).await;
    assert_eq!(
        recorder
            .calls()
            .iter()
            .flatten()
            .copied()
            .collect::<Vec<_>>(),
        [event.id]
    );

    let mut connection = connect(&mut h.control).await;
    assert_eq!(
        req_of(written(&mut connection).await),
        (sub.clone(), filters)
    );
    nothing_yielded(&req).await;
    send(
        &connection,
        InboundFrame::Eose {
            subscription_id: sub,
        },
    )
    .await;
    assert_eq!(answered(&req).await, eosed());
}

#[tokio::test]
async fn a_sent_subscription_is_not_merged_after_eose() {
    let mut h = harness();
    let relay = demanding(h.relay.clone());
    let mut connection = connect(&mut h.control).await;
    wait_for(|| *relay.connected().snapshot()).await;
    let alice = Keys::generate();
    let bob = Keys::generate();

    let alice_req = relay.req([Filter::new()
        .kind(Kind::Metadata)
        .author(alice.public_key())]);
    let (alice_sub, _) = req_of(written(&mut connection).await);
    send(
        &connection,
        InboundFrame::Eose {
            subscription_id: alice_sub,
        },
    )
    .await;
    assert_eq!(answered(&alice_req).await, eosed());

    let bob_req = relay.req([Filter::new().kind(Kind::Metadata).author(bob.public_key())]);
    let (bob_sub, _) = req_of(written(&mut connection).await);
    send(
        &connection,
        InboundFrame::Eose {
            subscription_id: bob_sub,
        },
    )
    .await;
    assert_eq!(answered(&bob_req).await, eosed());
    nothing_written(&mut connection).await;
}

#[tokio::test]
async fn a_req_asks_only_for_what_open_subscriptions_do_not_cover() {
    let mut h = harness();
    let relay = demanding(h.relay.clone());
    let mut connection = connect(&mut h.control).await;
    let keys = Keys::generate();
    let (a, b, c, d) = (
        note(&keys, "a"),
        note(&keys, "b"),
        note(&keys, "c"),
        note(&keys, "d"),
    );

    let first = relay.req([Filter::new().ids([a.id, b.id])]);
    let (first_sub, _) = req_of(written(&mut connection).await);
    for event in [&a, &b] {
        send(
            &connection,
            InboundFrame::Event {
                subscription_id: first_sub.clone(),
                event: event.clone(),
            },
        )
        .await;
    }
    send(
        &connection,
        InboundFrame::Eose {
            subscription_id: first_sub,
        },
    )
    .await;
    assert_eq!(answered(&first).await, eosed());

    let second = relay.req([Filter::new().id(c.id)]);
    let (second_sub, _) = req_of(written(&mut connection).await);
    send(
        &connection,
        InboundFrame::Event {
            subscription_id: second_sub.clone(),
            event: c.clone(),
        },
    )
    .await;
    send(
        &connection,
        InboundFrame::Eose {
            subscription_id: second_sub,
        },
    )
    .await;
    assert_eq!(answered(&second).await, eosed());

    let uncovered = relay.req([Filter::new().ids([b.id, c.id, d.id])]);
    let (uncovered_sub, filters) = req_of(written(&mut connection).await);
    assert_eq!(filters, [Filter::new().id(d.id)]);
    send(
        &connection,
        InboundFrame::Event {
            subscription_id: uncovered_sub.clone(),
            event: d.clone(),
        },
    )
    .await;
    send(
        &connection,
        InboundFrame::Eose {
            subscription_id: uncovered_sub,
        },
    )
    .await;
    assert_eq!(answered(&uncovered).await, eosed());
    assert!(stored(&h.events, d.id).is_some());
}

#[tokio::test]
async fn a_covered_req_asks_nothing() {
    {
        let mut h = harness();
        let relay = demanding(h.relay.clone());
        let mut connection = connect(&mut h.control).await;
        let alice = Keys::generate();
        let bob = Keys::generate();
        let broad = relay.req([Filter::new()
            .kind(Kind::TextNote)
            .authors([alice.public_key(), bob.public_key()])]);
        let (sub, _) = req_of(written(&mut connection).await);
        for event in [note(&alice, "alice"), note(&bob, "bob")] {
            send(
                &connection,
                InboundFrame::Event {
                    subscription_id: sub.clone(),
                    event,
                },
            )
            .await;
        }
        send(
            &connection,
            InboundFrame::Eose {
                subscription_id: sub,
            },
        )
        .await;
        assert_eq!(answered(&broad).await, eosed());

        let covered = relay.req([Filter::new().kind(Kind::TextNote).author(bob.public_key())]);
        nothing_written(&mut connection).await;
        assert_eq!(answered(&covered).await, eosed());
    }

    {
        let mut h = harness();
        let relay = demanding(h.relay.clone());
        let mut connection = connect(&mut h.control).await;
        let bob = Keys::generate();
        let _broad = relay.req([Filter::new().kind(Kind::TextNote)]);
        let _ = written(&mut connection).await;
        let narrow = relay.req([Filter::new().kind(Kind::TextNote).author(bob.public_key())]);
        nothing_written(&mut connection).await;
        assert_eq!(*narrow.state().snapshot(), active());
    }

    {
        let mut h = harness();
        let relay = demanding(h.relay.clone());
        let mut connection = connect(&mut h.control).await;
        let alice = Keys::generate();
        let _all_time = relay.req([Filter::new()
            .kind(Kind::TextNote)
            .author(alice.public_key())]);
        let _ = written(&mut connection).await;
        let since = Timestamp::from_secs(1);
        let _recent = relay.req([Filter::new()
            .kind(Kind::TextNote)
            .author(alice.public_key())
            .since(since)]);
        let (_, filters) = req_of(written(&mut connection).await);
        assert_eq!(
            filters,
            [Filter::new()
                .kind(Kind::TextNote)
                .author(alice.public_key())
                .since(since)]
        );
    }
}

#[tokio::test]
async fn reqs_made_together_are_sent_as_one() {
    let mut h = harness();
    let relay = demanding(h.relay.clone());
    let mut connection = connect(&mut h.control).await;
    wait_for(|| *relay.connected().snapshot()).await;
    let alice = Keys::generate();
    let bob = Keys::generate();
    let _alice = relay.req([Filter::new()
        .kind(Kind::Metadata)
        .author(alice.public_key())]);
    let _bob = relay.req([Filter::new().kind(Kind::Metadata).author(bob.public_key())]);

    let (_, filters) = req_of(written(&mut connection).await);
    assert_eq!(
        filters,
        [Filter::new()
            .kind(Kind::Metadata)
            .authors([alice.public_key(), bob.public_key()])]
    );
    nothing_written(&mut connection).await;
}

#[tokio::test]
async fn a_req_dropped_before_it_is_sent_writes_nothing() {
    let mut h = harness();
    let relay = demanding(h.relay.clone());
    let mut connection = connect(&mut h.control).await;
    wait_for(|| *relay.connected().snapshot()).await;
    drop(relay.req([Filter::new().kind(Kind::Metadata)]));
    nothing_written(&mut connection).await;
}

#[tokio::test]
async fn a_shared_subscription_closes_when_its_last_req_goes() {
    let mut h = harness();
    let relay = demanding(h.relay.clone());
    let mut connection = connect(&mut h.control).await;
    let (a, b) = (note(&Keys::generate(), "a"), note(&Keys::generate(), "b"));
    let first = relay.req([Filter::new().ids([a.id, b.id])]);
    let (subscription, _) = req_of(written(&mut connection).await);
    let second = relay.req([Filter::new().id(b.id)]);
    nothing_written(&mut connection).await;

    drop(first);
    nothing_written(&mut connection).await;
    drop(second);
    assert_eq!(
        written(&mut connection).await,
        OutboundFrame::Close {
            subscription_id: subscription
        }
    );
}

#[tokio::test]
async fn a_closed_shared_subscription_ends_every_req_holding_it() {
    let mut h = harness();
    let relay = demanding(h.relay.clone());
    let mut connection = connect(&mut h.control).await;
    let keys = Keys::generate();
    let (a, b, c) = (note(&keys, "a"), note(&keys, "b"), note(&keys, "c"));
    let first = relay.req([Filter::new().ids([a.id, b.id])]);
    let (shared, _) = req_of(written(&mut connection).await);
    let second = relay.req([Filter::new().ids([b.id, c.id])]);
    let (added, filters) = req_of(written(&mut connection).await);
    assert_eq!(filters, [Filter::new().id(c.id)]);

    send(
        &connection,
        InboundFrame::Closed {
            subscription_id: shared,
            message: "rate-limited: slow down".into(),
        },
    )
    .await;
    let closed = closed("rate-limited: slow down");
    assert_eq!(answered(&first).await, closed);
    assert!(first.state().is_closed());
    assert_eq!(answered(&second).await, closed);
    assert!(second.state().is_closed());
    assert_eq!(
        written(&mut connection).await,
        OutboundFrame::Close {
            subscription_id: added
        }
    );
}

#[tokio::test]
async fn state_reads_waiting_relay_while_disconnected() {
    let h = harness();
    let relay = demanding(h.relay.clone());
    let req = relay.req([Filter::new().kind(Kind::TextNote)]);
    assert_eq!(*req.state().snapshot(), pending());
}

#[tokio::test]
async fn state_reads_waiting_relay_before_the_pending_deadline() {
    tokio::time::pause();
    let mut h = harness();
    let relay = demanding(h.relay.clone());
    let mut connection = connect(&mut h.control).await;
    wait_for(|| *relay.connected().snapshot()).await;
    let req = relay.req([Filter::new().kind(Kind::TextNote)]);
    assert_eq!(*req.state().snapshot(), pending());
    tokio::time::advance(Duration::from_millis(6)).await;
    let _ = written(&mut connection).await;
    wait_for(|| *req.state().snapshot() == active()).await;
}

#[tokio::test]
async fn a_req_nobody_watched_reads_the_eose_once_it_arrives() {
    let mut h = harness();
    let relay = demanding(h.relay.clone());
    let mut connection = connect(&mut h.control).await;
    let req = relay.req([Filter::new().kind(Kind::TextNote)]);
    let (sub, _) = req_of(written(&mut connection).await);
    send(
        &connection,
        InboundFrame::Eose {
            subscription_id: sub,
        },
    )
    .await;
    // Nothing reads the state until well after the relay has answered.
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert_eq!(*req.state().snapshot(), eosed());
}

#[tokio::test]
async fn a_req_nobody_watched_reads_the_close_once_it_arrives() {
    let mut h = harness();
    let relay = demanding(h.relay.clone());
    let mut connection = connect(&mut h.control).await;
    let req = relay.req([Filter::new().kind(Kind::TextNote)]);
    let (sub, _) = req_of(written(&mut connection).await);
    send(
        &connection,
        InboundFrame::Closed {
            subscription_id: sub,
            message: "restricted: members only".into(),
        },
    )
    .await;
    // Nothing reads the state until well after the relay has closed it.
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert_eq!(*req.state().snapshot(), closed("restricted: members only"));
}

#[tokio::test]
async fn eose_then_closed_before_the_reader_runs_coalesces_to_closed() {
    let mut h = harness();
    let relay = demanding(h.relay.clone());
    let mut connection = connect(&mut h.control).await;
    let req = relay.req([Filter::new().kind(Kind::TextNote)]);
    let (sub, _) = req_of(written(&mut connection).await);
    send(
        &connection,
        InboundFrame::Eose {
            subscription_id: sub.clone(),
        },
    )
    .await;
    send(
        &connection,
        InboundFrame::Closed {
            subscription_id: sub,
            message: "rate-limited: slow down".into(),
        },
    )
    .await;
    // Nothing reads the state until both have already landed.
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert_eq!(*req.state().snapshot(), closed("rate-limited: slow down"));
}

#[tokio::test]
async fn state_reads_waiting_relay_while_one_held_subscription_is_pending() {
    let mut h = harness();
    let relay = demanding(h.relay.clone());
    let mut connection = connect(&mut h.control).await;
    let keys = Keys::generate();
    let (a, b, c) = (note(&keys, "a"), note(&keys, "b"), note(&keys, "c"));
    let first = relay.req([Filter::new().ids([a.id, b.id])]);
    let (sub, _) = req_of(written(&mut connection).await);
    for event in [&a, &b] {
        send(
            &connection,
            InboundFrame::Event {
                subscription_id: sub.clone(),
                event: (*event).clone(),
            },
        )
        .await;
    }
    send(
        &connection,
        InboundFrame::Eose {
            subscription_id: sub,
        },
    )
    .await;
    assert_eq!(answered(&first).await, eosed());

    let grown = relay.req([Filter::new().ids([a.id, b.id, c.id])]);
    // `a, b` is already eosed; `c` is pending a fresh relay subscription. The
    // REQ waits on its weakest held relay subscription.
    assert_eq!(*grown.state().snapshot(), pending());
}

#[tokio::test]
async fn state_reads_asked_while_one_of_two_held_subscriptions_has_not_eosed() {
    let mut h = harness();
    let relay = demanding(h.relay.clone());
    let mut connection = connect(&mut h.control).await;
    let keys = Keys::generate();
    let (a, b) = (note(&keys, "a"), note(&keys, "b"));
    let first = relay.req([Filter::new().id(a.id)]);
    let (first_sub, _) = req_of(written(&mut connection).await);
    send(
        &connection,
        InboundFrame::Event {
            subscription_id: first_sub.clone(),
            event: a.clone(),
        },
    )
    .await;
    send(
        &connection,
        InboundFrame::Eose {
            subscription_id: first_sub,
        },
    )
    .await;
    assert_eq!(answered(&first).await, eosed());

    let second = relay.req([Filter::new().id(b.id)]);
    let (second_sub, _) = req_of(written(&mut connection).await);
    let both = relay.req([Filter::new().ids([a.id, b.id])]);
    assert_eq!(*both.state().snapshot(), active());

    send(
        &connection,
        InboundFrame::Event {
            subscription_id: second_sub.clone(),
            event: b.clone(),
        },
    )
    .await;
    send(
        &connection,
        InboundFrame::Eose {
            subscription_id: second_sub,
        },
    )
    .await;
    assert_eq!(answered(&both).await, eosed());
    drop(second);
}

#[tokio::test]
async fn a_dropped_connection_after_eosed_goes_waiting_then_asked_then_eosed_again() {
    let mut h = harness();
    let relay = demanding(h.relay.clone());
    let mut connection = connect(&mut h.control).await;
    let req = relay.req([Filter::new().kind(Kind::TextNote)]);
    let (sub, filters) = req_of(written(&mut connection).await);
    send(
        &connection,
        InboundFrame::Eose {
            subscription_id: sub.clone(),
        },
    )
    .await;
    assert_eq!(answered(&req).await, eosed());

    drop(connection);
    wait_for(|| *req.state().snapshot() == pending()).await;

    let mut connection = connect(&mut h.control).await;
    let (sub, again) = req_of(written(&mut connection).await);
    assert_eq!(again, filters);
    wait_for(|| *req.state().snapshot() == active()).await;

    send(
        &connection,
        InboundFrame::Eose {
            subscription_id: sub,
        },
    )
    .await;
    assert_eq!(answered(&req).await, eosed());
}

#[tokio::test]
async fn a_change_wakes_a_reader_awaiting_it() {
    let mut h = harness();
    let relay = demanding(h.relay.clone());
    let mut connection = connect(&mut h.control).await;
    let req = relay.req([Filter::new().kind(Kind::TextNote)]);
    let (sub, _) = req_of(written(&mut connection).await);
    let mut live = req.state();
    assert_eq!(*live.snapshot(), active());
    let woken = tokio::spawn(async move {
        live.changed().await.unwrap();
        (*live.snapshot()).clone()
    });
    // Let the spawned task start awaiting the change before it arrives.
    tokio::time::sleep(Duration::from_millis(20)).await;
    send(
        &connection,
        InboundFrame::Eose {
            subscription_id: sub,
        },
    )
    .await;
    assert_eq!(
        tokio::time::timeout(BOUND, woken).await.unwrap().unwrap(),
        eosed()
    );
}

#[tokio::test]
async fn a_req_made_on_a_shut_down_relay_has_a_closed_state() {
    let h = harness();
    h.relay.shutdown().await;
    let req = h.relay.req([Filter::new().kind(Kind::TextNote)]);
    assert!(req.state().is_closed());
}

#[tokio::test]
async fn a_pending_req_takes_the_added_values() {
    let mut h = harness();
    let relay = demanding(h.relay.clone());
    let mut connection = connect(&mut h.control).await;
    wait_for(|| *relay.connected().snapshot()).await;
    let keys = Keys::generate();
    let (a, b, c) = (note(&keys, "a"), note(&keys, "b"), note(&keys, "c"));
    let _first = relay.req([Filter::new().ids([a.id, b.id])]);
    let _second = relay.req([Filter::new().ids([a.id, b.id, c.id])]);

    let (subscription, filters) = req_of(written(&mut connection).await);
    assert_eq!(filters, [Filter::new().ids([a.id, b.id, c.id])]);
    nothing_written(&mut connection).await;
    send(
        &connection,
        InboundFrame::Event {
            subscription_id: subscription,
            event: c.clone(),
        },
    )
    .await;
    wait_for(|| stored(&h.events, c.id).is_some()).await;
}

#[tokio::test]
async fn reqs_made_while_connecting_are_sent_as_one_when_ready() {
    let mut h = harness();
    let relay = demanding(h.relay.clone());
    let alice = Keys::generate();
    let bob = Keys::generate();
    let _alice = relay.req([Filter::new()
        .kind(Kind::Metadata)
        .author(alice.public_key())]);
    let _bob = relay.req([Filter::new().kind(Kind::Metadata).author(bob.public_key())]);

    let mut connection = connect(&mut h.control).await;
    let (_, filters) = req_of(written(&mut connection).await);
    assert_eq!(
        filters,
        [Filter::new()
            .kind(Kind::Metadata)
            .authors([alice.public_key(), bob.public_key()])]
    );
    nothing_written(&mut connection).await;
}

#[tokio::test]
async fn reqs_made_after_the_debounce_are_sent_separately() {
    tokio::time::pause();
    let mut h = harness();
    let relay = demanding(h.relay.clone());
    let mut connection = connect(&mut h.control).await;
    wait_for(|| *relay.connected().snapshot()).await;
    let alice = Keys::generate();
    let bob = Keys::generate();

    let _alice = relay.req([Filter::new()
        .kind(Kind::Metadata)
        .author(alice.public_key())]);
    tokio::time::advance(Duration::from_millis(6)).await;
    let (_, alice_filters) = req_of(written(&mut connection).await);
    assert_eq!(
        alice_filters,
        [Filter::new()
            .kind(Kind::Metadata)
            .author(alice.public_key())]
    );

    let _bob = relay.req([Filter::new().kind(Kind::Metadata).author(bob.public_key())]);
    tokio::time::advance(Duration::from_millis(6)).await;
    let (_, bob_filters) = req_of(written(&mut connection).await);
    assert_eq!(
        bob_filters,
        [Filter::new().kind(Kind::Metadata).author(bob.public_key())]
    );
    nothing_written(&mut connection).await;
}

#[tokio::test]
async fn a_limit_combines_only_with_an_equal_filter() {
    let mut h = harness();
    let relay = demanding(h.relay.clone());
    let mut connection = connect(&mut h.control).await;
    wait_for(|| *relay.connected().snapshot()).await;
    let alice = Keys::generate();
    let bob = Keys::generate();
    let alice_filter = Filter::new()
        .kind(Kind::Metadata)
        .author(alice.public_key())
        .limit(20);
    let bob_filter = Filter::new()
        .kind(Kind::Metadata)
        .author(bob.public_key())
        .limit(20);
    let _first = relay.req([alice_filter.clone()]);
    let _equal = relay.req([alice_filter.clone()]);
    let _different = relay.req([bob_filter.clone()]);

    let (_, first) = req_of(written(&mut connection).await);
    let (_, second) = req_of(written(&mut connection).await);
    assert_eq!(first, [alice_filter]);
    assert_eq!(second, [bob_filter]);
    nothing_written(&mut connection).await;
}

#[tokio::test]
async fn a_reconnect_resends_each_subscription_as_it_was_sent() {
    let mut h = harness();
    let relay = demanding(h.relay.clone());
    let mut connection = connect(&mut h.control).await;
    let keys = Keys::generate();
    let (a, b, c) = (note(&keys, "a"), note(&keys, "b"), note(&keys, "c"));
    let _first = relay.req([Filter::new().ids([a.id, b.id])]);
    let first = req_of(written(&mut connection).await);
    let _second = relay.req([Filter::new().id(c.id)]);
    let second = req_of(written(&mut connection).await);
    let _shared = relay.req([Filter::new().ids([a.id, b.id, c.id])]);
    nothing_written(&mut connection).await;

    drop(connection);
    let mut connection = connect(&mut h.control).await;
    assert_eq!(req_of(written(&mut connection).await), first);
    assert_eq!(req_of(written(&mut connection).await), second);
    nothing_written(&mut connection).await;
}

#[tokio::test]
async fn connected_follows_drops_and_reconnects() {
    let mut h = harness();
    let relay = demanding(h.relay.clone());
    let connection = connect(&mut h.control).await;
    let connected = relay.connected();
    wait_for(|| *connected.snapshot()).await;
    drop(connection);
    wait_for(|| !*connected.snapshot()).await;
    let _connection = connect(&mut h.control).await;
    wait_for(|| *connected.snapshot()).await;
}

#[tokio::test]
async fn counts_answer_close_resend_and_time_out() {
    let (transport, mut control) = ChannelTransport::new();
    let context = Relay::new(url(), transport, accepting_events());
    let relay = demanding(context.clone());
    let mut connection = connect(&mut control).await;
    let count_of = |frame: OutboundFrame| match frame {
        OutboundFrame::Count {
            subscription_id, ..
        } => subscription_id,
        other => panic!("expected COUNT, got {other:?}"),
    };

    let answered = tokio::spawn(relay.count([Filter::new().kind(Kind::Reaction)]));
    let sub = count_of(written(&mut connection).await);
    send(
        &connection,
        InboundFrame::Count {
            subscription_id: sub,
            count: 12,
            approximate: false,
        },
    )
    .await;
    assert_eq!(
        answered.await.unwrap(),
        Ok(Count {
            count: 12,
            approximate: false
        })
    );

    let closed = tokio::spawn(relay.count([Filter::new().kind(Kind::Reaction)]));
    let sub = count_of(written(&mut connection).await);
    send(
        &connection,
        InboundFrame::Closed {
            subscription_id: sub,
            message: "unsupported: no counts".into(),
        },
    )
    .await;
    assert_eq!(closed.await.unwrap(), Err("unsupported: no counts".into()));

    let resent = tokio::spawn(relay.count([Filter::new().kind(Kind::Reaction)]));
    written(&mut connection).await;
    drop(connection);
    let mut connection = connect(&mut control).await;
    let sub = count_of(written(&mut connection).await);
    send(
        &connection,
        InboundFrame::Count {
            subscription_id: sub,
            count: 3,
            approximate: true,
        },
    )
    .await;
    assert_eq!(
        resent.await.unwrap(),
        Ok(Count {
            count: 3,
            approximate: true
        })
    );

    tokio::time::pause();
    let silent = tokio::spawn(relay.count([Filter::new().kind(Kind::Reaction)]));
    written(&mut connection).await;
    // Let the relay start the reply clock of the completed write.
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
    tokio::time::advance(Duration::from_secs(31)).await;
    assert_eq!(
        tokio::time::timeout(BOUND, silent).await.unwrap().unwrap(),
        Err("no answer".into())
    );
}

fn event_frame(frame: OutboundFrame) -> Event {
    match frame {
        OutboundFrame::Event { event } => event,
        other => panic!("expected EVENT, got {other:?}"),
    }
}

#[tokio::test]
async fn a_send_is_written_again_after_a_drop_and_after_no_answer() {
    let (transport, mut control) = ChannelTransport::new();
    let context = Relay::new(url(), transport, accepting_events());
    let relay = demanding(context.clone());
    tokio::time::pause();
    let mut connection = connect(&mut control).await;
    let event = note(&Keys::generate(), "deliver me");
    let sending = tokio::spawn(relay.send(event.clone()));

    assert_eq!(event_frame(written(&mut connection).await).id, event.id);
    drop(connection);
    let mut connection = connect(&mut control).await;
    assert_eq!(event_frame(written(&mut connection).await).id, event.id);
    // No answer within the reply timeout: written again on this connection.
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
    tokio::time::advance(Duration::from_secs(31)).await;
    assert_eq!(event_frame(written(&mut connection).await).id, event.id);
    send(
        &connection,
        InboundFrame::Ok {
            event_id: event.id,
            accepted: true,
            message: Some("".into()),
        },
    )
    .await;
    assert_eq!(
        sending.await.unwrap(),
        Some(Sent::Accepted {
            message: String::new()
        })
    );

    let refused = tokio::spawn(relay.send(note(&Keys::generate(), "spam")));
    let spam = event_frame(written(&mut connection).await);
    send(
        &connection,
        InboundFrame::Ok {
            event_id: spam.id,
            accepted: false,
            message: Some("blocked: spam".into()),
        },
    )
    .await;
    assert_eq!(
        refused.await.unwrap(),
        Some(Sent::Refused {
            message: "blocked: spam".into()
        })
    );
}

/// The author connection's AUTH, answered with `outcome`.
async fn send_needing_auth(
    policy: Arc<dyn AuthenticationPolicy>,
    signer_keys: Vec<Keys>,
    author: &Keys,
    reject_auth: bool,
) -> Option<Sent> {
    let (transport, mut control) = ChannelTransport::new();
    let context = Relay::with_authentication(
        url(),
        transport,
        accepting_events(),
        policy,
        Arc::new(Signer(signer_keys)),
    );
    let relay = demanding(context.clone());
    let mut main = connect(&mut control).await;
    let event = note(author, "members only");
    let sending = tokio::spawn(relay.send(event.clone()));
    event_frame(written(&mut main).await);
    send(
        &main,
        InboundFrame::Ok {
            event_id: event.id,
            accepted: false,
            message: Some("auth-required: members only".into()),
        },
    )
    .await;
    let mut authored = connect(&mut control).await;
    event_frame(written(&mut authored).await);
    send(
        &authored,
        InboundFrame::Auth {
            challenge: "c2".into(),
        },
    )
    .await;
    send(
        &authored,
        InboundFrame::Ok {
            event_id: event.id,
            accepted: false,
            message: Some("auth-required: members only".into()),
        },
    )
    .await;
    if let Ok(Some(write)) =
        tokio::time::timeout(Duration::from_millis(300), authored.writes.recv()).await
    {
        let frame = write.frame.clone();
        write.complete();
        let OutboundFrame::Auth { event: auth } = frame else {
            panic!("expected AUTH, got {frame:?}");
        };
        assert_eq!(auth.pubkey, author.public_key());
        send(
            &authored,
            InboundFrame::Ok {
                event_id: auth.id,
                accepted: !reject_auth,
                message: Some(
                    if reject_auth {
                        "restricted: not a member"
                    } else {
                        ""
                    }
                    .into(),
                ),
            },
        )
        .await;
        if !reject_auth {
            assert_eq!(event_frame(written(&mut authored).await).id, event.id);
            send(
                &authored,
                InboundFrame::Ok {
                    event_id: event.id,
                    accepted: true,
                    message: None,
                },
            )
            .await;
        }
    }
    tokio::time::timeout(BOUND, sending).await.unwrap().unwrap()
}

#[tokio::test]
async fn a_send_the_relay_wants_authenticated_goes_through_its_authors_connection() {
    let alice = Keys::generate();
    assert_eq!(
        send_needing_auth(Arc::new(Policy(None)), vec![alice.clone()], &alice, false).await,
        Some(Sent::Accepted {
            message: String::new()
        })
    );
}

#[tokio::test]
async fn an_unauthenticated_connection_authenticates_as_the_first_sends_author() {
    let (alice, bob) = (Keys::generate(), Keys::generate());
    let (transport, mut control) = ChannelTransport::new();
    let context = Relay::with_authentication(
        url(),
        transport,
        accepting_events(),
        Arc::new(Policy(None)),
        Arc::new(Signer(vec![alice.clone(), bob.clone()])),
    );
    let relay = demanding(context.clone());
    let mut main = connect(&mut control).await;
    send(
        &main,
        InboundFrame::Auth {
            challenge: "c4".into(),
        },
    )
    .await;
    let from_alice = note(&alice, "members only");
    let sending = tokio::spawn(relay.send(from_alice.clone()));
    event_frame(written(&mut main).await);
    send(
        &main,
        InboundFrame::Ok {
            event_id: from_alice.id,
            accepted: false,
            message: Some("auth-required: members only".into()),
        },
    )
    .await;
    let OutboundFrame::Auth { event: auth } = written(&mut main).await else {
        panic!("expected AUTH on the same connection");
    };
    assert_eq!(auth.pubkey, alice.public_key());
    send(
        &main,
        InboundFrame::Ok {
            event_id: auth.id,
            accepted: true,
            message: None,
        },
    )
    .await;
    assert_eq!(event_frame(written(&mut main).await).id, from_alice.id);
    send(
        &main,
        InboundFrame::Ok {
            event_id: from_alice.id,
            accepted: true,
            message: None,
        },
    )
    .await;
    assert_eq!(
        tokio::time::timeout(BOUND, sending).await.unwrap().unwrap(),
        Some(Sent::Accepted {
            message: String::new()
        })
    );
    assert!(
        tokio::time::timeout(Duration::from_millis(100), control.connects.recv())
            .await
            .is_err(),
        "one author needs one connection"
    );

    // The connection is Alice's now: Bob's send needs a connection of his own.
    let from_bob = note(&bob, "also members only");
    let _bob_sending = tokio::spawn(relay.send(from_bob.clone()));
    event_frame(written(&mut main).await);
    send(
        &main,
        InboundFrame::Ok {
            event_id: from_bob.id,
            accepted: false,
            message: Some("auth-required: members only".into()),
        },
    )
    .await;
    let mut bobs = connect(&mut control).await;
    assert_eq!(event_frame(written(&mut bobs).await).id, from_bob.id);
}

#[tokio::test]
async fn a_declined_author_is_refused_without_a_second_connection() {
    let foreign = Keys::generate();
    // The policy agrees but nothing can sign for this author.
    let (mut control, context) = authenticating(None, vec![]);
    let relay = demanding(context.clone());
    let mut main = connect(&mut control).await;
    let event = note(&foreign, "foreign");
    let sending = tokio::spawn(relay.send(event.clone()));
    event_frame(written(&mut main).await);
    send(
        &main,
        InboundFrame::Auth {
            challenge: "c6".into(),
        },
    )
    .await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    send(
        &main,
        InboundFrame::Ok {
            event_id: event.id,
            accepted: false,
            message: Some("auth-required: members only".into()),
        },
    )
    .await;
    assert_eq!(
        tokio::time::timeout(BOUND, sending).await.unwrap().unwrap(),
        Some(Sent::Refused {
            message: "auth-required: members only".into()
        })
    );
    assert!(
        tokio::time::timeout(Duration::from_millis(100), control.connects.recv())
            .await
            .is_err(),
        "a declined author gets no connection of their own"
    );
}

#[tokio::test]
async fn a_challenge_nothing_waits_on_still_reaches_the_policy() {
    let reader = Keys::generate();
    let (transport, mut control) = ChannelTransport::new();
    let context = Relay::with_authentication(
        url(),
        transport,
        accepting_events(),
        Arc::new(ReadsOnly(reader.clone())),
        Arc::new(Signer(vec![reader.clone()])),
    );
    let _relay = demanding(context.clone());
    let mut connection = connect(&mut control).await;
    send(
        &connection,
        InboundFrame::Auth {
            challenge: "idle".into(),
        },
    )
    .await;
    let OutboundFrame::Auth { event } = written(&mut connection).await else {
        panic!("expected AUTH with nothing waiting");
    };
    assert_eq!(event.pubkey, reader.public_key());
}

/// Authenticates for reads; declines any required author after a moment.
struct ReadsOnly(Keys);

impl AuthenticationPolicy for ReadsOnly {
    fn decide(&self, challenge: AuthenticationChallenge) -> AuthenticationDecisionFuture {
        let reader = self.0.public_key();
        Box::pin(async move {
            match challenge.required_account {
                Some(_) => {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    AuthenticationDecision::Decline
                }
                None => AuthenticationDecision::Authenticate { account: reader },
            }
        })
    }
}

#[tokio::test]
async fn declining_an_author_leaves_waiting_reqs_to_authenticate() {
    let (reader, carol) = (Keys::generate(), Keys::generate());
    let (transport, mut control) = ChannelTransport::new();
    let context = Relay::with_authentication(
        url(),
        transport,
        accepting_events(),
        Arc::new(ReadsOnly(reader.clone())),
        Arc::new(Signer(vec![reader.clone()])),
    );
    let relay = demanding(context.clone());
    let mut connection = connect(&mut control).await;
    let from_carol = note(&carol, "carol's");
    let sending = tokio::spawn(relay.send(from_carol.clone()));
    event_frame(written(&mut connection).await);
    let req = relay.req([Filter::new().kind(Kind::TextNote)]);
    let (sub, filters) = req_of(written(&mut connection).await);
    // The challenge is answered as Carol, whose send is on the connection.
    // While the policy decides, the relay closes the REQ for AUTH.
    send(
        &connection,
        InboundFrame::Auth {
            challenge: "c7".into(),
        },
    )
    .await;
    send(
        &connection,
        InboundFrame::Closed {
            subscription_id: sub.clone(),
            message: "auth-required: members only".into(),
        },
    )
    .await;
    // The policy declines Carol; the REQ still authenticates, as the account
    // the policy picks for reads.
    let OutboundFrame::Auth { event: auth } = written(&mut connection).await else {
        panic!("expected AUTH for the REQ");
    };
    assert_eq!(auth.pubkey, reader.public_key());
    send(
        &connection,
        InboundFrame::Ok {
            event_id: auth.id,
            accepted: true,
            message: None,
        },
    )
    .await;
    assert_eq!(
        req_of(written(&mut connection).await),
        (sub.clone(), filters)
    );
    send(
        &connection,
        InboundFrame::Eose {
            subscription_id: sub,
        },
    )
    .await;
    assert_eq!(answered(&req).await, eosed());

    // Carol's send is refused with the relay's message, not moved.
    send(
        &connection,
        InboundFrame::Ok {
            event_id: from_carol.id,
            accepted: false,
            message: Some("auth-required: members only".into()),
        },
    )
    .await;
    assert_eq!(
        tokio::time::timeout(BOUND, sending).await.unwrap().unwrap(),
        Some(Sent::Refused {
            message: "auth-required: members only".into()
        })
    );
    assert!(control.connects.try_recv().is_err());
}

#[tokio::test]
async fn required_read_account_is_passed_to_policy_and_signer() {
    let bob = Keys::generate();
    let (transport, mut control) = ChannelTransport::new();
    let relay = Relay::with_authentication(
        url(),
        transport,
        accepting_events(),
        Arc::new(Policy(None)),
        Arc::new(Signer(vec![bob.clone()])),
    )
    .requiring_account(bob.public_key());
    let req = relay.req([Filter::new().kind(Kind::TextNote)]);
    let mut connection = connect(&mut control).await;
    let (sub, _) = req_of(written(&mut connection).await);

    send(
        &connection,
        InboundFrame::Auth {
            challenge: "scoped-bob".into(),
        },
    )
    .await;
    let OutboundFrame::Auth { event: auth } = written(&mut connection).await else {
        panic!("expected scoped read AUTH");
    };
    assert_eq!(auth.pubkey, bob.public_key());
    send(
        &connection,
        InboundFrame::Ok {
            event_id: auth.id,
            accepted: true,
            message: None,
        },
    )
    .await;
    assert!(matches!(
        written(&mut connection).await,
        OutboundFrame::Req { .. }
    ));
    send(
        &connection,
        InboundFrame::Eose {
            subscription_id: sub,
        },
    )
    .await;
    assert_eq!(answered(&req).await, eosed());
}

#[tokio::test]
async fn required_account_relay_does_not_let_a_pending_send_win_main_auth() {
    let (bob, carol) = (Keys::generate(), Keys::generate());
    let (transport, mut control) = ChannelTransport::new();
    let relay = Relay::with_authentication(
        url(),
        transport,
        accepting_events(),
        Arc::new(Policy(None)),
        Arc::new(Signer(vec![bob.clone(), carol.clone()])),
    )
    .requiring_account(bob.public_key());
    let _req = relay.req([Filter::new().kind(Kind::TextNote)]);
    let mut main = connect(&mut control).await;
    let resumed = req_of(written(&mut main).await);

    let carol_event = note(&carol, "carol's pending send");
    let sending = tokio::spawn(relay.send(carol_event.clone()));
    assert_eq!(event_frame(written(&mut main).await).id, carol_event.id);

    send(
        &main,
        InboundFrame::Auth {
            challenge: "required-bob".into(),
        },
    )
    .await;
    let OutboundFrame::Auth { event: auth } = written(&mut main).await else {
        panic!("expected Bob's AUTH on Main");
    };
    assert_eq!(auth.pubkey, bob.public_key());
    send(
        &main,
        InboundFrame::Ok {
            event_id: auth.id,
            accepted: true,
            message: None,
        },
    )
    .await;
    assert_eq!(req_of(written(&mut main).await), resumed);
    assert!(
        tokio::time::timeout(Duration::from_millis(100), control.connects.recv())
            .await
            .is_err(),
        "a merely pending send must not request an author connection"
    );

    send(
        &main,
        InboundFrame::Ok {
            event_id: carol_event.id,
            accepted: false,
            message: Some("auth-required: members only".into()),
        },
    )
    .await;
    let mut authored = connect(&mut control).await;
    assert_eq!(event_frame(written(&mut authored).await).id, carol_event.id);
    nothing_written(&mut main).await;
    send(
        &authored,
        InboundFrame::Ok {
            event_id: carol_event.id,
            accepted: true,
            message: None,
        },
    )
    .await;
    assert_eq!(
        tokio::time::timeout(BOUND, sending).await.unwrap().unwrap(),
        Some(Sent::Accepted {
            message: String::new()
        })
    );
}

#[tokio::test]
async fn required_account_policy_naming_another_account() {
    let (alice, bob) = (Keys::generate(), Keys::generate());
    let (decision_tx, decision_rx) = oneshot::channel();
    let (transport, mut control) = ChannelTransport::new();
    let (store, event_path) = event_store();
    let events = Events::new(store);
    let relay = Relay::with_authentication(
        url(),
        transport,
        events.clone(),
        Arc::new(PendingPolicy(Mutex::new(Some(decision_rx)))),
        Arc::new(Signer(vec![alice.clone(), bob.clone()])),
    )
    .requiring_account(bob.public_key());
    let refused = relay.req([Filter::new()
        .kind(Kind::TextNote)
        .author(alice.public_key())]);
    let mut connection = connect(&mut control).await;
    let (refused_id, _) = req_of(written(&mut connection).await);
    let open = relay.req([Filter::new().kind(Kind::Metadata).author(bob.public_key())]);
    let (open_id, _) = req_of(written(&mut connection).await);

    send(
        &connection,
        InboundFrame::Auth {
            challenge: "required-bob-not-alice".into(),
        },
    )
    .await;
    send(
        &connection,
        InboundFrame::Closed {
            subscription_id: refused_id,
            message: "auth-required: members only".into(),
        },
    )
    .await;
    send(
        &connection,
        InboundFrame::Eose {
            subscription_id: open_id.clone(),
        },
    )
    .await;
    assert_eq!(answered(&open).await, eosed());

    assert!(
        decision_tx
            .send(AuthenticationDecision::Authenticate {
                account: alice.public_key(),
            })
            .is_ok()
    );
    assert_eq!(
        answered(&refused).await,
        closed("auth-required: members only")
    );
    nothing_written(&mut connection).await;

    let response = EventBuilder::new(Kind::Metadata, "{}")
        .finalize(&bob)
        .unwrap();
    send(
        &connection,
        InboundFrame::Event {
            subscription_id: open_id,
            event: response.clone(),
        },
    )
    .await;
    wait_for(|| stored(&events, response.id).is_some()).await;
    relay.shutdown().await;
    cleanup(&event_path);
}

#[tokio::test]
async fn required_account_unsignable_closes_the_waiting_req() {
    let (alice, bob) = (Keys::generate(), Keys::generate());
    let (signing_tx, signing_rx) = oneshot::channel();
    let (transport, mut control) = ChannelTransport::new();
    let (store, event_path) = event_store();
    let events = Events::new(store);
    let relay = Relay::with_authentication(
        url(),
        transport,
        events.clone(),
        Arc::new(Policy(None)),
        Arc::new(PendingSigner(Mutex::new(Some(signing_rx)))),
    )
    .requiring_account(bob.public_key());
    let refused = relay.req([Filter::new()
        .kind(Kind::TextNote)
        .author(alice.public_key())]);
    let mut connection = connect(&mut control).await;
    let (refused_id, _) = req_of(written(&mut connection).await);
    let open = relay.req([Filter::new().kind(Kind::Metadata).author(bob.public_key())]);
    let (open_id, _) = req_of(written(&mut connection).await);

    send(
        &connection,
        InboundFrame::Auth {
            challenge: "unsignable-required-bob".into(),
        },
    )
    .await;
    send(
        &connection,
        InboundFrame::Closed {
            subscription_id: refused_id,
            message: "auth-required: members only".into(),
        },
    )
    .await;
    send(
        &connection,
        InboundFrame::Eose {
            subscription_id: open_id.clone(),
        },
    )
    .await;
    assert_eq!(answered(&open).await, eosed());

    assert!(signing_tx.send(Err("no key for Bob".into())).is_ok());
    assert_eq!(
        answered(&refused).await,
        closed("auth-required: members only")
    );
    nothing_written(&mut connection).await;

    let response = EventBuilder::new(Kind::Metadata, "{}")
        .finalize(&bob)
        .unwrap();
    send(
        &connection,
        InboundFrame::Event {
            subscription_id: open_id,
            event: response.clone(),
        },
    )
    .await;
    wait_for(|| stored(&events, response.id).is_some()).await;
    relay.shutdown().await;
    cleanup(&event_path);
}

#[tokio::test]
async fn declined_required_read_auth_closes_the_waiting_count() {
    let (alice, bob) = (Keys::generate(), Keys::generate());
    let (decision_tx, decision_rx) = oneshot::channel();
    let (transport, mut control) = ChannelTransport::new();
    let (store, event_path) = event_store();
    let events = Events::new(store);
    let relay = Relay::with_authentication(
        url(),
        transport,
        events.clone(),
        Arc::new(PendingPolicy(Mutex::new(Some(decision_rx)))),
        Arc::new(Signer(vec![bob.clone()])),
    )
    .requiring_account(bob.public_key());
    let counting = tokio::spawn(relay.count([Filter::new().kind(Kind::Reaction)]));
    let mut connection = connect(&mut control).await;
    let count_id = match written(&mut connection).await {
        OutboundFrame::Count {
            subscription_id, ..
        } => subscription_id,
        other => panic!("expected COUNT, got {other:?}"),
    };
    let open = relay.req([Filter::new()
        .kind(Kind::Metadata)
        .author(alice.public_key())]);
    let (open_id, _) = req_of(written(&mut connection).await);

    send(
        &connection,
        InboundFrame::Auth {
            challenge: "declined-count-bob".into(),
        },
    )
    .await;
    send(
        &connection,
        InboundFrame::Closed {
            subscription_id: count_id,
            message: "auth-required: members only".into(),
        },
    )
    .await;
    send(
        &connection,
        InboundFrame::Eose {
            subscription_id: open_id.clone(),
        },
    )
    .await;
    assert_eq!(answered(&open).await, eosed());

    assert!(decision_tx.send(AuthenticationDecision::Decline).is_ok());
    assert_eq!(
        tokio::time::timeout(BOUND, counting)
            .await
            .unwrap()
            .unwrap(),
        Err("auth-required: members only".into())
    );

    let response = EventBuilder::new(Kind::Metadata, "{}")
        .finalize(&alice)
        .unwrap();
    send(
        &connection,
        InboundFrame::Event {
            subscription_id: open_id,
            event: response.clone(),
        },
    )
    .await;
    wait_for(|| stored(&events, response.id).is_some()).await;
    relay.shutdown().await;
    cleanup(&event_path);
}

#[tokio::test]
async fn unrefused_req_stays_open_after_declined_required_auth() {
    let (alice, bob) = (Keys::generate(), Keys::generate());
    let (decision_tx, decision_rx) = oneshot::channel();
    let (transport, mut control) = ChannelTransport::new();
    let (store, event_path) = event_store();
    let events = Events::new(store);
    let relay = Relay::with_authentication(
        url(),
        transport,
        events.clone(),
        Arc::new(PendingPolicy(Mutex::new(Some(decision_rx)))),
        Arc::new(Signer(vec![bob.clone()])),
    )
    .requiring_account(bob.public_key());
    let refused = relay.req([Filter::new()
        .kind(Kind::TextNote)
        .author(alice.public_key())]);
    let mut connection = connect(&mut control).await;
    let (refused_id, _) = req_of(written(&mut connection).await);
    let open = relay.req([Filter::new().kind(Kind::Metadata).author(bob.public_key())]);
    let (open_id, _) = req_of(written(&mut connection).await);

    send(
        &connection,
        InboundFrame::Auth {
            challenge: "declined-required-bob".into(),
        },
    )
    .await;
    send(
        &connection,
        InboundFrame::Closed {
            subscription_id: refused_id,
            message: "auth-required: members only".into(),
        },
    )
    .await;
    send(
        &connection,
        InboundFrame::Eose {
            subscription_id: open_id.clone(),
        },
    )
    .await;
    assert_eq!(answered(&open).await, eosed());

    assert!(decision_tx.send(AuthenticationDecision::Decline).is_ok());
    assert_eq!(
        answered(&refused).await,
        closed("auth-required: members only")
    );

    let response = EventBuilder::new(Kind::Metadata, "{}")
        .finalize(&bob)
        .unwrap();
    send(
        &connection,
        InboundFrame::Event {
            subscription_id: open_id,
            event: response.clone(),
        },
    )
    .await;
    wait_for(|| stored(&events, response.id).is_some()).await;
    relay.shutdown().await;
    cleanup(&event_path);
}

#[tokio::test]
async fn declined_required_read_auth_closes_the_waiting_req() {
    let bob = Keys::generate();
    let (transport, mut control) = ChannelTransport::new();
    let relay = Relay::with_authentication(
        url(),
        transport,
        accepting_events(),
        Arc::new(crate::Decline),
        Arc::new(Signer(vec![bob.clone()])),
    )
    .requiring_account(bob.public_key());
    let req = relay.req([Filter::new().kind(Kind::TextNote)]);
    let mut connection = connect(&mut control).await;
    let (sub, _) = req_of(written(&mut connection).await);

    send(
        &connection,
        InboundFrame::Auth {
            challenge: "declined-scoped-bob".into(),
        },
    )
    .await;
    send(
        &connection,
        InboundFrame::Closed {
            subscription_id: sub,
            message: "auth-required: members only".into(),
        },
    )
    .await;

    assert_eq!(answered(&req).await, closed("auth-required: members only"));
}

#[tokio::test]
async fn a_send_is_refused_with_the_relays_message_when_auth_cannot_be_done() {
    let alice = Keys::generate();
    let refused = Some(Sent::Refused {
        message: "auth-required: members only".into(),
    });
    // Our policy declines.
    assert_eq!(
        send_needing_auth(Arc::new(crate::Decline), vec![alice.clone()], &alice, false).await,
        refused
    );
    // Signing fails: the signer has no key for Alice.
    assert_eq!(
        send_needing_auth(Arc::new(Policy(None)), vec![], &alice, false).await,
        refused
    );
    // The relay rejects the AUTH.
    assert_eq!(
        send_needing_auth(Arc::new(Policy(None)), vec![alice.clone()], &alice, true).await,
        Some(Sent::Refused {
            message: "restricted: not a member".into()
        })
    );
}

#[tokio::test]
async fn a_declined_auth_refuses_with_the_relays_message() {
    struct Declining;
    impl AuthenticationPolicy for Declining {
        fn decide(&self, _: AuthenticationChallenge) -> AuthenticationDecisionFuture {
            Box::pin(async { AuthenticationDecision::Decline })
        }
    }
    let (transport, mut control) = ChannelTransport::new();
    let alice = Keys::generate();
    let context = Relay::with_authentication(
        url(),
        transport,
        accepting_events(),
        Arc::new(Declining),
        Arc::new(Signer(vec![alice.clone()])),
    );
    let relay = demanding(context.clone());
    let mut connection = connect(&mut control).await;
    let req = relay.req([Filter::new().kind(Kind::TextNote)]);
    let (sub, _) = req_of(written(&mut connection).await);
    send(
        &connection,
        InboundFrame::Auth {
            challenge: "c3".into(),
        },
    )
    .await;
    send(
        &connection,
        InboundFrame::Closed {
            subscription_id: sub,
            message: "auth-required: members only".into(),
        },
    )
    .await;
    assert_eq!(answered(&req).await, closed("auth-required: members only"));
}

#[tokio::test]
async fn nip11_gives_the_document_or_why_not_and_follows_reconnects() {
    let mut h = harness();
    let relay = demanding(h.relay.clone());
    let key = Keys::generate().public_key();
    let document = relay.nip11();
    assert_eq!(*document.snapshot(), None);
    let request = tokio::time::timeout(BOUND, h.control.documents.recv())
        .await
        .unwrap()
        .unwrap();
    request.complete(Some(json!({"self": key.to_hex()})));
    wait_for(|| document.snapshot().is_some()).await;
    let present = document.snapshot();
    assert_eq!(
        present
            .as_ref()
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .self_key,
        Some(key)
    );

    // A new connection fetches the document again.
    let connection = connect(&mut h.control).await;
    drop(connection);
    let _connection = connect(&mut h.control).await;
    let changed = Keys::generate().public_key();
    tokio::time::timeout(BOUND, h.control.documents.recv())
        .await
        .unwrap()
        .unwrap()
        .complete(Some(json!({"self": changed.to_hex()})));
    wait_for(|| {
        document.snapshot().as_ref().as_ref().is_some_and(|result| {
            result
                .as_ref()
                .is_ok_and(|doc| doc.self_key == Some(changed))
        })
    })
    .await;
}

#[tokio::test]
async fn a_relay_asked_for_again_fetches_its_document_again() {
    let mut h = harness();
    let relay = demanding(h.relay.clone());
    let document = relay.nip11();
    tokio::time::timeout(BOUND, h.control.documents.recv())
        .await
        .unwrap()
        .unwrap()
        .complete(None);
    let first = connect(&mut h.control).await;
    wait_for(|| document.snapshot().is_some()).await;
    drop(relay);
    drop(first);

    let key = Keys::generate().public_key();
    let again = demanding(h.relay.clone());
    let _connection = connect(&mut h.control).await;
    tokio::time::timeout(BOUND, h.control.documents.recv())
        .await
        .expect("the new connection did not fetch the document again")
        .unwrap()
        .complete(Some(json!({"self": key.to_hex()})));
    let current = again.nip11();
    wait_for(|| {
        current
            .snapshot()
            .as_ref()
            .as_ref()
            .is_some_and(|result| result.as_ref().is_ok_and(|doc| doc.self_key == Some(key)))
    })
    .await;
}

#[tokio::test]
async fn a_failed_later_fetch_keeps_the_document() {
    let mut h = harness();
    let relay = demanding(h.relay.clone());
    let key = Keys::generate().public_key();
    let document = relay.nip11();
    tokio::time::timeout(BOUND, h.control.documents.recv())
        .await
        .unwrap()
        .unwrap()
        .complete(Some(json!({"self": key.to_hex()})));
    wait_for(|| document.snapshot().is_some()).await;
    let connection = connect(&mut h.control).await;
    drop(connection);
    let _connection = connect(&mut h.control).await;
    tokio::time::timeout(BOUND, h.control.documents.recv())
        .await
        .unwrap()
        .unwrap()
        .fail("unreachable");
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(matches!(
        document.snapshot().as_ref(),
        Some(Ok(doc)) if doc.self_key == Some(key)
    ));
}

#[tokio::test]
async fn nip11_missing_and_failed_give_the_reason() {
    for (answer, reason) in [
        (
            Ok(None),
            "relay serves no NIP-11 document",
        ),
        (Err("unreachable"), "unreachable"),
    ] {
        let mut h = harness();
        let relay = demanding(h.relay.clone());
        let document = relay.nip11();
        let request = tokio::time::timeout(BOUND, h.control.documents.recv())
            .await
            .unwrap()
            .unwrap();
        match answer {
            Ok(result) => request.complete(result),
            Err(reason) => request.fail(reason),
        }
        wait_for(|| document.snapshot().is_some()).await;
        assert_eq!(*document.snapshot(), Some(Err(reason.to_owned())));
    }
}

#[tokio::test]
async fn holding_only_the_document_keeps_no_connection() {
    let mut h = harness();
    let relay = demanding(h.relay.clone());
    let mut connect_request = tokio::time::timeout(BOUND, h.control.connects.recv())
        .await
        .unwrap()
        .unwrap();
    let document = relay.nip11();
    drop(relay);
    tokio::time::timeout(BOUND, connect_request.cancelled())
        .await
        .expect("the connect attempt outlived every handle");
    assert!(
        tokio::time::timeout(Duration::from_millis(300), h.control.connects.recv())
            .await
            .is_err(),
        "a connection was opened for the document alone"
    );
    drop(document);
}

/// Measures the coverage pass cost in `add_reader` at three open-subscription
/// counts (design decision 2). Run with `--release --ignored --nocapture`.
#[ignore]
#[tokio::test]
async fn add_reader_cost() {
    use std::time::Instant;

    const MEASURE: usize = 1_000;

    for n_open in [10_usize, 100, 1_000] {
        let (transport, mut control) = ChannelTransport::new();
        let context = Relay::new(url(), transport, accepting_events());
        let relay = demanding(context.clone());
        let mut connection = connect(&mut control).await;

        // Open N relay subscriptions of one shape. Different `since` values
        // prevent absorption, so each becomes its own relay subscription.
        let _open_reqs: Vec<crate::Req> = (1..=n_open as u64)
            .map(|i| relay.req([Filter::new().kind(Kind::TextNote).since(Timestamp::from(i))]))
            .collect();

        // Drain all REQ frames written after the debounce flushes them.
        // Completing each write unblocks the relay actor for the next frame.
        while let Ok(Some(write)) =
            tokio::time::timeout(Duration::from_millis(50), connection.writes.recv()).await
        {
            write.complete();
        }

        // Measure 1,000 new single-filter REQs. Each has a unique `since`
        // that no open subscription covers, triggering the full O(N) pass.
        // Dropping immediately keeps the open count stable at N.
        let mut durations = Vec::with_capacity(MEASURE);
        for i in 0..MEASURE {
            let since = Timestamp::from((n_open as u64 + 1 + i as u64) * 1_000_000_000);
            let filter = Filter::new().kind(Kind::TextNote).since(since);
            let t0 = Instant::now();
            let req = relay.req([filter]);
            durations.push(t0.elapsed());
            drop(req);
        }

        durations.sort();
        let p50 = durations[MEASURE / 2];
        let p99 = durations[MEASURE * 99 / 100];
        println!("add_reader_cost: {n_open:>5} open  p50={p50:?}  p99={p99:?}");
    }
}

#[tokio::test]
async fn shutdown_ends_reqs_and_sends() {
    let mut h = harness();
    let relay = demanding(h.relay.clone());
    let mut connection = connect(&mut h.control).await;
    let req = relay.req([Filter::new().kind(Kind::TextNote)]);
    written(&mut connection).await;
    let sending = tokio::spawn(relay.send(note(&Keys::generate(), "late")));
    written(&mut connection).await;
    tokio::time::timeout(BOUND, h.relay.shutdown())
        .await
        .unwrap();
    assert!(req.state().is_closed());
    assert_eq!(sending.await.unwrap(), None);
    let _ = Timestamp::now();
}
