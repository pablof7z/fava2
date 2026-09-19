## Why

A `Req` reports the relay's answer only as edges — one `ReqItem::Eose`, then
possibly one `ReqItem::Closed` — so nothing can ask a REQ what is true now.
Anything that needs the REQ's current execution state has to watch the stream
from its first moment and reconstruct that state from edges it may have missed,
already consumed, or that arrived on a connection that has since dropped.
`fava-subscriptions` already does exactly that: it spawns a forwarding task per
REQ, queues the items, and pairs each `Eose` with the relay's `connected`
revision to decide whether that edge still describes the current connection.
The relay knows the truth directly — whether the REQ is written on the open
connection, whether `EOSE` arrived on this attempt, whether the relay closed it.
That fact should be readable from the `Req`, not rebuilt by every reader.

## What Changes

- **BREAKING** A `Req` exposes its current execution state as one live value:
  `WaitingRelay`, `Asked`, `Eosed`, or `Closed` with the relay's message. The
  value can be read at any moment and wakes its readers on every change, so a
  reader that arrives late, or that stopped watching, reads the truth instead
  of inferring it.
- **BREAKING** Remove `ReqItem` and the `Stream`/`next()` edge door on `Req`.
  The state is the one door for what the relay answered; keeping both would
  leave two ways to learn the same fact, one of them lossy.
- The state is relay-owned: it is derived from the relay subscriptions the REQ
  holds and the connection attempt they were written on, using the facts the
  relay already keeps (`pipeline`, `eosed`, connection readiness and attempt).
- `WaitingRelay` means the REQ is not written on the relay's current
  connection — the relay is not connected, the 5 ms pending deadline has not
  passed, or the connection dropped and the REQ has not been written again.
- `Closed` is terminal. An `auth-required:` `CLOSED` that fava successfully
  answers with NIP-42 does not reach the state; the REQ stays `Asked`. A REQ
  actually refused because its required-account authentication is declined,
  mismatched or unsignable reads terminal `Closed(message)`.
- Each REQ belongs to one stable `(relay URL, required account)` connection
  identity. This change reads that relay's state and never combines identities
  for different accounts.
- Holding a `Req` remains the demand for its relay connection and the hold on
  its relay subscriptions. Reading the state changes neither. The state value
  closes when the `Req` is dropped or the relay shuts down.
- Call sites migrate mechanically from consuming edges to observing the state:
  `fava-subscriptions`' forwarding task, the `fava` facade re-export, tests,
  examples, and docs.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `relay-access`: a REQ reports its current execution state as a readable live
  value instead of yielding `EOSE` and `CLOSED` as stream items.

## Impact

- Public API breaks in `fava-relay` (`ReqItem` removed, `Req` is no longer a
  `Stream`, `Req::state()` added, `ReqState` added) and in the `fava` facade
  re-export.
- `fava-subscriptions` keeps its own per-relay status model and its reply
  queues; only how its per-REQ task learns of a transition changes. Its deeper
  simplification — dropping the `eose_revision`/`connected.revision()` pairing
  now that the relay owns that truth — is a finding handed to the subscriptions
  owner, not work in this change.
- `fava-relay` tests, `crates/fava` tests, `examples/`, `crates/fava-relay/README.md`,
  `crates/fava/README.md`, `docs/architecture/API.md`, `docs/architecture/relays.md`,
  and `docs/architecture/subscriptions.md` need migration.
- No routing, subscription, `Events`, `Scope`, or account-scoped connection
  behavior changes. No new dependency, no polling loop, no second REQ door.
