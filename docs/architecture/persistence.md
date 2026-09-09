# Persistence
Storage is local to its state owner. There is no global database through which one owner reads or mutates another owner's state.

Fava2 is a new codebase with no consumers. Its stores have one exact current
layout: no layout version, migration, import path, compatibility alias or
fallback decoder exists. A backend may reopen state written by this same
layout, but it does not interpret data from an earlier Fava implementation.
Creating a store initializes its one current table set. Opening a store is
read-only until the owner commits domain state; it never adds tables or mutates
an uninitialized database to make it fit the current layout.


## Owner storage
Every Events instance requires an app-supplied `EventStore`, whether its contents survive restart or not. It stores:
- accepted signed events;
- relay occurrences;
- replaceable winners;
- deletion records;
- expiry;
- indexes needed to read them efficiently.
Publications always persist:
- accepted app intentions;
- stable publication identities;
- complete unsigned event builders and exact already signed event bytes;
- the one produced or supplied event id and its materialization state;
- pending-projection eligibility;
- acquired relay destinations, their reasons and the exact event's relay answers or local stops.
Accounts is process-lifetime state and has no storage backend. The app persists
its chosen account record, current selection, and signer restoration data, then
reconstructs Accounts explicitly with public-key addition, selection, and
signer attachment.
Relay aggregates, NIP-11 documents, physical Connections, authentication attempts, wire-read state and open Subscriptions are process state. After restart they are rebuilt from current semantic demand rather than restored as old sockets, authentication proofs or subscriptions. Durable Publications still retain event-qualified delivery state; a process-local `RelaySend` is not a second receipt.


## Independent retention
Learned events and accepted publications have different value:
```text
Events: MemoryEventStore     Publications: durable PublicationStore
Events: RedbEventStore       Publications: durable PublicationStore
```
The MVP chooses `MemoryEventStore`: events are stored and queryable during the process. After restart they may be relearned when rebuilt demand, relay availability and relay retention permit it. `fava-event-store-redb` is the concrete durable alternative: locally accepted and relay-learned Events are queryable immediately after reopening. A failed autonomous expiry enters Events' `ExpiryBlocked` condition and requires one explicit recovery input; it neither polls nor treats unrelated traffic as recovery.
Publications owns queue semantics, not a database. It requires a `PublicationStore`; the MVP supplies a redb-backed implementation. Events and Publications choose stores independently and never share ownership merely because both persist state.


## Local atomicity
Each owner commits its own invariants atomically.
Accepting a publication atomically records:
- the intention;
- its stable publication id;
- enough state to resume it after a crash.
Acquiring routed destinations is another Publications transaction. It atomically unions the Route's current choices and reasons into the durable publication ledger before those relays can become send demand. A failed acquisition commit starts no work from unconfirmed memory.
Each delivery answer or local stop is stored under both relay and the Publication's one event id. Events accepting a newer winner for the same replaceable coordinate does not rewrite this durable Publication, withdraw its send demand or add another delivery. Its exact accepted event continues toward every acquired destination; the app may observe the newer winner and accept another complete Publication when it wants another update.
Acquisition alone creates no wire work. Publications exposes send demand only when it has consumed Events' committed acceptance for the signed candidate and a committed destination lacks a terminal delivery for that exact event id. A crash cannot therefore leave Relays sending an event or destination known only to uncommitted Publications memory.
The pending projection is derived directly from accepted publication state. Signing commits a candidate event id in Publications but leaves that projection eligible. An already signed input durably supplies the same candidate boundary without a signing transition. Events then accepts the signed event in its own transaction. Nothing is copied between owners, so no transaction across Publications and Events is required.
Accepting a relay event atomically records:
- the verified event;
- its relay occurrence;
- replacement-winner changes;
- deletion and expiry changes;
- affected indexes.
EventStore transaction failures distinguish `NotCommitted`, which proves no Events state changed, from `Indeterminate`, which requires an exact reread after reopening or repair. An indeterminate transaction is never translated into Event refusal. When a definitely failed acceptance was for a Publication candidate, Publications may durably record `EventAcceptanceFailed`; that is its consumed operation result, not Events state.

PublicationStore must distinguish three transaction results. `Committed` means the complete transition is durable. `Aborted` proves the transition absent and the store still usable. `Indeterminate` means atomicity preserved the complete transition or none of it but the caller cannot know which; the store must be closed and reopened. A backend that cannot prove both absence and usability may not return `Aborted`.

An aborted initial Publication acceptance returns its attempted `PublicationId`, exposes no projection or effect and leaves Publications running. An indeterminate acceptance returns the attempted id, exposes no unconfirmed state and fails that Publications instance; after reopening, lookup by that id reveals whether the complete acceptance survived. Any store failure after acceptance, including `Aborted`, irreversibly fails the current Publications instance because the exact effect result may never produce another wake. The failed owner freezes its last committed publication facts, wakes readers after that failure is readable, preserves pending projections from those facts, rejects new acceptance and exposes no further effects or send demand. It never polls, retries the commit, invents an outcome or calls the affected Publication terminal.

After Events commits a locally signed event, Subscriptions may observe both current owner facts before Publications consumes the acceptance result. It correlates them by Publications' stable publication id and current materialized event id, exposes the Events-owned match and suppresses the pending projection. Publications retires that projection only in its following local transaction. This overlap is valid state, not partial failure.
If an invariant appears to require transactions across owners, the ownership boundary must be revised. A distributed transaction is not the repair.

