# OWN-05: relay operations own independent connection lifecycles

Status: closed across `380716b` and `04df027`, including original-backoff joining,
shared operation lifetimes, bounded pressure and actual release. See
[final evidence](../resource-demand-plan.md#final-integrated-acceptance).
Candidate checkpoints below are historical; their remaining work is now verified.
The baseline below confirms the former independent connection paths, not an
accidental failure of the documented isolated-operation behavior.

Contract: [ownership follows the resource](../resource-demand.md#ownership-follows-the-resource)
and [sharing and lifetime constraints](../resource-demand.md#sharing-and-lifetime-constraints).

## Reviewed baseline flow and evidence

This section describes `bdc0d1e`, before the shared-owner candidate.

In `fava-relays`, [Relays::read](../../../crates/fava-relays/src/autonomous.rs#L545)
and [Relays::send](../../../crates/fava-relays/src/autonomous.rs#L585) each allocate
a new `OperationId`, control state, cancellation registration, and task.

[run_read](../../../crates/fava-relays/src/autonomous.rs#L923) calls
`runtime.transport.connect` for its own attempt. So does
[run_send](../../../crates/fava-relays/src/autonomous.rs#L1212).
The [WebSocket transport](../../../crates/fava-transport-websocket/src/lib.rs#L90)
opens a fresh WebSocket for a connection request; it does not hide a shared pool.

```text
current:  REQ X -> task X -> connection X
          REQ Y -> task Y -> connection Y
          send Z -> task Z -> connection Z

intended: REQ X, REQ Y, pending send Z
            -> independent claims on a compatible shared connection
              -> connection owner decides acquisition and release
```

The [Relays documentation](../relays.md) describes the per-operation stage.
Public callers already request a read or send rather than issuing socket
commands. The gap is below that public boundary: operations still contain the
physical connection lifecycle instead of retaining demand on its owner.

## Consequences

Compatible work for one relay opens independent connections and independently
runs connection/authentication machinery. Ending an operation ends its own
session; there is no aggregate of other operation claims to consult.

This does not demonstrate one current operation disconnecting another: they
have separate sessions. It means the intended shared-resource behavior is not
implemented. Hiding reuse inside the transport without changing ownership would
leave operation-local close, reconnect, authentication, and reply attribution
semantics unresolved.

## Responsibility correction

Within `fava-relays`, distinguish operation state from connection state.
Operations retain compatible connection requirements; the connection owner
aggregates those claims and alone decides connect, reconnect, and release.
REQs and sends observe readiness and advance their own protocol work.

The first generic relay demand starts connection establishment immediately,
including while a REQ group is waiting for its deadline. Connection management
does not inspect filters or grouping timers. A registry/pool chooses compatible
relay instances; each relay's connectivity component alone owns socket state.
Execution flows pool -> relay -> transport I/O, without an ownership cycle or a
second app-facing pool. The Rust WebSocket adapter depends on the relay-owned
`Transport` contract, not the reverse. Retire both operation-local
connect authorities; isolated compatibility classes use the same owner path.

This need not add a public crate or an app-facing pool API. Compatibility must
account for authentication and operation requirements, not merely relay URL.
Resolve [OWN-09](connection-authentication-state.md) as part of this boundary.
Independent same-event sends also require isolation unless their event-ID-only
OK replies can be correlated by a separately defined shared-delivery contract.
Execution starts with [milestone 1](../resource-demand-plan.md#first-executable-slice).

## Closure criteria

- A controlled transport witnesses one connection satisfying multiple
  compatible REQs and a pending send through the public relay API.
- Finishing the send or releasing one REQ leaves other operations working.
- The first demand begins connect before any grouping deadline; further demand
  joins the same compatible attempt/backoff without restarting either.
- Releasing the final operation claim permits connection release under an
  explicit pool policy, with an observable resource-release witness.
- A retained final result can outlive active connection demand.
- Repeated readiness notifications do not resend a completed event.
- Reconnect results and late frames belong to the correct connection attempt
  and cannot revive withdrawn operations.
- Incompatible claims remain isolated. Transport stays responsible for I/O,
  not publication policy, query lifetime, or hidden demand aggregation.
- Controlled slow acceptance and bounded queue pressure preserve control progress
  or expose honest interruption; no unbounded buffering or false processed EOSE.

## Candidate checkpoint

`connection.rs` now owns physical connect/retry/receive/AUTH/write/close. Read/send
tasks retain claims and their own protocol outcomes. Explicit no-auth construction
pools; custom policy remains isolated through the same owner path. Final-view
release removes demand synchronously. Per-operation/connection EVENT budgets,
bounded handoffs and send-identity history have controlled overflow witnesses.

Independent review found and reproduced a held-write AUTH resumption defect after
the first 31-test pass. The fix now has controlled read/send regressions:
35/35 relay tests, strict Clippy, doctests and an uncached Bazel relay target pass
for the committed slice. Exact run identifiers are in the
[plan](../resource-demand-plan.md#shared-connections-verified-first-slice).
This is not composed shutdown or whole-foundation acceptance.

Remaining M2 boundary correction: the committed connection infers read CLOSE
from its dispatch key. The physical REQ owner must declare that cleanup; generic
connectivity enforces ordering without choosing subscription lifetime policy.
Keep that removal explicit while adding grouping; do not preserve it as a second
REQ authority. Composed shutdown remains OWN-08.
