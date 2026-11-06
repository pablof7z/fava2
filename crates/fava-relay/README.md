# fava-relay

One relay: a reconnecting WebSocket-shaped session that writes NIP-01 `EVENT`/`REQ`/`CLOSE` frames,
reads back `OK`/`EVENT`/`EOSE`/`CLOSED`/`NOTICE`, and fetches a relay's NIP-11 document over HTTP.
It owns the NIP-01 wire codec and asks a caller-supplied `Transport` to open connections and
fetch relay documents.

A `Relay` does no signature/id verification of what it sends, and verifies both the id and the
signature of an inbound `EVENT` before handing it on (see [Accepted events](#accepted-events)). It
makes no decision about which relays to use and does not read or write a cache; a registry that
picks or reuses `Relay`s is a separate owner — see [Scope](#scope).

## State

- `Relay::new` must be called from inside a Tokio runtime: it spawns one background task (via
  `tokio::spawn`) that drives the relay for as long as any strong handle to its shared state
  exists — a `Relay` clone, a retained `Req`, or an unreleased `SendHandle` (a `SendReply` from
  `release()` does not count; see [Connection and sends](#connection-and-sends)). The task itself
  holds a weak reference, upgraded to a strong one for the whole of each connect/write/session
  cycle; only once it finds nothing giving the relay demand does it drop back to that weak
  reference and wait. From that idle point, the very last external handle dropping wakes it and it
  ends on its own, with no separate call needed. There is no relay-level timeout on connecting: a
  `Transport::connect` call that never resolves holds the task (and so the relay's whole state)
  open for exactly that long, whether or not anything still wants the relay by then.
- **Demand** is retaining a `Req` (from `request`) or an unreleased `SendHandle` (from `send`), until it
  resolves, is dropped, or is released. Holding, cloning or merely observing a `Relay` —
  `connection()`, `nip11()` — creates no demand by itself, and neither does holding a `SendReply`.
  The connection opens once anything creates demand and closes once nothing holds any.
- Pending sends are keyed by event id: two `send()` calls for the same `Event` share one tracked
  entry and one wire write, but each caller's own `SendHandle` keeps an independent `SendProgress`.
- A `Req` references the relay subscriptions (`REQ` messages) that serve its filters; a relay
  subscription's `holders` are the `Req`s that reference it. New relay subscriptions wait about
  5 ms (`DEFAULT_REQ_DEBOUNCE`, or the length `Relay::with_req_debounce` takes) for others (the first one sets the deadline) and, while they wait, filters that are equal or
  differ in the values of one field become one. A new filter is compared with every relay
  subscription already on the relay, sent or waiting: the `Req` references each one that covers
  all or part of it (same `since` and `until`, no `limit` unless equal, every field the open
  filter constrains a subset, at most one field partly), and only the values nothing covers are
  written. Nothing uncovered writes nothing. A subscription is written once per connection and
  is never merged, narrowed, widened or replaced after it was written. Once two subscriptions of
  the same `Req` that differ in the values of one field both have their `EOSE`, a new
  subscription for their union is written under a new id with `limit: 1`, and when it has its
  `EOSE` the `Req`s move to it and both are `CLOSE`d, so a filter that grows ends as one `REQ`.
  A subscription is `CLOSE`d when its last holder lets go. Each `Req` keeps its own independent `Live<ReqProgress>`, combined from the
  subscriptions it references (`Closed` if any is closed, else `Pending` if any is unwritten,
  else `Active`; `eose` when all have theirs) and kept in step as those facts change.
- `relay.subscriptions()` lists the relay's REQs as `RelaySubscription { id, filters, holders,
  progress }`, republished whenever one opens, closes or changes progress. `holders` counts
  the `Req`s referencing the REQ; the same `ReqProgress` goes into each of them. A REQ leaves the list
  once its `CLOSE` is written, or when a disconnect finds no holder left. Reading it is passive,
  like `connection()`.
- `relay.connection()` is fully passive: reading it never has a side effect. `relay.nip11()` is not:
  its first call always starts one HTTP fetch — a real side effect — even though it never opens a
  WebSocket, and it arms every later connection (opened for some other reason) to fetch again. A
  fetch that fails after a document was already read keeps the last document.
- `Relay` is a cheap `Clone` `Arc` handle over this shared state: another handle to the same
  connection, the same pending sends and the same REQs.

## Connection and sends

`relay.send(event)` (`event: fava_primitives::Event`, already signed) returns a `SendHandle` at once. `SendHandle`
implements `Future<Output = Option<SendOutcome>>`: it resolves to `Some(SendOutcome::Accepted { message })` or
`Some(SendOutcome::Refused { message })` only on the relay's own `OK` for that event id. While retained
(not released) a `SendHandle` has no other way to settle — it is written again on every new connection
for as long as it is held, indefinitely, until that `OK` actually arrives. Drop it, or call
`release()`, if it should stop being retried; dropping it closes its `progress()` views the same
moment. `send.progress()` is a `Live<SendProgress>` counting actual connection attempts made while
that handle is retained — a second `SendHandle` for the same event, made after the first one already
wrote it, starts its own count at zero.

`send.release()` consumes the `SendHandle` and gives a `SendReply`. Releasing stops this handle's
rewrite-and-retry; whether the `SendReply` still receives an answer depends on whether the
connection the event was last written on is still the relay's current one by the time the `OK`
arrives. If that connection ends first, without an `OK` — including because nothing else is left
giving the relay demand — the `SendReply` resolves to `None`; a fresh `send()` of the same event is
an independent retry cycle on whatever connection is current. `SendReply` itself has no
`progress()`; a `Live<SendProgress>` taken from the `SendHandle` beforehand keeps working after release,
though it stops advancing (a released answer is no longer retried, so it never gains another
attempt) — if the event had never actually been written, that view closes the moment `release()`
is called; if it had, releasing leaves it open a while longer, closing only once that answer is
finally removed by an `OK`/`Refused`, a disconnect, or no longer being wanted.

`relay.request(filters, ReqOptions::default())` returns a `Req` at once; see [State](#state) for how REQs share a wire
subscription. `req.progress()` is a `Live<ReqProgress>`: `state` is `ReqState::Pending` (not yet on
the wire for the current connection), `Active` (written), or `Closed(message)` (the relay closed
this subscription with a `CLOSED` message). `Closed` is per-connection, not terminal for the `Req`:
a reconnect resets every still-retained subscription's state back to `Pending` and rewrites its
`REQ`, `Closed` included. `req.set_filters(new)` plans the demand again for those filters,
referencing what the new filters need before it lets go of what they no longer need, so a
subscription it still uses is neither closed nor rewritten; a smaller filter that is still
covered writes nothing. It is a no-op only when called with filters that already
equal what this exact `Req` currently has. The same `progress()` `Live` keeps working across any number
of `set_filters()` calls; it closes only when this `Req` itself drops. `eose` is a plain flag, not a
state: it becomes `true` once the relay's `EOSE` arrives, after the events the relay sent before it
have been delivered or rejected (`Relay::new` takes `EventInput { record, settled }` from one
`FavaEvents::input()`), and goes back to `false` on every
reconnect; holding the `Req` after `EOSE` keeps asking for later matching events.
`relay.request(filters, options)` takes `ReqOptions`: three optional callbacks, one per kind of frame,
and `groupable`. `on_event_seen(event)` runs for every `EVENT` frame on any subscription the `Req`
references whose event `fava-events` verified and kept or already held, repeats included (the held
`Arc<Event>`), and never for an invalid, deleted or expired event. A covering subscription carries
events outside the `Req`'s own filters, and an event can arrive on two subscriptions the `Req`
references, so check an event against the filters when only matches matter; `on_eose()` runs when
all the subscriptions the `Req` references have their `EOSE`; `on_closed(message)` for the `CLOSED`
of any of them. `on_eose` and `on_closed` can run again after a reconnect, which rewrites the `REQ`.
Every callback runs on the event worker: `on_event_seen` as the continuation that `EventInput::record`
carries with the event (a frame no request listens to passes none), `on_eose` and `on_closed`
through `EventInput::settled`, after the events the relay sent before them, and
`on_eose` after `progress()` reads `eose`. No callback runs under a lock of this crate. A frame is
reported when its subscription is on the connection it was read from, even if the connection ends
before the callback runs; an `EOSE` or `CLOSED` whose subscription is no longer on that connection
when its turn comes is dropped. The callbacks belong to the demand: they follow it through
`set_filters` and end with the `Req`. A `Req` that comes to reference only subscriptions which
already have their `EOSE` hears `on_eose` at once (through `settled`, if they still have their
`EOSE` on that connection) and then only the frames that arrive after it referenced them. A closed
subscription is never referenced by a new `Req`: an equal request opens a subscription of its own.
`groupable: false` gives a `Req` a `REQ` of its own: it references no other subscription and none
references its, also across `set_filters`. Dropping the
last `Req` on a subscription writes `CLOSE` for it only if that subscription's `REQ` had actually been
written on the current connection; one that never made it onto the wire — for example, the relay
is not currently connected — is simply forgotten, since there is nothing on the wire to close. A
`Req` yields no events itself — see [Accepted events](#accepted-events).

`relay.connection()` is a `Live<Connection>`, `Connection` being `Disconnected` (no session, no attempt:
initially, and whenever the relay waits with no demand), `Connecting` (an attempt is in flight),
`Connected` or `Retrying` (the last attempt failed and the relay waits to try again).
`Connected` runs from the moment an actual transport session is acquired
until the relay stops using it — on a failed initial write, no remaining work, or the session's
`incoming` ending or erroring. It reflects whether the relay currently has a usable session, not
whether that session's own background work (such as a `Transport`'s reader/writer tasks) has
actually finished; a `Transport` implementation's own cleanup, if any, happens independently and is
not awaited here. Both it and `nip11()` close only when the relay's whole shared state finally drops
(see [State](#state)), not from any call of their own.

## Accepted events

`Relay::new` takes a `fava_event_model::EventInput`, whose `record` is a `fava_event_model::EventRecorder` (`Arc<dyn Fn(EventWithRelays, Option<EventContinuation>) + std::marker::Send + Sync>`), as its sink for
everything the relay accepts, and calls it **synchronously**, inline on its own background task,
once per accepted event, with no relay-internal lock held across the call. There are
two distinct sources handed to it:

- An inbound `EVENT` is wrapped in one `fava_event_model::EventWithRelays` (relays: just this
  relay's URL, which showed the event) and passed to the sink. `fava-relay` does not check its id or
  signature; `fava-events` does.
- An `OK { accepted: true, .. }` re-emits the *caller's own* `Event` — the exact value given to
  `send(event)` — the same way (the caller is
  trusted to have signed what it asked to send). `OK { accepted: false, .. }` emits nothing.

## NIP-11 document

`relay.nip11()` is a `Live<Option<Result<RelayDocument, String>>>`: `None` while the first fetch is
in flight, `Ok(RelayDocument { fields, self_key })` with the document's JSON `fields` as served and
`self_key` (the relay's own `self` field, parsed as a `PublicKey` when present and valid), or
`Err(message)` — either "relay serves no NIP-11 document" for a transport that answers with `None`,
or the transport's error text.

## Scope

- **NIP-42 AUTH, observing `NOTICE`.** These belong to `Relay` — answering AUTH and surfacing
  `NOTICE` are part of what a relay connection does — but
  none is built yet: the wire codec and relay runtime carry no `AUTH` frame handling;
  `RelayMessage::Notice` is decoded by `decode`, but the relay runtime's `receive()`
  has no match arm for it, so nothing surfaces it publicly yet. Which account authenticates a
  connection, and what happens when AUTH fails, is [Authentication](../../docs/specs/authentication.md)'s
  to decide; answering AUTH on the connection itself is still `fava-relay`'s unfinished work.
- **A relay registry.** Callers can reuse `Relay` handles through a registry. Each `Relay` owns
  the connection work requested through its handles.
- Relay scoring, blocklists, address filtering, NIP-50 `search`, and NIP-77 negentropy are out of
  scope.

## Observe an existing connection

`relay.transport()` returns its active `Arc<dyn TransportConnection>`, or `None` when it is
disconnected. Install a synchronous callback with `connection.on_traffic(Some(callback)).await`;
remove it with `connection.on_traffic(None).await`. Installation returns once both directions
are monitored, and removal returns once both have stopped invoking the callback. The handle
identifies this connection; a reconnect creates another handle.

`Traffic::Sending(&str)` supplies the exact outgoing text before its write attempt.
`Traffic::Sent` or `Traffic::SendFailed(&TransportError)` supplies its local outcome.
`Traffic::Received(&str)` supplies incoming text before decoding, including unrecognized text.
Each callback receives the borrowed relay URL and `Traffic` observation. Callbacks are serialized
in local observation order. Keep or display observations in the callback
when needed; the connection retains no traffic history. A successful local write does not prove
relay receipt, and these observations describe Nostr text messages rather than physical packets.

## Implementing `Transport`

A `Transport` is `std::marker::Send + Sync + 'static` with two methods:

```text
fn connect(&self, relay: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>>;
fn document(&self, relay: RelayUrl) -> BoxFuture<Result<Option<JsonValue>, TransportError>>;
```

`connect` resolves to one `TransportSession { connection, incoming }`:

- `connection: Arc<dyn TransportConnection>` — `write(&self, message: ClientMessage) -> BoxFuture<Result<(),
  TransportError>>`. The relay calls this to write every `EVENT`/`REQ`/`CLOSE` message for this
  session; a call that resolves `Err` tells the relay this session is unusable and it moves on to
  reconnecting.
- `incoming: mpsc::Receiver<Result<RelayMessage, TransportError>>` — the implementor decodes each
  message it reads (`fava_relay::decode`) and sends the result here; an `Err` or a closed channel
  ends the session the same way a write failure does. A message `decode` cannot parse, or one of a
  kind `fava-relay` does not handle, should be skipped rather than sent — it must not end the
  session.

When a session ends, `connection()` leaves `Connected` right away (`Disconnected` with no demand left,
`Connecting` otherwise); a `connect` call itself failing shows `Retrying` and is retried after a
short pause, and its error is kept in `relay.connect_error()` (a `Live<Option<TransportError>>`)
until a connection opens. A session ending does not set it. Stopping a reader and writer promptly on each other's end is the
implementation's own concern.

`document` answers a NIP-11 fetch without opening a `connect` session: `Ok(Some(fields))` for a
document, `Ok(None)` for a relay that serves none (such as an HTTP 404), `Err(..)` for a transport
failure.

## API

```text
impl Relay {
    fn new(relay: RelayUrl, transport: Arc<dyn Transport>, input: EventInput) -> Relay
    fn url(&self) -> &RelayUrl
    fn send(&self, event: fava_primitives::Event) -> SendHandle
    fn request(&self, filters: Vec<FilterSnapshot>, options: ReqOptions) -> Req
    fn connection(&self) -> Live<Connection>
    fn connect_error(&self) -> Live<Option<TransportError>>
    fn subscriptions(&self) -> Live<Arc<[RelaySubscription]>>
    fn nip11(&self) -> Live<Option<Result<RelayDocument, String>>>
}
// Relay: Clone

impl SendHandle {                         // Future<Output = Option<SendOutcome>>
    fn progress(&self) -> Live<SendProgress>
    fn release(self) -> SendReply
}
impl SendReply {}                         // Future<Output = Option<SendOutcome>>

impl Req {
    fn progress(&self) -> Live<ReqProgress>
    fn set_filters(&self, filters: Vec<FilterSnapshot>)
}
// Req, SendHandle: Drop sends CLOSE / stops retrying this handle's demand.

enum SendOutcome { Accepted { message: String }, Refused { message: String } }
struct SendProgress { attempts: u32 }
struct ReqProgress { state: ReqState, eose: bool }
struct ReqOptions {                       // Default: groupable true, no callbacks
    groupable: bool,
    on_event_seen: Option<Arc<dyn Fn(&Arc<Event>) + Send + Sync>>,
    on_eose: Option<Arc<dyn Fn() + Send + Sync>>,
    on_closed: Option<Arc<dyn Fn(&str) + Send + Sync>>,
}
struct RelaySubscription { id: String, filters: Vec<FilterSnapshot>, holders: usize, progress: ReqProgress }
enum ReqState { Pending, Active, Closed(String) }
struct RelayDocument { fields: serde_json::Value, self_key: Option<fava_primitives::PublicKey> }
type EventContinuation = Box<dyn FnOnce(Option<Arc<Event>>) + Send>
type EventRecorder = Arc<dyn Fn(fava_event_model::EventWithRelays, Option<EventContinuation>) + std::marker::Send + Sync>
struct EventInput { record: EventRecorder, settled: Arc<dyn Fn(Box<dyn FnOnce() + Send>) + Send + Sync> }

trait Transport: std::marker::Send + Sync + 'static {
    fn connect(&self, relay: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>>;
    fn document(&self, relay: RelayUrl) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>>;
}
struct TransportSession {
    connection: Arc<dyn TransportConnection>,
    incoming: tokio::sync::mpsc::Receiver<Result<RelayMessage, TransportError>>,
}
trait TransportConnection: std::marker::Send + Sync + 'static {
    fn write(&self, message: ClientMessage) -> BoxFuture<Result<(), TransportError>>;
    fn close(&self);
    fn on_traffic(&self, callback: Option<TrafficCallback>) -> BoxFuture<Result<(), TransportError>>;
}
struct TransportError(String);            // new(impl Into<String>), Display, Error
type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + std::marker::Send + 'static>>;

enum ClientMessage {
    Event(fava_primitives::Event),
    Req { subscription_id: String, filters: Vec<FilterSnapshot> },
    Close { subscription_id: String },
}
enum RelayMessage {
    Event { subscription_id: String, event: fava_primitives::Event },
    Eose { subscription_id: String },
    Closed { subscription_id: String, message: String },
    Ok { event_id: EventId, accepted: bool, message: Option<String> },
    Notice { message: String },
}
struct WireError(String);                 // Display, Error
fn encode(message: &ClientMessage) -> Result<String, WireError>
fn decode(text: &str) -> Result<Option<RelayMessage>, WireError>
```

`fava-relay` re-exports nothing from its dependencies; the examples below name `fava_primitives::Event`,
the other `fava_primitives` types (`EventId`, `FilterSnapshot`, `PublicKey`, `RelayUrl`) and `fava_event_model::EventWithRelays`
from each crate's own dependency. `Live` is `fava-live`'s type; `snapshot()`, `changed()` and
closure are that crate's contract, used here as shown below.

## Using it

The examples below use in-process transports to show frames, progress and lifetime through the
same `Transport` interface a network implementation supplies.

### Send an event through a real sink, then watch the relay disconnect on its own

```rust
use std::sync::Arc;
use fava_event_model::EventWithRelays;
use fava_relay::{
    BoxFuture, Connection, RelayMessage, ClientMessage, Relay, SendOutcome, Transport, TransportError,
    TransportSession, TransportConnection,
};
use fava_test_support::TestAccount;
use fava_primitives::RelayUrl;
use serde_json::Value as JsonValue;
use tokio::sync::{mpsc, oneshot};

/// Hands each new connection's writer side a channel the test drives by hand,
/// and lets the test answer each connection attempt in turn.
#[derive(Clone)]
struct TestTransport {
    connects: mpsc::UnboundedSender<oneshot::Sender<TransportSession>>,
}

struct RecordingWriter(mpsc::UnboundedSender<ClientMessage>);

impl TransportConnection for RecordingWriter {
    fn write(&self, message: ClientMessage) -> BoxFuture<Result<(), TransportError>> {
        let sent = self.0.send(message);
        Box::pin(async move { sent.map_err(|_| TransportError::new("connection closed")) })
    }
    fn close(&self) {}
}

impl Transport for TestTransport {
    fn connect(&self, _relay: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
        let connects = self.connects.clone();
        Box::pin(async move {
            let (session, received) = oneshot::channel();
            connects
                .send(session)
                .map_err(|_| TransportError::new("transport stopped"))?;
            received.await.map_err(|_| TransportError::new("connection refused"))
        })
    }

    fn document(&self, _relay: RelayUrl) -> BoxFuture<Result<Option<JsonValue>, TransportError>> {
        Box::pin(async { Ok(None) })
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let (connects, mut connection_requests) = mpsc::unbounded_channel();
    let transport = Arc::new(TestTransport { connects });

    // Forward each accepted or returned event to the consumer's channel.
    let (sunk, mut arrived) = mpsc::unbounded_channel::<EventWithRelays>();
    let records: fava_event_model::EventRecorder = Arc::new(move |record, _| {
        let _ = sunk.send(record);
    });
    let relay = Relay::new(
        "wss://relay.example".parse::<RelayUrl>().unwrap(),
        transport,
        fava_event_model::EventInput { record: records, settled: Arc::new(|task| task()) },
    );
    let mut connection = relay.connection();
    assert_eq!(*connection.snapshot(), Connection::Disconnected);

    let event = TestAccount::new("alice").note("hello", 1).await;
    let send = relay.send(event);

    // Answer the connection the relay opened because `send` gave it demand.
    let accept = connection_requests.recv().await.unwrap();
    let (writes, mut written) = mpsc::unbounded_channel();
    let (incoming_tx, incoming_rx) = mpsc::channel(8);
    assert!(
        accept
            .send(TransportSession {
                connection: Arc::new(RecordingWriter(writes)),
                incoming: incoming_rx,
            })
            .is_ok()
    );

    let sent_id = match written.recv().await.unwrap() {
        ClientMessage::Event(written) => written.id,
        other => panic!("expected EVENT, got {other:?}"),
    };
    while *connection.snapshot() != Connection::Connected {
        connection.changed().await.unwrap();
    }

    // The transport decodes the relay's answer and hands it to `incoming`;
    // here the test plays the relay's part directly.
    incoming_tx
        .send(Ok(RelayMessage::Ok {
            event_id: sent_id,
            accepted: true,
            message: Some("stored".into()),
        }))
        .await
        .unwrap();

    assert_eq!(
        send.await,
        Some(SendOutcome::Accepted { message: "stored".into() })
    );
    // An accepted `OK` re-emits the caller's own event to the sink.
    assert_eq!(arrived.recv().await.unwrap().id(), sent_id);

    // Nothing retains any demand anymore (the only `SendHandle` already resolved),
    // so the relay disconnects on its own, the ordinary way.
    while *connection.snapshot() != Connection::Disconnected {
        connection.changed().await.unwrap();
    }
}
```

### Share a REQ, reach EOSE, refilter without losing the other holder, then close

```rust
use std::sync::Arc;
use fava_relay::{ClientMessage, Relay, ReqState};
use fava_primitives::{FilterSnapshot, KIND_METADATA, KIND_TEXT_NOTE, RelayUrl};
use tokio::sync::{mpsc, oneshot};
# use fava_relay::{BoxFuture, RelayMessage, Transport, TransportError, TransportSession, TransportConnection};
# use serde_json::Value as JsonValue;
# #[derive(Clone)]
# struct TestTransport { connects: mpsc::UnboundedSender<oneshot::Sender<TransportSession>> }
# struct RecordingWriter(mpsc::UnboundedSender<ClientMessage>);
# impl TransportConnection for RecordingWriter {
#     fn write(&self, message: ClientMessage) -> BoxFuture<Result<(), TransportError>> {
#         let sent = self.0.send(message);
#         Box::pin(async move { sent.map_err(|_| TransportError::new("connection closed")) })
#     }
#     fn close(&self) {}
# }
# impl Transport for TestTransport {
#     fn connect(&self, _relay: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
#         let connects = self.connects.clone();
#         Box::pin(async move {
#             let (session, received) = oneshot::channel();
#             connects.send(session).map_err(|_| TransportError::new("transport stopped"))?;
#             received.await.map_err(|_| TransportError::new("connection refused"))
#         })
#     }
#     fn document(&self, _relay: RelayUrl) -> BoxFuture<Result<Option<JsonValue>, TransportError>> {
#         Box::pin(async { Ok(None) })
#     }
# }

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let (connects, mut connection_requests) = mpsc::unbounded_channel();
    let transport = Arc::new(TestTransport { connects });
    let records: fava_event_model::EventRecorder = Arc::new(|_record: fava_event_model::EventWithRelays, _then| {});
    let relay = Relay::new(
        "wss://relay.example".parse::<RelayUrl>().unwrap(),
        transport,
        fava_event_model::EventInput { record: records, settled: Arc::new(|task| task()) },
    );

    let notes = vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)];
    let first = relay.request(notes.clone(), Default::default());
    assert_eq!(first.progress().snapshot().state, ReqState::Pending);

    let accept = connection_requests.recv().await.unwrap();
    let (writes, mut written) = mpsc::unbounded_channel();
    let (incoming_tx, incoming_rx) = mpsc::channel(8);
    assert!(
        accept
            .send(TransportSession {
                connection: Arc::new(RecordingWriter(writes)),
                incoming: incoming_rx,
            })
            .is_ok()
    );
    let subscription_id = match written.recv().await.unwrap() {
        ClientMessage::Req { subscription_id, .. } => subscription_id,
        other => panic!("expected REQ, got {other:?}"),
    };
    assert_eq!(first.progress().snapshot().state, ReqState::Active);

    // A second `Req` with the *same* filters joins the subscription already
    // on the wire: no new REQ is written for it, and the joining demand's own
    // `Live` is caught up to the subscription's current facts at once. `written`
    // is an ordered queue with nothing else expected on it yet, so the very
    // next message this example reads — the refiltered REQ below — proves that:
    // a spurious second REQ for this join would arrive first and fail that
    // match instead.
    let second = relay.request(notes.clone(), Default::default());
    assert_eq!(second.progress().snapshot().state, ReqState::Active);

    incoming_tx
        .send(Ok(RelayMessage::Eose {
            subscription_id: subscription_id.clone(),
        }))
        .await
        .unwrap();
    // Both `Req`s observe the shared subscription's facts, each on its own value.
    let mut first_progress = first.progress();
    while !first_progress.snapshot().eose {
        first_progress.changed().await.unwrap();
    }
    let mut second_progress = second.progress();
    while !second_progress.snapshot().eose {
        second_progress.changed().await.unwrap();
    }

    // Refiltering `first` moves its demand to a new subscription; `second`
    // alone still holds the old one, so it is not closed by this.
    first.set_filters(vec![FilterSnapshot::new().kind(KIND_METADATA)]);
    let new_subscription_id = match written.recv().await.unwrap() {
        ClientMessage::Req { subscription_id, filters } => {
            assert_eq!(filters, vec![FilterSnapshot::new().kind(KIND_METADATA)]);
            subscription_id
        }
        other => panic!("expected REQ, got {other:?}"),
    };
    assert_ne!(new_subscription_id, subscription_id);

    // A third, distinct-filter `Req` proves the old subscription is still
    // untouched at this point, within one bounded pass: `write_pending`
    // writes every subscription that needs one in a single call, in
    // ascending subscription-id order (ids are assigned "fava-1", "fava-2", ...
    // in this relay, and plain string order matches creation order for as
    // long as none has reached two digits, true of this whole example). The
    // old subscription's id sorts before this third one's, so if it had been
    // wrongly left closable, its `CLOSE` would be written first in this same
    // pass and show up here instead of the `REQ` this asserts on.
    let third = relay.request(vec![FilterSnapshot::new().kind(7)], Default::default());
    let third_subscription_id = match written.recv().await.unwrap() {
        ClientMessage::Req { subscription_id, filters } => {
            assert_eq!(filters, vec![FilterSnapshot::new().kind(7)]);
            subscription_id
        }
        other => panic!("expected REQ, got {other:?}"),
    };

    // `second` was the last holder of the old subscription: dropping it
    // closes that one.
    drop(second);
    assert!(matches!(
        written.recv().await,
        Some(ClientMessage::Close { subscription_id: closed }) if closed == subscription_id
    ));
    // `first` was the refiltered subscription's only holder; dropping it closes that one.
    drop(first);
    assert!(matches!(
        written.recv().await,
        Some(ClientMessage::Close { subscription_id: closed }) if closed == new_subscription_id
    ));
    // `third` was the reaction subscription's only holder; dropping it closes that one.
    drop(third);
    assert!(matches!(
        written.recv().await,
        Some(ClientMessage::Close { subscription_id: closed }) if closed == third_subscription_id
    ));

    // Nothing else is retained now; the queue holds no further frames once
    // the relay, with no demand left, drops this connection's writer.
    assert_eq!(written.recv().await, None);
}
```

### Watch a `SendHandle`'s progress across a reconnect, then release it while another demand keeps it reachable

```rust
use std::sync::Arc;
use fava_relay::{Relay, SendOutcome};
use fava_test_support::TestAccount;
use fava_primitives::{FilterSnapshot, KIND_TEXT_NOTE, RelayUrl};
use tokio::sync::{mpsc, oneshot};
# use fava_relay::{BoxFuture, RelayMessage, ClientMessage, Transport, TransportError, TransportSession, TransportConnection};
# use serde_json::Value as JsonValue;
# #[derive(Clone)]
# struct TestTransport { connects: mpsc::UnboundedSender<oneshot::Sender<TransportSession>> }
# struct RecordingWriter(mpsc::UnboundedSender<ClientMessage>);
# impl TransportConnection for RecordingWriter {
#     fn write(&self, message: ClientMessage) -> BoxFuture<Result<(), TransportError>> {
#         let sent = self.0.send(message);
#         Box::pin(async move { sent.map_err(|_| TransportError::new("connection closed")) })
#     }
#     fn close(&self) {}
# }
# impl Transport for TestTransport {
#     fn connect(&self, _relay: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
#         let connects = self.connects.clone();
#         Box::pin(async move {
#             let (session, received) = oneshot::channel();
#             connects.send(session).map_err(|_| TransportError::new("transport stopped"))?;
#             received.await.map_err(|_| TransportError::new("connection refused"))
#         })
#     }
#     fn document(&self, _relay: RelayUrl) -> BoxFuture<Result<Option<JsonValue>, TransportError>> {
#         Box::pin(async { Ok(None) })
#     }
# }

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let event = TestAccount::new("alice").note("progress across a reconnect", 1).await;
    let (connects, mut connection_requests) = mpsc::unbounded_channel();
    let transport = Arc::new(TestTransport { connects });
    let records: fava_event_model::EventRecorder = Arc::new(|_record: fava_event_model::EventWithRelays, _then| {});
    let relay = Relay::new(
        "wss://relay.example".parse::<RelayUrl>().unwrap(),
        transport,
        fava_event_model::EventInput { record: records, settled: Arc::new(|task| task()) },
    );

    // This `Req` is the *other* demand that will keep the connection open
    // long enough, after release below, for the in-flight answer to arrive.
    let _kept_open = relay.request(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)], Default::default());

    let send = relay.send(event.clone());

    let first = connection_requests.recv().await.unwrap();
    let (writes, mut written) = mpsc::unbounded_channel();
    let (incoming_tx, incoming_rx) = mpsc::channel(8);
    assert!(
        first
            .send(TransportSession {
                connection: Arc::new(RecordingWriter(writes)),
                incoming: incoming_rx,
            })
            .is_ok()
    );
    assert!(matches!(written.recv().await, Some(ClientMessage::Event(written)) if written.id == event.id));
    assert_eq!(send.progress().snapshot().attempts, 1);

    // Ending this connection (closing its `incoming`) leaves the `Req`'s
    // demand in place, so the relay reconnects and rewrites the still
    // unanswered event: `attempts` counts this second connection too.
    drop(incoming_tx);
    let second = connection_requests.recv().await.unwrap();
    let (writes, mut written) = mpsc::unbounded_channel();
    let (incoming_tx, incoming_rx) = mpsc::channel(8);
    assert!(
        second
            .send(TransportSession {
                connection: Arc::new(RecordingWriter(writes)),
                incoming: incoming_rx,
            })
            .is_ok()
    );
    assert!(matches!(written.recv().await, Some(ClientMessage::Event(written)) if written.id == event.id));
    assert_eq!(send.progress().snapshot().attempts, 2);

    // Releasing stops further rewrites of this handle's demand, but `_kept_open`
    // keeps this very connection alive, so the answer already in flight on it
    // still arrives.
    let reply = send.release();
    incoming_tx
        .send(Ok(RelayMessage::Ok {
            event_id: event.id,
            accepted: true,
            message: Some("stored".into()),
        }))
        .await
        .unwrap();
    assert_eq!(
        reply.await,
        Some(SendOutcome::Accepted { message: "stored".into() })
    );
}
```

### Read a relay's NIP-11 document from a local HTTP fixture

```rust
use std::sync::Arc;
use fava_relay::{BoxFuture, Relay, Transport, TransportError, TransportSession};
use fava_test_support::TestAccount;
use fava_primitives::RelayUrl;
use serde_json::Value as JsonValue;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// Never asked to open a WebSocket in this example; only `document` is used.
#[derive(Clone)]
struct FixtureTransport {
    document_addr: std::net::SocketAddr,
}

impl Transport for FixtureTransport {
    fn connect(&self, _relay: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
        Box::pin(async { Err(TransportError::new("fixture never opens a connection")) })
    }

    fn document(&self, _relay: RelayUrl) -> BoxFuture<Result<Option<JsonValue>, TransportError>> {
        let addr = self.document_addr;
        Box::pin(async move {
            let mut stream = TcpStream::connect(addr)
                .await
                .map_err(|error| TransportError::new(error.to_string()))?;
            stream
                .write_all(b"GET / HTTP/1.1\r\n\r\n")
                .await
                .map_err(|error| TransportError::new(error.to_string()))?;
            let mut response = Vec::new();
            stream
                .read_to_end(&mut response)
                .await
                .map_err(|error| TransportError::new(error.to_string()))?;
            let text = String::from_utf8_lossy(&response);
            let body = text.split("\r\n\r\n").nth(1).unwrap_or_default();
            serde_json::from_str(body).map(Some).map_err(|error| TransportError::new(error.to_string()))
        })
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let self_key = TestAccount::new("relay").public_key();

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let body = serde_json::json!({ "name": "fixture relay", "self": self_key.to_hex() }).to_string();
    let server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut request = [0_u8; 1024];
        let _ = stream.read(&mut request).await.unwrap();
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        stream.write_all(response.as_bytes()).await.unwrap();
    });

    let relay = Relay::new(
        "wss://relay.example".parse::<RelayUrl>().unwrap(),
        Arc::new(FixtureTransport { document_addr: address }),
        fava_event_model::EventInput { record: Arc::new(|_, _| {}), settled: Arc::new(|task| task()) },
    );

    let mut document = relay.nip11();
    while document.snapshot().is_none() {
        document.changed().await.unwrap();
    }
    match document.snapshot().as_ref() {
        Some(Ok(document)) => {
            assert_eq!(document.fields["name"], "fixture relay");
            assert_eq!(document.self_key, Some(self_key));
        }
        other => panic!("expected a fetched document, got {other:?}"),
    }

    server.await.unwrap();
}
```

### Encode and decode NIP-01 messages

```rust
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
use fava_relay::{RelayMessage, ClientMessage, decode, encode};
use fava_test_support::TestAccount;
use fava_primitives::EventId;

let event = TestAccount::new("alice").note("hello", 1).await;
let text = encode(&ClientMessage::Event(event.clone())).unwrap();
assert!(text.starts_with("[\"EVENT\","));
assert!(text.contains(&event.id.to_string()));

assert_eq!(
    decode(r#"["OK","0000000000000000000000000000000000000000000000000000000000000000",true,"stored"]"#)
        .unwrap(),
    Some(RelayMessage::Ok {
        event_id: EventId::from_byte_array([0; 32]),
        accepted: true,
        message: Some("stored".into()),
    })
);

// A well-formed message of a kind this crate does not handle (NIP-42 `AUTH`,
// unimplemented — see Scope) decodes to `Ok(None)`: recognized JSON, nothing
// to report.
assert_eq!(decode(r#"["AUTH","challenge-string"]"#).unwrap(), None);

// Text that isn't even a JSON array is a decoding failure, not a missing message.
assert!(decode("not json").is_err());
# }
```

## Swift

With the `uniffi` feature the crate exports `AnyTransport`, an empty trait with `Transport` as
supertrait, which a transport crate implements and hands out as an `Arc<dyn AnyTransport>`. See
[Swift bindings](../../docs/specs/swift-bindings.md).
