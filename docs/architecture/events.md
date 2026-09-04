# Events

Events own the Nostr events Fava currently accepts as real and the lifecycle rules that determine which remain visible.

## Owned state

- signed events whose id and signature were accepted;
- which relays actually delivered each event;
- the current winner for each replaceable or addressable coordinate;
- same-author deletion records;
- expiry.

An unsigned publication, or a signed materialization that Events has not accepted, is not an event. It remains publication state and may contribute a pending projection to subscriptions.

## Event store

Events cannot exist without one `EventStore`. The app supplies it when assembling Fava; there is no hidden default and no second event-ingress path. The store is inside the Events boundary and is not another owner or an app query door. The MVP supplies `MemoryEventStore`, so accepted events live for the process. After restart, events may be relearned from relays when rebuilt demand, relay availability and relay retention permit it; durable Publications separately replay locally accepted work.

Storage is known hard: a later app may supply a durable SQLite, document or key-value implementation without changing Events, Subscriptions or protocol packages. The contract names Events' required operations rather than a database model. It must provide coherent revisioned snapshots, atomically commit accepted events with occurrences and lifecycle changes, and return bounded changes after a revision or require another snapshot. Events alone verifies events and decides replacement, deletion, expiry and affected coordinates; the store executes those decisions and owns its physical layout, indexes and transaction mechanism.

A store implementation that cannot commit those invariants atomically does not satisfy `EventStore`. Supporting a database family is not permission to weaken Events correctness or expose database queries to callers.

## Transitions

### Accept an event

1. decode it when it arrived in a Nostr envelope;
2. if the id is new, verify its id and Schnorr signature once;
3. refuse only a bad id or bad signature; malformed protocol-specific fields remain accepted raw material;
4. record a relay occurrence only when a relay actually delivered it;
5. update replacement, deletion and expiry state in one transaction;
6. advance the Events revision and expose the affected ids and coordinates after commit;
7. emit a change signal only after that state is readable.

A newly signed Publication enters through this same operation before relay delivery or send demand. Events commits independently, then returns acceptance, `EventRefusal`, or store failure as an effect result to Publications. Refusal means the signed value failed Events' id or signature rule. Store failure means no Events state changed. Local acceptance creates no relay occurrence. Events stores neither the `PublicationId` nor pending-projection eligibility; Subscriptions derives any publication correlation from both owners' public current state.

Accepting the same bytes under a known id returns the existing `EventRecord` without repeating Schnorr verification. A local replay adds no occurrence and advances no revision. A new relay occurrence for that id is committed and advances the revision because an exclusive source query may begin matching it. Different bytes claiming the known id are refused as `BadId`.

### Replace a winner

A newer valid version becomes the current winner. Older versions stop appearing in ordinary subscriptions immediately, regardless of arrival order.

### Delete or expire

A same-author deletion prevents its target from returning through a later fetch. Expired events stop appearing. These records are not ordinary cache entries whose eviction could resurrect an event.

## Query reads

Events exposes revisioned snapshots over accepted current state. Each materialized `EventSelection` carries `ReadRelays::{Routed, From, OnlyFrom}` for the selection's complete acquisition and result-source semantics. Events performs no acquisition: for matching it derives `any occurrence` from `Routed` and `From`, and `an occurrence at one of these exact relays` from `OnlyFrom`. The raw event and every recorded relay occurrence remain unchanged.

A snapshot includes the Events revision from which it was read. Subscriptions can then read the affected ids and coordinates after that revision and catch up without treating a notification as truth.

Events keeps canonical event rows separate from indexes. Relay occurrences are unique `(event id, relay)` facts; recording another occurrence changes source-qualified results but does not rewrite the event's content postings. Replacement winners, deletion records and expiry remain correctness state, not query-planner guesses.

The minimum ordered indexes are:

```text
id                                               → canonical event
created_at, id                                   → visible events
pubkey, created_at, id                           → visible events
kind, created_at, id                             → visible events
single-letter tag name, exact value, created_at, id → visible events
```

NIP-01 generic tag filters name one case-sensitive ASCII letter, so the tag index supports all 52 letters and does not index arbitrary multi-character names. A tag without a value remains accepted raw data but contributes no posting. Repeated equal `(name, value)` rows in one event contribute one posting while every raw row remains untouched. New visibility, replacement, deletion and expiry update canonical correctness state and affected postings in the same Events transaction.

An id-constrained filter uses direct lookup to choose candidates. Every filter, including one using ids, then applies its complete predicate: every remaining axis, time bounds, replacement, deletion, expiry and `OnlyFrom` occurrence qualification. A filter without ids chooses one available ordered family—author, one tag axis, kind or the global time order—and merges its requested values before applying the same complete predicate. `limit` counts accepted matches, never raw postings examined. Choosing another candidate family may change cost but cannot change results.

Composite author-kind indexes, index intersections, durable planner statistics, per-relay content indexes and a special hashtag table are not part of the first design. They may be earned by measurement later without changing the query contract.

The exact Rust storage calls remain provisional, but every `EventStore` supplies this same snapshot, atomic-commit and bounded-change contract. If retained change descriptions no longer cover an old revision, Subscriptions takes another complete snapshot instead of guessing.

## App-facing shape

```rust
// Illustrative only.
let events_owner = Events::new(Arc::new(MemoryEventStore::new()));
let fava = Fava::new(events_owner, publications, relays);
let events = fava.subscribe(
    Query::events().kinds([992]),
);
for item in events.current().result {
    if let EventMatch::Event { record, .. } = item {
        render(record.event());
        show_sources(record.relays());
    }
}
```

Apps receive raw events without protocol registration. Unknown kinds and unrecognized tags are ordinary input.

## Reading rules

Protocol decoders take what they understand and ignore malformed or unrelated material. They do not invalidate the surrounding event.

Raw tags and content remain available exactly as accepted. A builder may derive tags when explicitly asked; that does not authorize changing raw tags supplied by the app.

## Does not own

- pending publication work, whether unsigned or awaiting Events acceptance;
- publication lifecycle or pending-projection eligibility;
- the semantic meaning of protocol-specific fields;
- open subscriptions;
- routing;
- delivery outcomes.
