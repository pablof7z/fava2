## Context

See `proposal.md` for motivation and `specs/scoped-fava-defaults/spec.md` for
the contract.

Current code, read at the start of this change:

- `Publications::publish` (`crates/fava-publications/src/lib.rs:1196`) creates
  a `PublicationId`, takes the transition lock, checks the owner condition
  (`Closed`/`Failed`), resolves the author (`NoCurrentAccount`/`NoSigner`),
  then at `:1253-1257` maps `relay_work: false` to `(BTreeSet::new(), false)`
  and otherwise takes `(options.on_relays, options.routing)` unchecked, and
  commits. Nothing refuses a path-less publish.
- `FavaHandle::publish` (`crates/fava/src/lib.rs:336-346`) only projects the
  resolved scope into `PublishOptions`; `Fava::publish` (`:238`) delegates to
  the default handle. Neither selects relays.
- `PublishError` (`:2048`) has `Closed`, `NoCurrentAccount`, `NoSigner`,
  `Aborted`, `Indeterminate`, `Failed`; every variant carries the attempted
  `id`, including the ones returned before anything is admitted.
- `PublicationState` fields are private; a state exists only through
  `publish` or `decode_store_state` (`:2233`), which already rejects invalid
  persisted authors and relay URLs with `StoreFailure`.
- `fava_simple_groups::scope` (`crates/fava-simple-groups/src/lib.rs:766-779`)
  returns a `Scope` with `on_relays` = the groups' hosts, routing resolved
  false by Scope normalization.

