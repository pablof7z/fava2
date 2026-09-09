# OWN-05: relay operations own independent connection lifecycles

Status: open structural gap against the intended resource model. Source review
confirms independent connection paths; this is not a claim that the currently
documented isolated-operation behavior is accidentally broken.

Contract: [ownership follows the resource](../resource-demand.md#ownership-follows-the-resource)
and [sharing and lifetime constraints](../resource-demand.md#sharing-and-lifetime-constraints).

## Current flow and evidence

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

This need not add a public crate or an app-facing pool API. Compatibility must
account for authentication and operation requirements, not merely relay URL.
Resolve [OWN-09](connection-authentication-state.md) as part of this boundary.

## Closure criteria

- A controlled transport witnesses one connection satisfying multiple
  compatible REQs and a pending send through the public relay API.
- Finishing the send or releasing one REQ leaves other operations working.
- Releasing the final operation claim permits connection release under an
  explicit pool policy, with an observable resource-release witness.
- A retained final result can outlive active connection demand.
- Repeated readiness notifications do not resend a completed event.
- Reconnect results and late frames belong to the correct connection attempt
  and cannot revive withdrawn operations.
- Incompatible claims remain isolated. Transport stays responsible for I/O,
  not publication policy, query lifetime, or hidden demand aggregation.
