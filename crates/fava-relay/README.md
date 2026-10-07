# fava-relay

One Nostr relay: its connection while something needs it, and the NIP-01 verbs
on it. Apps get relays from `fava.relays()` (see `fava-relay-pools`), which
keeps one per `(URL, required read-authentication account)` pair.

```rust,no_run
# use fava_event_store_sqlite::SqliteEventStore;
# use fava_events::Events;
# use fava_relay::channel_transport::ChannelTransport;
# use fava_relay::Relay;
# use nostr::prelude::{EventBuilder, EventId, Filter, FinalizeEvent, Keys, Kind};
# #[tokio::main]
# async fn main() -> Result<(), Box<dyn std::error::Error>> {
# let store: SqliteEventStore = SqliteEventStore::create("events.sqlite", Default::default())?;
# let events = Events::new(store);
# let (transport, _control) = ChannelTransport::new();
# let relay = Relay::new("wss://relay.example".parse()?, transport, events);
# let bob = Keys::generate().public_key();
# let x = EventId::from_byte_array([0; 32]);
# let signed_note = EventBuilder::new(Kind::TextNote, "gm").finalize(&Keys::generate())?;
use fava_relay::{ReqPhase, ReqState, Sent};

// `relay` comes from `fava.relays().relay(url, None)`.
let connection = relay.connect();       // explicit connection demand

let req = relay.req([Filter::new().kind(Kind::TextNote).author(bob)]);
let mut state = req.state();            // Live<ReqState>, readable at any moment
let ReqState { phase, eosed } = &*state.snapshot();
match phase {
    ReqPhase::Pending => {}   // not written on the relay's current connection
    ReqPhase::Active => {}    // written; `eosed`: the relay sent what it had stored
    ReqPhase::Closed(_) => {} // the relay closed it; terminal
}
state.changed().await?; // wakes on every state change

let count = relay.count([Filter::new().kind(Kind::Reaction).event(x)]).await; // Ok(Count { .. })
let sent = relay.send(signed_note).await; // Some(Sent::Accepted { message }) or Refused
let document = relay.nip11();             // Live<Option<Result<RelayDocument, String>>>
let mut notices = relay.notices();
let connected = relay.connected();        // Live<bool>
let invalid_events = relay.invalid_events(); // Live<u64>, no connection demand
# Ok(())
# }
```

- Holding or observing a `Relay` creates no connection demand. A
  `RelayConnection`, `Req`, `Notices` stream, or unsettled `count` or `send`
  keeps it connected. The connection closes when the last demand is dropped,
  while the stable relay identity and observations remain. The NIP-11 document
  fetches without opening a WebSocket.
- A REQ fava writes is a relay subscription under one id. Events reach the
  event cache from the relay subscription, not through the REQ. Each event is
  offered to the cache once per relay subscription, however many REQs hold it.
  A REQ reports what the relay answered only as its current `Req::state()`,
  a phase (`Pending`, `Active`, or terminal `Closed(message)`) and an `eosed` flag. A
  relay subscription is never replaced or rewritten; after a reconnect it is
  sent exactly as written. `Relay::invalid_events()` is a live count of the
  events this relay sent that failed id or signature verification; the relay
  is kept.
- REQs share relay subscriptions by reference. A new REQ compares its filters
  against open relay subscriptions, referencing those that cover part of its
  filters (the same filters, or a superset with the same `since` and `until`
  and no `limit`) and writing a new
  relay subscription only for what is not covered. New relay subscriptions are
  batched for up to 5 ms before being sent, so filters made at the same instant
  combine into one.
- A send settles only on `OK`. It writes the event again after a dropped
  connection or when no answer comes in time.
- AUTH goes through the app's `AuthenticationPolicy`. A required-account
  relay answers its main connection only as that account; a pending sender
  cannot substitute another identity. Without a required account, a pending
  sender still supplies ordinary send-only AUTH, and only otherwise do open
  REQs or COUNTs ask the policy to choose an account. A policy choice or
  signed AUTH for a different required account fails like a decline: no AUTH
  is written, and only REQs, COUNTs, or sends actually refused for AUTH end
  with the relay's message. After successful AUTH every open REQ is sent
  again. A send by another author gets its own connection. A new challenge
  only replaces the stored text; an AUTH in flight completes.
- The NIP-11 document is fetched when first asked for, and again on every
  later connection to that URL.
- A `NOTICE`, or a message of a type fava does not handle, leaves the
  connection open.

The crate also owns the wire frames (`InboundFrame`, `OutboundFrame`), their
codec (`encode`, `decode`), and the `Transport` contract. Each stable `Relay`
owns the transport execution, event ingress, AUTH policy/signer, NIP-11 state,
deadlines, and shutdown for its `(URL, required account)` identity.
`channel_transport` is a transport for tests.

See [relays](../../docs/specs/relays.md) and [authentication](../../docs/specs/authentication.md).
