# Semantic demand versus wire state experiment

## Status

Retained containment experiment. It validates reconstruction of transient wire
work from current semantic demand within its deterministic scope. Its explicit
`run()` calls simulate demand, transport, and deadline wakes; they are not an
app polling contract or a second semantic read/send door. It does not implement
production WebSockets, Routing, successful authentication, or relay policy.

## Question

Can Relays be destroyed, recreated, disconnected, and reordered while
Subscriptions and Publications retain unchanged semantic intent and work resumes
from their complete current demand levels without caller retries or copied wire
state?

## Rationale

This is the direct test of poison containment. A relay implementation will
eventually contain sockets, request ids, batching, authentication, backoff, and
late messages. None of those mechanisms should become necessary state in
Subscriptions or Publications.

A fake transport makes reset and message ordering deterministic. Real network
testing would make failures harder to reproduce without providing stronger
architectural evidence.

## Hypothesis

Subscriptions' complete read-demand level and Publications' complete send-demand
level are Relays' only ingress. Relays derives every Connection, `REQ`, `CLOSE`,
and `EVENT` attempt from those levels. A fresh Relays owner can therefore resume
all current unfinished work without notification history or a retry command from
either requester.

Wire-only changes do not mutate semantic demand. Terminal wire outcomes are not
recreated. Late results qualified by an old physical connection settle nothing.

## Scope

In scope:

- one exact relay URL;
- one explicit Subscription producing semantic read demand;
- one already signed, Events-accepted Publication with an explicit destination
  producing semantic send demand;
- a deterministic fake transport that can connect, disconnect, hold, reorder,
  and release frames;
- fresh physical Connection identity after reconnection;
- one immutable `REQ` identity per handed-off replay attempt;
- `EVENT`, `OK`, `REQ`, `EOSE`, and `CLOSE` behavior needed by the scenario;
- destroying and rebuilding all Relays-owned state;
- stale messages from an ended Connection;
- shared read demand with contributor removal;
- zero polling outside demand-caused or Relays-owned waits.

Out of scope:

- implicit Routing or relay discovery;
- NIP-11;
- successful NIP-42 and authentication policy;
- production WebSocket libraries;
- request batching optimization beyond what the scenario needs;
- Publication signing and Events validation;
- time-based abandonment, delivery budgets, or aggregate completion.

## Target interaction

Illustrative target only; this is not a claim that these exact names exist.

```rust
let read = fava.subscribe(
    Query::events()
        .kinds([Kind::TextNote])
        .from([relay.clone()]),
);

let publication = fava
    .to([relay.clone()])
    .publish(already_signed_event)
    .await?;

transport.set_online(false);
assert!(read.current().still_wants(relay.clone()));
assert!(publication.current().still_wants(relay.clone()));

transport.set_online(true);
```

The assertions are conceptual. The public API need not expose methods named
`still_wants`; the experiment must inspect the ordinary complete states from
which semantic demand is derived.

## Scenario

1. Open an explicit Subscription and accept an already signed Publication for
   the same relay while the fake transport is offline.
2. Confirm that both semantic demands are current and that Relays alone records
   connection waiting or backoff.
3. Bring the transport online. Relays creates a fresh Connection, hands off one
   `REQ`, and sends the exact signed Event.
4. Hold `EOSE` and `OK`, then destroy Relays completely while both semantic
   demands remain current.
5. Recreate Relays using only current public demand levels. It creates a new
   Connection and new `REQ`, and may resend the same immutable event id because
   the missing `OK` proved no terminal outcome.
6. Release the old Connection's `EOSE` and `OK`. They change nothing.
7. Deliver `EOSE` and `OK true` for the current Connection. The read remains live
   after its replay boundary; the exact send becomes accepted.
8. Destroy and recreate Relays again. The live read may be recreated from current
   demand, but the already accepted send must not be sent again.
9. Add a second contributor for an equivalent read. Removing one contributor
   leaves shared wire work current. Removing the last contributor sends exactly
   one `CLOSE` and removes further read demand.
10. Disconnect again after all demand has gone. No new connection attempt or
    retry occurs.

## Success criteria

- **S-1 — One ingress:** all wire work is derived from complete current
  Subscriptions and Publications demand; no direct read/send door exists.
