# Persistence

Persistence is local to the state owner whose truth must survive. There is no global store through which one owner reads or mutates another owner's state.

## Durable owners

Events may persist:

- accepted signed events;
- relay occurrences;
- replaceable winners;
- deletion records;
- expiry;
- indexes needed to read them efficiently.

Publications persist:

- accepted app intentions;
- stable publication identities;
- drafts and portable edits;
- produced event ids;
- pending-projection eligibility for the current materialization;
- acquired relay destinations, their reasons and outcomes.

Accounts produces a serializable session payload, but the app chooses how and where to store it.

Relay connections and open subscriptions are process state. After restart they are rebuilt from current app demand rather than restored as old sockets or subscriptions.

## Independent retention

Learned events and unfinished publications have different value:

```text
learned events: memory    publications: memory
learned events: memory    publications: durable
learned events: durable   publications: durable
```

The app chooses each independently. A single physical database may implement both persistence boundaries, but that does not combine their ownership or permit cross-domain reads.

## Local atomicity

Each owner commits its own invariants atomically.

Accepting a publication atomically records:

- the intention;
- its stable publication id;
- enough state to resume it after a crash.

Acquiring routed destinations is another Publications transaction. It atomically unions the route's current choices and reasons into the durable publication ledger before those relays can become send demand. A failed acquisition commit creates no relay work and emits no publication change signal.

Acquisition alone creates no wire work. Publications exposes send demand only when it has consumed Events' committed acceptance for the signed candidate and a committed unfinished destination exists. A crash cannot therefore leave Relays sending an unaccepted event or a destination that Publications did not durably record.

The pending subscription is derived directly from accepted publication state. Signing commits a candidate event id in Publications but leaves that projection eligible. Events then accepts the signed event in its own transaction. Nothing is copied between owners, so no transaction across Publications and Events is required.

Accepting a relay event atomically records:

- the verified event;
- its relay occurrence;
- replacement-winner changes;
- deletion and expiry changes;
- affected indexes.

A failed owner commit changes none of that owner's visible state and emits no change signal.

After Events commits a locally signed event, Subscriptions may observe both current owner facts before Publications consumes the acceptance result. It correlates them by Publications' stable publication id and current materialized event id, exposes the Events-owned match and suppresses the pending projection. Publications retires that projection only in its following local transaction. This overlap is valid state, not partial failure.

If an invariant appears to require transactions across owners, the ownership boundary must be revised. A distributed transaction is not the repair.

## Recovery

Each durable owner reconstructs its own current state and emits its normal change signal. Dependants then reread that state and transition normally.

There is no separate recovery path that mutates several domains:

- Publications discovers that an unsigned intention still needs a signer;
- Accounts later reports that its signer is attached;
- Publications wakes and requests signing;
- Subscriptions reads recovered Publications and immediately includes pending projections;
- Publications records a signed candidate but keeps its projection eligible while Events acceptance is outstanding;
- Events acceptance may be replayed idempotently after a crash;
- Subscriptions prefers an already accepted Event during the overlap, even before Publications retires its projection;
- Publications exposes no send demand until Events has committed the event and Publications has consumed that result;
- Relays reconnects only when Publications or Subscriptions expresses semantic demand.

For an implicit publication, Routing and its supporting discovery subscriptions are rebuilt from the publication description. Publications does not need them to rediscover destinations already in its ledger: when Events acceptance has already been consumed it resumes unfinished delivery from durable state; when only a signed candidate exists it first resumes that acceptance handoff; otherwise it resumes signing. It exposes no send demand before acceptance. It then acquires any additional choices exposed by the rebuilt route.

Recovery therefore exercises the same public relationships as normal operation.

A crash after sending an event but before Publications records the relay's answer may cause the same immutable event to be sent again. Fava cannot promise exactly-once wire delivery.

Source-scoped `EOSE` progress and live route projections are rebuildable process state. They need not be persisted to preserve publication correctness; acquired destinations and their outcomes do.

## Implementation boundaries

Each durable owner defines the persistence operations its invariants require. Implementations may live in separate crates when storage technology or platform dependencies differ.

A persistence implementation owns transactions, indexes, crash safety and format compatibility. It does not decide replacement semantics, publication progress, routing, retries or app notification.

Recovery stores portable drafts and edits. It never invokes protocol-specific callbacks or requires apps to register recovery code.
