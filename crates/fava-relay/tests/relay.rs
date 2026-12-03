//! `Relay` driven through `fava-transport-mock`'s step-by-step mode: the test accepts each
//! connection, takes each message the relay writes and sends each message the relay receives.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fava_event_model::{EventInput, EventRecorder, EventWithRelays};
use fava_live::Live;
use fava_primitives::{
    Event, EventId, FilterSnapshot, KIND_AUTH, KIND_METADATA, KIND_TEXT_NOTE, PublicKey, RelayUrl,
    Signature, Timestamp,
};
use fava_relay::{
    AuthIdentity, AuthenticationChallenge, AuthenticationDecision, AuthenticationDecisionFuture,
    AuthenticationPolicy, ClientMessage, Connection, DEFAULT_REQ_DEBOUNCE, Decline, Relay,
    RelayAccountMatch, RelayAuthState, RelaySubscription, Req, ReqOptions, ReqProgress, ReqState,
    SendOutcome, TransportError,
};
use fava_signer::{Signer, SignerError, SignerFuture};
use fava_test_support::TestAccount;
use fava_transport_mock::{Connect, MockRelay, MockTransport};
use tokio::sync::{mpsc, oneshot};

use fava_relay::RelayMessage;

fn url() -> RelayUrl {
    RelayUrl::parse("wss://relay.example").unwrap()
}

/// The connection attempts a stepped relay waits on.
struct Dial(MockRelay);

/// A connection attempt the test has not answered. Dropping it refuses the connection.
struct Pending(Connect);

/// What the test hands a [`Pending`] to open the connection.
struct Session;

/// What the relay writes on its connection.
struct Writes(MockRelay);

/// The relay's side of its connection: dropping it ends the connection.
struct Incoming(MockRelay);

impl Dial {
    async fn recv(&mut self) -> Option<Pending> {
        Some(Pending(self.0.next_connect().await))
    }

    fn session(&self) -> (Writes, Incoming, Session) {
        (Writes(self.0.clone()), Incoming(self.0.clone()), Session)
    }
}

impl Pending {
    fn send(self, _: Session) -> Result<(), Session> {
        self.0.accept();
        Ok(())
    }
}

impl Writes {
    /// The next message written, waiting for one. The write is finished, and the relay has run
    /// on from it, when this returns.
    async fn recv(&mut self) -> Option<ClientMessage> {
        let message = self.0.next_write().await.finish();
        for _ in 0..10 {
            tokio::task::yield_now().await;
        }
        Some(message)
    }

    /// The message already written and not taken, if any.
    async fn try_recv(&mut self) -> Option<ClientMessage> {
        tokio::time::timeout(Duration::ZERO, self.recv())
            .await
            .ok()
            .flatten()
    }
}

impl Incoming {
    async fn send(&self, message: Result<RelayMessage, TransportError>) -> Result<(), ()> {
        self.0.reply(message.map_err(|_| ())?).await;
        Ok(())
    }
}

impl Drop for Incoming {
    fn drop(&mut self) {
        self.0.disconnect();
    }
}

fn transport() -> (Arc<MockTransport>, Dial) {
    let transport = MockTransport::new();
    let mock = transport.relay(&url());
    mock.stepped(true);
    (Arc::new(transport), Dial(mock))
}

/// A relay whose connections, writes and replies the test steps through.
fn stepped(input: EventInput) -> (Relay, Dial) {
    let (transport, dial) = transport();
    (Relay::builder(url(), transport, input).build(), dial)
}

fn immediate(record: EventRecorder) -> EventInput {
    EventInput {
        record,
        settled: Arc::new(|task| task()),
    }
}

fn record_sink(records: mpsc::UnboundedSender<EventWithRelays>) -> EventInput {
    immediate(Arc::new(move |record, _| {
        let _ = records.send(record);
    }))
}

fn discarded_records() -> EventInput {
    immediate(Arc::new(|_, _| {}))
}

/// Waits until `live` shows `state`.
async fn reaches(live: &mut Live<Connection>, state: Connection) {
    while *live.snapshot() != state {
        live.changed().await.unwrap();
    }
}

async fn event(content: &str) -> Event {
    TestAccount::new("relay-tests").note(content, 1).await
}

fn parse_id(id: &str) -> Option<u64> {
    id.strip_prefix("fava-")?.parse().ok()
}

#[tokio::test]
async fn nip11_is_cached_on_the_relay_without_connecting() {
    let (relay, dial) = stepped(discarded_records());

    let mut document = relay.nip11();
    assert_eq!(*document.snapshot(), None);
    let request = tokio::time::timeout(Duration::from_secs(1), dial.0.next_document())
        .await
        .unwrap();
    request.answer(Ok(Some(serde_json::json!({"name": "fixture"}))));
    document.changed().await.unwrap();
    assert_eq!(
        document
            .snapshot()
            .as_ref()
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .fields,
        serde_json::json!({"name": "fixture"})
    );
    assert_eq!(dial.0.connects(), 0);
}

#[tokio::test]
async fn nip11_refreshes_on_its_first_connection_and_ignores_a_delayed_fetch() {
    let (relay, mut dial) = stepped(discarded_records());
    let mut document = relay.nip11();
    let lazy = dial.0.next_document().await;

    let request = relay.request(
        vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
        Default::default(),
    );
    let first = dial.recv().await.unwrap();
    let (_writes, _incoming, first_session) = dial.session();
    assert!(first.send(first_session).is_ok());
    let refresh = dial.0.next_document().await;
    refresh.answer(Ok(Some(serde_json::json!({"name": "connected"}))));
    document.changed().await.unwrap();
    lazy.answer(Ok(Some(serde_json::json!({"name": "lazy"}))));
    assert!(
        tokio::time::timeout(Duration::from_millis(50), document.changed())
            .await
            .is_err()
    );
    assert_eq!(
        document
            .snapshot()
            .as_ref()
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .fields,
        serde_json::json!({"name": "connected"})
    );
    drop(request);
}

async fn subscriptions_until(
    live: &mut Live<Arc<[RelaySubscription]>>,
    ready: impl Fn(&[RelaySubscription]) -> bool,
) -> Arc<[RelaySubscription]> {
    tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            let snapshot = (*live.snapshot()).clone();
            if ready(&snapshot) {
                return snapshot;
            }
            live.changed().await.unwrap();
        }
    })
    .await
    .expect("subscriptions did not reach the expected state")
}

#[tokio::test]
async fn subscriptions_follow_requests_holders_progress_and_close() {
    let (relay, mut dial) = stepped(discarded_records());
    let mut subscriptions = relay.subscriptions();
    assert!(subscriptions.snapshot().is_empty());
    // Observing opens nothing.
    assert_eq!(dial.0.connects(), 0);

    let notes = vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)];
    let first = relay.request(notes.clone(), Default::default());
    let second = relay.request(notes.clone(), Default::default());
    let listed = subscriptions_until(&mut subscriptions, |all| {
        all.len() == 1 && all[0].holders == 2
    })
    .await;
    assert_eq!(listed[0].filters, notes);
    assert_eq!(listed[0].progress, ReqProgress::default());
    let id = listed[0].id.clone();

    let (mut written, incoming, connection) = dial.session();
    assert!(dial.recv().await.unwrap().send(connection).is_ok());
    assert!(matches!(
        written.recv().await,
        Some(ClientMessage::Req { subscription_id, .. }) if subscription_id == id
    ));
    let listed = subscriptions_until(&mut subscriptions, |all| {
        all[0].progress.state == ReqState::Active
    })
    .await;
    assert!(!listed[0].progress.eose);

    incoming
        .send(Ok(RelayMessage::Eose {
            subscription_id: id.clone(),
        }))
        .await
        .unwrap();
    subscriptions_until(&mut subscriptions, |all| all[0].progress.eose).await;

    // Moving one holder splits the shared REQ; the other keeps its progress.
    let metadata = vec![FilterSnapshot::new().kind(KIND_METADATA)];
    first.set_filters(metadata.clone());
    // Each write the test takes is one the relay can move on from.
    assert!(matches!(
        written.recv().await,
        Some(ClientMessage::Req { subscription_id, .. }) if subscription_id != id
    ));
    let listed = subscriptions_until(&mut subscriptions, |all| {
        all.len() == 2 && all.iter().all(|one| one.holders == 1)
    })
    .await;
    let kept = listed.iter().find(|one| one.id == id).unwrap();
    assert_eq!(kept.filters, notes);
    assert!(kept.progress.eose);
    let moved = listed.iter().find(|one| one.id != id).unwrap();
    assert_eq!(moved.filters, metadata);
    assert!(!moved.progress.eose);

    drop(second);
    assert!(matches!(
        written.recv().await,
        Some(ClientMessage::Close { subscription_id }) if subscription_id == id
    ));
    subscriptions_until(&mut subscriptions, |all| {
        all.len() == 1 && all[0].filters == metadata
    })
    .await;
    drop(first);
    assert!(matches!(
        written.recv().await,
        Some(ClientMessage::Close { .. })
    ));
    subscriptions_until(&mut subscriptions, |all| all.is_empty()).await;
    drop(incoming);
}

/// How long after `request` the first `REQ` is written on an open connection, on the paused
/// clock, so the answer is the debounce itself.
async fn req_delay(req_debounce: Option<Duration>) -> Duration {
    let (transport, mut dial) = transport();
    let relay = match req_debounce {
        Some(req_debounce) => Relay::builder(url(), transport, discarded_records())
            .req_debounce(req_debounce)
            .build(),
        None => Relay::builder(url(), transport, discarded_records()).build(),
    };
    let started = tokio::time::Instant::now();
    let _first = relay.request(
        vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
        Default::default(),
    );
    let (mut written, _incoming, connection) = dial.session();
    assert!(dial.recv().await.unwrap().send(connection).is_ok());
    assert!(matches!(
        written.recv().await,
        Some(ClientMessage::Req { .. })
    ));
    started.elapsed()
}

#[tokio::test(start_paused = true)]
async fn a_req_waits_the_relays_debounce_before_it_is_written() {
    assert_eq!(req_delay(None).await, DEFAULT_REQ_DEBOUNCE);
    assert_eq!(DEFAULT_REQ_DEBOUNCE, Duration::from_millis(5));
    assert_eq!(req_delay(Some(Duration::ZERO)).await, Duration::ZERO);
    assert_eq!(
        req_delay(Some(Duration::from_secs(60))).await,
        Duration::from_secs(60)
    );
}

#[tokio::test]
async fn send_progress_counts_connections_while_the_send_is_retained() {
    let (relay, mut dial) = stepped(discarded_records());

    let send = relay.send(event("count connections").await, None);
    let _connection = tokio::time::timeout(Duration::from_secs(1), dial.recv())
        .await
        .unwrap()
        .unwrap();

    assert_eq!(send.progress().snapshot().attempts, 1);
}

#[tokio::test]
async fn shared_event_sends_keep_independent_attempt_counts() {
    let (relay, mut dial) = stepped(discarded_records());

    let event = event("shared event").await;
    let first = relay.send(event.clone(), None);
    let _connection = tokio::time::timeout(Duration::from_secs(1), dial.recv())
        .await
        .unwrap()
        .unwrap();
    let second = relay.send(event, None);

    assert_eq!(first.progress().snapshot().attempts, 1);
    assert_eq!(second.progress().snapshot().attempts, 0);
}

