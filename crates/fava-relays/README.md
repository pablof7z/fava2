# fava-relays

`fava-relays` owns retained, autonomous Nostr relay reads, sends, document fetches, protocol deadlines, retries, authentication handoff, and teardown.

## Retained operations

```rust,ignore
let relays = Relays::new(transport, event_acceptor);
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

The crate defines Nostr frame codecs plus injected `Transport`, `TransportWriter`, document, event-acceptance, authentication-policy, and authentication-signer contracts. `fava-transport-websocket` implements the transport contract and depends on this crate. This crate does not depend on Subscriptions, Publications, Routing, or the WebSocket implementation and never inspects their demand.

All socket, signing, and Events acceptance work happens outside owner locks. Incoming NIP-42 events are sent as `AUTH` frames and never enter Publications or Events. The channel-backed transport fixture implements the same asynchronous completion contract as production.

Each retained read or send currently owns one WebSocket. `R` reads plus `S` sends to the same relay can therefore use `R + S` connections instead of the prior implementation's potentially shared single connection. Multiplexing or pooling is outside this change.
