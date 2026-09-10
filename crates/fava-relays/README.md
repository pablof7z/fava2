# fava-relays

`fava-relays` owns retained, autonomous Nostr relay reads, sends, document fetches, protocol deadlines, retries, authentication handoff, and teardown.

## Retained operations

```rust,ignore
let relays = Relays::with_events(transport, events);
let read = relays.read(relay.clone(), [Filter::new().kind(Kind::TextNote)]);
let send = relays.send(relay.clone(), signed_event);
let document = relays.document(relay);

let read_state = read.snapshot();
let mut read_changes = read.live();
read_changes.changed().await?;
```

Creating an operation starts its asynchronous work. Cloning a handle or calling `live()` observes and retains that same `OperationId`; it never creates another wire operation. A snapshot is only an immutable `Arc<T>` and retains no work. Releasing the last retaining view cancels unfinished work. `Relays::shutdown` or dropping the last `Relays` clone stops every operation even when handles survive, and closes its observation while leaving the final snapshot readable.

`RelayReadState` keeps the current attempt's response separate from the exact immediately previous attempt. It also retains one attempt-tagged processed initial response across reconnects; that record contains only facts through the ordered EOSE boundary and settles to success or a typed failed/indeterminate acceptance outcome. `Receiving` means only that the REQ write completed and the connection is receiving events. It says nothing about initial-response success. Actual EOSE arrival is visible immediately, while its processed result waits only for preceding event acceptance; later live events cannot delay or alter that result. `RelaySendState` distinguishes socket-write completion from an accepted/refused relay reply and from an unconfirmed loss. Its absolute reply deadline is not renewed by unrelated frames.

`RelayDocumentRead` exposes `Loading`, `Present`, `Missing`, and `Failed`. `refresh()` fetches again on the same retained identity; there is no periodic refresh.

## Boundary

The crate defines Nostr frame codecs plus `Transport`, document and authentication-policy contracts. Production construction accepts Events directly; authenticated construction also accepts Accounts and uses `wait_and_sign`. `fava-transport-websocket` implements the transport contract. Relays does not depend on Subscriptions, Publications, Routing, or the WebSocket implementation.

All socket, signing, and Events acceptance work happens outside owner locks and is covered by Relays shutdown. Incoming NIP-42 events are sent as `AUTH` frames and never enter Publications or Events. The channel-backed transport fixture implements the same asynchronous completion contract as production.

Compatible claims share relay connections. Connection lifetime follows all read,
send, document and authentication demand for that relay; one subsystem never
imperatively disconnects work retained by another.