#[tokio::test]
async fn shares_demand_reconnects_and_emits_full_records() {
    let (records, mut received) = mpsc::unbounded_channel();
    let (relay, mut dial) = stepped(record_sink(records));

    assert!(
        tokio::time::timeout(Duration::from_millis(20), dial.recv())
            .await
            .is_err()
    );

    let first = event("first").await;
    let first_send = relay.send(first.clone(), None);
    let request = tokio::time::timeout(Duration::from_secs(1), dial.recv())
        .await
        .unwrap()
        .unwrap();
    let (mut writes, incoming, first_session) = dial.session();
    assert!(request.send(first_session).is_ok());
    assert!(
        matches!(writes.recv().await, Some(ClientMessage::Event(written)) if written.id == first.id)
    );

    incoming
        .send(Ok(RelayMessage::Event {
            subscription_id: "read".into(),
            event: first.clone(),
        }))
        .await
        .unwrap();
    let observed = received.recv().await.unwrap();
    assert_eq!(observed.id(), first.id);
    assert_eq!(observed.relays.len(), 1);

    let second = event("second").await;
    let second_send = relay.send(second.clone(), None);
    assert!(
        matches!(writes.recv().await, Some(ClientMessage::Event(written)) if written.id == second.id)
    );
    assert!(
        tokio::time::timeout(Duration::from_millis(20), writes.recv())
            .await
            .is_err()
    );

    drop(incoming);
    let request = tokio::time::timeout(Duration::from_secs(1), dial.recv())
        .await
        .unwrap()
        .unwrap();
    let (mut writes, incoming, second_session) = dial.session();
    assert!(request.send(second_session).is_ok());
    let resent = [writes.recv().await.unwrap(), writes.recv().await.unwrap()]
        .into_iter()
        .map(|message| match message {
            ClientMessage::Event(event) => event.id,
            _ => panic!("relay wrote a non-event"),
        })
        .collect::<BTreeSet<_>>();
    assert_eq!(resent, BTreeSet::from([first.id, second.id]));

    for event in [&first, &second] {
        incoming
            .send(Ok(RelayMessage::Ok {
                event_id: event.id,
                accepted: true,
                message: Some("stored".into()),
            }))
            .await
            .unwrap();
    }
    assert_eq!(
        first_send.await,
        Some(SendOutcome::Accepted {
            message: "stored".into()
        })
    );
    assert_eq!(
        second_send.await,
        Some(SendOutcome::Accepted {
            message: "stored".into()
        })
    );
    let accepted = [
        received.recv().await.unwrap(),
        received.recv().await.unwrap(),
    ];
    assert_eq!(
        accepted
            .into_iter()
            .map(|record| record.id())
            .collect::<BTreeSet<_>>(),
        BTreeSet::from([first.id, second.id])
    );
    drop(incoming);
    assert!(
        tokio::time::timeout(Duration::from_millis(20), dial.recv())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn released_written_send_receives_an_answer_while_another_demand_keeps_the_socket_open() {
    let (records, mut received) = mpsc::unbounded_channel();
    let (relay, mut dial) = stepped(record_sink(records));
    let demand = relay.request(
        vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
        Default::default(),
    );
    let event = event("late answer").await;
    let send = relay.send(event.clone(), None);
    let request = dial.recv().await.unwrap();
    let (mut writes, incoming, session) = dial.session();
    assert!(request.send(session).is_ok());
    // The REQ and the EVENT go out in either order.
    let mut written_event = false;
    while !written_event {
        written_event = matches!(
            writes.recv().await,
            Some(ClientMessage::Event(written)) if written.id == event.id
        );
    }

    drop(send);
    incoming
        .send(Ok(RelayMessage::Ok {
            event_id: event.id,
            accepted: true,
            message: Some("stored".into()),
        }))
        .await
        .unwrap();
    assert_eq!(received.recv().await.unwrap().id(), event.id);
    drop(demand);
    drop(incoming);
    assert!(
        tokio::time::timeout(Duration::from_millis(20), dial.recv())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn released_same_event_reply_ends_on_disconnect_before_another_send_retries() {
    let (relay, mut dial) = stepped(discarded_records());
    let event = event("shared late answer").await;
    let old = relay.send(event.clone(), None);
    let connect = dial.recv().await.unwrap();
    let (mut writes, incoming, first_session) = dial.session();
    assert!(connect.send(first_session).is_ok());
    assert!(
        matches!(writes.recv().await, Some(ClientMessage::Event(written)) if written.id == event.id)
    );

    let other = relay.send(event.clone(), None);
    let old_reply = old.release();
    drop(incoming);

    let reconnect = dial.recv().await.unwrap();
    let (mut writes, incoming, second_session) = dial.session();
    assert!(reconnect.send(second_session).is_ok());
    assert!(
        matches!(writes.recv().await, Some(ClientMessage::Event(written)) if written.id == event.id)
    );
    incoming
        .send(Ok(RelayMessage::Ok {
            event_id: event.id,
            accepted: true,
            message: Some("stored".into()),
        }))
        .await
        .unwrap();

    assert_eq!(
        other.await,
        Some(SendOutcome::Accepted {
            message: "stored".into()
        })
    );
    assert_eq!(old_reply.await, None);
}

#[tokio::test]
async fn request_stays_open_after_eose_and_reports_progress() {
    let (records, _received) = mpsc::unbounded_channel();
    let (relay, mut dial) = stepped(record_sink(records));
    let request = relay.request(
        vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
        Default::default(),
    );
    let connect = tokio::time::timeout(Duration::from_secs(1), dial.recv())
        .await
        .unwrap()
        .unwrap();
    let (mut writes, incoming, session) = dial.session();
    assert!(connect.send(session).is_ok());
    let subscription_id = match writes.recv().await.unwrap() {
        ClientMessage::Req {
            subscription_id, ..
        } => subscription_id,
        message => panic!("expected REQ, got {message:?}"),
    };
    assert_eq!(request.progress().snapshot().state, ReqState::Active);
    incoming
        .send(Ok(RelayMessage::Eose { subscription_id }))
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            if request.progress().snapshot().eose {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(matches!(
        request.progress().snapshot().state,
        ReqState::Active
    ));
    drop(request);
}

type Held = Arc<Mutex<Vec<Box<dyn FnOnce() + Send>>>>;
type Log = Arc<Mutex<Vec<&'static str>>>;

/// An event input standing in for a slow event worker: each event is logged as it arrives, and
/// each settle request is logged and its task held until the test runs it. An event that
/// comes with a continuation holds it too, until the test runs it; the worker accepts the
/// event unless its content is `"rejected"`.
fn held_input() -> (Held, Log, EventInput) {
    let held: Held = Arc::default();
    let log: Log = Arc::default();
    let (events, settles) = (Arc::clone(&log), Arc::clone(&log));
    let (continued, queue) = (Arc::clone(&held), Arc::clone(&held));
    (
        held,
        log,
        EventInput {
            record: Arc::new(move |record, then| {
                events.lock().unwrap().push("event");
                if let Some(then) = then {
                    let rejected = record.event.content == "rejected";
                    continued.lock().unwrap().push(Box::new(move || {
                        then((!rejected).then_some(record.event));
                    }));
                }
            }),
            settled: Arc::new(move |task| {
                settles.lock().unwrap().push("settle");
                queue.lock().unwrap().push(task);
            }),
        },
    )
}

struct HeldSession {
    relay: Relay,
    request: Req,
    held: Held,
    log: Log,
    subscription_id: String,
    incoming: Incoming,
    writes: Writes,
}

async fn held_session() -> HeldSession {
    held_session_with(ReqOptions::default()).await
}

async fn held_session_with(hooks: ReqOptions) -> HeldSession {
    let (held, log, input) = held_input();
    let (relay, mut dial) = stepped(input);
    let request = relay.request(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)], hooks);
    let connect = dial.recv().await.unwrap();
    let (mut writes, incoming, session) = dial.session();
    assert!(connect.send(session).is_ok());
    let ClientMessage::Req {
        subscription_id, ..
    } = writes.recv().await.unwrap()
    else {
        panic!("expected REQ");
    };
    HeldSession {
        relay,
        request,
        held,
        log,
        subscription_id,
        incoming,
        writes,
    }
}

/// Runs the oldest held task, waiting for one.
async fn run_next(held: &Held) {
    let task = held_task(held).await;
    task();
}

async fn held_task(held: &Held) -> Box<dyn FnOnce() + Send> {
    // The message has been read once its settle task is held.
    while held.lock().unwrap().is_empty() {
        tokio::task::yield_now().await;
    }
    held.lock().unwrap().remove(0)
}

#[tokio::test]
async fn eose_is_applied_only_after_the_events_before_it_settle() {
    let session = held_session().await;
    let progress = session.request.progress();
    let id = session.subscription_id.clone();
    for _ in 0..2 {
        session
            .incoming
            .send(Ok(RelayMessage::Event {
                subscription_id: id.clone(),
                event: event("before eose").await,
            }))
            .await
            .unwrap();
    }
    session
        .incoming
        .send(Ok(RelayMessage::Eose {
            subscription_id: id,
        }))
        .await
        .unwrap();
    let task = held_task(&session.held).await;
    // Both events reached the event input before the EOSE asked to be ordered after them.
    assert_eq!(*session.log.lock().unwrap(), ["event", "event", "settle"]);
    assert!(!progress.snapshot().eose);
    task();
    assert!(progress.snapshot().eose);
}

type Heard = Arc<Mutex<Vec<String>>>;

/// Hooks that write what they hear into one list.
fn listening() -> (Heard, ReqOptions) {
    let heard = Heard::default();
    let (seen, eose, closed) = (Arc::clone(&heard), Arc::clone(&heard), Arc::clone(&heard));
    (
        heard,
        ReqOptions {
            groupable: true,
            on_event_seen: Some(Arc::new(move |event| {
                seen.lock().unwrap().push(format!("seen {}", event.id));
            })),
            on_eose: Some(Arc::new(move || eose.lock().unwrap().push("eose".into()))),
            on_closed: Some(Arc::new(move |message| {
                closed.lock().unwrap().push(format!("closed {message}"));
            })),
            auth: None,
        },
    )
}

async fn send_message(session: &HeldSession, message: RelayMessage) {
    session.incoming.send(Ok(message)).await.unwrap();
}

#[tokio::test]
async fn every_valid_event_frame_on_the_subscription_is_heard_after_the_worker_handled_it() {
    let (heard, hooks) = listening();
    let session = held_session_with(hooks).await;
    let id = session.subscription_id.clone();
    let account = TestAccount::new("relay-tests");
    let (first, second) = (account.note("one", 1).await, account.note("two", 2).await);
    let ids = [first.id, second.id, first.id];
    // An event on another subscription is not this request's.
    send_message(
        &session,
        RelayMessage::Event {
            subscription_id: "other".into(),
            event: account.note("elsewhere", 3).await,
        },
    )
    .await;
    for event in [first.clone(), second, first] {
        send_message(
            &session,
            RelayMessage::Event {
                subscription_id: id.clone(),
                event,
            },
        )
        .await;
    }
    for _ in 0..3 {
        run_next(&session.held).await;
    }
    assert_eq!(
        *heard.lock().unwrap(),
        ids.map(|id| format!("seen {id}")),
        "repeats included, in arrival order"
    );
    assert_eq!(
        *session.log.lock().unwrap(),
        ["event", "event", "event", "event"],
        "one send per frame (the other subscription's included): no settle task"
    );
}

#[tokio::test]
async fn a_rejected_event_frame_is_not_heard() {
    let (heard, hooks) = listening();
    let session = held_session_with(hooks).await;
    let account = TestAccount::new("relay-tests");
    let (rejected, kept) = (
        account.note("rejected", 1).await,
        account.note("kept", 2).await,
    );
    for event in [rejected, kept.clone()] {
        send_message(
            &session,
            RelayMessage::Event {
                subscription_id: session.subscription_id.clone(),
                event,
            },
        )
        .await;
    }
    for _ in 0..2 {
        run_next(&session.held).await;
    }
    assert_eq!(*heard.lock().unwrap(), [format!("seen {}", kept.id)]);
}

#[tokio::test]
async fn a_frame_with_no_listener_passes_no_continuation() {
    let session = held_session().await;
    send_message(
        &session,
        RelayMessage::Event {
            subscription_id: session.subscription_id.clone(),
            event: event("nobody listens").await,
        },
    )
    .await;
    while session.log.lock().unwrap().is_empty() {
        tokio::task::yield_now().await;
    }
    assert!(session.held.lock().unwrap().is_empty());
}

#[tokio::test]
async fn an_event_frame_queued_across_a_reconnect_is_still_heard() {
    let (heard, hooks) = listening();
    let session = held_session_with(hooks).await;
    send_message(
        &session,
        RelayMessage::Event {
            subscription_id: session.subscription_id.clone(),
            event: event("queued").await,
        },
    )
    .await;
    let task = held_task(&session.held).await;
    let HeldSession {
        request,
        incoming,
        writes,
        ..
    } = session;
    drop(incoming);
    drop(writes);
    while request.progress().snapshot().state != ReqState::Pending {
        tokio::task::yield_now().await;
    }
    task();
    assert_eq!(heard.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn eose_and_closed_reach_their_hooks_after_the_progress_is_set() {
    let (heard, mut hooks) = listening();
    // Each hook records the progress it reads when it runs.
    let read: Arc<Mutex<Option<Live<ReqProgress>>>> = Arc::default();
    let (at_eose, eose_heard) = (Arc::clone(&read), Arc::clone(&heard));
    hooks.on_eose = Some(Arc::new(move || {
        let eose = at_eose.lock().unwrap().as_ref().unwrap().snapshot().eose;
        eose_heard
            .lock()
            .unwrap()
            .push(format!("eose, reads eose {eose}"));
    }));
    let (at_closed, closed_heard) = (Arc::clone(&read), Arc::clone(&heard));
    hooks.on_closed = Some(Arc::new(move |message| {
        let state = at_closed
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .snapshot()
            .state
            .clone();
        closed_heard
            .lock()
            .unwrap()
            .push(format!("closed {message}, reads {state:?}"));
    }));
    let session = held_session_with(hooks).await;
    let progress = session.request.progress();
    *read.lock().unwrap() = Some(progress.clone());
    let id = session.subscription_id.clone();
    send_message(
        &session,
        RelayMessage::Eose {
            subscription_id: id.clone(),
        },
    )
    .await;
    let task = held_task(&session.held).await;
    assert!(heard.lock().unwrap().is_empty());
    task();
    assert_eq!(*heard.lock().unwrap(), ["eose, reads eose true"]);

    send_message(
        &session,
        RelayMessage::Closed {
            subscription_id: id,
            message: "auth-required".into(),
        },
    )
    .await;
    run_next(&session.held).await;
    assert_eq!(
        *heard.lock().unwrap(),
        [
            "eose, reads eose true",
            "closed auth-required, reads Closed(\"auth-required\")"
        ]
    );
}

#[tokio::test]
async fn a_hook_runs_with_no_relay_lock_held() {
    let (_, mut hooks) = listening();
    let session_relay: Arc<Mutex<Option<Relay>>> = Arc::default();
    let relay_for_hook = Arc::clone(&session_relay);
    hooks.on_eose = Some(Arc::new(move || {
        let relay = relay_for_hook.lock().unwrap().clone().unwrap();
        // Opening a request takes the relay's locks.
        drop(relay.request(
            vec![FilterSnapshot::new().kind(KIND_METADATA)],
            Default::default(),
        ));
    }));
    let session = held_session_with(hooks).await;
    *session_relay.lock().unwrap() = Some(session.relay.clone());
    send_message(
        &session,
        RelayMessage::Eose {
            subscription_id: session.subscription_id.clone(),
        },
    )
    .await;
    run_next(&session.held).await;
}

#[tokio::test]
async fn a_late_joiner_hears_eose_once_settled_and_only_later_frames() {
    let session = held_session().await;
    let id = session.subscription_id.clone();
    send_message(
        &session,
        RelayMessage::Event {
            subscription_id: id.clone(),
            event: event("before the join").await,
        },
    )
    .await;
    send_message(
        &session,
        RelayMessage::Eose {
            subscription_id: id.clone(),
        },
    )
    .await;
    run_next(&session.held).await;
    assert!(session.request.progress().snapshot().eose);

    let (heard, hooks) = listening();
    let late = session
        .relay
        .request(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)], hooks);
    assert!(
        late.progress().snapshot().eose,
        "joined at the current facts"
    );
    assert!(heard.lock().unwrap().is_empty(), "ordered after the worker");
    run_next(&session.held).await;
    assert_eq!(*heard.lock().unwrap(), ["eose"]);

    let later = event("after the join").await;
    send_message(
        &session,
        RelayMessage::Event {
            subscription_id: id,
            event: later.clone(),
        },
    )
    .await;
    run_next(&session.held).await;
    assert_eq!(
        *heard.lock().unwrap(),
        ["eose".to_string(), format!("seen {}", later.id)]
    );
}

#[tokio::test]
async fn a_late_joiners_eose_is_dropped_when_the_connection_ends_before_it_settles() {
    let session = held_session().await;
    send_message(
        &session,
        RelayMessage::Eose {
            subscription_id: session.subscription_id.clone(),
        },
    )
    .await;
    run_next(&session.held).await;
    let (heard, hooks) = listening();
    let late = session
        .relay
        .request(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)], hooks);
    let task = held_task(&session.held).await;
    let HeldSession {
        request,
        incoming,
        writes,
        ..
    } = session;
    drop(incoming);
    drop(writes);
    while request.progress().snapshot().state != ReqState::Pending {
        tokio::task::yield_now().await;
    }
    task();
    assert!(heard.lock().unwrap().is_empty());
    drop(late);
}

/// Release-only diagnostic: the reader's cost per `EVENT` frame, with and without an
/// `on_event_seen` hook. The sink runs inline and calls the continuation, so the difference
/// is the lookup of the demands' hooks, the boxed continuation and the hook call itself. The
/// frames are sent through the mock while the reader runs, so the clock covers both.
/// `tools/bazelw test -c opt //crates/fava-relay:integration --test_arg=event_seen_cost --test_arg=--ignored --test_arg=--nocapture`
#[tokio::test(flavor = "multi_thread")]
#[ignore = "release-only diagnostic; run alone"]
async fn event_seen_cost_per_frame() {
    const FRAMES: usize = 400_000;
    let note = event("measured").await;
    for round in 0..3 {
        for hooked in [false, true] {
            let received = Arc::new(AtomicUsize::new(0));
            let sink = Arc::clone(&received);
            let (relay, mut dial) = stepped(EventInput {
                record: Arc::new(move |record, then| {
                    sink.fetch_add(1, Ordering::Relaxed);
                    if let Some(then) = then {
                        then(Some(record.event));
                    }
                }),
                settled: Arc::new(|task| task()),
            });
            let seen = Arc::new(AtomicUsize::new(0));
            let counted = Arc::clone(&seen);
            let request = relay.request(
                vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
                ReqOptions {
                    on_event_seen: hooked.then(|| {
                        Arc::new(move |_: &Arc<Event>| {
                            counted.fetch_add(1, Ordering::Relaxed);
                        }) as _
                    }),
                    ..ReqOptions::default()
                },
            );
            let connect = dial.recv().await.unwrap();
            let (mut writes, incoming, session) = dial.session();
            assert!(connect.send(session).is_ok());
            // The first request of a relay is `fava-1`.
            assert!(matches!(
                writes.recv().await,
                Some(ClientMessage::Req { .. })
            ));
            let started = std::time::Instant::now();
            for _ in 0..FRAMES {
                incoming
                    .send(Ok(RelayMessage::Event {
                        subscription_id: "fava-1".into(),
                        event: note.clone(),
                    }))
                    .await
                    .unwrap();
            }
            let wanted = if hooked { &seen } else { &received };
            while wanted.load(Ordering::Relaxed) < FRAMES {
                tokio::task::yield_now().await;
            }
            let elapsed = started.elapsed();
            if hooked {
                assert_eq!(seen.load(Ordering::Relaxed), FRAMES);
            }
            println!(
                "round {round} on_event_seen {}: {:.0} ns/frame ({FRAMES} frames, {elapsed:?})",
                if hooked { "on " } else { "off" },
                elapsed.as_nanos() as f64 / FRAMES as f64
            );
            drop(request);
        }
    }
}

#[tokio::test]
async fn a_request_that_is_not_groupable_joins_nothing_and_nothing_joins_it() {
    let mut session = held_session().await;
    let notes = vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)];
    let alone = session.relay.request(
        notes.clone(),
        ReqOptions {
            groupable: false,
            ..ReqOptions::default()
        },
    );
    let ClientMessage::Req {
        subscription_id: own,
        ..
    } = session.writes.recv().await.unwrap()
    else {
        panic!("expected a REQ of its own");
    };
    assert_ne!(own, session.subscription_id);
    // An ordinary equal request joins the first subscription, not the exclusive one.
    let joined = session.relay.request(notes.clone(), Default::default());
    let listed = session.relay.subscriptions().snapshot();
    let holders = |id: &str| listed.iter().find(|s| s.id == id).map(|s| s.holders);
    assert_eq!(holders(&session.subscription_id), Some(2));
    assert_eq!(holders(&own), Some(1));
    // A refilter back and forth stays exclusive.
    alone.set_filters(vec![FilterSnapshot::new().kind(KIND_METADATA)]);
    alone.set_filters(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)]);
    let listed = session.relay.subscriptions().snapshot();
    let exclusive = listed
        .iter()
        .find(|s| s.holders == 1 && s.filters == notes)
        .map(|s| s.id.clone())
        .unwrap();
    assert_ne!(exclusive, session.subscription_id);
    // With the exclusive subscription the only equal one open, a new request still does not
    // join it.
    drop(joined);
    drop(session.request);
    let third = session.relay.request(notes, Default::default());
    let listed = session.relay.subscriptions().snapshot();
    assert_eq!(
        listed.iter().find(|s| s.id == exclusive).map(|s| s.holders),
        Some(1)
    );
    drop((alone, third));
}

#[tokio::test]
async fn a_request_that_is_not_groupable_is_not_merged_on_reconnect() {
    let (relay, mut dial) = stepped(discarded_records());
    let filters = vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)];
    let shared = relay.request(filters.clone(), Default::default());
    let alone = relay.request(
        filters,
        ReqOptions {
            groupable: false,
            ..ReqOptions::default()
        },
    );
    let connect = dial.recv().await.unwrap();
    let (mut first_writes, incoming, first_session) = dial.session();
    assert!(connect.send(first_session).is_ok());
    // A write in flight would hold the relay back from noticing the connection end.
    for _ in 0..2 {
        assert!(matches!(
            first_writes.recv().await,
            Some(ClientMessage::Req { .. })
        ));
    }
    drop(incoming);
    let reconnect = dial.recv().await.unwrap();
    let (mut writes, _incoming, second_session) = dial.session();
    assert!(reconnect.send(second_session).is_ok());
    for _ in 0..2 {
        let written = tokio::time::timeout(Duration::from_secs(1), writes.recv()).await;
        assert!(
            matches!(written, Ok(Some(ClientMessage::Req { .. }))),
            "a REQ per request after the reconnect"
        );
    }
    let listed = relay.subscriptions().snapshot();
    assert_eq!(listed.len(), 2);
    assert!(listed.iter().all(|s| s.holders == 1));
    drop((shared, alone));
}

#[tokio::test]
async fn a_closed_request_is_not_joined() {
    let mut session = held_session().await;
    let id = session.subscription_id.clone();
    send_message(
        &session,
        RelayMessage::Closed {
            subscription_id: id.clone(),
            message: "auth-required".into(),
        },
    )
    .await;
    run_next(&session.held).await;
    let (heard, hooks) = listening();
    let second = session
        .relay
        .request(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)], hooks);
    assert_eq!(second.progress().snapshot().state, ReqState::Pending);
    let ClientMessage::Req {
        subscription_id, ..
    } = session.writes.recv().await.unwrap()
    else {
        panic!("expected a REQ of its own");
    };
    assert_ne!(subscription_id, id);
    assert!(heard.lock().unwrap().is_empty());
}

#[tokio::test]
async fn closed_is_applied_only_after_the_events_before_it_settle() {
    let session = held_session().await;
    let progress = session.request.progress();
    let id = session.subscription_id.clone();
    session
        .incoming
        .send(Ok(RelayMessage::Event {
            subscription_id: id.clone(),
            event: event("before closed").await,
        }))
        .await
        .unwrap();
    session
        .incoming
        .send(Ok(RelayMessage::Closed {
            subscription_id: id,
            message: "auth-required".into(),
        }))
        .await
        .unwrap();
    let task = held_task(&session.held).await;
    assert_eq!(*session.log.lock().unwrap(), ["event", "settle"]);
    assert_eq!(progress.snapshot().state, ReqState::Active);
    task();
    assert_eq!(
        progress.snapshot().state,
        ReqState::Closed("auth-required".into())
    );
}

