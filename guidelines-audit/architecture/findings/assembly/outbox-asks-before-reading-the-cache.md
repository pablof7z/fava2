# Outbox asks indexers before reading the lists it already has

**Confirmed from source.** A key absent from the outbox map immediately enters a batch of
indexer searches. The router reads the current stored relay list only afterward, when opening
the held local observation. Even if that observation supplies the list synchronously, there
is already a search for that key. A key missing from the router's own map and a key missing
from local storage are different facts. The search path currently treats them as one.
[Open order](../../../../crates/routers/outbox/src/lib.rs#L162-L217) ·
[What the search starts](../../../../crates/routers/outbox/src/lib.rs#L347-L363) ·
[Synchronous initial observation](../../../../crates/fava-observations/src/lib.rs#L108-L116)

The documented order is local read first, then ask indexers only for keys still unknown. For
example, a new router can have an empty map while the event store already holds Alice's relay
list. Routing Alice's notes can use that list immediately, but currently also opens an indexer
subscription for it. The existing indexer example stores its relay list in the mock server, so
that test checks the network case. This review did not run the stored-local example.
[Cache-first design](../../../../docs/specs/routing.md#L878-L889) ·
[Existing mock-server case](../../../../crates/routers/outbox/src/lib.rs#L835-L887)

**Keep or cut.** Use the first answer from the ordinary local held read to fill the map. Send
the ordinary fixed-indexer subscriptions only for keys that remain unresolved. Keep selection
of the current event with the observation, and keep the indexer decision with `fava-router-outbox`.
