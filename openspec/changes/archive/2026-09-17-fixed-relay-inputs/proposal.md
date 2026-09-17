## Why

Fava still exposes a lower-owner subscription path whose explicit relay URLs can change after work starts, so callers can silently retarget active REQs. Relay demand must instead be fixed at operation admission, including when `fava-simple-groups` derives that demand from groups.

## What Changes

- **BREAKING** Remove every Fava API that accepts a live relay set, including `Subscriptions::subscribe_with_live_relays`; do not retain aliases or compatibility shims.
- Capture caller-specified relay URLs as plain fixed values when an operation starts, while allowing router-owned route updates to continue changing router-selected URLs.
- **BREAKING** Make relay-dependent `fava-simple-groups` operations accept fixed group sets and derive their fixed host relay set once at operation start. Later group or host changes affect only newly started work.
- Keep generic live filter fields, live subscription results, NIP-11 observation, and router-owned route changes reactive.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `event-subscriptions`: Separate reactive filter inputs and results from fixed caller-specified relay demand, and require protocol projections that determine relay demand to start from fixed inputs.
- `derived-values`: Keep generic fixed/live value composition while removing the relay-specific scenario that implies an API expects a live relay set.

## Impact

- Public API break in `fava-subscriptions` and `fava-simple-groups` for callers of live relay/group inputs.
- Subscription request identity, sharing, input tracking, and reconciliation no longer need a separate live-relay path.
- `fava-simple-groups` host selection, NIP-11-derived author checks, tests, and documentation must use a fixed `BTreeSet<SimpleGroup>` per operation.
- The generic derived-value implementation and follow-list composition remain unchanged.
