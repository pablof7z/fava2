## Context

See `proposal.md` for motivation and
`specs/scoped-fava-defaults/spec.md` for the behavioral contract.

`fava-scope` currently normalizes a partial Scope before merging it. An
exclusive relay field supplies `on_relays` when that field is omitted, and
either relay field implies routing false unless the same partial Scope
explicitly supplies a routing value. `ResolvedScope::apply` then writes each
field directly into an existing resolved value and cannot fail. This lets an
explicit routing value win and leaves a resolved value containing both an
exclusive relay set and routing enabled.

`Fava` stores one `ResolvedScope` behind `Arc<Mutex<_>>`. `Fava::apply`
currently mutates that shared value in place, while `Fava::scoped` clones it,
applies the partial Scope, and immediately constructs a handle. The validation
must therefore live below both facade methods, while `Fava::apply` must still
hold its existing lock across the complete prospective update.

Three current tests encode the now-invalid state as success:
`fava-scope::merge_normalizes_each_scope_before_composition`,
`fava-live::live_scope_composition_replaces_only_inner_set_axes`, and the
constrained case inside
`fava::scoped_publication_resolves_explicit_routed_exclusive_and_disabled_destinations`.
Those exact cases must become rejection coverage; their old successful
resolution or intersected-destination expectations are not compatibility
requirements.

## Goals / Non-Goals

**Goals:**

- Make every public resolved-scope construction or update validate the same
  invariant.
- Give callers one typed, inspectable error for the prohibited combination.
- Preserve all-or-nothing mutation for both `ResolvedScope` and Fava's shared
  defaults.
- Keep valid normalization, inheritance, clearing, and concurrent default
  update behavior unchanged.

**Non-Goals:**

- Changing production `WriteRelays`, publication destination persistence,
  publication execution, routing calculation, or exclusive-source filtering.
  Converting the named constrained-publication test case to assert rejection
  before publication execution is explicitly in scope.
- Prohibiting `on_relays` together with routing.
- Adding fallback behavior that silently disables routing or clears
  exclusivity.
- Adding compatibility aliases or a new policy hierarchy.

## Decisions

### 1. `fava-scope` owns one typed validation error

Add public `ScopeError` in `fava-scope`, with the single precise variant
`ExclusiveRelaysWithRouting`. Re-export it from `fava` beside `Scope`,
`Sources`, and `ResolvedScope`. The variant's display text will name both
conflicting fields; callers can match the variant instead of parsing a string.

The invalid predicate is exactly:

```text
resolved.exclusive_relays().is_some() && resolved.routing()
```

An empty exclusive set is still `Some` and is invalid with routing enabled.
The values of `relays` and `on_relays` do not affect validation. This keeps the
decision about whether a context is coherent separate from whether a
particular operation would currently create relay work.

Alternatives considered:

- A facade-local string error would duplicate the rule and would allow direct
  `fava-scope` users to create invalid resolved values.
- Silently forcing routing false would hide a contradictory explicit request
  and would not satisfy immediate rejection.

### 2. Resolve into a candidate and commit only after validation

Change `Scope::resolve` to return `Result<ResolvedScope, ScopeError>`. Change
`ResolvedScope::apply` to return `Result<(), ScopeError>` while retaining its
existing receiver shape for callers. Internally it will clone `self`, apply the
already-established normalization and field precedence to the candidate,
validate the fully merged candidate, and assign it back to `self` only on
success.

The fields of `ResolvedScope` remain private and its default is valid, so this
makes every public construction and mutation path preserve the invariant.
`Scope::merge` remains an infallible composition of partial values: a partial
Scope is not rejected until it is resolved against concrete defaults.

This placement is important because exclusivity may be inherited while a later
partial Scope explicitly enables routing. Checking only the fields explicitly
present in that later Scope would miss both defaults that already contain
exclusivity and an `outer.merge(&inner)` composition where the outer Scope
supplies exclusivity and the inner Scope supplies routing true.

The reverse is not an inherited conflict. A partial Scope that supplies
`exclusive_relays` and omits routing normalizes itself to routing false before
it is applied or composed, overriding inherited routing true and producing a
valid result. A single partial Scope that supplies both exclusivity and routing
true is a direct conflict and is rejected after resolution.

