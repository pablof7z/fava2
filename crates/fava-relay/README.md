# fava-relay

One relay: a reconnecting WebSocket-shaped session that writes NIP-01 `EVENT`/`REQ`/`CLOSE` frames,
reads back `OK`/`EVENT`/`EOSE`/`CLOSED`/`NOTICE`, and fetches a relay's NIP-11 document over HTTP.
It owns the NIP-01 wire codec and the `Transport` contract that a network crate (such as
`fava-transport-websocket`) implements; `fava-relay` itself never opens a socket.

A `Relay` does no signature/id verification of what it sends, and verifies only the signature of
what it receives before handing it on (see [Accepted events](#accepted-events)). It makes no
decision about which relays to use, does not read or write a cache, and keeps no registry of
other relays — see [Scope](#scope).

## State

- `Relay::new` spawns one background task that runs for the relay's whole life. The task is idle,
  with no socket open, until something gives the relay demand.
- **Demand** is retaining a `Req` (from `request`) or an unresolved `Send`/`SendReply` (from
  `send`, until it resolves or is released and its answer settles). Holding, cloning or merely
  observing a `Relay` — `connected()`, `nip11()` — creates no demand by itself. The connection
  opens once anything creates demand and closes once nothing holds any.
- Pending sends are keyed by event id: two `send()` calls for the same `Event` share one tracked
  entry and one wire write, but each caller's own `Send` keeps an independent `SendProgress`.
- Retained REQs are keyed by their exact filter list: two `Req`s created with equal `Vec<Filter>`
  share one relay subscription and its `REQ` frame; any difference — even in one field — gets its
  own subscription id and its own frame. A subscription is written once per connection and is
  never replaced; it is `CLOSE`d only when its last `Req` drops.
- The NIP-11 document is fetched once, the first time `nip11()` is called, and again on every
  connection opened after that first call; calling `nip11()` never opens a connection by itself. A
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

`send.release()` consumes the `Send` and gives a `SendReply`: the relay stops rewriting and
retrying that event for this handle, but the `SendReply` can still receive an answer already in
flight on the connection the event was last written on. If that connection ends first, without an
`OK`, the `SendReply` resolves to `None`; a fresh `send()` of the same event is an independent
retry cycle on whatever connection is current.

`relay.request(filters)` returns a `Req` at once; see [State](#state) for how REQs share a wire
subscription. `req.progress()` is a `Live<ReqProgress>`: `state` is `ReqState::Pending` (not yet on
the wire for the current connection), `Active` (written), or `Closed(message)` (the relay closed
it; terminal — a later `req.filters(...)` is then a no-op). `eose` is a plain flag, not a state: it
becomes `true` once the relay's `EOSE` arrives and goes back to `false` on every reconnect; holding
the `Req` after `EOSE` keeps asking for later matching events. `req.filters(new)` moves the demand
to a (possibly new, possibly another existing) subscription with those filters; dropping the last
`Req` on a subscription writes `CLOSE`. A `Req` yields no events itself — see
[Accepted events](#accepted-events).

`relay.connected()` is a `Live<bool>`: true from the moment an actual transport session is acquired
until that session's own `completion` future finishes, including a session that failed on its first
write, did no work, or ended on a read failure. Observing it opens nothing.

## Accepted events

`Relay::new` takes a `RecordSink` (`Arc<dyn Fn(EventRecord) + Send + Sync>`) as its sink for
everything the relay accepts. An inbound `EVENT` whose signature verifies, and the event of an
inbound `OK { accepted: true, .. }`, are each wrapped in one `fava_event_model::EventRecord` (that
relay's URL, observed now) and passed to the sink once. An `EVENT` that fails signature
verification is dropped silently; `fava-relay` makes no other judgment about what it hands the
sink. `fava-relay` does not depend on `fava-events`; an application wires the sink to whatever
feeds its own `fava-events::Events::update` (see that crate's README for the receiving side).

## NIP-11 document

`relay.nip11()` is a `Live<Option<Result<RelayDocument, String>>>`: `None` while the first fetch is
in flight, `Ok(RelayDocument { fields, self_key })` with the document's JSON `fields` as served and
`self_key` (the relay's own `self` field, parsed as a `PublicKey` when present and valid), or
`Err(message)` — either "relay serves no NIP-11 document" for a transport that answers with `None`,
or the transport's error text. See [State](#state) for when it (re)fetches.

## Shutdown

`relay.shutdown()` returns a future; every call before it resolves shares the same one. Once
admitted, it closes every retained `Req`'s progress to `ReqState::Closed("fava shut down")`, closes
the `nip11()` and `connected()` `Live`s, and lets any open `Send` resolve `None` — never a made-up
`Sent`. It resolves only after the background task and any in-flight document fetch have actually
finished. After it resolves, `relay.send(..)` immediately gives a `Send` that resolves `None`, and
`relay.request(..)` immediately gives a `Req` already in `ReqState::Closed`.

## Scope

Not part of `fava-relay`:

- **NIP-42 AUTH.** The wire codec and the relay runtime carry no `AUTH` frame today; `Relay` has no
  method to answer one. The design for how an account authenticates a connection is
  [Authentication](../../docs/specs/authentication.md)'s; it is not implemented here yet.
- **NIP-45 COUNT.** There is no `Relay::count` and no `COUNT`/`#COUNT`-reply handling in the wire
  codec.
- **Observing `NOTICE`.** `InboundFrame::Notice` is decoded by `decode`, but the relay runtime does
  not surface it through any public method; a `NOTICE` is read today only by decoding raw frame
  text with `decode` outside of `Relay`.
- **A relay registry or pool.** Nothing in this crate keeps one `Relay` per URL (or per URL and
  account), decides which relays an app should use, or connects/disconnects anything on its own;
  each `Relay` here manages only its own single connection. Keeping one shared `Relay` per identity
  is a different crate's job.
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
connection; `fava-transport-websocket`'s README shows the real one talking to an actual relay.

### Implement a minimal `Transport` and send an event

```rust
use std::sync::Arc;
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
    let records: fava_relay::RecordSink = Arc::new(|_record: fava_event_model::EventRecord| {});
    let relay = Relay::new(
        "wss://relay.example".parse::<RelayUrl>().unwrap(),
        transport,
        records,
    );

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
                completion: Box::pin(std::future::pending()),
            })
            .is_ok()
    );

    assert!(matches!(written.recv().await, Some(OutboundFrame::Event(written)) if written.id == event.id));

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
}
```

### Retain a REQ, watch it reach EOSE, then close it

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

    let request = relay.request(vec![Filter::new().kind(Kind::TextNote)]);
    assert_eq!(request.progress().snapshot().state, ReqState::Pending);

    let accept = connection_requests.recv().await.unwrap();
    let (writes, mut written) = mpsc::unbounded_channel();
    let (_incoming_tx, incoming_rx) = mpsc::channel(8);
    assert!(
        accept
            .send(TransportSession {
                writer: Arc::new(RecordingWriter(writes)),
                incoming: incoming_rx,
                completion: Box::pin(std::future::pending()),
            })
            .is_ok()
    );
    let subscription_id = match written.recv().await.unwrap() {
        OutboundFrame::Req { subscription_id, .. } => subscription_id,
        other => panic!("expected REQ, got {other:?}"),
    };
    assert_eq!(request.progress().snapshot().state, ReqState::Active);

    // Dropping the last `Req` on a subscription writes `CLOSE` for it.
    drop(request);
    assert!(matches!(
        written.recv().await,
        Some(OutboundFrame::Close { subscription_id: closed }) if closed == subscription_id
    ));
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
