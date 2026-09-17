## Why

`WriteRelays` is a second relay-selection vocabulary that exists only for
publication. Every other operation selects relays through `Scope`
(`sources.relays`, `sources.on_relays`, `sources.routing`), which
`FavaHandle::subscribe` projects into `SubscribeOptions` for the Subscriptions
owner. Publication is the one operation that instead asks the app to name
relays a second way, on its input.

The duplication is already producing wrong behavior:

- `FavaHandle::publish` (`crates/fava/src/lib.rs:329-357`) rebuilds the
  `PublicationInput` from the resolved scope and **discards** the
  `WriteRelays` the caller put on the input. Any destination a protocol crate
  attached is silently dropped.
- `fava_simple_groups::apply` (`crates/fava-simple-groups/src/lib.rs:763`)
  attaches the group host relay that way, and coerces a routed input into
  `WriteRelays::To`, silently disabling routing. `examples/e2e/simple-groups`
  already works around both by hand-building a `Scope` with the host relays in
  `on_relays`, so the helper's relay job is dead weight at the one shipped
  call site.
- `FavaHandle::publish` intersects `on_relays` with `exclusive_relays`
  (`crates/fava/src/lib.rs:346-349`), implementing the main-spec sentence that
  says exclusivity intersects publication destinations. For routed work that
  sentence is unreachable, because scope admission rejects `exclusive_relays`
  with routing enabled. For fixed destinations it is live, specified, and
  wrong: it breaks the decision that caller-specified relay sets stay fixed.
- `WriteRelays::RoutedWith { exclusive_relays: Some(_) }` is unreachable
  through the Fava facade for the same admission reason, yet `WriteRelays`,
  `WriteRelays::routed_with`, and `Publications::publish` are all public
  (`crates/fava-publications/src/lib.rs:593,612,1254`; re-exported at
  `crates/fava/src/lib.rs:12`). An app on `fava-publications` can still build
  that contradictory value in one line. Deleting the type is what closes it.
- `PublishError::EmptyDestinations` is never constructed anywhere in the
  workspace — only declared, displayed, and matched in `source()` — yet
  `examples/e2e/publication-progress/README.md:8` documents it as observable
  behavior.

This is the `WriteRelays` correction that
`2026-09-17-reject-exclusive-relays-with-routing` explicitly deferred.

## What Changes

- **BREAKING** Delete public `WriteRelays` and `PublicationInput`. The
  publication input becomes the existing `EventInput` (`Builder` or `Signed`)
  with `From<EventBuilder>` and `From<Event>`; it names no relay.
- **BREAKING** Replace `Publications::publish` / `publish_as` with one door,
  `publish(event, PublishOptions)`, where `PublishOptions { relay_work,
  on_relays, routing, account }` mirrors the existing `SubscribeOptions`
  (`crates/fava-subscriptions/src/lib.rs:162-169`) field for field and
  derive for derive.
  `FavaHandle::publish` fills it from its resolved scope exactly as
  `FavaHandle::subscribe` already fills `SubscribeOptions`, and keeps its
  `publish(impl Into<EventInput>)` shape.
- **BREAKING** Reduce retained publication state from a `WriteRelays` value to
  one `routing: bool`. `on_relays` seeds `destinations`, which is already
  retained; routed work keeps acquiring router-selected URLs into the same
  set. Terminality, `all_destinations_accepted`, `routed_description`, and
  `Publication::route` key on `routing`. Terminality's *contract* stays with
  `observable-states`; only the code reading the deleted field moves.
- **BREAKING** Change the persisted publication record: drop the
  `write_relays` wire enum, add `routing`. Existing stores do not decode.
- **BREAKING** Delete `PublishError::EmptyDestinations` (never constructed)
  and rename `ProgressError::ExplicitDestinations` to `NotRouted`.
- **BREAKING** Split `fava_simple_groups::apply` into the event contribution
  `apply(group, EventBuilder) -> EventBuilder` and the destination
  contribution `scope(groups) -> Scope`. `ApplyGroupError` disappears with the
  signed-event case it guarded.
- Remove the `exclusive_relays` intersection from publication destinations and
  remove the main `scoped-fava-defaults` requirement that demanded it,
  re-adding its read rule under a name that says what it constrains.
- No deprecated alias, no re-export shim, no renamed duplicate type, no
  coercion of a routed publication into a fixed one.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `scoped-fava-defaults`: Restrict `exclusive_relays` to admitted event
  sources; define publication destinations as the resolved relay work and
  which of them can still grow; require one relay-free publication input and
  one relay-selecting publish door per owner level; require protocol helpers
  to contribute destinations as a `Scope`. It states no terminality rule —
  that requirement lives in `observable-states`, which `stop-publishing` is
  changing.

## Impact

- `fava-publications`: `PublicationInput`, `WriteRelays`, `PublicationState`,
  admission, route acquisition, the terminality predicates that read the
  deleted field, wire codec, two error variants, its in-crate `#[cfg(test)]`
  module and integration tests, and its README.
- `fava`: `FavaHandle::publish`, `Fava::publish`, re-exports, and the
  `owner_failed` test helper at `crates/fava/src/lib.rs:1042`.
- `fava-publications-redb` (its in-crate test module), `fava-subscriptions`
  tests, `fava-simple-groups` and its tests and README,
  `examples/e2e/{publication-progress,publish-as-account,simple-groups}` and
  their READMEs, `examples/e2e/README.md`,
  `docs/architecture/{API,publications,persistence,nip29,routing}.md`,
  `crates/fava/README.md`, and `crates/fava-scope/README.md` plus the
  `exclusive_relays` doc comment at `crates/fava-scope/src/lib.rs:56` — both of
  which state in prose that exclusivity selects publication destinations.
- Persisted publication stores written by earlier builds must be recreated.
- Behavior deliberately deleted: the intersection of fixed `on_relays` with
  `exclusive_relays`. No test covers it today — every in-repo
  `exclusive_relays` publication case derives `on_relays` from the same set,
  making the intersection a no-op — so this change adds the coverage that
  proves the new rule.
- Coordination with three active changes — `unified-fava-event-observation`,
  `stop-publishing`, and `scoped-operations` — none of which this change
  depends on to build or validate; see `design.md` "Risks / Trade-offs" and
  the blocking pre-archive tasks.
- Non-goals: routing algorithms, router selection, relay send behavior,
  subscription relay work, `exclusive_relays` read admission, and Scope
  normalization all stay exactly as they are.