Alternative considered: mutate and then validate, restoring a saved value on
error. Candidate-first resolution has a smaller failure surface and makes it
impossible to observe partial mutation even if validation gains more checks
later.

### 3. Both Fava entry points propagate the same error before producing effects

Change the public signatures to:

```rust
pub fn apply(&self, scope: Scope) -> Result<(), ScopeError>
pub fn scoped(&self, scope: Scope) -> Result<FavaHandle<P>, ScopeError>
```

`Fava::apply` will lock the shared defaults once and call the atomic
`ResolvedScope::apply`. The mutex remains held from reading the latest defaults
through validation and conditional replacement, preserving serial concurrent
updates. An error returns through the lock guard without changing any field.

`Fava::scoped` will clone one locked defaults snapshot, release the lock, apply
and validate the local candidate, and call the private handle constructor only
after success. Therefore the error is returned synchronously at `scoped`, not
from a later handle operation, and no handle exists from which routing or any
other work could start.

Ordinary Fava operations may keep their existing result types and infallible
default-handle snapshot because successful `apply` is the only way to change
shared defaults. Valid existing callers must explicitly handle or unwrap the
new facade results; no compatibility shim will discard them.

### 4. Preserve relay semantics outside validation

Do not change Scope normalization: exclusive relays without explicit routing
still imply routing false and still supply `on_relays` when omitted. Explicit
`on_relays` with routing true remains valid and continues to union fixed URLs
with router-selected URLs. Clearing exclusivity and enabling routing in the
same partial Scope remains valid.

Convert `merge_normalizes_each_scope_before_composition` and
`live_scope_composition_replaces_only_inner_set_axes` so their outer-exclusive,
inner-routing composition asserts the validation error rather than a resolved
invalid value. Convert only the constrained case inside
`scoped_publication_resolves_explicit_routed_exclusive_and_disabled_destinations`
so `Fava::scoped` returns the validation error before it can call `publish`;
retain that test's valid explicit-only, routed-plus-explicit, exclusive-only,
and relay-disabled publication execution coverage. Because the rejected
constrained case no longer opens the counting router, update the same test's
final router-call assertion from `>= 2` to the exact remaining count `== 1`:
only the valid routed-plus-explicit `augmented` case opens it.

Do not change production `FavaHandle::publish`, `WriteRelays`, or downstream
destination calculation as part of this change. The main
`scoped-fava-defaults` spec still contains a stale sentence saying
`exclusive_relays` intersects destinations derived from routing. Correcting
that publication/`WriteRelays` contract is explicitly deferred to the separate
tracked `WriteRelays` change, not solved or redesigned here.

## Risks / Trade-offs

- **Valid call sites fail to compile after the facade signatures change.** →
  Update every repository caller deliberately and use compiler plus source
  searches to prove no result is accidentally ignored.
- **A rejected apply changes an unrelated field before discovering the
  conflict.** → Resolve and validate a clone, then commit once; compare the
  complete resolved defaults before and after a rejected mixed-field update.
- **Validation checks only the incoming fields and misses inherited
  exclusivity.** → Put the predicate on the fully merged candidate and convert
  both the fixed and live outer-exclusive/inner-routing composition tests to
  rejection coverage; retain valid coverage for incoming exclusivity with
  omitted routing normalizing to false.
- **The narrow decision expands into relay-selection redesign.** → Keep
  production `WriteRelays`, publication routing, subscription routing, and
  exclusive filtering out of the implementation diff; the sole publication
  test change replaces the prohibited constrained execution case with
  admission rejection.

## Migration Plan

1. Add `ScopeError` and candidate-first fallible resolution in `fava-scope`,
   adapting its tests without changing valid outcomes.
2. Make `Fava::apply` and `Fava::scoped` propagate that error and add facade
   tests for immediate rejection and unchanged defaults.
3. Update all valid repository callers and the complete documentation
   inventory—including `SPEC.md` and
   `examples/e2e/reactive-feed/README.md`—to handle the new results, then run
   focused and workspace-wide verification.

There is no persisted-data migration. Rollback is a source revert of the
error/signature change and its call-site adaptations.