## Recovery
Each durable owner reconstructs its own current state and emits its normal change signal. An Events owner using `MemoryEventStore` starts empty and fills through the ordinary local and relay acceptance door. Dependants reread current owner state and transition normally.
There is no separate recovery path that mutates several domains:
- Publications discovers that an unsigned intention still needs a signer;
- Accounts later reports that its signer is attached;
- Publications wakes and requests signing;
- Subscriptions reads recovered Publications and immediately includes pending projections;
- Publications records a newly signed candidate, or restores the exact bytes of an already signed input, while keeping its projection eligible until Events acceptance;
- Events acceptance may be replayed idempotently after a crash only while materialization remains `AwaitingEventAcceptance`;
- Subscriptions prefers an already accepted Event during the overlap, even before Publications retires its projection;
- Publications exposes no send demand until Events has committed the event and Publications has consumed that result;
- retained relay reads reconnect only while a Subscriptions-owned handle still exists; Fava opens sends only from Publications' current committed send demand.
For an implicit publication, Routing and its supporting discovery subscriptions are rebuilt from the publication description. Publications does not need them to rediscover destinations already in its ledger: when Events acceptance has already been consumed it resumes unfinished delivery from durable state; when a signed candidate still awaits Events it resumes that acceptance handoff; when the current materialization was refused or failed it remains inspectably stopped; otherwise it resumes signing. It exposes no send demand before acceptance. It then acquires any additional choices exposed by the rebuilt route.
Recovery therefore exercises the same public relationships as normal operation.

A failed Publications instance never recovers in place. The app closes it and its store, reopens the store and constructs another owner. Old handles remain failed. The new owner trusts only the reopened durable state: an indeterminate transaction may appear there as one complete committed transition or may be absent. For indeterminate initial acceptance, the attempted `PublicationId` returned to the caller is the reconciliation key. If that id exists, the app treats the recovered Publication as accepted; if it does not, the prior call accepted nothing. No repeated acceptance, guessed rollback or in-memory transition is merged into the recovered owner.

A crash or owner failure after sending an event but before Publications records the relay's answer may cause the same immutable event to be sent again. Fava cannot promise exactly-once wire delivery.
Per-relay `Pending`, `Live` or `Stopped` source state, relay operation identities and live Route projections are rebuildable process state. They need not be persisted to preserve publication correctness; acquired destinations and their event-qualified outcomes do.
For `WriteRelays::To`, `PublicationState::is_terminal()` is reconstructed from the persisted destination mode, materialization and exact deliveries. It proves only that no later Publications transition exists under the current design. A failed owner does not make a nonterminal Publication terminal. Terminality does not authorize deletion: a terminal materialization failure may still supply a pending local projection, and the app has not chosen a retention policy. Routed Publications remain nonterminal because rebuilt Routing may add destinations. Durable Publication garbage collection therefore still requires an explicit retention or removal rule, plus a future closure boundary for routed work; current quiescence is not enough.

## Implementation boundaries
`fava-events` defines `EventStore` because memory, SQLite, document and key-value stores are concrete interchangeable needs. `fava-event-store-memory` supplies the MVP implementation. A later implementation may live in another crate when its database dependency is chosen.
The contract is deliberately narrow: one coherent `read` door and one atomic `transact` door. The latter runs an Events-supplied decision against one coherent read and commits its complete domain mutation, revision, bounded change description and derived indexes together. The read view includes the earliest unprocessed usable NIP-40 expiration timestamp; Events awaits that exact deadline and returns the supplied wall time through `transact`. The store orders deadlines but owns no timer. It is not a growing event database API. Protocol packages cannot add methods, stores cannot choose event meaning, and Subscriptions cannot query a store directly. This avoids the prior broad-store failure where event, routing and publication policy accumulated behind nominal backend substitutability.
`MemoryEventStore` retains all accepted event facts until process exit. It has no capacity or eviction operation; only its change descriptions are bounded and may require a new snapshot. It performs no I/O or protocol validation, and its `read` and `transact` operations return no operational store failure. Allocation or internal invariant failure is not converted into an Events store result. This is an explicit MVP cost and simplification: the in-memory store has no scheduled-expiry failure branch. A fallible EventStore enters the implemented non-polling `ExpiryBlocked` transition when autonomous expiry cannot read or transact; explicit `recover_expiry()` rereads durable state before processing all currently due facts. A bounded store or garbage collector must separately prove that deletion, expiry and supersession cannot be forgotten in a way that resurrects an event.

`fava-publications` defines `PublicationStore`; `fava-publications-redb` supplies the MVP's durable implementation. Publications depends only on that contract, never on redb. The store's atomic transition result is `Committed`, `Aborted` or `Indeterminate`; these are persistence facts, not publication policy. `Committed` requires the configured durability guarantee to have completed. `Aborted` requires proof that no part committed and that another transaction is safe. `Indeterminate` preserves atomicity but requires close and reopen to discover whether the whole transition is present. The redb implementation explicitly requests immediate durability and maps any commit failure whose rollback and continued usability are not both guaranteed to `Indeterminate`.
A store owns physical transactions, indexes, crash safety when durable, and its one exact current encoding. It does not decide event validity, replacement semantics, publication progress, routing, retries or app notification. Publications alone decides that an initial `Aborted` acceptance leaves the owner running and every post-acceptance store failure ends that owner instance.
Recovery needs no runtime protocol callback. Publications stores either one complete `EventBuilder` or one exact signed `Event`, and every transition after acceptance uses only that stored input and ordinary owner state. Protocol packages remain pure constructors and require no runtime registration. Automatic rebasing, if later required, is a separate capability with its own persistence and assembly contract; it cannot change this Publication shape silently.
