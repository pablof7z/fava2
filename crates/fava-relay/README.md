# fava-relay

One Nostr relay: its connection while something needs it, and the NIP-01 verbs
on it. Apps get relays from `fava.relays()` (see `fava-relay-pools`), which
keeps one per URL.

```rust,ignore
use fava_relay::{ReqItem, Sent};

let relay = fava.relays().relay("wss://relay.example".parse()?);

let mut req = relay.req([Filter::new().kind(Kind::TextNote).author(bob)]);
while let Some(item) = req.next().await {
    match item {
        ReqItem::Event(note) => {}     // already offered to the cache
        ReqItem::Eose => {}
        ReqItem::Closed(message) => {} // nothing follows
    }
}

let results = relay.search("nostr clients", [Filter::new().kind(Kind::TextNote)]);
let count = relay.count([Filter::new().kind(Kind::Reaction).event(x)]).await; // Ok(Count { .. })
let sent = relay.send(signed_note).await; // Some(Sent::Accepted { message }) or Refused
let document = relay.nip11();             // Live<Option<Result<RelayDocument, String>>>
let mut notices = relay.notices();
let connected = relay.connected();        // Live<bool>
```

- Holding a `Relay`, a `Req`, a `Notices` stream, or a `count` or `send` that
  has not settled keeps the relay connected. The connection closes when the
  last one is dropped. The NIP-11 document holds no connection.
- A REQ yields each event after offering it to the cache, and `Eose` only
  after the events before it. Events with a bad signature, or that do not
  match, are dropped. After a reconnect the REQ is sent again.
- REQs share the wire. A REQ with the same filters joins the open one and first
  gets what the relay already sent, from the cache. A REQ that only adds values
  to one set field asks the relay for the added values alone. REQs of one shape
  that have all sent `EOSE` merge into one.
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
codec (`encode`, `decode`), the `Transport` contract, and `RelayContext`, which
holds what every relay shares: the transport, the event cache, the AUTH policy
and signer, and NIP-11 documents. `channel_transport` is a transport for tests.

See [relays](../../docs/architecture/relays.md).
