## Why

Scope normalization derives ordinary field values, but the contract does not
say what happens to those values across later patches. Without an explicit
rule, clearing `exclusive_relays` could grow into provenance tracking or
history-dependent undo instead of remaining a simple partial update.

## What Changes

- Normalize each supplied `Scope` once from the fields in that Scope, then
  apply the normalized result as an ordinary partial patch.
- Store only the resulting resolved values; derived `on_relays` and `routing`
  values have no origin or continuing relationship to `exclusive_relays`.
- When a later Scope clears `exclusive_relays`, change only the fields written
  by that later normalized patch. Do not automatically restore or clear an
  earlier derived `on_relays` or `routing` value.
- Require callers that want different `on_relays` or `routing` values to write
  those desired values explicitly.
- Add a standalone requirement and repeated-apply scenarios without replacing
  the existing partial-Scope or source-configuration requirements.
- Add sequence-focused tests for direct resolved values, shared defaults, and
  scoped snapshots.
- Do not add reset modes, provenance, origin markers, history-dependent undo,
  or public APIs. Do not change validation of `exclusive_relays` together with
  routing; that is owned by a separate change.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `scoped-fava-defaults`: Add an independent value-only normalized-patch
  requirement without rewriting existing requirements.

## Impact

- Focused `fava-scope` and `fava` regression tests; the existing production
  normalization and patch mechanism is verified, not changed.
- `crates/fava-scope/README.md`, `docs/architecture/routing.md`, and
  `crates/fava/README.md` documentation describing explicit reset
  responsibility.
- No new API, dependency, storage schema, persisted-data migration, or change
  to relay/routing validation.
