# fava-relay

One Nostr relay: its connection while something needs it, and the NIP-01 verbs
on it. Apps get relays from `fava.relays()` (see `fava-relay-pools`), which
keeps one per URL.

```rust,ignore
use fava_relay::{ReqItem, Sent};

let relay = fava.relays().relay("wss://relay.example".parse()?);
let connection = relay.connect();       // explicit connection demand

let mut req = relay.req([Filter::new().kind(Kind::TextNote).author(bob)]);
while let Some(item) = req.next().await {
    match item {
        ReqItem::Eose => {}            // the relay sent what it had stored
        ReqItem::Closed(message) => {} // nothing follows
    }
}

let count = relay.count([Filter::new().kind(Kind::Reaction).event(x)]).await; // Ok(Count { .. })
let sent = relay.send(signed_note).await; // Some(Sent::Accepted { message }) or Refused
let document = relay.nip11();             // Live<Option<Result<RelayDocument, String>>>
let mut notices = relay.notices();
let connected = relay.connected();        // Live<bool>
```

- Holding or observing a `Relay` creates no connection demand. A
  `RelayConnection`, `Req`, `Notices` stream, or unsettled `count` or `send`
  keeps it connected. The connection closes when the last demand is dropped,
  while the stable relay identity and observations remain. The NIP-11 document
  fetches without opening a WebSocket.
- A REQ fava writes is a relay subscription under one id. Events reach the
  event cache from the relay subscription, not through the REQ. Each event is
  offered to the cache once per relay subscription, however many REQs hold it.
  The REQ yields only `Eose` and `Closed`. A relay subscription is never
  replaced or rewritten; after a reconnect it is sent exactly as written.
- REQs share relay subscriptions by reference. A new REQ compares its filters
  against open relay subscriptions, referencing those that cover part of its
  filters (same filters, or a superset in one set field) and writing a new
  relay subscription only for what is not covered. New relay subscriptions are
  batched for up to 5 ms before being sent, so filters made at the same instant
  combine into one.
- A send settles only on `OK`. It writes the event again after a dropped
  connection or when no answer comes in time.
- AUTH goes through the app's `AuthenticationPolicy`. A challenge is answered
  as soon as the policy agrees, as the author of a send on the connection if
  there is one. After a successful AUTH every open REQ is sent again, since
  some relays leave events out for unauthenticated connections. A send by a
  second author gets its own connection. A new challenge replaces the one being
  answered. A connection with only sends asks the policy only as a send's
  author. What cannot be authenticated ends with the relay's message; an
  author the policy declined has its sends refused until the relay
  reconnects, while the connection can still authenticate for reads or as
  another author.
- The NIP-11 document is fetched when first asked for, and again on every
  later connection to that URL.
- A `NOTICE`, or a message of a type fava does not handle, leaves the
  connection open.

The crate also owns the wire frames (`InboundFrame`, `OutboundFrame`), their
codec (`encode`, `decode`), and the `Transport` contract. Each stable `Relay`
owns the URL-specific transport execution, event ingress, AUTH policy/signer,
NIP-11 state, deadlines, and shutdown. `channel_transport` is a transport for
tests.

See [relays](../../docs/architecture/relays.md).
