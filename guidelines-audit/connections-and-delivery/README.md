# Connections and delivery

## Library and router ownership

- [The outbox router keeps the library alive](outbox-keeps-fava-alive.md)
- [Handles of the same library can use different owners](setup-splits-shared-owners.md)
- [A scope can retain unused relay settings](scope-retains-ignored-relays.md)
- [Fallback can lose a filter](fallback-loses-filters.md)
- [A running publication can miss a new destination](a-running-publication-can-miss-new-relays.md)
- [Relay hints are described as a built-in router](relay-hints-are-unbuilt.md)

## Relay and publication state

- [One relay acceptance reaches the event owner twice](relay-acceptance-reported-twice.md)
- [Duplicate sends add bookkeeping to the relay](duplicate-send-sharing.md)
- [A partial relay answer can be remembered as complete](partial-relay-answer-remembered.md)
- [A publication can finish without asking a relay](publication-with-no-destination.md)
- [An interrupted save can prevent startup](one-broken-publication-blocks-startup.md)
- [Stopping a publication advertises an impossible error](publication-errors-that-cannot-happen.md)
- [Relay authentication is described as available](authentication-is-unbuilt.md)
- [The invalid-event count is missing](invalid-event-total-is-unbuilt.md)
- [Three crates decode public-key tags](public-key-tag-parsing.md)
