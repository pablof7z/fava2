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
Events cannot exist without one `EventStore`. The app supplies it when assembling Fava; there is no hidden default and no second event-ingress path. The store is inside the Events boundary and is not another owner or an app query door. The MVP supplies `MemoryEventStore`, so accepted events live for the process. `fava-event-store-redb` is the concrete durable implementation: it atomically persists one complete Events level and restores canonical facts, lifecycle state, revisions and bounded changes before Events makes a level visible. After restart, durable Events are immediately queryable; durable Publications separately replay locally accepted work.
Storage is known hard: a later app may supply a durable SQLite, document or key-value implementation without changing Events, Subscriptions or protocol packages. The contract names Events' required operations rather than a database model. It has two doors. `read` exposes one coherent revision and the event, occurrence, lifecycle, ordered-candidate, earliest-expiration and bounded-change reads Events needs. `transact` runs one Events-supplied decision against one coherent read and either commits its complete event, occurrence, lifecycle, revision, change-description and derived-index mutation or commits nothing. An empty mutation advances no revision.
Events alone verifies events and decides replacement, deletion, expiry and affected ids or coordinates. The store applies that decision, maintains the settled indexes and bounded change descriptions, and owns its physical layout and transaction mechanism. It emits no signal and offers no protocol-specific operation; after `transact` returns success, Events publishes the new current level and wakes dependants. A store implementation that cannot preserve that order and atomicity does not satisfy `EventStore`.
`MemoryEventStore` deliberately retains every accepted event fact for the life of the process and has no capacity or eviction operation. Only its change descriptions are bounded: an older revision receives `SnapshotRequired`. Its `read` and `transact` operations return no operational store failure: it performs no I/O or protocol validation and has no capacity refusal. Allocation or internal invariant failure is outside its result contract rather than a synthetic `EventAcceptanceError::Store`. Process exit is the MVP's event-retention boundary. Bounded event eviction and garbage collection are unsupported until they can preserve deletion, expiry and supersession records without resurrection. The memory cost therefore grows with accepted event state during one process; the MVP accepts that cost rather than inventing an unsafe retention policy.

## Transitions
### Accept an event
1. decode it when it arrived in a Nostr envelope;
2. if the id is new, verify its id and Schnorr signature once;
3. refuse only a bad id or bad signature; malformed protocol-specific fields remain accepted raw material;
4. record a relay occurrence only when a relay actually delivered it;
5. update replacement, deletion and expiry state in one transaction using the wall time supplied by Events, so an already-due arrival is stored but never becomes visible;
6. advance the Events revision and expose the affected ids and coordinates after commit;
7. emit a change signal only after that state is readable.
A newly signed Publication enters through this same operation before relay delivery or send demand. Events commits independently, then returns acceptance, `EventRefusal`, or store failure as an effect result to Publications. Refusal means the signed value failed Events' id or signature rule. Store failure means no Events state changed. Local acceptance creates no relay occurrence. Events stores neither the `PublicationId` nor pending-projection eligibility; Subscriptions derives any publication correlation from both owners' public current state.
Accepting the same bytes under a known id returns the existing `EventRecord` without repeating Schnorr verification. A local replay adds no occurrence and advances no revision. A new relay occurrence for that id is committed and advances the revision because an exclusive source query may begin matching it. Different bytes claiming the known id are refused as `BadId`.
### Replace a winner
A newer valid version becomes the current winner. Older versions stop appearing in ordinary subscriptions immediately, regardless of arrival order.
### Delete or expire
A same-author deletion prevents its target from returning through a later fetch. Expired events stop appearing. These records are not ordinary cache entries whose eviction could resurrect an event.


## Expiry deadlines
Events drives NIP-40 expiry from stored state rather than opportunistic traffic. The EventStore `read` view reports the earliest usable `expiration` timestamp among events not yet marked expired. `None` means there is no expiry wake to await; it is not a read failure.

At most one expiry wait is current:
```rust
// Illustrative only.
pub enum ExpiryWait {
    None,
    Waiting { deadline: Timestamp },
}
```
Events awaits that absolute deadline. After startup and every ordinary completed transaction, Events reads the next deadline. If it is unchanged, the still-active wait remains; if it changed, the next `ExpiryWait` replaces it. A completed wait is accepted only while its deadline equals the current wait. A completion for another deadline changes nothing. Returning to the same deadline makes an older completion equivalent rather than stale because the due-time transaction still decides from current state.

Accepting a current wait consumes that wait before Events supplies the actual current wall time to one `transact`. The decision marks every event with any usable `expiration` timestamp less than or equal to that time as expired, retracts its current visibility and records every affected id or coordinate. Canonical event bytes, malformed sibling tags and the fact of expiry remain stored. An empty result advances no revision and emits no signal. After a successful due-time transaction, including an empty one, Events reads the next deadline and installs a fresh wait even when its value equals the consumed deadline. This is a state-derived deadline, not a periodic sweep.