#[tokio::test]
async fn an_eose_that_settles_after_a_reconnect_is_dropped() {
    let session = held_session().await;
    session
        .incoming
        .send(Ok(RelayMessage::Eose {
            subscription_id: session.subscription_id.clone(),
        }))
        .await
        .unwrap();
    let task = held_task(&session.held).await;
    // The connection ends before the held task runs.
    let HeldSession {
        request,
        incoming,
        writes,
        ..
    } = session;
    drop(incoming);
    drop(writes);
    while request.progress().snapshot().state != ReqState::Pending {
        tokio::task::yield_now().await;
    }
    task();
    assert_eq!(*request.progress().snapshot(), ReqProgress::default());
}

#[tokio::test]
async fn an_eose_that_settles_after_the_last_holder_left_does_not_reach_a_new_holder() {
    let mut session = held_session().await;
    session
        .incoming
        .send(Ok(RelayMessage::Eose {
            subscription_id: session.subscription_id.clone(),
        }))
        .await
        .unwrap();
    let task = held_task(&session.held).await;
    // The last holder leaves and an equal request joins before the relay writes anything.
    drop(session.request);
    let rejoined = session.relay.request(
        vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
        Default::default(),
    );
    let ClientMessage::Req {
        subscription_id: new_id,
        ..
    } = session.writes.recv().await.unwrap()
    else {
        panic!("the replacement REQ goes out first");
    };
    assert!(matches!(
        session.writes.recv().await,
        Some(ClientMessage::Close { subscription_id }) if subscription_id == session.subscription_id
    ));
    // The new holder gets its own subscription id, so the old EOSE has nothing to mark.
    assert_ne!(new_id, session.subscription_id);
    task();
    assert_eq!(
        *rejoined.progress().snapshot(),
        ReqProgress {
            state: ReqState::Active,
            eose: false,
        }
    );
}

#[tokio::test]
async fn refiltering_one_shared_request_keeps_the_other_on_its_old_wire_id() {
    let (records, _received) = mpsc::unbounded_channel();
    let (relay, mut dial) = stepped(record_sink(records));
    let first = relay.request(
        vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
        Default::default(),
    );
    let second = relay.request(
        vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
        Default::default(),
    );
    let connect = dial.recv().await.unwrap();
    let (mut writes, _incoming, session) = dial.session();
    assert!(connect.send(session).is_ok());
    let old_id = match writes.recv().await.unwrap() {
        ClientMessage::Req {
            subscription_id, ..
        } => subscription_id,
        message => panic!("expected REQ, got {message:?}"),
    };
    assert!(
        tokio::time::timeout(Duration::from_millis(20), writes.recv())
            .await
            .is_err()
    );

    first.set_filters(vec![FilterSnapshot::new().kind(KIND_METADATA)]);

    assert!(
        matches!(writes.recv().await, Some(ClientMessage::Req { subscription_id, filters }) if subscription_id != old_id && filters == vec![FilterSnapshot::new().kind(KIND_METADATA)])
    );
    assert!(
        tokio::time::timeout(Duration::from_millis(20), writes.recv())
            .await
            .is_err()
    );
    drop(second);
    assert!(
        matches!(writes.recv().await, Some(ClientMessage::Close { subscription_id }) if subscription_id == old_id)
    );
}

#[tokio::test]
async fn closed_request_is_not_restarted_by_an_unrelated_send() {
    let (records, _received) = mpsc::unbounded_channel();
    let (relay, mut dial) = stepped(record_sink(records));
    let request = relay.request(
        vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
        Default::default(),
    );
    let connect = dial.recv().await.unwrap();
    let (mut writes, incoming, session) = dial.session();
    assert!(connect.send(session).is_ok());
    let subscription_id = match writes.recv().await.unwrap() {
        ClientMessage::Req {
            subscription_id, ..
        } => subscription_id,
        message => panic!("expected REQ, got {message:?}"),
    };
    incoming
        .send(Ok(RelayMessage::Closed {
            subscription_id,
            message: "closed".into(),
        }))
        .await
        .unwrap();
    tokio::task::yield_now().await;
    assert!(matches!(
        request.progress().snapshot().state,
        ReqState::Closed(_)
    ));

    let sent = relay.send(event("other work").await, None);
    assert!(matches!(writes.recv().await, Some(ClientMessage::Event(_))));
    assert!(
        tokio::time::timeout(Duration::from_millis(20), writes.recv())
            .await
            .is_err()
    );
    drop(sent);
}

#[tokio::test]
async fn equal_requests_are_one_request_after_a_reconnect() {
    let (relay, mut dial) = stepped(discarded_records());
    let filters = vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)];
    let a = relay.request(filters.clone(), Default::default());
    let connect = dial.recv().await.unwrap();
    let (mut writes, incoming, first_session) = dial.session();
    assert!(connect.send(first_session).is_ok());
    let closed_id = match writes.recv().await.unwrap() {
        ClientMessage::Req {
            subscription_id, ..
        } => subscription_id,
        message => panic!("expected REQ, got {message:?}"),
    };
    incoming
        .send(Ok(RelayMessage::Closed {
            subscription_id: closed_id,
            message: "closed".into(),
        }))
        .await
        .unwrap();
    while !matches!(a.progress().snapshot().state, ReqState::Closed(_)) {
        tokio::task::yield_now().await;
    }
    // An equal request opens its own subscription: the closed one is never joined.
    let b = relay.request(filters, Default::default());
    assert!(matches!(
        writes.recv().await,
        Some(ClientMessage::Req { .. })
    ));
    assert_eq!(relay.subscriptions().snapshot().len(), 2);

    drop(incoming);
    let reconnect = dial.recv().await.unwrap();
    let (mut writes, _incoming, second_session) = dial.session();
    assert!(reconnect.send(second_session).is_ok());
    assert!(matches!(
        writes.recv().await,
        Some(ClientMessage::Req { .. })
    ));
    assert!(
        tokio::time::timeout(Duration::from_millis(50), writes.recv())
            .await
            .is_err()
    );
    let listed = relay.subscriptions().snapshot();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].holders, 2);
    drop((a, b));
}

#[tokio::test]
async fn dropping_the_last_request_writes_close_while_an_event_keeps_the_socket_open() {
    let (records, _received) = mpsc::unbounded_channel();
    let (relay, mut dial) = stepped(record_sink(records));
    let request = relay.request(
        vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
        Default::default(),
    );
    let connect = dial.recv().await.unwrap();
    let (mut writes, _incoming, session) = dial.session();
    assert!(connect.send(session).is_ok());
    let subscription_id = match writes.recv().await.unwrap() {
        ClientMessage::Req {
            subscription_id, ..
        } => subscription_id,
        message => panic!("expected REQ, got {message:?}"),
    };
    let send = relay.send(event("keeps socket open").await, None);
    assert!(matches!(writes.recv().await, Some(ClientMessage::Event(_))));
    drop(request);
    assert!(
        matches!(writes.recv().await, Some(ClientMessage::Close { subscription_id: closed }) if closed == subscription_id)
    );
    drop(send);
}

#[tokio::test]
async fn refilter_during_a_write_closes_the_written_old_request_then_sends_the_new_one() {
    let (records, _received) = mpsc::unbounded_channel();
    let (relay, mut dial) = stepped(record_sink(records));
    let request = relay.request(
        vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
        Default::default(),
    );
    let connect = dial.recv().await.unwrap();
    let (mut writes, _incoming, session) = dial.session();
    assert!(connect.send(session).is_ok());
    // The old REQ's write stays in flight until the test finishes it.
    let old_write = dial.0.next_write().await;
    let ClientMessage::Req {
        subscription_id: old_id,
        ..
    } = old_write.message().clone()
    else {
        panic!("expected REQ");
    };
    request.set_filters(vec![FilterSnapshot::new().kind(KIND_METADATA)]);
    old_write.finish();
    assert!(
        matches!(writes.recv().await, Some(ClientMessage::Req { subscription_id, filters }) if subscription_id != old_id && filters == vec![FilterSnapshot::new().kind(KIND_METADATA)])
    );
    assert!(
        matches!(writes.recv().await, Some(ClientMessage::Close { subscription_id }) if subscription_id == old_id)
    );
}

#[tokio::test]
async fn disconnect_resets_active_eose_to_pending() {
    let (records, _received) = mpsc::unbounded_channel();
    let (relay, mut dial) = stepped(record_sink(records));
    let request = relay.request(
        vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
        Default::default(),
    );
    let connect = dial.recv().await.unwrap();
    let (mut writes, incoming, session) = dial.session();
    assert!(connect.send(session).is_ok());
    let subscription_id = match writes.recv().await.unwrap() {
        ClientMessage::Req {
            subscription_id, ..
        } => subscription_id,
        message => panic!("expected REQ, got {message:?}"),
    };
    incoming
        .send(Ok(RelayMessage::Eose { subscription_id }))
        .await
        .unwrap();
    tokio::task::yield_now().await;
    assert!(request.progress().snapshot().eose);
    drop(incoming);
    dial.recv().await.unwrap();
    assert_eq!(*request.progress().snapshot(), ReqProgress::default());
}

#[tokio::test]
async fn connection_stays_disconnected_while_merely_observed_with_no_demand() {
    let (relay, mut dial) = stepped(discarded_records());

    let connection = relay.connection();

    assert_eq!(*connection.snapshot(), Connection::Disconnected);
    assert!(
        tokio::time::timeout(Duration::from_millis(20), dial.recv())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn connection_is_retrying_after_a_failed_attempt() {
    let (relay, mut dial) = stepped(discarded_records());
    let request = relay.request(
        vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
        Default::default(),
    );
    let mut connection = relay.connection();

    drop(dial.recv().await.unwrap());
    reaches(&mut connection, Connection::Retrying).await;

    let (mut writes, _incoming, retry_session) = dial.session();
    assert!(dial.recv().await.unwrap().send(retry_session).is_ok());
    reaches(&mut connection, Connection::Connected).await;
    assert!(matches!(
        writes.recv().await,
        Some(ClientMessage::Req { .. })
    ));

    drop(request);
    assert!(matches!(
        writes.recv().await,
        Some(ClientMessage::Close { .. })
    ));
    reaches(&mut connection, Connection::Disconnected).await;
}

#[tokio::test]
async fn connection_goes_through_connecting_across_a_reconnect() {
    let (relay, mut dial) = stepped(discarded_records());
    let request = relay.request(
        vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
        Default::default(),
    );
    let mut connection = relay.connection();

    let first = dial.recv().await.unwrap();
    assert_eq!(*connection.snapshot(), Connection::Connecting);
    let (mut writes, incoming, first_session) = dial.session();
    assert!(first.send(first_session).is_ok());
    reaches(&mut connection, Connection::Connected).await;
    assert!(matches!(
        writes.recv().await,
        Some(ClientMessage::Req { .. })
    ));

    drop(incoming);
    reaches(&mut connection, Connection::Connecting).await;

    let second = dial.recv().await.unwrap();
    let (_writes, _incoming, second_session) = dial.session();
    assert!(second.send(second_session).is_ok());
    reaches(&mut connection, Connection::Connected).await;

    drop(request);
}

#[tokio::test]
async fn connect_error_holds_the_last_failure_until_a_connection_opens() {
    let (relay, mut dial) = stepped(discarded_records());
    let mut connect_error = relay.connect_error();
    assert!(connect_error.snapshot().is_none());
    let request = relay.request(
        vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
        Default::default(),
    );

    // Dropping the attempt refuses the connection.
    drop(dial.recv().await.unwrap());
    connect_error.changed().await.unwrap();
    assert_eq!(
        connect_error
            .snapshot()
            .as_ref()
            .as_ref()
            .unwrap()
            .to_string(),
        "connection refused"
    );

    // The same error on the next attempt does not notify again.
    let first_failure = connect_error.snapshot();
    drop(dial.recv().await.unwrap());
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(Arc::ptr_eq(&first_failure, &connect_error.snapshot()));

    let (mut writes, incoming, session) = dial.session();
    assert!(dial.recv().await.unwrap().send(session).is_ok());
    connect_error.changed().await.unwrap();
    assert!(connect_error.snapshot().is_none());
    reaches(&mut relay.connection(), Connection::Connected).await;
    assert!(matches!(
        writes.recv().await,
        Some(ClientMessage::Req { .. })
    ));

    // A session ending is not a connection attempt failing.
    drop(incoming);
    let second = dial.recv().await.unwrap();
    assert!(connect_error.snapshot().is_none());

    // A failed attempt after a session ended is recorded.
    drop(second);
    connect_error.changed().await.unwrap();
    assert!(connect_error.snapshot().is_some());

    drop(request);
}

#[tokio::test]
async fn reconnect_waits_grow_after_failures_and_reset_after_a_success() {
    let (relay, mut dial) = stepped(discarded_records());
    let request = relay.request(
        vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
        Default::default(),
    );
    let ms = Duration::from_millis;

    // Failed attempts: 200 ms, then 400 ms.
    let first = dial.recv().await.unwrap();
    let failed_at = std::time::Instant::now();
    drop(first);
    let second = dial.recv().await.unwrap();
    assert!(failed_at.elapsed() >= ms(200));
    let failed_at = std::time::Instant::now();
    drop(second);
    let third = dial.recv().await.unwrap();
    assert!(failed_at.elapsed() >= ms(400));

    // A success resets the count; a dropped connection waits 100 ms,
    // and a failure right after waits 200 ms again.
    let (mut writes, incoming, session) = dial.session();
    assert!(third.send(session).is_ok());
    reaches(&mut relay.connection(), Connection::Connected).await;
    assert!(matches!(
        writes.recv().await,
        Some(ClientMessage::Req { .. })
    ));
    let dropped_at = std::time::Instant::now();
    drop(incoming);
    let fourth = dial.recv().await.unwrap();
    let waited = dropped_at.elapsed();
    assert!(waited >= ms(100) && waited < ms(200), "{waited:?}");
    let failed_at = std::time::Instant::now();
    drop(fourth);
    let _fifth = dial.recv().await.unwrap();
    let waited = failed_at.elapsed();
    assert!(waited >= ms(200) && waited < ms(400), "{waited:?}");

    drop(request);
}

fn key(n: u8) -> PublicKey {
    PublicKey::from_byte_array([n; 32])
}

fn notes_by(authors: &[u8]) -> Vec<FilterSnapshot> {
    vec![
        FilterSnapshot::new()
            .kind(KIND_TEXT_NOTE)
            .authors(authors.iter().map(|n| key(*n))),
    ]
}

/// A relay with a connection already open, a `Req` that keeps it open, and what it writes.
async fn open_relay() -> (Relay, Req, Writes, Incoming) {
    let (relay, mut dial) = stepped(discarded_records());
    // Demand that keeps the connection open without being a note request.
    let keeper = relay.request(
        vec![FilterSnapshot::new().kind(KIND_METADATA)],
        Default::default(),
    );
    let (mut writes, incoming, connection) = dial.session();
    assert!(dial.recv().await.unwrap().send(connection).is_ok());
    assert!(matches!(
        writes.recv().await,
        Some(ClientMessage::Req { .. })
    ));
    (relay, keeper, writes, incoming)
}

async fn next_req(writes: &mut Writes) -> (String, Vec<FilterSnapshot>) {
    let written = tokio::time::timeout(Duration::from_secs(5), writes.recv())
        .await
        .expect("no message was written");
    match written {
        Some(ClientMessage::Req {
            subscription_id,
            filters,
        }) => (subscription_id, filters),
        other => panic!("expected REQ, got {other:?}"),
    }
}

/// The next message written, which must be a `CLOSE`: its subscription id.
async fn next_close(writes: &mut Writes) -> String {
    let written = tokio::time::timeout(Duration::from_secs(5), writes.recv())
        .await
        .expect("no message was written");
    match written {
        Some(ClientMessage::Close { subscription_id }) => subscription_id,
        other => panic!("expected CLOSE, got {other:?}"),
    }
}

async fn nothing_written(writes: &mut Writes) {
    assert!(
        tokio::time::timeout(Duration::from_millis(60), writes.recv())
            .await
            .is_err(),
        "nothing should have been written"
    );
}

fn held_by(relay: &Relay, id: &str) -> Option<usize> {
    relay
        .subscriptions()
        .snapshot()
        .iter()
        .find(|one| one.id == id)
        .map(|one| one.holders)
}

/// Lets the relay task run until it waits again.
async fn let_the_relay_task_run() {
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
}

#[tokio::test]
async fn requests_inside_the_debounce_on_an_open_connection_become_one() {
    let (relay, _keeper, mut writes, _incoming) = open_relay().await;
    let _a = relay.request(notes_by(&[1]), Default::default());
    let_the_relay_task_run().await;
    // With a debounce of 0 ms the relay task writes `a` alone at this point.
    let _b = relay.request(notes_by(&[2]), Default::default());
    let _c = relay.request(notes_by(&[3]), Default::default());
    let (_, filters) = next_req(&mut writes).await;
    assert_eq!(filters, notes_by(&[1, 2, 3]));
    nothing_written(&mut writes).await;
}

#[tokio::test]
async fn requests_made_before_the_connection_opens_become_one() {
    let (relay, mut dial) = stepped(discarded_records());
    let first = relay.request(notes_by(&[1]), Default::default());
    let second = relay.request(notes_by(&[1, 2]), Default::default());
    let third = relay.request(notes_by(&[3]), Default::default());
    let (mut writes, _incoming, connection) = dial.session();
    assert!(dial.recv().await.unwrap().send(connection).is_ok());
    let (id, filters) = next_req(&mut writes).await;
    assert_eq!(filters, notes_by(&[1, 2, 3]), "a,b + a,b,c = a,b,c");
    nothing_written(&mut writes).await;
    assert_eq!(held_by(&relay, &id), Some(3));
    drop((first, second, third));
}

// The debounce is on the tokio test clock: yielding does not advance it, however slow the
// machine is.
#[tokio::test(start_paused = true)]
async fn a_new_subscription_waits_for_its_deadline_before_it_is_written() {
    let (relay, _keeper, mut writes, _incoming) = open_relay().await;
    let _a = relay.request(notes_by(&[1]), Default::default());
    let_the_relay_task_run().await;
    assert!(
        writes.try_recv().await.is_none(),
        "still inside the debounce"
    );
    let (_, filters) = next_req(&mut writes).await;
    assert_eq!(filters, notes_by(&[1]));
}

#[tokio::test]
async fn a_new_request_sends_only_what_open_ones_do_not_cover() {
    let (relay, _keeper, mut writes, _incoming) = open_relay().await;
    let x = relay.request(notes_by(&[1, 2]), Default::default());
    let (one, _) = next_req(&mut writes).await;

    // b,c - a,b = [c]; the covering REQ is referenced, not replaced.
    let y = relay.request(notes_by(&[2, 3]), Default::default());
    let (two, filters) = next_req(&mut writes).await;
    assert_eq!(filters, notes_by(&[3]));
    assert_eq!(held_by(&relay, &one), Some(2));
    assert_eq!(held_by(&relay, &two), Some(1));

    // Fully covered: nothing is written, the refcount goes up.
    let z = relay.request(notes_by(&[1]), Default::default());
    nothing_written(&mut writes).await;
    assert_eq!(held_by(&relay, &one), Some(3));
    assert_eq!(held_by(&relay, &two), Some(1));

    drop(x);
    nothing_written(&mut writes).await;
    drop(y);
    assert!(matches!(
        writes.recv().await,
        Some(ClientMessage::Close { subscription_id }) if subscription_id == two
    ));
    assert_eq!(held_by(&relay, &one), Some(1));
    drop(z);
    assert!(matches!(
        writes.recv().await,
        Some(ClientMessage::Close { subscription_id }) if subscription_id == one
    ));
}

#[tokio::test]
async fn a_request_compares_only_with_compatible_open_ones() {
    let (relay, _keeper, mut writes, _incoming) = open_relay().await;
    let _open = relay.request(notes_by(&[1]), Default::default());
    let (open_id, _) = next_req(&mut writes).await;
    // A narrower window, a limit and an unconstrained author are not covered.
    let windowed = FilterSnapshot::new()
        .kind(KIND_TEXT_NOTE)
        .author(key(1))
        .since(Timestamp::from_secs(5));
    let _since = relay.request(vec![windowed.clone()], Default::default());
    assert_eq!(next_req(&mut writes).await.1, vec![windowed]);
    let limited = FilterSnapshot::new()
        .kind(KIND_TEXT_NOTE)
        .author(key(1))
        .limit(20);
    let _limit = relay.request(vec![limited.clone()], Default::default());
    assert_eq!(next_req(&mut writes).await.1, vec![limited]);
    let all_authors = vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)];
    let _any = relay.request(all_authors.clone(), Default::default());
    assert_eq!(next_req(&mut writes).await.1, all_authors);
    assert_eq!(held_by(&relay, &open_id), Some(1));
}

