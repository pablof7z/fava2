## Why

Reading a relay's connection state or NIP-11 document must not create WebSocket
demand. The earlier plan achieved that by moving individual-relay facts to
`RelayPool`; `separate-relay-event-ownership` supersedes that ownership choice.

## What Changes

- A stable per-URL `Relay` owns its connection and NIP-11 observations.
- Merely holding or observing a relay is non-demanding.
- `Relay::connect()` and live connection-using operations create explicit demand.
- `RelayPool` retains and reuses relays but exposes no pool-level observation door.
- Existing callers that only observe a relay stop creating connection demand.

The independent observable goal of this change is preserved; implementation and
verification are owned by `separate-relay-event-ownership` so the two changes do
not create competing APIs.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `relay-access`: stable relays expose demand-free connection and NIP-11 state.

## Impact

No separate production edit is applied from this change. Its compatible delta is
kept for later archive ordering; the superseding change owns `fava-relay`,
`fava-relay-pools`, callers, docs, and verification.
