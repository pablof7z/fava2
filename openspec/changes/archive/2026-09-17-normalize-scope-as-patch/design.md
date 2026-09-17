## Context

See `proposal.md` for motivation and
`specs/scoped-fava-defaults/spec.md` for the behavioral contract.

`fava-scope` currently represents an incoming `Scope` as optional field
updates and a `ResolvedScope` as concrete values. Its private normalization
step derives `on_relays` and `routing` from relay fields, after which
`ResolvedScope::apply` replaces each field present in the normalized Scope.
`Fava::apply` performs that operation under the shared-defaults lock, while
`Fava::scoped` applies it to a cloned defaults snapshot.

The production implementation already has the necessary value-only shape. The
missing pieces are an independent added requirement, regression coverage for
repeated patches, and exact documentation. No production implementation change
is needed or permitted by this change.

## Goals / Non-Goals

**Goals:**

- Keep one simple normalize-then-patch model at every resolved Scope boundary.
- Make derived values indistinguishable from explicitly supplied values after
  normalization.
- Prove the same sequential behavior in `fava-scope` and through the Fava
  shared-default and scoped-snapshot facade.
- Keep this change independently archivable by adding one requirement instead
  of replacing requirements modified by the separate validation change.
- Keep the behavior compatible with candidate-first validation if the separate
  exclusive-relays-plus-routing change lands before or after this change.

**Non-Goals:**

- Tracking the Scope, field, or rule that produced a resolved value.
- Adding reset modes, origin markers, undo logs, public methods, or new types.
- Changing the normalization fallback rules themselves.
- Changing any production implementation.
- Deciding whether `exclusive_relays` and routing may coexist.
- Changing relay selection, publication persistence, subscription behavior, or
  any lifecycle owner.

## Decisions

### 1. Specify and verify the existing normalize-then-patch mechanism

The existing private normalization remains a pure transformation of one
supplied Scope. This change verifies rather than modifies it. It examines only
that Scope:

1. `exclusive_relays = Some(urls)` supplies `on_relays = urls` only when the
   Scope omits `on_relays`.
2. A supplied relay field, including an exclusive-relay clear, supplies
   `routing = false` only when the Scope omits `routing`.
3. An explicit `on_relays` or `routing` value wins over its fallback.

The transformed value is an ordinary patch in the same field shape. It carries
no bit saying that `on_relays` or `routing` was derived.

Alternative considered: retain derivation metadata so a later exclusive-relay
clear can reverse earlier fallback writes. That makes the result depend on
history, requires new state, and prevents explicit and derived equal values
from behaving alike.

### 2. Repeated applications follow ordinary replacement semantics

For each patch field, a present update replaces the resolved value and an
absent update leaves it alone. Clearing `exclusive_relays` therefore writes
only the normalized clear patch: it clears exclusivity, repeats the routing
false fallback when routing is omitted, and does not write `on_relays`.

The required repeated-apply cases are:

| Later Scope sequence | Final `exclusive_relays` | Final `on_relays` | Final routing |
|---|---|---|---|
| Prior explicit relay1/true, then exclusive-only relay2 | relay2 | relay2 | false |
| Exclusive relay1, then clear-only, then empty-`on_relays`-only, then routing-true-only | unset | empty | true |
| Exclusive relay1, then clear-only, then routing-true-only | unset | relay1 | true |
| Exclusive relay1, then clear-only, then routing-true-only, then empty-`on_relays`-only | unset | empty | false |

The last row is intentional: an `on_relays`-only Scope normalizes routing to
false. To request empty `on_relays` and routing true atomically, the caller puts
both values in the same Scope. This is explicit data, not a reset instruction
with special history-sensitive meaning.

Alternative considered: treat clearing exclusivity as a compound reset. That
would couple three independently writable fields and make the result depend on
whether their current values happened to originate from exclusivity.

### 3. Test the same resolved-patch boundary for defaults and snapshots

Tests exercise the existing behavior: `Fava::apply` holds the defaults lock
while applying the normalized patch, and `Fava::scoped` clones one resolved
snapshot and applies the normalized patch to that clone. Neither facade
duplicates normalization or stores the incoming Scope.

`Scope::merge` continues to normalize its operands before fieldwise
composition, so derived fields become ordinary fields in the composed patch as
well. No new public normalization or reset API is introduced.

Alternative considered: implement special clearing behavior in `Fava`. That
would make direct `ResolvedScope` use, shared defaults, and scoped handles
disagree.

### 4. Add a separate requirement and keep validation orthogonal

The delta adds `Normalized Scope patches retain only resulting values`. It does
not modify `Scope is partial and FavaHandle captures a snapshot` or `Source
configuration resolves predictably`, which remain available for the separate
`reject-exclusive-relays-with-routing` change to modify and archive.

That separate change may validate a fully merged candidate before committing
it. Validation can wrap this ordinary patch application without changing how
the patch is normalized or recording provenance. This change adds no
invalid-combination rule, error type, or failure-path scenario.

### 5. Update only the three named documentation files

Document the repeated-apply contract in `crates/fava-scope/README.md`,
`docs/architecture/routing.md`, and `crates/fava/README.md`. Do not add a second
documentation task or broaden the documentation surface.

## Risks / Trade-offs

- **A future cleanup adds "helpful" automatic undo.** -> Assert the complete
  three-field state after an exclusive set followed by a clear.
- **Facade behavior diverges from direct `ResolvedScope` behavior.** -> Run the
  same set, clear, and explicit-reset sequences in focused `fava-scope` and
  `fava` tests.
- **The neighboring validation change gets pulled into this work.**
  -> Keep all scenarios valid after the final patch and make no assertions
  about rejection or errors.
- **"Normalize once" is mistaken for durable normalized state.** -> Keep the
  normalized value local to patch application and store only `ResolvedScope`
  field values.

## Migration Plan

1. Add direct resolved-value sequence tests around the existing normalization
   and patch boundary without changing production implementation.
2. Add Fava facade tests for shared defaults, snapshots, and explicit reset.
3. Update `crates/fava-scope/README.md`, `docs/architecture/routing.md`, and
   `crates/fava/README.md`, then run focused verification.

There is no production or persisted-data migration. Rollback removes only the
tests and documentation; no stored format or API changes.