#[tokio::test]
async fn an_exclusive_request_does_not_cover_a_narrower_one() {
    let (relay, _keeper, mut writes, _incoming) = open_relay().await;
    let _alone = relay.request(
        notes_by(&[1, 2]),
        ReqOptions {
            groupable: false,
            ..ReqOptions::default()
        },
    );
    let (alone_id, _) = next_req(&mut writes).await;
    let _narrower = relay.request(notes_by(&[1]), Default::default());
    let (own_id, filters) = next_req(&mut writes).await;
    assert_eq!(filters, notes_by(&[1]));
    assert_eq!(held_by(&relay, &alone_id), Some(1));
    assert_eq!(held_by(&relay, &own_id), Some(1));
}

#[tokio::test]
async fn a_closed_request_does_not_cover_a_narrower_one() {
    let (relay, _keeper, mut writes, incoming) = open_relay().await;
    let wide = relay.request(notes_by(&[1, 2]), Default::default());
    let (wide_id, _) = next_req(&mut writes).await;
    incoming
        .send(Ok(RelayMessage::Closed {
            subscription_id: wide_id.clone(),
            message: "auth-required".into(),
        }))
        .await
        .unwrap();
    while !matches!(wide.progress().snapshot().state, ReqState::Closed(_)) {
        tokio::task::yield_now().await;
    }
    let _narrower = relay.request(notes_by(&[1]), Default::default());
    let (own_id, filters) = next_req(&mut writes).await;
    assert_eq!(filters, notes_by(&[1]));
    assert_ne!(own_id, wide_id);
    assert_eq!(held_by(&relay, &wide_id), Some(1));
}

#[tokio::test]
async fn the_old_close_goes_out_after_the_replacement_req() {
    let (relay, _keeper, mut writes, _incoming) = open_relay().await;
    let x = relay.request(notes_by(&[1]), Default::default());
    let (old_id, _) = next_req(&mut writes).await;
    // A window nothing covers: x needs a new subscription and the old one has no holder.
    let windowed = FilterSnapshot::new()
        .kind(KIND_TEXT_NOTE)
        .author(key(1))
        .since(Timestamp::from_secs(5));
    x.set_filters(vec![windowed.clone()]);
    let_the_relay_task_run().await;
    assert!(
        writes.try_recv().await.is_none(),
        "the CLOSE waits for the replacement REQ"
    );
    let (new_id, filters) = next_req(&mut writes).await;
    assert_eq!(filters, vec![windowed]);
    assert!(matches!(
        writes.recv().await,
        Some(ClientMessage::Close { subscription_id }) if subscription_id == old_id
    ));
    assert_ne!(new_id, old_id);
}

#[tokio::test]
async fn a_late_joiner_that_gains_an_uncovered_value_is_not_told_eose_early() {
    let mut session = held_session().await;
    send_message(
        &session,
        RelayMessage::Eose {
            subscription_id: session.subscription_id.clone(),
        },
    )
    .await;
    run_next(&session.held).await;
    let (heard, hooks) = listening();
    let notes = FilterSnapshot::new().kind(KIND_TEXT_NOTE);
    let metadata = FilterSnapshot::new().kind(KIND_METADATA);
    let late = session.relay.request(vec![notes.clone()], hooks);
    assert!(late.progress().snapshot().eose);
    // Before its settle task runs, the joiner asks for something no open subscription has.
    late.set_filters(vec![notes, metadata]);
    assert!(!late.progress().snapshot().eose);
    run_next(&session.held).await;
    assert!(
        heard.lock().unwrap().is_empty(),
        "eose is false: the new subscription has not answered"
    );
    let ClientMessage::Req {
        subscription_id, ..
    } = session.writes.recv().await.unwrap()
    else {
        panic!("expected the REQ for the new value");
    };
    send_message(&session, RelayMessage::Eose { subscription_id }).await;
    run_next(&session.held).await;
    assert_eq!(*heard.lock().unwrap(), ["eose"]);
}

#[tokio::test]
async fn a_late_joiner_that_narrows_before_it_settles_is_told_eose() {
    let session = held_session().await;
    send_message(
        &session,
        RelayMessage::Eose {
            subscription_id: session.subscription_id.clone(),
        },
    )
    .await;
    run_next(&session.held).await;
    let (heard, hooks) = listening();
    let late = session.relay.request(notes_by(&[1, 2]), hooks);
    assert!(late.progress().snapshot().eose);
    // Before its settle task runs, the joiner narrows to what the same subscription covers.
    late.set_filters(notes_by(&[1]));
    assert!(late.progress().snapshot().eose);
    run_next(&session.held).await;
    assert_eq!(*heard.lock().unwrap(), ["eose"]);
    assert!(session.held.lock().unwrap().is_empty(), "told once");
}

#[tokio::test]
async fn a_late_joiner_that_joins_another_answered_subscription_is_told_eose_once() {
    let mut session = held_session().await;
    send_message(
        &session,
        RelayMessage::Eose {
            subscription_id: session.subscription_id.clone(),
        },
    )
    .await;
    run_next(&session.held).await;
    let metadata = FilterSnapshot::new().kind(KIND_METADATA);
    let other = session
        .relay
        .request(vec![metadata.clone()], Default::default());
    let (other_id, _) = next_req(&mut session.writes).await;
    send_message(
        &session,
        RelayMessage::Eose {
            subscription_id: other_id,
        },
    )
    .await;
    run_next(&session.held).await;
    let (heard, hooks) = listening();
    let notes = FilterSnapshot::new().kind(KIND_TEXT_NOTE);
    let late = session.relay.request(vec![notes.clone()], hooks);
    // Before its settle task runs, the joiner also takes the other answered subscription.
    late.set_filters(vec![notes, metadata]);
    assert!(late.progress().snapshot().eose);
    run_next(&session.held).await;
    run_next(&session.held).await;
    assert_eq!(*heard.lock().unwrap(), ["eose"]);
    drop(other);
}

#[tokio::test]
async fn a_sent_request_is_never_widened_or_narrowed() {
    let (relay, _keeper, mut writes, _incoming) = open_relay().await;
    let x = relay.request(notes_by(&[1, 2]), Default::default());
    let (one, _) = next_req(&mut writes).await;
    // A shrinking filter is still covered: nothing is written, nothing is closed.
    x.set_filters(notes_by(&[1]));
    nothing_written(&mut writes).await;
    let listed = relay.subscriptions().snapshot();
    let sent = listed.iter().find(|one_| one_.id == one).unwrap();
    assert_eq!(sent.filters, notes_by(&[1, 2]));
    assert_eq!(sent.holders, 1);
}

#[tokio::test]
async fn set_filters_acquires_before_it_releases() {
    let (relay, _keeper, mut writes, _incoming) = open_relay().await;
    let x = relay.request(notes_by(&[1, 2]), Default::default());
    let (one, _) = next_req(&mut writes).await;
    x.set_filters(notes_by(&[1, 2, 3]));
    // Only the key nothing covers is written, and the old REQ is not closed.
    let (two, filters) = next_req(&mut writes).await;
    assert_eq!(filters, notes_by(&[3]));
    nothing_written(&mut writes).await;
    assert_eq!(held_by(&relay, &one), Some(1));
    assert_eq!(held_by(&relay, &two), Some(1));
    drop(x);
    let mut closed = [writes.recv().await, writes.recv().await]
        .into_iter()
        .map(|message| match message {
            Some(ClientMessage::Close { subscription_id }) => subscription_id,
            other => panic!("expected CLOSE, got {other:?}"),
        })
        .collect::<Vec<_>>();
    closed.sort();
    assert_eq!(closed, [one, two]);
}

#[tokio::test]
async fn removing_a_key_writes_nothing_and_a_covering_request_closes_when_it_contributes_nothing() {
    let (relay, _keeper, mut writes, _incoming) = open_relay().await;
    let keys: Vec<u8> = (1..=5).collect();
    let x = relay.request(notes_by(&keys), Default::default());
    let (one, _) = next_req(&mut writes).await;
    // add c2
    let with_new: Vec<u8> = keys.iter().copied().chain([6]).collect();
    x.set_filters(notes_by(&with_new));
    let (two, filters) = next_req(&mut writes).await;
    assert_eq!(filters, notes_by(&[6]));
    // remove m: fava-1 takes the rest of the list and fava-7 covers [c2] whole (Cover::All
    // after a subtraction), so nothing is written and nothing is closed.
    let without_m: Vec<u8> = with_new.iter().copied().filter(|n| *n != 3).collect();
    x.set_filters(notes_by(&without_m));
    nothing_written(&mut writes).await;
    assert_eq!(held_by(&relay, &one), Some(1));
    assert_eq!(held_by(&relay, &two), Some(1));
    // remove c2: fava-7 contributes nothing any more.
    let without_new: Vec<u8> = without_m.iter().copied().filter(|n| *n != 6).collect();
    x.set_filters(notes_by(&without_new));
    assert!(matches!(
        writes.recv().await,
        Some(ClientMessage::Close { subscription_id }) if subscription_id == two
    ));
    assert_eq!(held_by(&relay, &one), Some(1));
    nothing_written(&mut writes).await;
}

#[tokio::test]
async fn disjoint_pieces_cover_a_filter_together() {
    let (relay, _keeper, mut writes, _incoming) = open_relay().await;
    let _a = relay.request(notes_by(&[1, 2]), Default::default());
    let (one, _) = next_req(&mut writes).await;
    let _b = relay.request(notes_by(&[3, 4, 5]), Default::default());
    let (two, _) = next_req(&mut writes).await;
    // [1..5] loses [1,2] to the first by values and the second covers the rest whole.
    let c = relay.request(notes_by(&[1, 2, 3, 4, 5]), Default::default());
    nothing_written(&mut writes).await;
    assert_eq!(held_by(&relay, &one), Some(2));
    assert_eq!(held_by(&relay, &two), Some(2));
    drop(c);
    nothing_written(&mut writes).await;
}