Archived `remove-write-relays` made the path-less shapes valid on purpose: its
spec admitted relay-disabled publications ("Disabled relay work publishes
nowhere") and empty sets ("An empty destination set SHALL be admitted rather
than refused"), its design decision 4 called an empty group scope "publishes
nowhere", and its decision 5 deleted `PublishError::EmptyDestinations` because
`relay_work: false` "legitimately admits a publication with no destination".
This change reverses exactly those points; see "Reversal inventory".

## Goals / Non-Goals

**Goals:**

- One gate, in the one relay-selecting door, deciding admissibility from the
  already resolved relay work.
- A refused publish is observably a no-op: after allocating the attempted id,
  it has no owner, store, signer, Event, Route, relay, or observer effect.
- Every retained `PublicationState` satisfies `routing || !destinations.is_empty()`.
- The canonical "Source configuration resolves predictably" states the
  relay-disabled split exactly: a read creates no REQ demand, a publish is
  refused.

**Non-Goals:**

- Changing Scope resolution, `ScopeError`, or making `Fava::scoped` refuse a
  path-less scope. A path-less scope is still a valid read scope
  (`relays: false` is how watches and cached reads are expressed).
- Changing terminality, `all_destinations_accepted`, routing, or send.
  `all_destinations_accepted` keeps its `!destinations.is_empty()` guard and
  its "non-empty" doc comment as a defensive predicate; this change neither
  deletes nor relies on them, so it adds no coordination with
  `stop-publishing` over that predicate.
- A local-only publication mode, or any opt-out.

## Decisions

### 1. One new variant: `PublishError::NoDeliveryPath { id: PublicationId }`

`Display`: `publication {id} has no delivery path: relay work is disabled, or
no relay is set and routing is off`. `source()` returns `None`.

Name alternatives rejected:

- `EmptyDestinations` (the variant `remove-write-relays` deleted). Wrong on
  both axes: routed-empty has empty destinations and is valid, and
  `relay_work: false` with non-empty `on_relays` is refused with a non-empty
  set. Reusing the old name would also resurrect a variant whose archive
  record says it was never constructed.
- `NoDestination`, `NoRelays`. Same flaw as above.
- `RelayWorkDisabled` plus `NoRelaysUnrouted`, two variants. The caller
  already holds the options that caused the refusal, and both cases have one
  fix: give the publish a relay or routing. Two variants would be two names
  for one error.

It carries `id: PublicationId` like every other variant. `NoCurrentAccount`
and `NoSigner` already carry the id of a publication that was never created; a
field-less variant would be the one outlier every `match` has to special-case.
`PublicationId::new()` allocates the id before the check; it names nothing
retained. That allocation is the one step a refused publish takes.

### 2. The gate is the first admissibility check, right after id allocation

```rust
let id = PublicationId::new();
if !options.relay_work || (options.on_relays.is_empty() && !options.routing) {
    return Err(PublishError::NoDeliveryPath { id });
}
let _transition = ...;
```

It sits after `PublicationId::new()` and before the transition lock, the
owner-condition check, `event.into()`, the `created_at` stamp, account and
signer resolution, the state clone, and the commit. That placement is what
makes every "no effect" clause of the spec true by construction: only the id
allocation has run, and nothing after it. It also makes the error
deterministic for the caller's input, independent of owner state, which is why
it precedes `Closed`/`Failed`/`NoCurrentAccount`/`NoSigner`. Ordinary
`Fava::publish` reaches the same gate through the default handle, so a scope
applied with `Fava::apply` is refused exactly like a scoped handle.

With the gate in place the `relay_work` branch at `:1253-1257` becomes dead
and is deleted: admission is `(options.on_relays, options.routing)` directly.

Alternative rejected: checking in `FavaHandle::publish`. The Publications
owner is the one relay-selecting door (canonical "One publication input
carries only the event"); a facade-only check leaves `Publications::publish`,
which is public, free to admit the path-less shape. A check in both places is
two doors for one rule.

Alternative rejected: deleting `PublishOptions::relay_work` and having
`FavaHandle::publish` project `relays: false` as empty `on_relays` with
routing off, so the owner's one condition refuses it. That makes the facade
rewrite resolved `sources` instead of projecting them, which the canonical
"One publication input carries only the event" forbids, and it breaks the
field-for-field mirror with `SubscribeOptions` that `remove-write-relays`
decision 3 settled. An app calling `Publications::publish` directly with
`relay_work: false` also deserves the same refusal, which only works if the
owner is told.

### 3. Decode rejects a path-less persisted record

`decode_store_state` returns
`StoreFailure::new("persisted publication has no delivery path")` for a
record with `routing == false` and empty `destinations`. With `publish` gated
and `destinations` only ever growing, this makes the invariant hold for every
`PublicationState` in memory. Readers that already guard against the shape,
such as `all_destinations_accepted`, keep their guards. It follows
the decoder's existing posture — invalid author or relay URL is a
`StoreFailure`, and `deny_unknown_fields` already refuses stale layouts.

Stores written after `remove-write-relays` that contain a relay-disabled or
empty-unrouted publication stop loading and must be recreated. This is a
pre-release format with no migration, the same stance `remove-write-relays`
took. Alternative rejected: loading such records silently. It keeps a retained
publication that contradicts the spec and forces terminality, route, and send
code to keep treating the case as reachable.

### 4. Relay-disabled resolution: reads create no demand, publishes are refused

Canonical "Source configuration resolves predictably" says a relay-disabled
operation creates "neither REQ demand nor publication delivery", and its
scenario "Relay work is disabled" says the same for any valid operation. Read
beside this change, that describes an admitted publish that delivers nowhere.
The delta MODIFIES that requirement with its full text and every existing
scenario: the prose names read operations for "no REQ demand" and routes a
relay-disabled publish to `PublishError::NoDeliveryPath`; the existing
scenario keeps its name and becomes the read half; a new scenario "Disabled
relay work refuses a publish" is the publish half. Scope resolution is
unchanged: `relays: false` stays valid for every operation, and the refusal
belongs to `publish`.

Alternative rejected: leaving the requirement untouched because "no
publication delivery" stays literally true of a refusal. It would keep a
canonical sentence that an implementer can read as admission, in the
requirement that defines relay-disabled behavior.

### 5. `fava_simple_groups::scope([])` stays an empty scope

Its signature and output are unchanged. The spec's helper rule says the
helper must not invent a delivery path; the refusal comes from `publish`, so
the app learns about the missing group at the one place that can know it is a
publish. The doc comment on `scope` states that publishing under an empty
group set is refused with `PublishError::NoDeliveryPath`.

### 6. Test fixtures that used an empty unrouted set move to a real path

Most `fixed([])` and `local_only()` uses are not about emptiness; they wanted
"admit, deliver nowhere" for lock, signing, acceptance, or store-failure
tests. Rule for the migration:

- If the test asserts nothing about destinations, answers, or terminality,
  use routed-empty (`PublishOptions::default()` with the account it needs).
  Where the fixture installs no `Routing`, `install_route` returns without
  routing (`:1553-1561`), so no destination is ever acquired and no send
  happens, exactly the old behavior. Where it does install `Routing`, check
  that an acquired destination does not change what the test asserts, or use
  a fixed relay instead.
- If the test asserts destinations, answers, or terminality, give it a named
  fixed relay and assert on that relay.
- If the test's claim *was* that path-less publication is admitted, delete
  the claim and replace it with the matching refusal assertion. Never weaken
  an unrelated assertion to make a fixture fit.

## Reversal inventory

Exact compatibility reversals of archived `remove-write-relays`
(`openspec/changes/archive/2026-09-18-remove-write-relays/`):

| Archived artifact | Reversed point | Replaced by |
| --- | --- | --- |
| spec, "Publication destinations are the resolved relay work" | `relays` false creates a publication with no destination | refusal (ADDED requirement) |
| same | "An empty destination set SHALL be admitted rather than refused, and SHALL NOT produce a publication error" | admitted only when routed |
| canonical "Source configuration resolves predictably" (current, not archived) | relay-disabled operation creates "neither REQ demand nor publication delivery"; scenario "Relay work is disabled" | reads create no REQ demand; publish refused; new scenario "Disabled relay work refuses a publish" |
| same, scenario "Disabled relay work publishes nowhere" | body: admitted with no destination | same name, body: refused, no publication (the validator does not let a MODIFIED block drop a scenario, and "publishes nowhere" stays literally true) |
| spec, "Protocol helpers…", scenario "No groups require no relay" | "publishing under that scope creates no destination" | "…is refused…no publication is created" |
| design decision 4 | empty group scope "publishes nowhere … matches `relay_work: false`" | both refused |
| design decision 5 | `relay_work: false` "legitimately admits a publication with no destination" | new `NoDeliveryPath`, not `EmptyDestinations` |
| tasks 1.4 | "`relay_work: false` seeds no destination and retains `routing: false`" | branch deleted |
| tasks 3.3 | "`relays = false` admits a publication with no destination" test | refusal test |

Code and docs carrying those points are enumerated in `tasks.md` sections 2-5.
Historical run logs (`examples/e2e/publication-progress/RUN-E2E-*.log`) are
evidence and are not rewritten.

## Risks / Trade-offs

- [An app that relied on publish-and-retain-locally breaks] → That is the
  intended break; the error names the cause, and the fix is a relay or
  routing. No in-repo production caller does it: `fava-follows` publishes
  through defaults (routing on), and every example publish supplies a relay,
  except the `publication-progress` scenario that exists to show the old
  behavior and is rewritten.
- [Owner-level tests silently change meaning when moved to routed-empty] →
  Decision 6 restricts routed-empty to tests that assert nothing about
  destinations or terminality; `empty_explicit_set_is_terminal_only_after_materialization_and_never_all_accepted`
  (`:3748`) is deleted rather than migrated. Its terminality claim is not
  replaced: terminality and `all_destinations_accepted` are non-goals.
- [Collision with `stop-publishing` (active), which edits
  `Publications::publish` neighbours, the wire record, and terminality] →
  No shared requirement; the gate precedes all code it touches. Whichever
  lands second rebases the codec: the decode check reads only `routing` and
  `destinations` (task 6.3). This change does not touch
  `all_destinations_accepted`, so it creates no terminality coordination.
- [Collision with `unified-fava-event-observation` (active), which MODIFIES
  two other `scoped-fava-defaults` requirements] → Disjoint requirement
  headers; its tests that open pending publications must publish with a
  delivery path. Checked before archive (task 6.3).
- [Collision with `filtered-publication-events` (active), which deletes
  `Publications::unsigned` and `pub type Unsigned`, adds a filtered pending
  read and a pending-publication change wake, and migrates
  `crates/fava-subscriptions/tests/stream.rs`] → The refusal test's "no
  pending publication Event" assertion reads whichever door exists when this
  change is implemented: if `filtered-publication-events` landed first, a
  match-all filtered pending read is unchanged and its change wake did not
  fire; if this change lands first, it asserts `unsigned()` and the
  `filtered-publication-events` owner must migrate that assertion to the
  filtered read and wake when its task 2.3 deletes `unsigned()`. Its tests
  that open pending publications must publish with a delivery path. Task 6.3.
- [Collision with `event-match-payload` (active), whose tests create pending
  publications] → Same delivery-path rule; checked before archive (task 6.3).
- [Collision on the canonical `scoped-fava-defaults` requirements this change
  MODIFIES] → When planning, no other active change MODIFIES "Source
  configuration resolves predictably", "Publication destinations are the
  resolved relay work", or "Protocol helpers contribute destinations as
  Scope"; task 6.4 re-checks before merging.

## Migration Plan

1. `fava-publications`: add the variant, the gate, the decode check; delete
   the relay-disabled admission branch. `all_destinations_accepted` is not
   edited.
2. Migrate tests and fixtures crate by crate (decision 6), then the example,
   then docs and READMEs.
3. Workspace build, tests, strict validation.

Rollback is a source revert; stores written in between contain no path-less
record and load under either build.
