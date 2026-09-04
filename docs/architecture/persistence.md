# Persistence

Storage is local to its state owner. There is no global database through which one owner reads or mutates another owner's state.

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
- drafts and portable edits;
- produced event ids and the current materialization state;
- pending-projection eligibility for the current materialization;
- acquired relay destinations, their reasons and event-qualified relay answers or local stops.

Accounts produces a serializable session payload, but the app chooses how and where to store it.

Relay aggregates, NIP-11 documents, physical Connections, authentication attempts, wire-read state and open Subscriptions are process state. After restart they are rebuilt from current semantic demand rather than restored as old sockets, authentication proofs or subscriptions. Durable Publications still retain event-qualified delivery state; a process-local `RelaySend` is not a second receipt.

## Independent retention

Learned events and accepted publications have different value:

```text
Events: MemoryEventStore     Publications: durable PublicationStore
Events: durable EventStore   Publications: durable PublicationStore
```

The MVP chooses `MemoryEventStore`: events are stored and queryable during the process. After restart they may be relearned when rebuilt demand, relay availability and relay retention permit it. Locally accepted work instead returns through durable Publications replay. A later app may supply a durable EventStore without changing the Events contract.

Publications owns queue semantics, not a database. It requires a `PublicationStore`; the MVP supplies a redb-backed implementation. Events and Publications choose stores independently and never share ownership merely because both persist state.

## Local atomicity

Each owner commits its own invariants atomically.

Accepting a publication atomically records:

- the intention;
- its stable publication id;
- enough state to resume it after a crash.

Acquiring routed destinations is another Publications transaction. It atomically unions the Route's current choices and reasons into the durable publication ledger before those relays can become send demand. A failed acquisition commit creates no relay work and emits no publication change signal.

Each delivery answer or local stop is stored under both relay and materialized event id. When a rebased successor is accepted by Events, Publications atomically adds a new delivery entry for that event at every acquired destination, withdraws predecessor send demand and exposes successor demand. A predecessor already handed off may still consume an exact answer while its Connection remains open, but it is not recreated after interruption. Its durable entry remains `Waiting` unless the relay answered. An answer for an older event id can update only the older entry and cannot settle the successor.

Acquisition alone creates no wire work. Publications exposes send demand only when it has consumed Events' committed acceptance for the signed candidate and a committed destination lacks a terminal delivery for that exact event id. A crash cannot therefore leave Relays sending an unaccepted event or a destination that Publications did not durably record.

The pending subscription is derived directly from accepted publication state. Signing commits a candidate event id in Publications but leaves that projection eligible. Events then accepts the signed event in its own transaction. Nothing is copied between owners, so no transaction across Publications and Events is required.

Accepting a relay event atomically records:

- the verified event;
- its relay occurrence;
- replacement-winner changes;
- deletion and expiry changes;
- affected indexes.

A failed owner commit changes none of that owner's visible state and emits no change signal. When the failed commit was Events acceptance for a Publication candidate, Publications may durably record `EventAcceptanceFailed`; that is its consumed operation result, not Events state.

After Events commits a locally signed event, Subscriptions may observe both current owner facts before Publications consumes the acceptance result. It correlates them by Publications' stable publication id and current materialized event id, exposes the Events-owned match and suppresses the pending projection. Publications retires that projection only in its following local transaction. This overlap is valid state, not partial failure.

If an invariant appears to require transactions across owners, the ownership boundary must be revised. A distributed transaction is not the repair.

## Recovery

Each durable owner reconstructs its own current state and emits its normal change signal. An Events owner using `MemoryEventStore` starts empty and fills through the ordinary local and relay acceptance door. Dependants reread current owner state and transition normally.

There is no separate recovery path that mutates several domains:

- Publications discovers that an unsigned intention still needs a signer;
- Accounts later reports that its signer is attached;
- Publications wakes and requests signing;
- Subscriptions reads recovered Publications and immediately includes pending projections;
- Publications records a signed candidate but keeps its projection eligible while Events acceptance is outstanding;
- Events acceptance may be replayed idempotently after a crash only while materialization remains `AwaitingEventAcceptance`;
- Subscriptions prefers an already accepted Event during the overlap, even before Publications retires its projection;
- Publications exposes no send demand until Events has committed the event and Publications has consumed that result;
- Relays reconnects only when Publications or Subscriptions expresses semantic demand.

For an implicit publication, Routing and its supporting discovery subscriptions are rebuilt from the publication description. Publications does not need them to rediscover destinations already in its ledger: when Events acceptance has already been consumed it resumes unfinished delivery from durable state; when a signed candidate still awaits Events it resumes that acceptance handoff; when the current materialization was refused or failed it remains inspectably stopped; otherwise it resumes signing. It exposes no send demand before acceptance. It then acquires any additional choices exposed by the rebuilt route.

Recovery therefore exercises the same public relationships as normal operation.

A crash after sending an event but before Publications records the relay's answer may cause the same immutable event to be sent again. Fava cannot promise exactly-once wire delivery.

Source-scoped `EOSE` or stopped replay state, Connection identities and live Route projections are rebuildable process state. They need not be persisted to preserve publication correctness; acquired destinations and their event-qualified outcomes do.

Persistence cannot infer that a Publication is forgettable because its current deliveries are terminal or its current Route is settled. Both may gain work later. Forgetting requires the future Publication-level terminal boundary; until that is defined, a durable Publication cannot be garbage-collected from current quiescence.

## Implementation boundaries

`fava-events` defines `EventStore` because memory, SQLite, document and key-value stores are concrete interchangeable needs. `fava-event-store-memory` supplies the MVP implementation. A later implementation may live in another crate when its database dependency is chosen.

`fava-publications` defines `PublicationStore`; `fava-publications-redb` supplies the MVP's durable implementation. Publications depends only on that contract, never on redb.

A store owns physical transactions, indexes, crash safety when durable, and format compatibility. It does not decide event validity, replacement semantics, publication progress, routing, retries or app notification.

Recovery can replay only changes whose meaning is durably represented without runtime protocol callbacks. Drafts satisfy that boundary. The portable-edit representation remains unsettled; opaque protocol edits are outside durable recovery until Fava either defines explicit interpreter assembly or declines durable rebasing. Protocol packages require no runtime registration under the current design.