For a fallible EventStore, a failed autonomous read or transaction enters the Events-visible `ExpiryBlocked` condition. Events consumes the wait, sends no replacement wait and refuses new ingress, so a due event cannot silently remain current while unrelated traffic advances state. The application fixes storage and calls `recover_expiry()` once; Events rereads the complete durable level, expires every currently due event in one transaction, then installs the next state-derived wait. It never polls or retries by itself. A transaction outcome can be `NotCommitted` or `Indeterminate`; the latter remains blocked until recovery rereads durable state rather than assuming success or rollback.

Malformed `expiration` rows are ignored without invalidating the event. If several usable rows exist, the earliest one controls because any due usable row expires the event. Equality is due. A newly accepted event whose earliest usable timestamp is already due is stored with its expiry fact in the acceptance transaction and never enters current query visibility. These rules are Events semantics; EventStore only orders the timestamps and applies Events' atomic decision.

Expiry changes current event visibility, not the historical fact that Events accepted an event. It does not restore a superseded version, revive a retired pending projection or withdraw a Publication's exact durable delivery obligation.

The MVP falsifier accepts one event expiring later, observes it through an unchanged Subscription, advances a controlled clock without accepting another event, and requires one change that removes it exactly at the deadline. Adding an earlier-expiring event must replace the wait; completing the superseded later wait while the earlier one is current changes no state. An unrelated commit that leaves the earliest deadline unchanged must not restart its active wait. A successful expiry operation whose next deadline has the same value must install a fresh wait. An already-due arrival never enters current results. Malformed sibling rows remain stored and ignored, two usable rows expire at the earlier value, and a due-time transaction with nothing due advances no revision. No ordinary `MemoryEventStore` operation returns `EventAcceptanceError::Store`, and its scheduled expiry has no returned-failure transition.

## Query reads
Events exposes revisioned snapshots over accepted current state. Query execution supplies native filters and, for `EventSource::OnlyFrom`, an exact required-occurrence set. Events performs no acquisition: `Routed` and `From` use every accepted local match, while `OnlyFrom` requires an occurrence at one of its exact relays. The raw event and every recorded relay occurrence remain unchanged.
A snapshot includes the Events revision from which it was read. Subscriptions can then read the affected ids and coordinates after that revision and catch up without treating a notification as truth.

The Redb store clone family retains one committed decoded level. Repeated reads
share unchanged `Arc<Event>` payloads; overlapping query results keep their own
membership and source metadata, not duplicate accepted-event bodies. Successful
commits install the Events-produced next level. No-change and proven aborts keep
the current level; an indeterminate commit invalidates it before durable reread.
Old snapshots remain readable without retaining the database. Metadata/index
copying remains, and the current level grows with persisted history; this is not
an unbounded global intern table or a second per-query cache.

Events keeps canonical event rows separate from indexes. Relay occurrences are unique `(event id, relay)` facts; recording another occurrence changes source-qualified results but does not rewrite the event's content postings. Replacement winners, deletion records and expiry remain correctness state, not query-planner guesses.
The minimum ordered indexes are:
```text
id                                               → canonical event
created_at, id                                   → visible events
pubkey, created_at, id                           → visible events
kind, created_at, id                             → visible events
single-letter tag name, exact value, created_at, id → visible events
expiration, id                                   → not-yet-expired events with a usable deadline
```
The expiration order exists to find the exact next deadline and every event due through one supplied time; it is lifecycle state, not another query axis. NIP-01 generic tag filters name one case-sensitive ASCII letter, so the tag index supports all 52 letters and does not index arbitrary multi-character names. A tag without a value remains accepted raw data but contributes no posting. Repeated equal `(name, value)` rows in one event contribute one posting while every raw row remains untouched. New visibility, replacement, deletion and expiry update canonical correctness state and affected postings in the same Events transaction.
An id-constrained filter uses direct lookup to choose candidates. Every filter, including one using ids, then applies its complete predicate: every remaining axis, time bounds, replacement, deletion, expiry and `OnlyFrom` occurrence qualification. A filter without ids chooses one available ordered family—author, one tag axis, kind or the global time order—and merges its requested values before applying the same complete predicate. `limit` counts accepted matches, never raw postings examined. Choosing another candidate family may change cost but cannot change results.
Composite author-kind indexes, index intersections, durable planner statistics, per-relay content indexes and a special hashtag table are not part of the first design. They may be earned by measurement later without changing the query contract.
The exact Rust transaction and read-view spellings remain provisional; the one coherent `read` door, one Events-decided `transact` door and bounded-change fallback do not. If retained change descriptions no longer cover an old revision, Subscriptions takes another complete snapshot instead of guessing.


## App-facing shape
```rust
// Illustrative only.
let events_owner = Events::new(Arc::new(MemoryEventStore::new()));
let fava = Fava::new(events_owner, publications, relays);
let events = fava.subscribe(
    Query::events([Filter::new().kind(Kind::Custom(992))]),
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