#[tokio::test]
async fn a_request_with_two_pieces_has_the_weakest_progress_of_them() {
    let (relay, _keeper, mut writes, incoming) = open_relay().await;
    let eoses = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&eoses);
    let _a = relay.request(notes_by(&[1, 2]), Default::default());
    let (one, _) = next_req(&mut writes).await;
    let x = relay.request(
        notes_by(&[2, 3]),
        ReqOptions {
            on_eose: Some(Arc::new(move || {
                counted.fetch_add(1, Ordering::SeqCst);
            })),
            ..Default::default()
        },
    );
    let (two, _) = next_req(&mut writes).await;
    assert_eq!(x.progress().snapshot().state, ReqState::Active);
    incoming
        .send(Ok(RelayMessage::Eose {
            subscription_id: one,
        }))
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert!(!x.progress().snapshot().eose, "one piece has not answered");
    assert_eq!(eoses.load(Ordering::SeqCst), 0);
    incoming
        .send(Ok(RelayMessage::Eose {
            subscription_id: two,
        }))
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert!(x.progress().snapshot().eose);
    assert_eq!(eoses.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_covered_request_hears_every_frame_of_the_request_that_covers_it() {
    let input = EventInput {
        record: Arc::new(|record, then| {
            if let Some(then) = then {
                then(Some(record.event));
            }
        }),
        settled: Arc::new(|task| task()),
    };
    let (relay, mut dial) = stepped(input);
    let heard = Arc::new(Mutex::new(0));
    let counted = Arc::clone(&heard);
    let _wide = relay.request(notes_by(&[1, 2]), Default::default());
    let narrow = relay.request(
        notes_by(&[1]),
        ReqOptions {
            on_event_seen: Some(Arc::new(move |_| *counted.lock().unwrap() += 1)),
            ..Default::default()
        },
    );
    let (mut writes, incoming, connection) = dial.session();
    assert!(dial.recv().await.unwrap().send(connection).is_ok());
    let (id, filters) = next_req(&mut writes).await;
    assert_eq!(filters, notes_by(&[1, 2]));
    // An event by the other author arrives on the shared REQ; the narrow one hears it too.
    let other = TestAccount::new("someone-else").note("not yours", 1).await;
    incoming
        .send(Ok(RelayMessage::Event {
            subscription_id: id,
            event: other,
        }))
        .await
        .unwrap();
    while *heard.lock().unwrap() == 0 {
        tokio::task::yield_now().await;
    }
    assert_eq!(*heard.lock().unwrap(), 1);
    drop(narrow);
}

fn id(n: u8) -> EventId {
    EventId::from_byte_array([n; 32])
}

/// Notes that tag any of the events numbered `tagged` (`#e`).
fn notes_tagging(tagged: &[u8]) -> FilterSnapshot {
    FilterSnapshot::new()
        .kind(KIND_TEXT_NOTE)
        .events(tagged.iter().map(|n| id(*n)))
}

async fn answer_eose(incoming: &Incoming, id: &str) {
    incoming
        .send(Ok(RelayMessage::Eose {
            subscription_id: id.to_owned(),
        }))
        .await
        .unwrap();
}

/// Nothing is written once the relay task has run as far as it can.
async fn idle_without_writes(writes: &mut Writes) {
    let_the_relay_task_run().await;
    assert!(
        writes.try_recv().await.is_none(),
        "nothing should be written yet"
    );
}

/// The next two messages written, which must be `CLOSE`s: their subscription ids, sorted.
async fn next_two_closes(writes: &mut Writes) -> Vec<String> {
    let mut closed = vec![next_close(writes).await, next_close(writes).await];
    closed.sort_by_key(|id| parse_id(id));
    closed
}

fn subscription(relay: &Relay, id: &str) -> RelaySubscription {
    relay
        .subscriptions()
        .snapshot()
        .iter()
        .find(|one| one.id == id)
        .cloned()
        .unwrap_or_else(|| panic!("{id} is not listed"))
}

#[tokio::test]
async fn values_added_while_open_fold_into_a_new_req_that_closes_the_old_ones() {
    let (relay, _keeper, mut writes, incoming) = open_relay().await;
    let list = relay.request(vec![notes_tagging(&[1, 2, 3])], Default::default());
    let (one, _) = next_req(&mut writes).await;
    answer_eose(&incoming, &one).await;

    // d is backfilled by its own REQ, as before.
    list.set_filters(vec![notes_tagging(&[1, 2, 3, 4])]);
    let (two, filters) = next_req(&mut writes).await;
    assert_eq!(filters, vec![notes_tagging(&[4])]);
    idle_without_writes(&mut writes).await;
    answer_eose(&incoming, &two).await;

    // Its EOSE opens a REQ under a new id for the whole filter, asking for one stored event.
    let (three, filters) = next_req(&mut writes).await;
    assert!(three != one && three != two, "a new id");
    assert_eq!(filters, vec![notes_tagging(&[1, 2, 3, 4]).limit(1)]);
    idle_without_writes(&mut writes).await;
    assert_eq!(held_by(&relay, &one), Some(1));
    assert_eq!(held_by(&relay, &two), Some(1));
    assert_eq!(held_by(&relay, &three), Some(0));

    // Its EOSE moves the holders to it and closes both old REQs.
    answer_eose(&incoming, &three).await;
    assert_eq!(next_two_closes(&mut writes).await, vec![one, two]);
    let left = subscription(&relay, &three);
    assert_eq!(
        left.filters,
        vec![notes_tagging(&[1, 2, 3, 4])],
        "the kept filter has no wire limit"
    );
    assert_eq!(left.holders, 1);
    assert!(left.progress.eose);
    assert!(list.progress().snapshot().eose);
}

#[tokio::test]
async fn nothing_closes_before_the_new_reqs_eose() {
    let (relay, _keeper, mut writes, incoming) = open_relay().await;
    let list = relay.request(vec![notes_tagging(&[1, 2, 3])], Default::default());
    let (one, _) = next_req(&mut writes).await;
    answer_eose(&incoming, &one).await;
    list.set_filters(vec![notes_tagging(&[1, 2, 3, 4])]);
    let (two, _) = next_req(&mut writes).await;
    answer_eose(&incoming, &two).await;
    let (three, _) = next_req(&mut writes).await;
    // Well past the debounce that every CLOSE waits for.
    nothing_written(&mut writes).await;
    assert_eq!(held_by(&relay, &one), Some(1));
    assert_eq!(held_by(&relay, &two), Some(1));
    // A Req placed meanwhile is covered by the old REQs, not by the unanswered one.
    let part = relay.request(vec![notes_tagging(&[2, 3])], Default::default());
    nothing_written(&mut writes).await;
    assert_eq!(held_by(&relay, &one), Some(2));
    assert_eq!(held_by(&relay, &three), Some(0));
    // The fold is for `list` alone: `part` stays on the old REQ, which is not closed (A61).
    answer_eose(&incoming, &three).await;
    assert_eq!(next_close(&mut writes).await, two);
    nothing_written(&mut writes).await;
    assert_eq!(held_by(&relay, &one), Some(1));
    assert_eq!(held_by(&relay, &three), Some(1));
    drop(part);
}

#[tokio::test]
async fn a_fold_never_takes_in_a_req_another_req_holds() {
    let (relay, _keeper, mut writes, incoming) = open_relay().await;
    let req1 = relay.request(vec![notes_tagging(&[1])], Default::default());
    let (a, _) = next_req(&mut writes).await;
    answer_eose(&incoming, &a).await;
    // Req2 is covered by `a`.
    let req2 = relay.request(vec![notes_tagging(&[1])], Default::default());
    idle_without_writes(&mut writes).await;
    assert_eq!(held_by(&relay, &a), Some(2));
    // Req1 grows: its backfill `b` is covered for Req3.
    req1.set_filters(vec![notes_tagging(&[1, 2])]);
    let (b, filters) = next_req(&mut writes).await;
    assert_eq!(filters, vec![notes_tagging(&[2])]);
    let req3 = relay.request(vec![notes_tagging(&[2])], Default::default());
    idle_without_writes(&mut writes).await;
    assert_eq!(held_by(&relay, &b), Some(2));
    answer_eose(&incoming, &b).await;

    // Both of Req1's REQs are shared, so nothing folds: no new REQ, nothing closed.
    nothing_written(&mut writes).await;
    assert_eq!(held_by(&relay, &a), Some(2));
    assert_eq!(held_by(&relay, &b), Some(2));
    drop((req1, req2, req3));
}

#[tokio::test]
async fn a_req_batched_with_another_stays_on_their_req_when_the_other_grows() {
    let (relay, _keeper, mut writes, incoming) = open_relay().await;
    // Two Reqs in one debounce window are written as one REQ.
    let req1 = relay.request(vec![notes_tagging(&[1])], Default::default());
    let req2 = relay.request(vec![notes_tagging(&[2])], Default::default());
    let (a, filters) = next_req(&mut writes).await;
    assert_eq!(filters, vec![notes_tagging(&[1, 2])]);
    answer_eose(&incoming, &a).await;
    assert_eq!(held_by(&relay, &a), Some(2));

    req1.set_filters(vec![notes_tagging(&[1, 3])]);
    let (b, filters) = next_req(&mut writes).await;
    assert_eq!(filters, vec![notes_tagging(&[3])]);
    answer_eose(&incoming, &b).await;
    // `b` stays apart from the shared `a`: no fold, Req2 untouched.
    nothing_written(&mut writes).await;
    assert_eq!(held_by(&relay, &a), Some(2));
    assert_eq!(held_by(&relay, &b), Some(1));

    // A later backfill folds with `b`, Req1's own REQ, and never with `a`. The new REQ is
    // Req1's whole filter, 1 included, so nothing it asks for depends on `a` staying open.
    req1.set_filters(vec![notes_tagging(&[1, 3, 5])]);
    let (e, filters) = next_req(&mut writes).await;
    assert_eq!(filters, vec![notes_tagging(&[5])]);
    answer_eose(&incoming, &e).await;
    let (f, filters) = next_req(&mut writes).await;
    assert_eq!(filters, vec![notes_tagging(&[1, 3, 5]).limit(1)]);
    answer_eose(&incoming, &f).await;
    assert_eq!(next_two_closes(&mut writes).await, vec![b, e]);
    nothing_written(&mut writes).await;
    assert_eq!(held_by(&relay, &a), Some(2));
    assert_eq!(held_by(&relay, &f), Some(1));
    assert!(req2.progress().snapshot().eose);
    drop((req1, req2));
}

#[tokio::test]
async fn a_fold_writes_what_the_req_asks_for_now_not_the_union_of_its_reqs() {
    let (relay, _keeper, mut writes, incoming) = open_relay().await;
    let req = relay.request(vec![notes_tagging(&[1, 2])], Default::default());
    let (a, _) = next_req(&mut writes).await;
    answer_eose(&incoming, &a).await;
    req.set_filters(vec![notes_tagging(&[1, 2, 3])]);
    let (b, filters) = next_req(&mut writes).await;
    assert_eq!(filters, vec![notes_tagging(&[3])]);
    // 2 is no longer asked for before the backfill answers.
    req.set_filters(vec![notes_tagging(&[1, 3])]);
    answer_eose(&incoming, &b).await;
    let (c, filters) = next_req(&mut writes).await;
    assert_eq!(filters, vec![notes_tagging(&[1, 3]).limit(1)]);
    answer_eose(&incoming, &c).await;
    assert_eq!(next_two_closes(&mut writes).await, vec![a, b]);
}

#[tokio::test]
async fn a_value_asked_for_again_during_a_fold_keeps_its_req() {
    let (relay, _keeper, mut writes, incoming) = open_relay().await;
    let req = relay.request(vec![notes_tagging(&[1, 2, 3])], Default::default());
    let (a, _) = next_req(&mut writes).await;
    answer_eose(&incoming, &a).await;
    // 3 is dropped; `a` still carries it.
    req.set_filters(vec![notes_tagging(&[1, 2])]);
    req.set_filters(vec![notes_tagging(&[1, 2, 4])]);
    let (b, _) = next_req(&mut writes).await;
    answer_eose(&incoming, &b).await;
    let (c, filters) = next_req(&mut writes).await;
    assert_eq!(filters, vec![notes_tagging(&[1, 2, 4]).limit(1)]);
    // 3 is asked for again before `c` answers: `a` covers it, so nothing is written.
    req.set_filters(vec![notes_tagging(&[1, 2, 3, 4])]);
    idle_without_writes(&mut writes).await;

    // `c` lacks 3: closing `a` on its EOSE would leave 3 on no REQ. The fold is dropped and
    // tried again with what the Req asks for now.
    answer_eose(&incoming, &c).await;
    let (d, filters) = next_req(&mut writes).await;
    assert_eq!(filters, vec![notes_tagging(&[1, 2, 3, 4]).limit(1)]);
    assert_eq!(next_close(&mut writes).await, c);
    assert_eq!(held_by(&relay, &a), Some(1));
    answer_eose(&incoming, &d).await;
    assert_eq!(next_two_closes(&mut writes).await, vec![a, b]);
    assert_eq!(held_by(&relay, &d), Some(1));
}

#[tokio::test]
async fn a_req_whose_filters_join_into_one_folds() {
    let (relay, _keeper, mut writes, incoming) = open_relay().await;
    // A routed Req: one filter per routing pass, each a subset of the next.
    let req = relay.request(vec![notes_tagging(&[1, 2])], Default::default());
    let (a, _) = next_req(&mut writes).await;
    answer_eose(&incoming, &a).await;
    req.set_filters(vec![notes_tagging(&[1, 2]), notes_tagging(&[1, 2, 3])]);
    let (b, _) = next_req(&mut writes).await;
    answer_eose(&incoming, &b).await;
    let (c, filters) = next_req(&mut writes).await;
    assert_eq!(filters, vec![notes_tagging(&[1, 2, 3]).limit(1)]);
    answer_eose(&incoming, &c).await;
    assert_eq!(next_two_closes(&mut writes).await, vec![a, b]);
}

#[tokio::test]
async fn a_req_that_becomes_the_sole_holder_folds_its_reqs() {
    let (relay, _keeper, mut writes, incoming) = open_relay().await;
    let req1 = relay.request(vec![notes_tagging(&[1, 2])], Default::default());
    let (a, _) = next_req(&mut writes).await;
    answer_eose(&incoming, &a).await;
    let req2 = relay.request(vec![notes_tagging(&[1])], Default::default());
    req1.set_filters(vec![notes_tagging(&[1, 2, 3])]);
    let (b, _) = next_req(&mut writes).await;
    answer_eose(&incoming, &b).await;
    // `a` is shared with req2: no fold.
    nothing_written(&mut writes).await;
    // req2 lets go: req1 holds two REQs alone, so they fold.
    drop(req2);
    let (c, filters) = next_req(&mut writes).await;
    assert_eq!(filters, vec![notes_tagging(&[1, 2, 3]).limit(1)]);
    answer_eose(&incoming, &c).await;
    assert_eq!(next_two_closes(&mut writes).await, vec![a, b]);
    drop(req1);
}

#[tokio::test]
async fn a_later_addition_still_folds_because_grouping_ignores_the_wire_limit() {
    let (relay, _keeper, mut writes, incoming) = open_relay().await;
    let list = relay.request(vec![notes_tagging(&[1, 2, 3])], Default::default());
    let (one, _) = next_req(&mut writes).await;
    answer_eose(&incoming, &one).await;
    list.set_filters(vec![notes_tagging(&[1, 2, 3, 4])]);
    let (two, _) = next_req(&mut writes).await;
    answer_eose(&incoming, &two).await;
    let (three, _) = next_req(&mut writes).await;
    answer_eose(&incoming, &three).await;
    next_two_closes(&mut writes).await;

    // The folded REQ was written with limit 1, and the next addition folds with it again.
    list.set_filters(vec![notes_tagging(&[1, 2, 3, 4, 5])]);
    let (four, filters) = next_req(&mut writes).await;
    assert_eq!(filters, vec![notes_tagging(&[5])]);
    answer_eose(&incoming, &four).await;
    let (five, filters) = next_req(&mut writes).await;
    assert_eq!(filters, vec![notes_tagging(&[1, 2, 3, 4, 5]).limit(1)]);
    answer_eose(&incoming, &five).await;
    assert_eq!(next_two_closes(&mut writes).await, vec![three, four]);
    assert_eq!(held_by(&relay, &five), Some(1));
}

#[tokio::test]
async fn a_closed_new_req_leaves_the_old_ones_serving_and_a_later_addition_tries_again() {
    let (relay, _keeper, mut writes, incoming) = open_relay().await;
    let list = relay.request(vec![notes_tagging(&[1, 2, 3])], Default::default());
    let (one, _) = next_req(&mut writes).await;
    answer_eose(&incoming, &one).await;
    list.set_filters(vec![notes_tagging(&[1, 2, 3, 4])]);
    let (two, _) = next_req(&mut writes).await;
    answer_eose(&incoming, &two).await;
    let (three, _) = next_req(&mut writes).await;
    incoming
        .send(Ok(RelayMessage::Closed {
            subscription_id: three.clone(),
            message: "error: too many values".to_owned(),
        }))
        .await
        .unwrap();
    // Only the refused REQ is closed; the old ones are neither closed nor folded again now.
    assert_eq!(next_close(&mut writes).await, three);
    idle_without_writes(&mut writes).await;
    let old = subscription(&relay, &one);
    assert_eq!(old.filters, vec![notes_tagging(&[1, 2, 3])]);
    assert_eq!(old.holders, 1);
    assert_eq!(old.progress.state, ReqState::Active);
    assert_eq!(held_by(&relay, &two), Some(1));
    assert!(list.progress().snapshot().eose);

    // The next addition's backfill gets its EOSE and the old ones fold, with it, again.
    list.set_filters(vec![notes_tagging(&[1, 2, 3, 4, 5])]);
    let (four, filters) = next_req(&mut writes).await;
    assert_eq!(filters, vec![notes_tagging(&[5])]);
    answer_eose(&incoming, &four).await;
    let (five, filters) = next_req(&mut writes).await;
    assert_eq!(filters, vec![notes_tagging(&[1, 2, 3, 4, 5]).limit(1)]);
    answer_eose(&incoming, &five).await;
    let mut closed = vec![
        next_close(&mut writes).await,
        next_close(&mut writes).await,
        next_close(&mut writes).await,
    ];
    closed.sort_by_key(|id| parse_id(id));
    assert_eq!(closed, vec![one, two, four]);
}

#[tokio::test]
async fn a_refused_fold_is_not_tried_again_on_another_reqs_eose() {
    let (relay, _keeper, mut writes, incoming) = open_relay().await;
    let list = relay.request(vec![notes_tagging(&[1, 2, 3])], Default::default());
    let (one, _) = next_req(&mut writes).await;
    answer_eose(&incoming, &one).await;
    list.set_filters(vec![notes_tagging(&[1, 2, 3, 4])]);
    let (two, _) = next_req(&mut writes).await;
    answer_eose(&incoming, &two).await;
    let (three, _) = next_req(&mut writes).await;
    incoming
        .send(Ok(RelayMessage::Closed {
            subscription_id: three.clone(),
            message: "error: too many values".to_owned(),
        }))
        .await
        .unwrap();
    assert_eq!(next_close(&mut writes).await, three);

    // Another Req's EOSE does not send `list`'s refused filter again (A60.4).
    let other = relay.request(vec![notes_tagging(&[9])], Default::default());
    let (four, _) = next_req(&mut writes).await;
    answer_eose(&incoming, &four).await;
    idle_without_writes(&mut writes).await;
    assert_eq!(held_by(&relay, &one), Some(1));
    assert_eq!(held_by(&relay, &two), Some(1));
    drop((list, other));
}

#[tokio::test]
async fn a_fold_waits_for_every_backfill_of_its_req() {
    let (relay, _keeper, mut writes, incoming) = open_relay().await;
    let list = relay.request(vec![notes_tagging(&[1, 2, 3])], Default::default());
    let (one, _) = next_req(&mut writes).await;
    answer_eose(&incoming, &one).await;
    list.set_filters(vec![notes_tagging(&[1, 2, 3, 4])]);
    let (two, _) = next_req(&mut writes).await;
    // A second backfill, written before the first has its EOSE.
    list.set_filters(vec![notes_tagging(&[1, 2, 3, 4, 5])]);
    let (three, _) = next_req(&mut writes).await;
    // two has no EOSE yet: folding one and three now would write the whole list twice.
    answer_eose(&incoming, &three).await;
    idle_without_writes(&mut writes).await;
    // The last EOSE folds all three into one new REQ.
    answer_eose(&incoming, &two).await;
    let (four, filters) = next_req(&mut writes).await;
    assert_eq!(filters, vec![notes_tagging(&[1, 2, 3, 4, 5]).limit(1)]);
    answer_eose(&incoming, &four).await;
    let mut closed = vec![
        next_close(&mut writes).await,
        next_close(&mut writes).await,
        next_close(&mut writes).await,
    ];
    closed.sort_by_key(|id| parse_id(id));
    assert_eq!(closed, vec![one, two, three]);
    assert_eq!(held_by(&relay, &four), Some(1));
}

#[tokio::test]
async fn a_fold_whose_old_reqs_all_lost_their_holders_is_closed() {
    let (relay, _keeper, mut writes, incoming) = open_relay().await;
    let list = relay.request(vec![notes_tagging(&[1, 2, 3])], Default::default());
    let (one, _) = next_req(&mut writes).await;
    answer_eose(&incoming, &one).await;
    list.set_filters(vec![notes_tagging(&[1, 2, 3, 4])]);
    let (two, _) = next_req(&mut writes).await;
    answer_eose(&incoming, &two).await;
    let (three, _) = next_req(&mut writes).await;
    drop(list);
    let mut closed = vec![
        next_close(&mut writes).await,
        next_close(&mut writes).await,
        next_close(&mut writes).await,
    ];
    closed.sort_by_key(|id| parse_id(id));
    assert_eq!(closed, vec![one, two, three]);
}

#[tokio::test]
async fn no_frame_reuses_the_id_of_an_open_req() {
    let (relay, _keeper, mut writes, incoming) = open_relay().await;
    let mut open = BTreeSet::new();
    let mut opened = |id: &str| assert!(open.insert(id.to_owned()), "{id} was written twice");
    let list = relay.request(vec![notes_tagging(&[1, 2, 3])], Default::default());
    let (one, _) = next_req(&mut writes).await;
    opened(&one);
    answer_eose(&incoming, &one).await;
    list.set_filters(vec![notes_tagging(&[1, 2, 3, 4])]);
    let (two, _) = next_req(&mut writes).await;
    opened(&two);
    list.set_filters(vec![notes_tagging(&[1, 2, 3, 4, 5])]);
    let (three, _) = next_req(&mut writes).await;
    opened(&three);
    answer_eose(&incoming, &three).await;
    answer_eose(&incoming, &two).await;
    let (four, _) = next_req(&mut writes).await;
    opened(&four);
    answer_eose(&incoming, &four).await;
    for _ in 0..3 {
        next_close(&mut writes).await;
    }
    list.set_filters(vec![notes_tagging(&[1, 2, 3, 4, 5, 6])]);
    let (five, _) = next_req(&mut writes).await;
    opened(&five);
    answer_eose(&incoming, &five).await;
    let (six, _) = next_req(&mut writes).await;
    opened(&six);
    answer_eose(&incoming, &six).await;
    next_two_closes(&mut writes).await;
    // Six distinct ids for six REQs: every fold was a new one.
    assert_eq!(parse_id(&six), Some(parse_id(&one).unwrap() + 5));
}

#[tokio::test]
async fn a_reconnect_drops_an_unfinished_fold_and_folds_again() {
    let (relay, mut dial) = stepped(discarded_records());
    let list = relay.request(vec![notes_tagging(&[1, 2, 3])], Default::default());
    let (mut writes, incoming, connection) = dial.session();
    assert!(dial.recv().await.unwrap().send(connection).is_ok());
    let (one, _) = next_req(&mut writes).await;
    answer_eose(&incoming, &one).await;
    list.set_filters(vec![notes_tagging(&[1, 2, 3, 4])]);
    let (two, _) = next_req(&mut writes).await;
    answer_eose(&incoming, &two).await;
    let (three, filters) = next_req(&mut writes).await;
    assert_eq!(filters, vec![notes_tagging(&[1, 2, 3, 4]).limit(1)]);

    // The connection ends before the new REQ's EOSE.
    drop(incoming);
    let (mut writes, incoming, connection) = dial.session();
    assert!(dial.recv().await.unwrap().send(connection).is_ok());
    // Each old REQ is written again with its own filter and no limit; the unfinished fold's
    // REQ is gone, and nothing is closed.
    let mut rewritten = vec![next_req(&mut writes).await, next_req(&mut writes).await];
    rewritten.sort_by_key(|(id, _)| parse_id(id));
    assert_eq!(
        rewritten,
        vec![
            (one.clone(), vec![notes_tagging(&[1, 2, 3])]),
            (two.clone(), vec![notes_tagging(&[4])]),
        ]
    );
    idle_without_writes(&mut writes).await;
    assert_eq!(held_by(&relay, &one), Some(1));
    assert_eq!(held_by(&relay, &two), Some(1));
    assert_eq!(held_by(&relay, &three), None);

    // Once both have their EOSE on the new connection, they fold again, under a new id.
    answer_eose(&incoming, &one).await;
    idle_without_writes(&mut writes).await;
    answer_eose(&incoming, &two).await;
    let (four, filters) = next_req(&mut writes).await;
    assert!(four != three);
    assert_eq!(filters, vec![notes_tagging(&[1, 2, 3, 4]).limit(1)]);
    answer_eose(&incoming, &four).await;
    assert_eq!(next_two_closes(&mut writes).await, vec![one, two]);
    assert_eq!(held_by(&relay, &four), Some(1));
    assert!(list.progress().snapshot().eose);
}

#[tokio::test]
async fn an_idle_relay_lets_go_of_its_transport_after_the_last_handle_drops() {
    let transport = Arc::new(MockTransport::new());
    let mock = transport.relay(&url());
    let relay = Relay::builder(url(), transport.clone(), discarded_records()).build();
    let request = relay.request(
        vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
        Default::default(),
    );
    tokio::time::timeout(Duration::from_secs(5), async {
        while transport.reqs().is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the REQ was never written");
    // No demand is left: the connection closes and the relay waits for more.
    drop(request);
    tokio::time::timeout(Duration::from_secs(5), async {
        while !transport.closed(&transport.reqs()[0].1) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the REQ was never closed");

    drop(relay);
    tokio::time::timeout(Duration::from_secs(5), async {
        while Arc::strong_count(&transport) > 1 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the relay still held its transport after the last handle dropped");
    assert_eq!(mock.connects(), 1, "an idle relay does not reconnect");
}

#[tokio::test]
async fn authentication_defaults_to_unauthenticated_without_connecting() {
    let (relay, dial) = stepped(discarded_records());

    let auth = relay.authentication();
    assert_eq!(*auth.snapshot(), RelayAuthState::Unauthenticated);
    assert_eq!(*relay.connection().snapshot(), Connection::Disconnected);
    assert_eq!(dial.0.connects(), 0);
}

#[tokio::test]
async fn authentication_resets_to_unauthenticated_on_transport_disconnect() {
    let (relay, mut dial) = stepped(discarded_records());
    let alice = TestAccount::new("alice").public_key();
    let bob = TestAccount::new("bob").public_key();
    let mut auth = relay.authentication();
    let mut connection = relay.connection();

    let req = relay.request(
        vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
        Default::default(),
    );
    let (mut writes, incoming, session) = dial.session();
    assert!(dial.recv().await.unwrap().send(session).is_ok());
    reaches(&mut connection, Connection::Connected).await;
    assert!(matches!(
        writes.recv().await,
        Some(ClientMessage::Req { .. })
    ));

    // Server-side disconnect while demand stays active resets auth back to Unauthenticated.
    relay.set_authentication_for_test(RelayAuthState::Authenticated(alice));
    assert_eq!(*auth.snapshot(), RelayAuthState::Authenticated(alice));
    drop(incoming);
    tokio::time::timeout(Duration::from_secs(1), async {
        while *auth.snapshot() != RelayAuthState::Unauthenticated {
            auth.changed().await.unwrap();
        }
    })
    .await
    .expect("authentication did not reset on disconnect");

    // Reconnect, authenticate as another account, then drop all demand to disconnect idly.
    let (mut writes, _incoming, session) = dial.session();
    assert!(dial.recv().await.unwrap().send(session).is_ok());
    reaches(&mut connection, Connection::Connected).await;
    assert!(matches!(
        writes.recv().await,
        Some(ClientMessage::Req { .. })
    ));
    relay.set_authentication_for_test(RelayAuthState::Authenticating(bob));
    assert_eq!(*auth.snapshot(), RelayAuthState::Authenticating(bob));

    drop(req);
    assert!(matches!(
        writes.recv().await,
        Some(ClientMessage::Close { .. })
    ));
    reaches(&mut connection, Connection::Disconnected).await;
    assert_eq!(*auth.snapshot(), RelayAuthState::Unauthenticated);
}

#[tokio::test]
async fn account_match_reflects_socket_authentication_state() {
    let (relay, _dial) = stepped(discarded_records());
    let alice = TestAccount::new("alice").public_key();
    let bob = TestAccount::new("bob").public_key();

    assert_eq!(relay.account_match(None), RelayAccountMatch::Unattributed);
    assert_eq!(
        relay.account_match(Some(alice)),
        RelayAccountMatch::Unattributed
    );
    assert_eq!(
        relay.account_match(Some(bob)),
        RelayAccountMatch::Unattributed
    );

    relay.set_authentication_for_test(RelayAuthState::Requested);
    assert_eq!(relay.account_match(None), RelayAccountMatch::Unattributed);
    assert_eq!(
        relay.account_match(Some(alice)),
        RelayAccountMatch::Unattributed
    );

    relay.set_authentication_for_test(RelayAuthState::Authenticating(bob));
    assert_eq!(
        relay.account_match(Some(bob)),
        RelayAccountMatch::ExactAccount
    );
    assert_eq!(
        relay.account_match(Some(alice)),
        RelayAccountMatch::Incompatible
    );
    assert_eq!(relay.account_match(None), RelayAccountMatch::Incompatible);

    relay.set_authentication_for_test(RelayAuthState::Authenticated(bob));
    assert_eq!(
        relay.account_match(Some(bob)),
        RelayAccountMatch::ExactAccount
    );
    assert_eq!(
        relay.account_match(Some(alice)),
        RelayAccountMatch::Incompatible
    );
    assert_eq!(relay.account_match(None), RelayAccountMatch::Incompatible);

    relay.set_authentication_for_test(RelayAuthState::Rejected("declined".into()));
    assert_eq!(
        relay.account_match(Some(bob)),
        RelayAccountMatch::Incompatible
    );
    assert_eq!(
        relay.account_match(Some(alice)),
        RelayAccountMatch::Incompatible
    );
    assert_eq!(relay.account_match(None), RelayAccountMatch::Incompatible);
}

#[tokio::test]
async fn is_idle_tracks_active_requests_and_pending_sends() {
    let (relay, mut dial) = stepped(discarded_records());
    let mut connection = relay.connection();
    assert!(relay.is_idle());

    // A retained Req makes the relay non-idle immediately, before and while connected.
    let req = relay.request(
        vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
        Default::default(),
    );
    assert!(!relay.is_idle());

    let (mut writes, incoming, session) = dial.session();
    assert!(dial.recv().await.unwrap().send(session).is_ok());
    assert!(matches!(
        writes.recv().await,
        Some(ClientMessage::Req { .. })
    ));
    assert!(!relay.is_idle());

    // Adding a SendHandle while Req is held keeps the relay non-idle even after Req drops.
    let first = event("idle-check-1").await;
    let send = relay.send(first.clone(), None);
    assert!(matches!(
        writes.recv().await,
        Some(ClientMessage::Event(written)) if written.id == first.id
    ));
    drop(req);
    assert!(!relay.is_idle());

    // Releasing the SendHandle ends active send demand, returning is_idle() to true.
    let _reply = send.release();
    assert!(relay.is_idle());

    // End the first session so the next send opens a clean session deterministically.
    drop(incoming);
    reaches(&mut connection, Connection::Disconnected).await;

    // An unanswered SendHandle stays non-idle until its OK arrives.
    let second = event("idle-check-2").await;
    let send = relay.send(second.clone(), None);
    assert!(!relay.is_idle());
    let (mut writes, incoming, session) = dial.session();
    assert!(dial.recv().await.unwrap().send(session).is_ok());
    assert!(matches!(
        writes.recv().await,
        Some(ClientMessage::Event(written)) if written.id == second.id
    ));
    assert!(!relay.is_idle());
    incoming
        .send(Ok(RelayMessage::Ok {
            event_id: second.id,
            accepted: true,
            message: None,
        }))
        .await
        .unwrap();
    assert_eq!(
        send.await,
        Some(SendOutcome::Accepted {
            message: String::new()
        })
    );
    assert!(relay.is_idle());
    drop(incoming);
}

// =============================================================================
// NIP-42 single-socket authentication integration tests
// =============================================================================

struct FnPolicy<F>(F);

impl<F, Fut> AuthenticationPolicy for FnPolicy<F>
where
    F: Fn(AuthenticationChallenge) -> Fut + Send + Sync + 'static,
    Fut: std::future::Future<Output = Option<AuthenticationDecision>> + Send + 'static,
{
    fn decide(&self, challenge: AuthenticationChallenge) -> AuthenticationDecisionFuture {
        Box::pin((self.0)(challenge))
    }
}

fn fn_policy<F, Fut>(f: F) -> Arc<dyn AuthenticationPolicy>
where
    F: Fn(AuthenticationChallenge) -> Fut + Send + Sync + 'static,
    Fut: std::future::Future<Output = Option<AuthenticationDecision>> + Send + 'static,
{
    Arc::new(FnPolicy(f))
}

type StubSignFn = Arc<dyn Fn(&Event) -> SignerFuture<Signature> + Send + Sync>;

struct StubSigner {
    pubkey: PublicKey,
    behavior: StubSignFn,
}

impl Signer for StubSigner {
    fn public_key(&self) -> PublicKey {
        self.pubkey
    }

    fn signature(&self, event: &Event) -> SignerFuture<Signature> {
        (self.behavior)(event)
    }
}

fn stepped_with_policies(
    input: EventInput,
    policies: Vec<Arc<dyn AuthenticationPolicy>>,
) -> (Relay, Dial) {
    let (transport, dial) = transport();
    let relay = Relay::builder(url(), transport, input)
        .req_debounce(Duration::ZERO)
        .auth_policies(policies)
        .build();
    (relay, dial)
}

async fn reaches_auth(live: &mut Live<RelayAuthState>, expected: &RelayAuthState) {
    tokio::time::timeout(Duration::from_secs(2), async {
        while &*live.snapshot() != expected {
            live.changed().await.unwrap();
        }
    })
    .await
    .unwrap_or_else(|_| {
        panic!(
            "authentication did not reach {expected:?}; current {:?}",
            *live.snapshot()
        )
    });
}

#[tokio::test]
async fn nip42_proactive_auth_transitions_state_rewrites_open_reqs_and_never_emits_auth_event() {
    let alice = TestAccount::new("alice");
    let alice_pk = alice.public_key();
    let alice_signer: Arc<dyn Signer> = alice.signer();
    let (records, mut received) = mpsc::unbounded_channel();

    let seen_challenges = Arc::new(Mutex::new(Vec::new()));
    let recorded_challenges = Arc::clone(&seen_challenges);
    let (approve_tx, approve_rx) = oneshot::channel::<AuthenticationDecision>();
    let approve_rx = Arc::new(Mutex::new(Some(approve_rx)));

    let policy = fn_policy(move |challenge| {
        recorded_challenges.lock().unwrap().push((
            challenge.relay.clone(),
            challenge.challenge.clone(),
            challenge.account,
        ));
        let rx = approve_rx.lock().unwrap().take();
        async move {
            match rx {
                Some(rx) => rx.await.ok(),
                None => Some(AuthenticationDecision::Decline),
            }
        }
    });

    let (relay, mut dial) = stepped_with_policies(record_sink(records), vec![policy]);
    let mut auth = relay.authentication();
    assert_eq!(*auth.snapshot(), RelayAuthState::Unauthenticated);

    let req = relay.request(
        vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
        ReqOptions::default().with_auth(AuthIdentity::with_signer(Arc::clone(&alice_signer))),
    );

    let (mut writes, incoming, session) = dial.session();
    assert!(dial.recv().await.unwrap().send(session).is_ok());

    let ClientMessage::Req {
        subscription_id, ..
    } = writes.recv().await.unwrap()
    else {
        panic!("expected initial REQ");
    };
    incoming
        .send(Ok(RelayMessage::Eose {
            subscription_id: subscription_id.clone(),
        }))
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(1), async {
        let mut progress = req.progress();
        while !progress.snapshot().eose {
            progress.changed().await.unwrap();
        }
    })
    .await
    .unwrap();

    // Relay sends proactive AUTH.
    incoming
        .send(Ok(RelayMessage::Auth {
            challenge: "challenge-proactive".into(),
        }))
        .await
        .unwrap();
    reaches_auth(&mut auth, &RelayAuthState::Requested).await;
    assert_eq!(
        *seen_challenges.lock().unwrap(),
        vec![(url(), "challenge-proactive".into(), Some(alice_pk))]
    );

    // Approve policy: state moves to Authenticating(alice) and kind 22242 AUTH is written.
    approve_tx
        .send(AuthenticationDecision::Authenticate {
            signer: Arc::clone(&alice_signer),
        })
        .unwrap();
    let ClientMessage::Auth(auth_event) = writes.recv().await.unwrap() else {
        panic!("expected AUTH frame");
    };
    assert_eq!(*auth.snapshot(), RelayAuthState::Authenticating(alice_pk));
    assert_eq!(
        relay.account_match(Some(alice_pk)),
        RelayAccountMatch::ExactAccount
    );
    assert_eq!(auth_event.kind, KIND_AUTH);
    assert_eq!(auth_event.pubkey, alice_pk);
    assert_eq!(auth_event.content, "");
    assert_eq!(
        auth_event
            .tags
            .iter()
            .map(|t| t.as_slice())
            .collect::<Vec<_>>(),
        vec![
            &["relay".to_owned(), url().as_str().to_owned()][..],
            &["challenge".to_owned(), "challenge-proactive".to_owned()][..],
        ]
    );
    assert!(auth_event.verify().is_ok());

    // Relay accepts AUTH: state becomes Authenticated(alice), open REQ is rewritten under same id.
    incoming
        .send(Ok(RelayMessage::Ok {
            event_id: auth_event.id,
            accepted: true,
            message: Some(String::new()),
        }))
        .await
        .unwrap();
    reaches_auth(&mut auth, &RelayAuthState::Authenticated(alice_pk)).await;
    assert_eq!(
        relay.account_match(Some(alice_pk)),
        RelayAccountMatch::ExactAccount
    );

    let ClientMessage::Req {
        subscription_id: rewritten_id,
        ..
    } = writes.recv().await.unwrap()
    else {
        panic!("expected open REQ rewrite after AUTH OK true");
    };
    assert_eq!(rewritten_id, subscription_id);

    // AUTH event must never be fed to EventInput.
    assert!(received.try_recv().is_err());

    drop(req);
    drop(incoming);
}

#[tokio::test]
async fn nip42_closed_auth_required_parks_req_and_recovers_after_ok_true() {
    let alice = TestAccount::new("alice");
    let alice_signer: Arc<dyn Signer> = alice.signer();
    let (records, mut received) = mpsc::unbounded_channel();
    let policy = fn_policy(move |challenge| {
        let signer = challenge.signer.expect("request carried alice signer");
        async move { Some(AuthenticationDecision::Authenticate { signer }) }
    });
    let (relay, mut dial) = stepped_with_policies(record_sink(records), vec![policy]);

    let closed_called = Arc::new(AtomicUsize::new(0));
    let closed_counter = Arc::clone(&closed_called);
    let eose_called = Arc::new(AtomicUsize::new(0));
    let eose_counter = Arc::clone(&eose_called);
    let req = relay.request(
        vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
        ReqOptions {
            on_eose: Some(Arc::new(move || {
                eose_counter.fetch_add(1, Ordering::AcqRel);
            })),
            on_closed: Some(Arc::new(move |_| {
                closed_counter.fetch_add(1, Ordering::AcqRel);
            })),
            ..ReqOptions::default()
        }
        .with_auth(AuthIdentity::with_signer(alice_signer)),
    );

    let (mut writes, incoming, session) = dial.session();
    assert!(dial.recv().await.unwrap().send(session).is_ok());

    let ClientMessage::Req {
        subscription_id, ..
    } = writes.recv().await.unwrap()
    else {
        panic!("expected REQ");
    };
    // Relay sends CLOSED auth-required BEFORE sending AUTH.
    incoming
        .send(Ok(RelayMessage::Closed {
            subscription_id: subscription_id.clone(),
            message: "auth-required: login to read".into(),
        }))
        .await
        .unwrap();
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
    assert_eq!(req.progress().snapshot().state, ReqState::Active);
    assert_eq!(closed_called.load(Ordering::Acquire), 0);

    // Now relay sends AUTH challenge -> policy approves -> AUTH written.
    incoming
        .send(Ok(RelayMessage::Auth {
            challenge: "c-closed".into(),
        }))
        .await
        .unwrap();
    let ClientMessage::Auth(auth_event) = writes.recv().await.unwrap() else {
        panic!("expected AUTH");
    };
    incoming
        .send(Ok(RelayMessage::Ok {
            event_id: auth_event.id,
            accepted: true,
            message: Some(String::new()),
        }))
        .await
        .unwrap();

    // REQ is rewritten under the same subscription_id.
    let ClientMessage::Req {
        subscription_id: rewritten_id,
        ..
    } = writes.recv().await.unwrap()
    else {
        panic!("expected rewritten REQ");
    };
    assert_eq!(rewritten_id, subscription_id);

    let private_note = alice.note("private group message", 42).await;
    incoming
        .send(Ok(RelayMessage::Event {
            subscription_id: rewritten_id.clone(),
            event: private_note.clone(),
        }))
        .await
        .unwrap();
    incoming
        .send(Ok(RelayMessage::Eose {
            subscription_id: rewritten_id,
        }))
        .await
        .unwrap();

    assert_eq!(received.recv().await.unwrap().id(), private_note.id);
    tokio::time::timeout(Duration::from_secs(1), async {
        let mut progress = req.progress();
        while !progress.snapshot().eose {
            progress.changed().await.unwrap();
        }
    })
    .await
    .unwrap();
    assert_eq!(eose_called.load(Ordering::Acquire), 1);
    assert_eq!(closed_called.load(Ordering::Acquire), 0);

    drop(req);
    drop(incoming);
}

#[tokio::test]
async fn nip42_send_parks_while_policy_pending_and_unrelated_reads_keep_flowing() {
    let alice = TestAccount::new("alice");
    let alice_signer: Arc<dyn Signer> = alice.signer();
    let (records, mut received) = mpsc::unbounded_channel();

    let (tx, rx) = oneshot::channel::<AuthenticationDecision>();
    let rx = Arc::new(Mutex::new(Some(rx)));
    let policy = fn_policy(move |_challenge| {
        let rx = rx.lock().unwrap().take();
        async move { rx.unwrap().await.ok() }
    });
    let (relay, mut dial) = stepped_with_policies(record_sink(records), vec![policy]);

    let published = alice.note("secret post", 10).await;
    let mut send = relay.send(
        published.clone(),
        Some(AuthIdentity::with_signer(Arc::clone(&alice_signer))),
    );

    let (mut writes, incoming, session) = dial.session();
    assert!(dial.recv().await.unwrap().send(session).is_ok());

    let ClientMessage::Event(first_write) = writes.recv().await.unwrap() else {
        panic!("expected EVENT");
    };
    assert_eq!(first_write.id, published.id);

    // Relay refuses EVENT with auth-required and challenges.
    incoming
        .send(Ok(RelayMessage::Ok {
            event_id: published.id,
            accepted: false,
            message: Some("auth-required: sign in to publish".into()),
        }))
        .await
        .unwrap();
    incoming
        .send(Ok(RelayMessage::Auth {
            challenge: "c-send".into(),
        }))
        .await
        .unwrap();

    let mut auth = relay.authentication();
    reaches_auth(&mut auth, &RelayAuthState::Requested).await;

    // While policy is pending, send does not resolve and unrelated reads keep moving!
    assert!(
        tokio::time::timeout(Duration::from_millis(50), &mut send)
            .await
            .is_err(),
        "send must remain pending while policy waits"
    );

    let read_req = relay.request(
        vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
        ReqOptions::default(),
    );
    let ClientMessage::Req {
        subscription_id, ..
    } = writes.recv().await.unwrap()
    else {
        panic!("unrelated REQ must still be written while policy is pending");
    };
    let public_note = TestAccount::new("bob").note("public feed", 11).await;
    incoming
        .send(Ok(RelayMessage::Event {
            subscription_id: subscription_id.clone(),
            event: public_note.clone(),
        }))
        .await
        .unwrap();
    incoming
        .send(Ok(RelayMessage::Eose { subscription_id }))
        .await
        .unwrap();
    assert_eq!(received.recv().await.unwrap().id(), public_note.id);
    tokio::time::timeout(Duration::from_secs(1), async {
        let mut progress = read_req.progress();
        while !progress.snapshot().eose {
            progress.changed().await.unwrap();
        }
    })
    .await
    .unwrap();

    // Now the user approves authentication!
    tx.send(AuthenticationDecision::Authenticate {
        signer: alice_signer,
    })
    .unwrap();
    let ClientMessage::Auth(auth_event) = writes.recv().await.unwrap() else {
        panic!("expected AUTH");
    };
    incoming
        .send(Ok(RelayMessage::Ok {
            event_id: auth_event.id,
            accepted: true,
            message: Some(String::new()),
        }))
        .await
        .unwrap();

    // Both the waiting EVENT and the open REQ are rewritten.
    let mut saw_event = false;
    let mut saw_req = false;
    for _ in 0..2 {
        match writes.recv().await.unwrap() {
            ClientMessage::Event(ev) if ev.id == published.id => saw_event = true,
            ClientMessage::Req { .. } => saw_req = true,
            other => panic!("unexpected write after AUTH OK: {other:?}"),
        }
    }
    assert!(saw_event && saw_req);

    incoming
        .send(Ok(RelayMessage::Ok {
            event_id: published.id,
            accepted: true,
            message: Some("stored".into()),
        }))
        .await
        .unwrap();
    assert_eq!(
        send.await,
        Some(SendOutcome::Accepted {
            message: "stored".into()
        })
    );

    drop(read_req);
    drop(incoming);
}

#[tokio::test]
async fn nip42_decline_empty_chain_signer_error_and_relay_ok_false_end_waiting_work() {
    let alice = TestAccount::new("alice");
    let alice_pk = alice.public_key();
    let alice_signer: Arc<dyn Signer> = alice.signer();

    // 1. Policy Decline ends waiting REQ and waiting send with their auth-required: messages.
    {
        let (relay, mut dial) = stepped_with_policies(discarded_records(), vec![Arc::new(Decline)]);
        let closed_msg = Arc::new(Mutex::new(None));
        let closed_capture = Arc::clone(&closed_msg);
        let req = relay.request(
            vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
            ReqOptions {
                on_closed: Some(Arc::new(move |msg| {
                    *closed_capture.lock().unwrap() = Some(msg.to_owned());
                })),
                ..ReqOptions::default()
            }
            .with_auth(AuthIdentity::with_signer(Arc::clone(&alice_signer))),
        );
        let note = alice.note("declined send", 1).await;
        let send = relay.send(
            note.clone(),
            Some(AuthIdentity::with_signer(Arc::clone(&alice_signer))),
        );

        let (mut writes, incoming, session) = dial.session();
        assert!(dial.recv().await.unwrap().send(session).is_ok());
        let mut sub_id = None;
        for _ in 0..2 {
            match writes.recv().await.unwrap() {
                ClientMessage::Req {
                    subscription_id, ..
                } => sub_id = Some(subscription_id),
                ClientMessage::Event(_) => {}
                other => panic!("unexpected {other:?}"),
            }
        }
        let sub_id = sub_id.unwrap();

        incoming
            .send(Ok(RelayMessage::Closed {
                subscription_id: sub_id,
                message: "auth-required: req denied".into(),
            }))
            .await
            .unwrap();
        incoming
            .send(Ok(RelayMessage::Ok {
                event_id: note.id,
                accepted: false,
                message: Some("auth-required: send denied".into()),
            }))
            .await
            .unwrap();
        incoming
            .send(Ok(RelayMessage::Auth {
                challenge: "c-decline".into(),
            }))
            .await
            .unwrap();

        assert_eq!(
            send.await,
            Some(SendOutcome::Refused {
                message: "auth-required: send denied".into()
            })
        );
        tokio::time::timeout(Duration::from_secs(1), async {
            let mut progress = req.progress();
            while progress.snapshot().state != ReqState::Closed("auth-required: req denied".into())
            {
                progress.changed().await.unwrap();
            }
        })
        .await
        .unwrap();
        assert_eq!(
            *closed_msg.lock().unwrap(),
            Some("auth-required: req denied".into())
        );
        assert!(matches!(
            *relay.authentication().snapshot(),
            RelayAuthState::Rejected(_)
        ));
        assert_eq!(
            relay.account_match(Some(alice_pk)),
            RelayAccountMatch::Incompatible
        );
        drop(req);
        drop(incoming);
    }

    // 2. Empty policy chain (default) falls through and declines.
    {
        let (relay, mut dial) = stepped_with_policies(discarded_records(), vec![]);
        let note = alice.note("empty chain", 2).await;
        let send = relay.send(
            note.clone(),
            Some(AuthIdentity::with_signer(Arc::clone(&alice_signer))),
        );
        let (mut writes, incoming, session) = dial.session();
        assert!(dial.recv().await.unwrap().send(session).is_ok());
        assert!(matches!(writes.recv().await, Some(ClientMessage::Event(_))));
        incoming
            .send(Ok(RelayMessage::Ok {
                event_id: note.id,
                accepted: false,
                message: Some("auth-required: no policy".into()),
            }))
            .await
            .unwrap();
        incoming
            .send(Ok(RelayMessage::Auth {
                challenge: "c-empty".into(),
            }))
            .await
            .unwrap();
        assert_eq!(
            send.await,
            Some(SendOutcome::Refused {
                message: "auth-required: no policy".into()
            })
        );
        drop(incoming);
    }

    // 3. SignerError sets Rejected(error) and fails waiting work with its auth-required: message.
    {
        let failing_signer: Arc<dyn Signer> = Arc::new(StubSigner {
            pubkey: alice_pk,
            behavior: Arc::new(|_| {
                Box::pin(async { Err(SignerError::new("hardware key locked")) })
            }),
        });
        let signer_clone = Arc::clone(&failing_signer);
        let policy = fn_policy(move |_| {
            let signer = Arc::clone(&signer_clone);
            async move { Some(AuthenticationDecision::Authenticate { signer }) }
        });
        let (relay, mut dial) = stepped_with_policies(discarded_records(), vec![policy]);
        let _keep_open = relay.request(
            vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
            ReqOptions::default(),
        );
        let note = alice.note("signer fail", 3).await;
        let send = relay.send(
            note.clone(),
            Some(AuthIdentity::with_signer(failing_signer)),
        );
        let (mut writes, incoming, session) = dial.session();
        assert!(dial.recv().await.unwrap().send(session).is_ok());
        for _ in 0..2 {
            assert!(matches!(
                writes.recv().await,
                Some(ClientMessage::Event(_) | ClientMessage::Req { .. })
            ));
        }
        incoming
            .send(Ok(RelayMessage::Ok {
                event_id: note.id,
                accepted: false,
                message: Some("auth-required: signer needed".into()),
            }))
            .await
            .unwrap();
        incoming
            .send(Ok(RelayMessage::Auth {
                challenge: "c-sign-err".into(),
            }))
            .await
            .unwrap();
        assert_eq!(
            send.await,
            Some(SendOutcome::Refused {
                message: "auth-required: signer needed".into()
            })
        );
        assert_eq!(
            *relay.authentication().snapshot(),
            RelayAuthState::Rejected("hardware key locked".into())
        );
        drop(_keep_open);
        drop(incoming);
    }

    // 4. Relay answering AUTH with OK false ends waiting REQ and send with the AUTH refusal text.
    {
        let signer_clone = Arc::clone(&alice_signer);
        let policy = fn_policy(move |_| {
            let signer = Arc::clone(&signer_clone);
            async move { Some(AuthenticationDecision::Authenticate { signer }) }
        });
        let (relay, mut dial) = stepped_with_policies(discarded_records(), vec![policy]);
        let req = relay.request(
            vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
            ReqOptions::default().with_auth(AuthIdentity::with_signer(Arc::clone(&alice_signer))),
        );
        let note = alice.note("relay rejects auth", 4).await;
        let send = relay.send(
            note.clone(),
            Some(AuthIdentity::with_signer(Arc::clone(&alice_signer))),
        );

        let (mut writes, incoming, session) = dial.session();
        assert!(dial.recv().await.unwrap().send(session).is_ok());
        let mut sub_id = None;
        for _ in 0..2 {
            match writes.recv().await.unwrap() {
                ClientMessage::Req {
                    subscription_id, ..
                } => sub_id = Some(subscription_id),
                ClientMessage::Event(_) => {}
                other => panic!("unexpected {other:?}"),
            }
        }
        incoming
            .send(Ok(RelayMessage::Closed {
                subscription_id: sub_id.unwrap(),
                message: "auth-required: req first".into(),
            }))
            .await
            .unwrap();
        incoming
            .send(Ok(RelayMessage::Ok {
                event_id: note.id,
                accepted: false,
                message: Some("auth-required: send first".into()),
            }))
            .await
            .unwrap();
        incoming
            .send(Ok(RelayMessage::Auth {
                challenge: "c-bad".into(),
            }))
            .await
            .unwrap();
        let ClientMessage::Auth(auth_event) = writes.recv().await.unwrap() else {
            panic!("expected AUTH");
        };
        incoming
            .send(Ok(RelayMessage::Ok {
                event_id: auth_event.id,
                accepted: false,
                message: Some("restricted: unknown pubkey".into()),
            }))
            .await
            .unwrap();

        assert_eq!(
            send.await,
            Some(SendOutcome::Refused {
                message: "restricted: unknown pubkey".into()
            })
        );
        tokio::time::timeout(Duration::from_secs(1), async {
            let mut progress = req.progress();
            while progress.snapshot().state != ReqState::Closed("restricted: unknown pubkey".into())
            {
                progress.changed().await.unwrap();
            }
        })
        .await
        .unwrap();
        assert_eq!(
            *relay.authentication().snapshot(),
            RelayAuthState::Rejected("restricted: unknown pubkey".into())
        );
        assert_eq!(relay.account_match(None), RelayAccountMatch::Incompatible);
        drop(req);
        drop(incoming);
    }
}

#[tokio::test]
async fn nip42_policy_chain_evaluates_in_order_and_stops_at_first_decision() {
    let alice = TestAccount::new("alice");
    let alice_signer: Arc<dyn Signer> = alice.signer();
    let trace = Arc::new(Mutex::new(Vec::<&'static str>::new()));

    let t1 = Arc::clone(&trace);
    let p1 = fn_policy(move |_| {
        t1.lock().unwrap().push("p1");
        async { None }
    });

    let t2 = Arc::clone(&trace);
    let s2 = Arc::clone(&alice_signer);
    let p2 = fn_policy(move |_| {
        t2.lock().unwrap().push("p2");
        let signer = Arc::clone(&s2);
        async move { Some(AuthenticationDecision::Authenticate { signer }) }
    });

    let t3 = Arc::clone(&trace);
    let p3 = fn_policy(move |_| {
        t3.lock().unwrap().push("p3");
        async { Some(AuthenticationDecision::Decline) }
    });

    let (relay, mut dial) = stepped_with_policies(discarded_records(), vec![p1, p2, p3]);
    let _req = relay.request(
        vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
        ReqOptions::default(),
    );
    let (mut writes, incoming, session) = dial.session();
    assert!(dial.recv().await.unwrap().send(session).is_ok());
    assert!(matches!(
        writes.recv().await,
        Some(ClientMessage::Req { .. })
    ));

    incoming
        .send(Ok(RelayMessage::Auth {
            challenge: "chain-c".into(),
        }))
        .await
        .unwrap();
    let ClientMessage::Auth(auth_event) = writes.recv().await.unwrap() else {
        panic!("expected AUTH");
    };
    assert_eq!(auth_event.pubkey, alice.public_key());
    assert_eq!(*trace.lock().unwrap(), vec!["p1", "p2"]);
    drop(incoming);
}

#[tokio::test]
async fn nip42_replacement_auth_during_policy_or_signing_completes_without_cancellation() {
    let alice = TestAccount::new("alice");
    let alice_pk = alice.public_key();
    let alice_signer: Arc<dyn Signer> = alice.signer();

    // Case A: replacement AUTH arrives while policy is pending.
    {
        let policy_calls = Arc::new(AtomicUsize::new(0));
        let calls = Arc::clone(&policy_calls);
        let (tx, rx) = oneshot::channel();
        let rx = Arc::new(Mutex::new(Some(rx)));
        let policy = fn_policy(move |_| {
            calls.fetch_add(1, Ordering::AcqRel);
            let rx = rx.lock().unwrap().take();
            async move { rx.unwrap().await.ok() }
        });
        let (relay, mut dial) = stepped_with_policies(discarded_records(), vec![policy]);
        let _req = relay.request(
            vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
            ReqOptions::default(),
        );
        let (mut writes, incoming, session) = dial.session();
        assert!(dial.recv().await.unwrap().send(session).is_ok());
        assert!(matches!(
            writes.recv().await,
            Some(ClientMessage::Req { .. })
        ));

        incoming
            .send(Ok(RelayMessage::Auth {
                challenge: "c1".into(),
            }))
            .await
            .unwrap();
        let mut auth = relay.authentication();
        reaches_auth(&mut auth, &RelayAuthState::Requested).await;

        // Replacement AUTH while policy is in flight does not cancel or re-run policy.
        incoming
            .send(Ok(RelayMessage::Auth {
                challenge: "c2".into(),
            }))
            .await
            .unwrap();
        for _ in 0..10 {
            tokio::task::yield_now().await;
        }
        assert_eq!(policy_calls.load(Ordering::Acquire), 1);

        tx.send(AuthenticationDecision::Authenticate {
            signer: Arc::clone(&alice_signer),
        })
        .unwrap();
        let ClientMessage::Auth(auth_event) = writes.recv().await.unwrap() else {
            panic!("expected AUTH");
        };
        assert_eq!(
            auth_event
                .tags
                .iter()
                .find(|t| t.kind() == "challenge")
                .and_then(|t| t.content()),
            Some("c2")
        );
        assert_eq!(policy_calls.load(Ordering::Acquire), 1);
        drop(incoming);
    }

    // Case B: replacement AUTH arrives while signing is in flight (no generation guard).
    {
        let (sig_tx, sig_rx) = oneshot::channel::<Signature>();
        let sig_rx = Arc::new(Mutex::new(Some(sig_rx)));
        let slow_signer: Arc<dyn Signer> = Arc::new(StubSigner {
            pubkey: alice_pk,
            behavior: Arc::new(move |_| {
                let rx = sig_rx.lock().unwrap().take().unwrap();
                Box::pin(async move { Ok(rx.await.unwrap()) })
            }),
        });
        let signer_clone = Arc::clone(&slow_signer);
        let policy = fn_policy(move |_| {
            let signer = Arc::clone(&signer_clone);
            async move { Some(AuthenticationDecision::Authenticate { signer }) }
        });
        let (relay, mut dial) = stepped_with_policies(discarded_records(), vec![policy]);
        let _req = relay.request(
            vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
            ReqOptions::default(),
        );
        let (mut writes, incoming, session) = dial.session();
        assert!(dial.recv().await.unwrap().send(session).is_ok());
        assert!(matches!(
            writes.recv().await,
            Some(ClientMessage::Req { .. })
        ));

        incoming
            .send(Ok(RelayMessage::Auth {
                challenge: "c1".into(),
            }))
            .await
            .unwrap();
        let mut auth = relay.authentication();
        reaches_auth(&mut auth, &RelayAuthState::Authenticating(alice_pk)).await;

        // Replacement AUTH while signing is in flight does not abort signing.
        incoming
            .send(Ok(RelayMessage::Auth {
                challenge: "c2".into(),
            }))
            .await
            .unwrap();
        for _ in 0..10 {
            tokio::task::yield_now().await;
        }
        let raw_sig = Signature::from_byte_array([0x42; 64]);
        sig_tx.send(raw_sig).unwrap();

        let ClientMessage::Auth(auth_event) = writes.recv().await.unwrap() else {
            panic!("expected AUTH written after slow signer finished");
        };
        assert_eq!(
            auth_event
                .tags
                .iter()
                .find(|t| t.kind() == "challenge")
                .and_then(|t| t.content()),
            Some("c1")
        );
        assert_eq!(auth_event.sig, Some(raw_sig));
        drop(incoming);
    }
}

#[tokio::test]
async fn nip42_already_authenticated_socket_does_not_loop_on_further_auth_required() {
    let alice = TestAccount::new("alice");
    let alice_pk = alice.public_key();
    let alice_signer: Arc<dyn Signer> = alice.signer();
    let policy_calls = Arc::new(AtomicUsize::new(0));
    let calls = Arc::clone(&policy_calls);
    let signer_clone = Arc::clone(&alice_signer);
    let policy = fn_policy(move |_| {
        calls.fetch_add(1, Ordering::AcqRel);
        let signer = Arc::clone(&signer_clone);
        async move { Some(AuthenticationDecision::Authenticate { signer }) }
    });

    let (relay, mut dial) = stepped_with_policies(discarded_records(), vec![policy]);
    let req = relay.request(
        vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
        ReqOptions::default().with_auth(AuthIdentity::with_signer(Arc::clone(&alice_signer))),
    );
    let (mut writes, incoming, session) = dial.session();
    assert!(dial.recv().await.unwrap().send(session).is_ok());
    assert!(matches!(
        writes.recv().await,
        Some(ClientMessage::Req { .. })
    ));

    incoming
        .send(Ok(RelayMessage::Auth {
            challenge: "c1".into(),
        }))
        .await
        .unwrap();
    let ClientMessage::Auth(auth_event) = writes.recv().await.unwrap() else {
        panic!("expected AUTH");
    };
    incoming
        .send(Ok(RelayMessage::Ok {
            event_id: auth_event.id,
            accepted: true,
            message: Some(String::new()),
        }))
        .await
        .unwrap();
    let ClientMessage::Req {
        subscription_id, ..
    } = writes.recv().await.unwrap()
    else {
        panic!("expected rewritten REQ");
    };
    assert_eq!(
        *relay.authentication().snapshot(),
        RelayAuthState::Authenticated(alice_pk)
    );
    assert_eq!(policy_calls.load(Ordering::Acquire), 1);

    // Another AUTH frame and another auth-required CLOSED/OK false must NOT re-run policy.
    incoming
        .send(Ok(RelayMessage::Auth {
            challenge: "c-extra".into(),
        }))
        .await
        .unwrap();
    incoming
        .send(Ok(RelayMessage::Closed {
            subscription_id,
            message: "auth-required: still forbidden".into(),
        }))
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(1), async {
        let mut progress = req.progress();
        while progress.snapshot().state != ReqState::Closed("auth-required: still forbidden".into())
        {
            progress.changed().await.unwrap();
        }
    })
    .await
    .unwrap();

    let note = alice.note("post after auth", 9).await;
    let send = relay.send(note.clone(), Some(AuthIdentity::with_signer(alice_signer)));
    assert!(matches!(writes.recv().await, Some(ClientMessage::Event(_))));
    incoming
        .send(Ok(RelayMessage::Ok {
            event_id: note.id,
            accepted: false,
            message: Some("auth-required: no write perm".into()),
        }))
        .await
        .unwrap();
    assert_eq!(
        send.await,
        Some(SendOutcome::Refused {
            message: "auth-required: no write perm".into()
        })
    );
    assert_eq!(policy_calls.load(Ordering::Acquire), 1);
    drop(req);
    drop(incoming);
}

#[tokio::test]
async fn nip42_reconnect_resets_state_clears_declines_and_cancels_in_flight_policy() {
    let alice = TestAccount::new("alice");
    let alice_pk = alice.public_key();
    let alice_signer: Arc<dyn Signer> = alice.signer();

    // Part A: Reconnect cancels an in-flight policy future and resets state to Unauthenticated.
    {
        let cancelled = Arc::new(AtomicUsize::new(0));
        struct DropGuard(Arc<AtomicUsize>);
        impl Drop for DropGuard {
            fn drop(&mut self) {
                self.0.fetch_add(1, Ordering::AcqRel);
            }
        }
        let cancelled_clone = Arc::clone(&cancelled);
        let policy = fn_policy(move |_| {
            let guard = DropGuard(Arc::clone(&cancelled_clone));
            async move {
                let _guard = guard;
                std::future::pending::<Option<AuthenticationDecision>>().await
            }
        });

        let (relay, mut dial) = stepped_with_policies(discarded_records(), vec![policy]);
        let _req = relay.request(
            vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
            ReqOptions::default(),
        );
        let (mut writes, incoming, session) = dial.session();
        assert!(dial.recv().await.unwrap().send(session).is_ok());
        assert!(matches!(
            writes.recv().await,
            Some(ClientMessage::Req { .. })
        ));

        incoming
            .send(Ok(RelayMessage::Auth {
                challenge: "c-hang".into(),
            }))
            .await
            .unwrap();
        let mut auth = relay.authentication();
        reaches_auth(&mut auth, &RelayAuthState::Requested).await;
        assert_eq!(cancelled.load(Ordering::Acquire), 0);

        drop(incoming);
        reaches_auth(&mut auth, &RelayAuthState::Unauthenticated).await;
        assert_eq!(cancelled.load(Ordering::Acquire), 1);
    }

    // Part B: Reconnect clears decline history so the next connection can authenticate.
    {
        let attempt = Arc::new(AtomicUsize::new(0));
        let attempt_clone = Arc::clone(&attempt);
        let signer_clone = Arc::clone(&alice_signer);
        let policy = fn_policy(move |_| {
            let n = attempt_clone.fetch_add(1, Ordering::AcqRel);
            let signer = Arc::clone(&signer_clone);
            async move {
                if n == 0 {
                    Some(AuthenticationDecision::Decline)
                } else {
                    Some(AuthenticationDecision::Authenticate { signer })
                }
            }
        });
        let (relay, mut dial) = stepped_with_policies(discarded_records(), vec![policy]);
        let mut auth = relay.authentication();
        let req = relay.request(
            vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
            ReqOptions::default().with_auth(AuthIdentity::with_signer(Arc::clone(&alice_signer))),
        );

        let (mut writes, incoming, session) = dial.session();
        assert!(dial.recv().await.unwrap().send(session).is_ok());
        assert!(matches!(
            writes.recv().await,
            Some(ClientMessage::Req { .. })
        ));
        incoming
            .send(Ok(RelayMessage::Auth {
                challenge: "c1".into(),
            }))
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_secs(1), async {
            while !matches!(*auth.snapshot(), RelayAuthState::Rejected(_)) {
                auth.changed().await.unwrap();
            }
        })
        .await
        .unwrap();
        assert_eq!(
            relay.account_match(Some(alice_pk)),
            RelayAccountMatch::Incompatible
        );

        // Disconnect clears declines and resets to Unauthenticated.
        drop(incoming);
        reaches_auth(&mut auth, &RelayAuthState::Unauthenticated).await;
        assert_eq!(
            relay.account_match(Some(alice_pk)),
            RelayAccountMatch::Unattributed
        );

        // Reconnect: policy runs again and succeeds.
        let (mut writes, incoming, session) = dial.session();
        assert!(dial.recv().await.unwrap().send(session).is_ok());
        assert!(matches!(
            writes.recv().await,
            Some(ClientMessage::Req { .. })
        ));
        incoming
            .send(Ok(RelayMessage::Auth {
                challenge: "c2".into(),
            }))
            .await
            .unwrap();
        let ClientMessage::Auth(auth_event) = writes.recv().await.unwrap() else {
            panic!("expected AUTH on second connection");
        };
        incoming
            .send(Ok(RelayMessage::Ok {
                event_id: auth_event.id,
                accepted: true,
                message: Some(String::new()),
            }))
            .await
            .unwrap();
        reaches_auth(&mut auth, &RelayAuthState::Authenticated(alice_pk)).await;
        drop(req);
        drop(incoming);
    }
}

#[tokio::test]
async fn nip42_writes_signer_signature_verbatim_without_verification_or_event_input_leak() {
    let alice_pk = TestAccount::new("alice").public_key();
    let bogus_sig = Signature::from_byte_array([0xab; 64]);
    let bogus_signer: Arc<dyn Signer> = Arc::new(StubSigner {
        pubkey: alice_pk,
        behavior: Arc::new(move |_| Box::pin(async move { Ok(bogus_sig) })),
    });
    let signer_clone = Arc::clone(&bogus_signer);
    let policy = fn_policy(move |_| {
        let signer = Arc::clone(&signer_clone);
        async move { Some(AuthenticationDecision::Authenticate { signer }) }
    });

    let (records, mut received) = mpsc::unbounded_channel();
    let (relay, mut dial) = stepped_with_policies(record_sink(records), vec![policy]);
    let _req = relay.request(
        vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
        ReqOptions::default(),
    );
    let (mut writes, incoming, session) = dial.session();
    assert!(dial.recv().await.unwrap().send(session).is_ok());
    assert!(matches!(
        writes.recv().await,
        Some(ClientMessage::Req { .. })
    ));

    incoming
        .send(Ok(RelayMessage::Auth {
            challenge: "c-verbatim".into(),
        }))
        .await
        .unwrap();
    let ClientMessage::Auth(auth_event) = writes.recv().await.unwrap() else {
        panic!("expected AUTH");
    };
    assert_eq!(auth_event.sig, Some(bogus_sig));
    assert!(
        auth_event.verify().is_err(),
        "bogus signature is written verbatim"
    );

    incoming
        .send(Ok(RelayMessage::Ok {
            event_id: auth_event.id,
            accepted: true,
            message: Some(String::new()),
        }))
        .await
        .unwrap();
    assert!(matches!(
        writes.recv().await,
        Some(ClientMessage::Req { .. })
    ));
    assert!(
        received.try_recv().is_err(),
        "AUTH event must never reach EventInput"
    );
    drop(incoming);
}

#[tokio::test]
async fn nip42_anonymous_decline_still_allows_account_send_to_authenticate() {
    let bob = TestAccount::new("bob");
    let bob_pk = bob.public_key();
    let bob_signer: Arc<dyn Signer> = bob.signer();

    // Decline anonymous challenges; approve when Bob's account is named.
    let policy = fn_policy(move |challenge| async move {
        match (challenge.account, challenge.signer) {
            (Some(pk), Some(signer)) if pk == bob_pk => {
                Some(AuthenticationDecision::Authenticate { signer })
            }
            _ => Some(AuthenticationDecision::Decline),
        }
    });
    let (relay, mut dial) = stepped_with_policies(discarded_records(), vec![policy]);
    let mut auth = relay.authentication();
    let _anon_req = relay.request(
        vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
        ReqOptions::default(),
    );

    let (mut writes, incoming, session) = dial.session();
    assert!(dial.recv().await.unwrap().send(session).is_ok());
    assert!(matches!(
        writes.recv().await,
        Some(ClientMessage::Req { .. })
    ));

    // Proactive anonymous AUTH is declined.
    incoming
        .send(Ok(RelayMessage::Auth {
            challenge: "c-shared".into(),
        }))
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(1), async {
        while !matches!(*auth.snapshot(), RelayAuthState::Rejected(_)) {
            auth.changed().await.unwrap();
        }
    })
    .await
    .unwrap();
    assert_eq!(
        relay.account_match(Some(bob_pk)),
        RelayAccountMatch::Unattributed
    );

    // Bob's send gets auth-required and authenticates the socket as Bob using stored challenge!
    let bob_note = bob.note("bob publishes", 5).await;
    let send = relay.send(
        bob_note.clone(),
        Some(AuthIdentity::with_signer(bob_signer)),
    );
    assert!(matches!(writes.recv().await, Some(ClientMessage::Event(_))));
    incoming
        .send(Ok(RelayMessage::Ok {
            event_id: bob_note.id,
            accepted: false,
            message: Some("auth-required: bob must auth".into()),
        }))
        .await
        .unwrap();

    let ClientMessage::Auth(auth_event) = writes.recv().await.unwrap() else {
        panic!("expected AUTH for Bob");
    };
    assert_eq!(auth_event.pubkey, bob_pk);
    incoming
        .send(Ok(RelayMessage::Ok {
            event_id: auth_event.id,
            accepted: true,
            message: Some(String::new()),
        }))
        .await
        .unwrap();
    reaches_auth(&mut auth, &RelayAuthState::Authenticated(bob_pk)).await;

    // Bob's send and the open REQ are both rewritten.
    let mut saw_event = false;
    let mut saw_req = false;
    for _ in 0..2 {
        match writes.recv().await.unwrap() {
            ClientMessage::Event(ev) if ev.id == bob_note.id => saw_event = true,
            ClientMessage::Req { .. } => saw_req = true,
            other => panic!("unexpected {other:?}"),
        }
    }
    assert!(saw_event && saw_req);

    incoming
        .send(Ok(RelayMessage::Ok {
            event_id: bob_note.id,
            accepted: true,
            message: Some("ok".into()),
        }))
        .await
        .unwrap();
    assert_eq!(
        send.await,
        Some(SendOutcome::Accepted {
            message: "ok".into()
        })
    );
    drop(incoming);
}

#[tokio::test(start_paused = true)]
async fn check_connection_probes_connected_cancels_retrying_resets_backoff_and_ignores_idle_or_dialing()
 {
    let (relay, mut dial) = stepped(discarded_records());
    let mut state = relay.connection();

    // 1. Disconnected: check_connection() is a strict no-op (zero connects, zero demand).
    assert_eq!(*state.snapshot(), Connection::Disconnected);
    relay.check_connection();
    for _ in 0..8 {
        tokio::task::yield_now().await;
    }
    assert_eq!(dial.0.connects(), 0);
    assert_eq!(*state.snapshot(), Connection::Disconnected);

    // 2. In-flight dial (Connecting): burst of check_connection() calls does not cancel/duplicate
    //    the dial AND leaves no stale wakeup when that dial fails.
    let req = relay.request(
        vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
        Default::default(),
    );
    let first_dial = dial.recv().await.unwrap();
    reaches(&mut state, Connection::Connecting).await;
    for _ in 0..5 {
        relay.check_connection();
    }
    for _ in 0..8 {
        tokio::task::yield_now().await;
    }
    assert_eq!(dial.0.connects(), 1);

    // First dial fails -> must wait the full 200 ms backoff (zero stale wakeup from burst).
    first_dial.0.refuse();
    reaches(&mut state, Connection::Retrying).await;
    tokio::time::advance(Duration::from_millis(199)).await;
    for _ in 0..8 {
        tokio::task::yield_now().await;
    }
    assert_eq!(dial.0.connects(), 1);

    // Fail 2nd (400 ms) and 3rd (800 ms) attempts to escalate backoff.
    tokio::time::advance(Duration::from_millis(1)).await;
    dial.recv().await.unwrap().0.refuse();
    reaches(&mut state, Connection::Retrying).await;
    tokio::time::advance(Duration::from_millis(400)).await;
    dial.recv().await.unwrap().0.refuse();
    reaches(&mut state, Connection::Retrying).await;
    assert_eq!(dial.0.connects(), 3);

    // 3. Ordinary demand wakeup while Retrying (opening another Req) preserves the 800 ms backoff.
    let _req2 = relay.request(
        vec![FilterSnapshot::new().kind(KIND_METADATA)],
        Default::default(),
    );
    tokio::time::advance(Duration::from_millis(100)).await;
    for _ in 0..8 {
        tokio::task::yield_now().await;
    }
    assert_eq!(dial.0.connects(), 3);

    // 4. Retrying: check_connection() cancels the remaining 700 ms immediately and resets failures=0.
    relay.check_connection();
    let forced_dial = tokio::time::timeout(Duration::from_millis(50), dial.recv())
        .await
        .expect("check_connection must dial immediately")
        .unwrap();
    assert_eq!(dial.0.connects(), 4);

    // Because failures was reset to 0, failing this dial waits 200 ms (not 1600 ms).
    forced_dial.0.refuse();
    reaches(&mut state, Connection::Retrying).await;
    tokio::time::advance(Duration::from_millis(199)).await;
    for _ in 0..8 {
        tokio::task::yield_now().await;
    }
    assert_eq!(dial.0.connects(), 4);
    tokio::time::advance(Duration::from_millis(1)).await;
    let connected_session = dial.recv().await.unwrap().0.accept();
    reaches(&mut state, Connection::Connected).await;
    assert_eq!(dial.0.connects(), 5);

    // 5. Connected: check_connection() forwards to TransportConnection::check_liveness().
    assert_eq!(connected_session.liveness_checks(), 0);
    relay.check_connection();
    assert_eq!(connected_session.liveness_checks(), 1);
    assert_eq!(dial.0.liveness_checks(), 1);
    assert_eq!(*state.snapshot(), Connection::Connected);

    // 6. Post-drop pause (Connecting with remaining demand): check_connection() cuts 100 ms short.
    connected_session.disconnect();
    reaches(&mut state, Connection::Connecting).await;
    assert_eq!(dial.0.connects(), 5);
    relay.check_connection();
    let post_drop_dial = tokio::time::timeout(Duration::from_millis(20), dial.recv())
        .await
        .expect("check_connection must cut post-drop pause short")
        .unwrap();
    assert_eq!(dial.0.connects(), 6);
    drop(post_drop_dial);
    drop((req, _req2));
}
