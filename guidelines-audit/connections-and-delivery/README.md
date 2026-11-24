# Connections and delivery

An app asks `fava` to read or publish. The routers choose relays, `fava-relay-pools` shares each
relay, `fava-relay` runs its requests and sends, and `fava-publications` tracks delivery.
This review followed those boundaries through the public operations, the specifications and
the Rust implementation at `8779e084`.

## Start here

- [fava-router-outbox keeps fava alive after the app drops it](outbox-keeps-fava-alive.md)
- [One fava can turn into two differently configured handles](setup-splits-shared-owners.md)
- [Fallback routing can lose a whole filter](fallback-loses-filters.md)
- [Relay authentication is described as available](authentication-is-unbuilt.md)
- [A publication can finish without reaching any relay](publication-with-no-destination.md)
- [A running publication can miss a newly added relay](a-running-publication-can-miss-new-relays.md)

## Other findings

- [Stopping a publication advertises an error it cannot return](publication-errors-that-cannot-happen.md)
- [An interrupted save can prevent the whole library from reopening](one-broken-publication-blocks-startup.md)
- [One relay acceptance enters the event store twice](relay-acceptance-reported-twice.md)
- [fava-relay shares duplicate sends the user said did not need special handling](duplicate-send-sharing.md)
- [Three crates decode the same event tags](public-key-tag-parsing.md)
- [A scope can retain a relay list it says it cleared](scope-retains-ignored-relays.md)
- [Relay hints are described as a built-in router](relay-hints-are-unbuilt.md)
- [A partial relay answer can be remembered as complete](partial-relay-answer-remembered.md)
- [Apps cannot see a relay's invalid-event total](invalid-event-total-is-unbuilt.md)

The WebSocket transport has separate reading and writing work, and both use the same message format
and report to the relay. The timers reviewed here cover deadlines and reconnects. The pool owns
relay identity, and the relay owns connection demand.
