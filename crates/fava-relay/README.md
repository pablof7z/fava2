# fava-relay

One relay: a reconnecting WebSocket-shaped session that writes NIP-01 `EVENT`/`REQ`/`CLOSE` frames,
reads back `OK`/`EVENT`/`EOSE`/`CLOSED`/`NOTICE`, and fetches a relay's NIP-11 document over HTTP.
It owns the NIP-01 wire codec and the `Transport` contract that a network crate (such as
`fava-transport-websocket`) implements; `fava-relay` itself never opens a socket.

A `Relay` does no signature/id verification of what it sends, and verifies both the id and the
signature of an inbound `EVENT` before handing it on (see [Accepted events](#accepted-events)). It
makes no decision about which relays to use and does not read or write a cache; a registry that
picks or reuses `Relay`s is a separate owner — see [Scope](#scope).

## State

- `Relay::new` must be called from inside a Tokio runtime: it spawns one background task (via
  `tokio::spawn`) that runs for the relay's whole life. The task is idle, with no socket open,
  until something gives the relay demand.
- That background task holds its own `Arc` to the relay's shared state, independent of any `Relay`
  handle the caller holds. **Dropping every `Relay` clone does not stop it**: with no handle left
  to call `shutdown()` on, the task (and any open connection) keeps running, unreachable, for as
  long as the process does. Call `shutdown()` — see [Shutdown](#shutdown) — before dropping the
  last handle if the relay should actually stop.
- **Demand** is retaining a `Req` (from `request`) or an unresolved `Send`/`SendReply` (from
  `send`, until it resolves or its answer settles). Holding, cloning or merely observing a
  `Relay` — `connected()`, `nip11()` — creates no demand by itself. The connection opens once
  anything creates demand and closes once nothing holds any.
- Pending sends are keyed by event id: two `send()` calls for the same `Event` share one tracked
  entry and one wire write, but each caller's own `Send` keeps an independent `SendProgress`.
- Retained REQs are keyed by their exact filter list: two `Req`s created with equal `Vec<Filter>`
  share one relay subscription and its `REQ` frame; any difference — even in one field — gets its
  own subscription id and its own frame. A subscription is written once per connection and is
  never replaced. Each `Req` keeps its own independent `Live<ReqProgress>` — sharers are not one
  value — but a `Req` that joins an existing subscription has its value brought up to that
  subscription's current `state`/`eose` facts immediately, and every demand's value is then kept
  in step as those facts change.
- `relay.connected()` is fully passive: reading it never has a side effect. `relay.nip11()` is not:
  its first call always starts one HTTP fetch — a real side effect — even though it never opens a
  WebSocket, and it arms every later connection (opened for some other reason) to fetch again. A
  fetch that fails after a document was already read keeps the last document.
- `Relay` is a cheap `Clone` `Arc` handle over this shared state: cloning it does not add or remove
  demand, it is another handle to the same connection, the same pending sends and the same REQs.

## Connection and sends

`relay.send(event)` (`event: nostr::Event`, already signed) returns a `Send` at once. `Send`
implements `Future<Output = Option<Sent>>`: it resolves to `Some(Sent::Accepted { message })` or
`Some(Sent::Refused { message })` only on the relay's own `OK` for that event id, and to `None`
only when the whole relay shuts down. Until an answer arrives the event is written again on every
new connection, for as long as the `Send` (or a `SendReply` from `release()`) is held; dropping it
before an answer stops the retries. `send.progress()` is a `Live<SendProgress>` counting actual
connection attempts made while that handle is retained — a second `Send` for the same event, made
after the first one already wrote it, starts its own count at zero.

`send.release()` consumes the `Send` and gives a `SendReply`. A released `SendReply` is **not**
connection demand of its own: releasing stops this handle's rewrite-and-retry, and whether the
`SendReply` ever receives an answer depends entirely on whether *something else* (another `Req` or
`Send`) keeps the relay's connection open long enough for the relay's `OK` to actually arrive on
the connection the event was last written on. If nothing else holds the relay and that connection
ends first, without an `OK`, the `SendReply` resolves to `None`; a fresh `send()` of the same event
is an independent retry cycle on whatever connection is current.

`relay.request(filters)` returns a `Req` at once; see [State](#state) for how REQs share a wire
subscription. `req.progress()` is a `Live<ReqProgress>`: `state` is `ReqState::Pending` (not yet on
the wire for the current connection), `Active` (written), or `Closed(message)` (the relay closed
this subscription with a `CLOSED` message). `Closed` is per-connection, not terminal for the `Req`:
a reconnect resets every still-retained subscription's state back to `Pending` and rewrites its
`REQ`, `Closed` included. `req.filters(new)` moves the demand to a (possibly new, possibly another
existing) subscription with those filters regardless of the current state — it is never a no-op
because of a prior `CLOSED`. The one real no-op is after the *whole relay* has been shut down (see
[Shutdown](#shutdown)): `filters()` on a `Req` made before or after that point does nothing further.
`eose` is a plain flag, not a state: it becomes `true` once the relay's `EOSE` arrives and goes back
to `false` on every reconnect; holding the `Req` after `EOSE` keeps asking for later matching
events. Dropping the last `Req` on a subscription writes `CLOSE` for it only if that subscription's
`REQ` had actually been written on the current connection; one that never made it onto the wire (for
example, still debouncing, or on a relay that is not currently connected) is simply forgotten, since
there is nothing on the wire to close. A `Req` yields no events itself — see
[Accepted events](#accepted-events).

`relay.connected()` is a `Live<bool>`: true from the moment an actual transport session is acquired
until that session's own `completion` future finishes, including a session that failed on its first
write, did no work, or ended on a read failure. Observing it opens nothing.

## Accepted events

`Relay::new` takes a `RecordSink` (`Arc<dyn Fn(EventRecord) + Send + Sync>`) as its sink for
everything the relay accepts, and calls it **synchronously**, inline on its own background task,
once per accepted event — it is not spawned or debounced, so a sink that blocks or does
significant work blocks the relay's own frame processing. There are two distinct sources:

- An inbound `EVENT` whose id *and* signature both verify (`nostr::Event::verify()`) is wrapped in
  one `fava_event_model::EventRecord` (that relay's URL, observed now) and passed to the sink. One
  that fails either check is dropped silently; `fava-relay` makes no other judgment about it.
- An `OK { accepted: true, .. }` re-emits the *caller's own* `Event` — the exact value given to
  `send(event)` — the same way, with no independent `verify()` call of its own (the caller is
  trusted to have signed what it asked to send). `OK { accepted: false, .. }` emits nothing, and
  does not retract or otherwise affect a record already emitted for that same event through another
  path — emission is append-only.

`fava-relay` does not depend on `fava-events`; it only guarantees the handoff is nonblocking from
its own side. The crate assembling a real application (`fava`, in this workspace) wires the sink to
an unbounded channel and drains it from one dedicated thread that calls
`fava-events::Events::update` there — never inline inside the sink closure itself, so a slow or
reentrant `update` cannot stall `fava-relay`'s own task. See `fava-events`'s README for the
receiving side.

## NIP-11 document

`relay.nip11()` is a `Live<Option<Result<RelayDocument, String>>>`: `None` while the first fetch is
in flight, `Ok(RelayDocument { fields, self_key })` with the document's JSON `fields` as served and
`self_key` (the relay's own `self` field, parsed as a `PublicKey` when present and valid), or
`Err(message)` — either "relay serves no NIP-11 document" for a transport that answers with `None`,
or the transport's error text. The first call to `nip11()` always starts one HTTP fetch right away,
without opening a WebSocket; it also arms every connection opened afterwards (for whatever reason)
to fetch again once connected. See [State](#state).

## Shutdown

`relay.shutdown()` closes admission and starts retained cleanup **synchronously inside the call
itself** — before it even returns its future — so dropping that future immediately, without
awaiting it, does not cancel or delay any of it. What the call does immediately: close every
retained `Req`'s progress to `ReqState::Closed("fava shut down")`, close the `nip11()` `Live`, and
let any open `Send` resolve `None` — never a made-up `Sent`. The future it returns exists only to
let a caller wait for *physical* completion: the background task and any in-flight document fetch
actually finishing, after which `connected()` closes and reads `false`. Every call, whether or not
its future is awaited or dropped, shares that same one completion; calling `shutdown()` again later
does not start a second one. After admission has closed, `relay.send(..)` immediately gives a
`Send` that resolves `None`, and `relay.request(..)` immediately gives a `Req` already in
`ReqState::Closed`.

## Scope

- **NIP-42 AUTH, NIP-45 COUNT, observing `NOTICE`.** These belong to `Relay` — answering AUTH,
  asking NIP-45 `COUNT`, and surfacing `NOTICE` are all part of what a relay connection does — but
  none is built yet: the wire codec and relay runtime carry no `AUTH` frame handling and no
  `Relay::count`; `InboundFrame::Notice` is decoded by `decode`, but the relay runtime's `receive()`
  has no match arm for it, so nothing surfaces it publicly yet. Which account authenticates a
  connection, and what happens when AUTH fails, is [Authentication](../../docs/specs/authentication.md)'s
  to decide; answering AUTH on the connection itself is still `fava-relay`'s unfinished work.
- **A relay registry.** One already ships, outside this crate: `Fava::relay(url, required_account)`
  (in the `fava` crate) keeps one `Relay` per `(RelayUrl, Option<PublicKey>)` pair, creating it
  lazily and reusing it for an equal pair. `fava-relay` itself holds no registry and makes no
  decision about which relays an app should use; each `Relay` here manages only its own single
  connection. Exactly where that registry's getter should live long-term is still unsettled, but it
  is real and shipping today, not absent.
- Signature/id verification of what `fava-relay` sends, relay scoring, blocklists, address
  filtering, NIP-50 `search`, and NIP-77 negentropy are all out of scope; `fava-relay` under-trusts
  rather than over-validates (see [Accepted events](#accepted-events) for the one check it does
  make, on what it receives).

## Implementing `Transport`

A `Transport` is `Send + Sync + 'static` with two methods:

```text
fn connect(&self, relay: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>>;
fn document(&self, relay: RelayUrl) -> BoxFuture<Result<Option<JsonValue>, TransportError>>;
```

`connect` resolves to one `TransportSession { writer, incoming, completion }`:

- `writer: Arc<dyn TransportWriter>` — `write(&self, frame: OutboundFrame) -> BoxFuture<Result<(),
  TransportError>>`. The relay calls this to write every `EVENT`/`REQ`/`CLOSE` frame for this
  session; a call that resolves `Err` tells the relay this session is unusable and it moves on to
  reconnecting.
- `incoming: mpsc::Receiver<Result<InboundFrame, TransportError>>` — the implementor decodes each
  message it reads (`fava_relay::decode`) and sends the result here; an `Err` or a closed channel
  ends the session the same way a write failure does. A message `decode` cannot parse, or one of a
  kind `fava-relay` does not handle, should be skipped rather than sent — it must not end the
  session.
- `completion: BoxFuture<()>` — resolves only once every physical resource the session opened
  (sockets, tasks) has actually stopped. The relay awaits this before it reports `connected()` as
  `false` and before it tries to reconnect, so a slow `completion` directly delays reconnection.

`document` answers a NIP-11 fetch without opening a `connect` session: `Ok(Some(fields))` for a
document, `Ok(None)` for a relay that serves none (such as an HTTP 404), `Err(..)` for a transport
failure. `fava-transport-websocket`'s README shows the production implementation.

## API

```text
impl Relay {
    fn new(relay: RelayUrl, transport: Arc<dyn Transport>, records: RecordSink) -> Relay
    fn send(&self, event: nostr::Event) -> Send
    fn request(&self, filters: Vec<Filter>) -> Req
    fn connected(&self) -> Live<bool>
    fn nip11(&self) -> Live<Option<Result<RelayDocument, String>>>
    fn shutdown(&self) -> impl Future<Output = ()> + Send + 'static
}
// Relay: Clone

impl Send {                               // Future<Output = Option<Sent>>
    fn progress(&self) -> Live<SendProgress>
    fn release(self) -> SendReply
}
impl SendReply {}                         // Future<Output = Option<Sent>>

impl Req {
    fn progress(&self) -> Live<ReqProgress>
    fn filters(&self, filters: Vec<Filter>)
}
// Req, Send: Drop sends CLOSE / stops retrying this handle's demand.

enum Sent { Accepted { message: String }, Refused { message: String } }
struct SendProgress { attempts: u32 }
struct ReqProgress { state: ReqState, eose: bool }
enum ReqState { Pending, Active, Closed(String) }
struct RelayDocument { fields: serde_json::Value, self_key: Option<nostr::PublicKey> }
type RecordSink = Arc<dyn Fn(fava_event_model::EventRecord) + Send + Sync>

trait Transport: Send + Sync + 'static {
    fn connect(&self, relay: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>>;
    fn document(&self, relay: RelayUrl) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>>;
}
struct TransportSession {
    writer: Arc<dyn TransportWriter>,
    incoming: tokio::sync::mpsc::Receiver<Result<InboundFrame, TransportError>>,
    completion: BoxFuture<()>,
}
trait TransportWriter: Send + Sync + 'static {
    fn write(&self, frame: OutboundFrame) -> BoxFuture<Result<(), TransportError>>;
}
struct TransportError(String);            // new(impl Into<String>), Display, Error
type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send + 'static>>;

enum OutboundFrame {
    Event(nostr::Event),
    Req { subscription_id: String, filters: Vec<Filter> },
    Close { subscription_id: String },
}
enum InboundFrame {
    Event { subscription_id: String, event: nostr::Event },
    Eose { subscription_id: String },
    Closed { subscription_id: String, message: String },
    Ok { event_id: EventId, accepted: bool, message: Option<String> },
    Notice { message: String },
}
struct WireError(String);                 // Display, Error
fn encode(frame: &OutboundFrame) -> Result<String, WireError>
fn decode(text: &str) -> Result<Option<InboundFrame>, WireError>
```

`fava-relay` re-exports nothing from its dependencies; the examples below name `nostr::prelude`
types (`Event`, `EventId`, `Filter`, `PublicKey`, `RelayUrl`) and `fava_event_model::EventRecord`
from each crate's own dependency. `Live` is `fava-live`'s type; `snapshot()`, `changes()`,
`changed()` and closure are that crate's contract, used here as shown below.

## Using it

Every example below defines a small in-process `Transport` to stand in for a real network
connection; `fava-transport-websocket`'s README shows the real one talking to an actual relay. Each
mock session's `completion` is `Box::pin(async {})`: these toy sessions own no real socket or task,
so there is truthfully nothing further for them to wait for — unlike the real one, shown in
`fava-transport-websocket`'s README, whose `completion` actually stops and joins its two tasks.

### Send an event through a real sink, then shut the relay down

```rust
use std::sync::Arc;
use fava_event_model::EventRecord;
use fava_relay::{
    BoxFuture, InboundFrame, OutboundFrame, Relay, Sent, Transport, TransportError,
    TransportSession, TransportWriter,
};
use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, RelayUrl};
use serde_json::Value as JsonValue;
use tokio::sync::{mpsc, oneshot};

/// Hands each new connection's writer side a channel the test drives by hand,
/// and lets the test answer each connection attempt in turn.
#[derive(Clone)]
struct TestTransport {
    connects: mpsc::UnboundedSender<oneshot::Sender<TransportSession>>,
}

struct RecordingWriter(mpsc::UnboundedSender<OutboundFrame>);

impl TransportWriter for RecordingWriter {
    fn write(&self, frame: OutboundFrame) -> BoxFuture<Result<(), TransportError>> {
        let sent = self.0.send(frame);
        Box::pin(async move { sent.map_err(|_| TransportError::new("connection closed")) })
    }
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

    // A real sink: forward every accepted record to a channel instead of
    // discarding it, the way `fava`'s own assembly does (see Accepted events).
    let (sunk, mut arrived) = mpsc::unbounded_channel::<EventRecord>();
    let records: fava_relay::RecordSink = Arc::new(move |record| {
        let _ = sunk.send(record);
    });
    let relay = Relay::new(
        "wss://relay.example".parse::<RelayUrl>().unwrap(),
        transport,
        records,
    );
    assert!(!*relay.connected().snapshot());

    let event = EventBuilder::new(Kind::TextNote, "hello")
        .finalize(&Keys::generate())
        .unwrap();
    let send = relay.send(event.clone());

    // Answer the connection the relay opened because `send` gave it demand.
    let accept = connection_requests.recv().await.unwrap();
    let (writes, mut written) = mpsc::unbounded_channel();
    let (incoming_tx, incoming_rx) = mpsc::channel(8);
    assert!(
        accept
            .send(TransportSession {
                writer: Arc::new(RecordingWriter(writes)),
                incoming: incoming_rx,
                completion: Box::pin(async {}),
            })
            .is_ok()
    );

    assert!(matches!(written.recv().await, Some(OutboundFrame::Event(written)) if written.id == event.id));
    assert!(*relay.connected().snapshot());

    // The transport decodes the relay's answer and hands it to `incoming`;
    // here the test plays the relay's part directly.
    incoming_tx
        .send(Ok(InboundFrame::Ok {
            event_id: event.id,
            accepted: true,
            message: Some("stored".into()),
        }))
        .await
        .unwrap();

    assert_eq!(
        send.await,
        Some(Sent::Accepted { message: "stored".into() })
    );
    // An accepted `OK` re-emits the caller's own event to the sink.
    assert_eq!(arrived.recv().await.unwrap().id(), event.id);

    relay.shutdown().await;
    assert!(relay.connected().is_closed());
    assert!(!*relay.connected().snapshot());
    assert_eq!(relay.send(event).await, None);
}
```

### Share a REQ, reach EOSE, refilter without losing the other holder, then close

```rust
use std::sync::Arc;
use fava_relay::{OutboundFrame, Relay, ReqState};
use nostr::prelude::{Filter, Kind, RelayUrl};
use tokio::sync::{mpsc, oneshot};
# use fava_relay::{BoxFuture, InboundFrame, Transport, TransportError, TransportSession, TransportWriter};
# use serde_json::Value as JsonValue;
# #[derive(Clone)]
# struct TestTransport { connects: mpsc::UnboundedSender<oneshot::Sender<TransportSession>> }
# struct RecordingWriter(mpsc::UnboundedSender<OutboundFrame>);
# impl TransportWriter for RecordingWriter {
#     fn write(&self, frame: OutboundFrame) -> BoxFuture<Result<(), TransportError>> {
#         let sent = self.0.send(frame);
#         Box::pin(async move { sent.map_err(|_| TransportError::new("connection closed")) })
#     }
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
    let records: fava_relay::RecordSink = Arc::new(|_record: fava_event_model::EventRecord| {});
    let relay = Relay::new(
        "wss://relay.example".parse::<RelayUrl>().unwrap(),
        transport,
        records,
    );

    let notes = vec![Filter::new().kind(Kind::TextNote)];
    let first = relay.request(notes.clone());
    assert_eq!(first.progress().snapshot().state, ReqState::Pending);

    let accept = connection_requests.recv().await.unwrap();
    let (writes, mut written) = mpsc::unbounded_channel();
    let (incoming_tx, incoming_rx) = mpsc::channel(8);
    assert!(
        accept
            .send(TransportSession {
                writer: Arc::new(RecordingWriter(writes)),
                incoming: incoming_rx,
                completion: Box::pin(async {}),
            })
            .is_ok()
    );
    let subscription_id = match written.recv().await.unwrap() {
        OutboundFrame::Req { subscription_id, .. } => subscription_id,
        other => panic!("expected REQ, got {other:?}"),
    };
    assert_eq!(first.progress().snapshot().state, ReqState::Active);

    // A second `Req` with the *same* filters joins the subscription already
    // on the wire: no new REQ is written, and the joining demand's own
    // `Live` is caught up to the subscription's current facts at once.
    let second = relay.request(notes.clone());
    assert_eq!(second.progress().snapshot().state, ReqState::Active);
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(20), written.recv())
            .await
            .is_err(),
        "an equal-filter Req must not write a second REQ"
    );

    incoming_tx
        .send(Ok(InboundFrame::Eose {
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
    first.filters(vec![Filter::new().kind(Kind::Metadata)]);
    let new_subscription_id = match written.recv().await.unwrap() {
        OutboundFrame::Req { subscription_id, filters } => {
            assert_eq!(filters, vec![Filter::new().kind(Kind::Metadata)]);
            subscription_id
        }
        other => panic!("expected REQ, got {other:?}"),
    };
    assert_ne!(new_subscription_id, subscription_id);
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(20), written.recv())
            .await
            .is_err(),
        "`second` still holds the old subscription, so it must not close"
    );

    // `second` was the last holder of the old (already-written) subscription:
    // dropping it closes that one, leaving the new one (held by `first`) open.
    drop(second);
    assert!(matches!(
        written.recv().await,
        Some(OutboundFrame::Close { subscription_id: closed }) if closed == subscription_id
    ));

    // `first` is now the new subscription's only holder; dropping it closes that one too.
    drop(first);
    assert!(matches!(
        written.recv().await,
        Some(OutboundFrame::Close { subscription_id: closed }) if closed == new_subscription_id
    ));
}
```

### Watch a `Send`'s progress across a reconnect, then release it while another demand keeps it reachable

```rust
use std::sync::Arc;
use fava_relay::{Relay, Sent};
use nostr::prelude::{EventBuilder, FinalizeEvent, Filter, Keys, Kind, RelayUrl};
use tokio::sync::{mpsc, oneshot};
# use fava_relay::{BoxFuture, InboundFrame, OutboundFrame, Transport, TransportError, TransportSession, TransportWriter};
# use serde_json::Value as JsonValue;
# #[derive(Clone)]
# struct TestTransport { connects: mpsc::UnboundedSender<oneshot::Sender<TransportSession>> }
# struct RecordingWriter(mpsc::UnboundedSender<OutboundFrame>);
# impl TransportWriter for RecordingWriter {
#     fn write(&self, frame: OutboundFrame) -> BoxFuture<Result<(), TransportError>> {
#         let sent = self.0.send(frame);
#         Box::pin(async move { sent.map_err(|_| TransportError::new("connection closed")) })
#     }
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
    let records: fava_relay::RecordSink = Arc::new(|_record: fava_event_model::EventRecord| {});
    let relay = Relay::new(
        "wss://relay.example".parse::<RelayUrl>().unwrap(),
        transport,
        records,
    );

    // This `Req` is the *other* demand that will keep the connection open
    // long enough, after release below, for the in-flight answer to arrive.
    let _kept_open = relay.request(vec![Filter::new().kind(Kind::TextNote)]);

    let event = EventBuilder::new(Kind::TextNote, "progress across a reconnect")
        .finalize(&Keys::generate())
        .unwrap();
    let send = relay.send(event.clone());

    let first = connection_requests.recv().await.unwrap();
    let (writes, mut written) = mpsc::unbounded_channel();
    let (incoming_tx, incoming_rx) = mpsc::channel(8);
    assert!(
        first
            .send(TransportSession {
                writer: Arc::new(RecordingWriter(writes)),
                incoming: incoming_rx,
                completion: Box::pin(async {}),
            })
            .is_ok()
    );
    assert!(matches!(written.recv().await, Some(OutboundFrame::Event(written)) if written.id == event.id));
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
                writer: Arc::new(RecordingWriter(writes)),
                incoming: incoming_rx,
                completion: Box::pin(async {}),
            })
            .is_ok()
    );
    assert!(matches!(written.recv().await, Some(OutboundFrame::Event(written)) if written.id == event.id));
    assert_eq!(send.progress().snapshot().attempts, 2);

    // Releasing stops further rewrites of this handle's demand, but `_kept_open`
    // keeps this very connection alive, so the answer already in flight on it
    // still arrives.
    let reply = send.release();
    incoming_tx
        .send(Ok(InboundFrame::Ok {
            event_id: event.id,
            accepted: true,
            message: Some("stored".into()),
        }))
        .await
        .unwrap();
    assert_eq!(
        reply.await,
        Some(Sent::Accepted { message: "stored".into() })
    );
}
```

### Read a relay's NIP-11 document from a local HTTP fixture

```rust
use std::sync::Arc;
use fava_relay::{BoxFuture, Relay, Transport, TransportError, TransportSession};
use nostr::prelude::{Keys, RelayUrl};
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
    let self_key = Keys::generate().public_key();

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
        Arc::new(|_record: fava_event_model::EventRecord| {}),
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
    relay.shutdown().await;
}
```

### Encode and decode NIP-01 frames

```rust
use fava_relay::{InboundFrame, OutboundFrame, decode, encode};
use nostr::prelude::{EventBuilder, FinalizeEvent, EventId, Keys, Kind};

let event = EventBuilder::new(Kind::TextNote, "hello")
    .finalize(&Keys::generate())
    .unwrap();
let frame = encode(&OutboundFrame::Event(event.clone())).unwrap();
assert!(frame.starts_with("[\"EVENT\","));
assert!(frame.contains(&event.id.to_string()));

assert_eq!(
    decode(r#"["OK","0000000000000000000000000000000000000000000000000000000000000000",true,"stored"]"#)
        .unwrap(),
    Some(InboundFrame::Ok {
        event_id: EventId::from_byte_array([0; 32]),
        accepted: true,
        message: Some("stored".into()),
    })
);
```
