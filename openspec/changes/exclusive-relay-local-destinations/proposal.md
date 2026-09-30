## Why

An exclusive-relay read currently admits every matching local event, including a publication intended only for another relay. The user corrected this: "local events should only qualify if they want to publish in that relay when exclusive_relays is set".

## What Changes

- **BREAKING**: Under `exclusive_relays`, a local contribution qualifies only when a retained publication of that event intends delivery to at least one listed relay. Actual relay provenance remains an independent way to qualify.
- Apply the same rule to query, count, watch and subscribe, including publication destinations acquired after a read opens.
- Keep optimistic visibility before signing and acceptance, without presenting intended delivery as actual relay provenance.
- Record the correction in the requirement ledger and affected product specs. No new scope field, observed-only query, group helper change, or publication lifecycle is introduced.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `scoped-fava-defaults`: Destination-constrained local membership in exclusive-relay reads.

## Impact

`fava` scope delegation and `fava-subscriptions` event-level admission need the change. `fava-publications` already owns and exposes retained destination sets and their change signal. The event store and provenance contract stay unchanged. Existing write-side intersection of `on_relays` and `exclusive_relays` is preserved; older OpenSpec wording that denies that intersection is reconciled, not a new write behavior.