- **S-2 — Demand stability:** connection, request, and message changes do not
  revise semantic demand unless the underlying query, destination, event, or
  terminal outcome changes.
- **S-3 — Reset recovery:** a fresh Relays owner recreates every current
  unfinished obligation from current levels alone.
- **S-4 — Local wire state:** Connection ids, request ids, frame handoff,
  backoff, and transport errors are owned only by Relays.
- **S-5 — Physical identity:** reconnection creates a new Connection and old
  Connection-qualified results cannot settle current work.
- **S-6 — Correct resend:** an unfinished send may resend the same immutable
  event id after reset; an accepted or refused exact send is not recreated.
- **S-7 — EOSE meaning:** `EOSE` marks the stored replay boundary but does not
  end the live read or erase its demand.
- **S-8 — Contributor safety:** shared work closes only after its last semantic
  contributor leaves.
- **S-9 — No caller recovery logic:** Publications and Subscriptions contain no
  reconnect, retry, authentication, or wire-attempt transitions.
- **S-10 — Demand-bounded work:** after the final demand disappears, no new
  connection or retry attempt begins.

## Failure criteria

- **F-1:** Publications or Subscriptions stores a Connection id, request id,
  reconnect count, backoff state, or socket error as its own mutable truth.
- **F-2:** recreating Relays requires replaying notifications or restoring a
  foreign snapshot from Publications or Subscriptions.
- **F-3:** an app or semantic owner must call `retry`, `resume`, `reconnect`,
  `read`, or `send` after transport recovery.
- **F-4:** an old Connection's `OK`, `EOSE`, or other result advances current
  replacement work.
- **F-5:** accepted or refused exact send work is emitted again after reset.
- **F-6:** unfinished work disappears because Relays was reset.
- **F-7:** `EOSE` closes a live Subscription or establishes global permanent
  absence.
- **F-8:** removing one contributor closes wire work another contributor still
  needs.
- **F-9:** a timer outside Relays polls for connectivity or another owner's
  progress.
- **F-10:** Relays continues connecting or retrying with no current semantic
  demand.

## Evaluation metrics

| Metric | Measurement | Target |
|---|---|---:|
| Direct wire-work ingress APIs outside demand observation | Public API inventory | 0 |
| Semantic-demand revisions caused only by wire-state changes | Cross-owner revision trace | 0 |
| Connection/request fields stored by semantic owners | State/schema inspection | 0 |
| Caller retry/reconnect operations | Trace and source inspection | 0 |
| Current unfinished obligations resumed after Relays reset | Obligation set comparison | 100% |
| Terminal send obligations recreated after Relays reset | Captured frame log | 0 |
| Event-id changes across resend | Captured `EVENT` frames | 0 |
| Old-Connection results applied | Seeded message-order tests | 0 |
| Live reads ended by `EOSE` | State assertions | 0 |
| Premature `CLOSE` frames while contributors remain | Captured frame log | 0 |
| `CLOSE` frames after final contributor removal | Captured frame log | Exactly 1 per live shared request |
| Connection attempts after all demand disappears | Transport attempt log | 0 |
| Polling timers outside Relays | Static inspection and runtime timer log | 0 |

Record every emitted frame with its Connection, request or event identity and
the semantic contributors that retained it. The comparison before and after
reset must be over obligations, not frame counts: unfinished work may correctly
produce another frame on a replacement Connection.

## Required evidence

- deterministic fake transport with held and reordered completions;
- complete semantic-demand snapshots before failure, during failure, and after
  recovery;
- captured wire trace containing Connection and request identities;
- a full Relays reset test using no preserved Relays-owned state;
- stale-old-Connection result tests;
- terminal-versus-unfinished recreation tests;
- shared-contributor teardown tests;
- static dependency/state inspection showing no wire vocabulary in semantic
  owner state;
- a short results table containing every metric above.

## Decision rule

Proceed to a production transport adapter only if every unfinished obligation
survives reset, no terminal obligation is recreated, and semantic owners require
no wire-aware recovery code.

If a fresh Relays owner cannot resume from current demand, expand or correct the
semantic demand contract. Do not repair the failure by storing Relays internals
inside Publications or Subscriptions.
