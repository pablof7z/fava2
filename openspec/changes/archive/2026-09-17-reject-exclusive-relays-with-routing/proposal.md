## Why

An exclusive relay set is a closed boundary, while routing is an open-ended
source of additional relay destinations. Allowing both in one resolved Scope
creates a contradictory context and currently lets that context become either a
handle snapshot or the shared Fava defaults.

## What Changes

- Reject any prospective resolved Scope that has `exclusive_relays` set while
  routing is enabled.
- **BREAKING** Make `Fava::scoped` return an error instead of a handle for that
  invalid resolved combination, before any operation can use it.
- **BREAKING** Make `Fava::apply` return an error for that invalid prospective
  combination and leave the shared defaults exactly unchanged.
- Keep explicit `on_relays` compatible with routing; only
  `exclusive_relays` plus enabled routing is prohibited.
- Convert existing Scope-composition and constrained-publication test cases
  that currently construct the prohibited resolved state into boundary
  rejection coverage.
- Preserve `WriteRelays`, publication execution, and every unrelated Scope
  resolution rule and operation behavior.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `scoped-fava-defaults`: Define the invalid resolved combination, immediate
  failure timing for scoped handle creation, and atomic no-mutation behavior
  for shared defaults.

## Impact

- Public `Fava::scoped` and `Fava::apply` return types and their callers.
- Resolved-scope validation in `fava-scope` and prospective default resolution
  in `fava`.
- Focused Scope/default tests and documentation, including `SPEC.md` and
  `examples/e2e/reactive-feed/README.md`.
- No production changes to `WriteRelays`, routing algorithms, relay destination
  calculation, or unrelated Scope behavior. The existing main-spec sentence
  that says exclusivity intersects routed publication destinations is stale;
  correcting that separate `WriteRelays` contract is explicitly deferred to
  its own tracked change.
