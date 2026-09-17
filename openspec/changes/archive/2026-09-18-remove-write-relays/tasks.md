## 1. Replace the retained destination model in Publications

- [x] 1.1 In `crates/fava-publications/src/lib.rs`, delete `pub enum
  WriteRelays` and every `use`/re-export of it. Delete `pub struct
  PublicationInput` with its `builder`, `signed`, `event`, and `write_relays`
  methods, and move `From<EventBuilder>`/`From<Event>` onto `EventInput`
  without the `WriteRelays::Routed` default they hardcoded. Leave no type,
  alias, or module re-export named `WriteRelays` or `PublicationInput`.
- [x] 1.2 Add `pub struct PublishOptions { relay_work: bool, on_relays:
  BTreeSet<RelayUrl>, routing: bool, account: Option<PublicKey> }` with a
  `Default` of `true`, `{}`, `true`, `None`. Mirror `SubscribeOptions`
  (`crates/fava-subscriptions/src/lib.rs:161-178`) in field names, field
  ordering, and its exact derive list `#[derive(Clone, Debug, PartialEq, Eq,
  Hash)]` — every `PublishOptions` field type is already `Hash` there, so do
  not reduce the set. Carry no field publication does not use.
- [x] 1.3 Replace `PublicationState::write_relays: WriteRelays` with
  `routing: bool` and its accessor `routing()`. Rewrite the five readers:
  `routed_description()` returns `Some(..)` exactly when `routing`;
  `is_terminal()` and `all_destinations_accepted()` require `!routing` and
  otherwise keep their current conditions; `acquire_route_destinations`
  returns the not-routed error when `!routing` and inserts every supplied
  route URL with no exclusive-relay filter; `Publication::route()` returns
  `Some(..)` only when `routing`. Delete the exclusive filter in admission too.
- [x] 1.4 Replace `Publications::publish` and `Publications::publish_as` with
  one `publish(&self, event: impl Into<EventInput>, options: PublishOptions)`.
  It seeds `destinations` from `options.on_relays` and retains
  `options.routing`, except that `relay_work: false` seeds no destination and
  retains `routing: false` regardless of the other fields. It reads no scope
  value. Do not keep `publish_as` under any name — if `scoped-operations`
  landed first and already removed it, this half of the task is a no-op.
- [x] 1.5 Delete `PublishError::EmptyDestinations` and its `Display` and
  `source()` arms. First prove it is unconstructed: `git grep -n
  'EmptyDestinations' -- crates examples spikes experiments` must show only
  the declaration, the `Display` arm, the `source()` arm, and
  `examples/e2e/publication-progress/README.md`. If it shows a construction,
  stop and revisit the spec's empty-destination-set rule instead.
- [x] 1.6 Rename `ProgressError::ExplicitDestinations` to `NotRouted` and
  leave no alias. `ProgressError` had no `Display` or `Error` implementation;
  do not add either surface just for this rename.
- [x] 1.7 Verify with `tools/cargow build -p fava-publications --all-targets
  --locked --offline`, so the in-crate `#[cfg(test)]` module compiles with the
  library.

## 2. Change the persisted publication record

- [x] 2.1 In the same file's wire section, delete `enum WireRelays`, replace
  `WirePublication.write_relays` with `routing: bool`, and update
  `encode_store_state`/`decode_store_state` accordingly. Keep
  `deny_unknown_fields` so a record written by an earlier build fails to
  decode as a `StoreFailure` rather than loading partially.
- [x] 2.2 Migrate the in-crate `#[cfg(test)]` module of
  `crates/fava-publications/src/lib.rs` (`#[cfg(test)] mod tests` at
  `:2434-2435` through `:4437`, which holds the bulk of the `WriteRelays` call
  sites; the `#[cfg(test)]` at `:837` is a different, smaller module) and the in-crate test module of
  `crates/fava-publications-redb/src/lib.rs` (imports at `:125`, constructions
  at `:232,276,360,409,459,502`) to `publish(event, PublishOptions { .. })`,
  passing the relay work each case means rather than a blanket empty set.
  Update the codec round-trip tests there so a routed and an unrouted
  publication each round-trip with their destinations and `routing` value
  intact, including a routed publication that acquired a destination after
  admission.
- [x] 2.3 Verify with `tools/cargow nextest run -p fava-publications -p
  fava-publications-redb --locked --offline` and `tools/cargow build -p
  fava-publications-redb --all-targets --locked --offline`.

## 3. Project the resolved scope at the Fava boundary

- [x] 3.1 In `crates/fava/src/lib.rs`, rewrite `FavaHandle::publish` to take
  `impl Into<EventInput>` and call `Publications::publish` with
  `PublishOptions { relay_work: self.scope.relays(), on_relays:
  self.scope.on_relays().clone(), routing: self.scope.routing(), account:
  self.scope.account() }` and no other logic, matching the shape of
  `FavaHandle::subscribe` at `:388-399`. Remove the `exclusive_relays`
  intersection entirely; `publish` must not read `scope.exclusive_relays()`.
  Update `Fava::publish`'s signature to match, drop the
  `WriteRelays`/`PublicationInput` re-exports, and export `PublishOptions`.
- [x] 3.2 Update the `owner_failed` test helper at `crates/fava/src/lib.rs:1042`
  and its imports at `:412-413`, which construct `PublicationInput::signed(probe,
  WriteRelays::to([]))`.
- [x] 3.3 Add `fava` tests proving: explicit destinations equal the resolved
  `on_relays`; routing true with explicit relays seeds those relays and later
  acquires a router-selected one; routing true with empty `on_relays` starts
  with no destination; `relays = false` admits a publication with no
  destination, consults no router, and creates no delivery. Add the case the
  repo has never covered — a resolved `exclusive_relays` set and an
  `on_relays` set that differ, proving destinations are the full `on_relays`
  and are not intersected. Update the `exclusive_only` case in
  `scoped_publication_resolves_explicit_routed_exclusive_and_disabled_destinations`
  (`:1205-1300`) only where it names the removed behavior; its sets are equal
  today, so its expectations do not change.
- [x] 3.4 Add a `compile_fail` doctest proving a publication input cannot
  carry a relay set.
- [x] 3.5 Verify with `tools/cargow nextest run -p fava --locked --offline`.

## 4. Split the simple-groups protocol contribution

- [x] 4.1 In `crates/fava-simple-groups/src/lib.rs`, change `apply` to
  `apply(group: &SimpleGroup, event: EventBuilder) -> EventBuilder`, keeping
  the existing `h`-tag dedup and becoming infallible. Delete
  `ApplyGroupError` and its `SignedEvent` case.
- [x] 4.2 Add `scope<'a>(groups: impl IntoIterator<Item = &'a SimpleGroup>)
  -> Scope` returning a `Scope` whose `sources.on_relays` is the union of the
  groups' host relays, relying on Scope normalization to resolve routing to
  false. Do not add a per-group scope constructor: `Scope::merge` replaces
  `on_relays` rather than uniting it.
- [x] 4.3 Update `crates/fava-simple-groups/tests/package.rs` to assert the
  tag through the returned builder and the host destination through the
  published `PublicationState::destinations()`, not through an input value.
  Add a two-group case proving `scope` unites host relays, a case proving a
  second `apply` adds no second `h` tag, and a case proving `scope([])`
  resolves to empty `on_relays` with routing false.
- [x] 4.4 Update `crates/fava-simple-groups/README.md:56,64`, which imports
  `PublicationInput` and calls the fallible `apply(&group, ...)?`.
- [x] 4.5 Verify with `tools/cargow nextest run -p fava-simple-groups
  --locked --offline`.

## 5. Update remaining callers and tests

- [x] 5.1 Update `crates/fava-publications/tests/owner_transitions.rs`,
  `crates/fava-subscriptions/tests/stream.rs`, and
  `crates/fava/tests/shutdown_release.rs` to `publish(event, PublishOptions
  { .. })`, passing the relay work each case actually means rather than a
  blanket empty set. Also migrate the independent
  `spikes/api-performance/tests/pending_matching.rs`, whose manifest has a
  live path dependency on `crates/fava-publications`, preserving routed
  account-selected publication semantics and its pending-matching assertions.
- [x] 5.2 Update `examples/e2e/publication-progress/src/main.rs` and
  `examples/e2e/publish-as-account/main.rs`, whose `write_relays()` assertion
  at `:164` becomes `!routing()` plus the exact `destinations()`.
- [x] 5.3 Update `examples/e2e/simple-groups/main.rs`: delete `group_input`
  (`:371-377`), replace the hand-built one-group `Scope` (`:385-392`) with
  `fava_simple_groups::scope([group])`, and replace the two-group site
  (`:547-562`) — which chains `apply(group_b, first)` and hand-builds the
  union — with `apply` on the builder plus
  `fava_simple_groups::scope([group_a, group_b])`.
- [x] 5.4 Verify no reference survives anywhere, in code or in prose:

  ```sh
  hits="$(
    git grep -nP '\bWriteRelays\b|\bwrite_relays\b|\bPublicationInput\b|\bApplyGroupError\b|\bEmptyDestinations\b|\bExplicitDestinations\b|\bpublish_as\b' \
      -- crates examples docs spikes/api-performance/tests/pending_matching.rs SPEC.md README.md || true
  )"
  test "$(printf '%s\n' "$hits" | grep -c .)" -eq 1 &&
    printf '%s\n' "$hits" |
      grep -Eq '^crates/fava-publications-redb/src/lib\.rs:[0-9]+:        let old_field = "write_relays";$'
  ```

  must return success with exactly the one literal old-wire-layout fixture in
  `crates/fava-publications-redb/src/lib.rs`; every other occurrence remains
  forbidden, and any extra hit fails the count. Two details are load-bearing.
  Use `-P`, not `-E`: this
  repo's `git grep` does not support `\b` in ERE, so the `-E` form silently
  matches nothing for those alternatives and passes while stale references
  remain. And keep the anchors: an unanchored `write_relays` also matches
  `crates/fava-router-outbox/tests/outbox.rs:271`
  (`a_list_without_write_relays_leaves_the_author_to_fallback`), a NIP-65
  relay-list test with nothing to do with this change, which must not be
  touched — the anchored form excludes exactly that one line and nothing else.
  `publish_as` is included because it is deleted in task 1.4; the former
  source link in
  `docs/architecture/issues/publication-admission-serialization.md` is now
  retargeted to `Publications::publish`.
  Run the audit again after section 6, since documentation is where these
  names survive longest. The active API-performance spike source is included
  because its separate manifest path-depends on the live publications crate;
  historical reports below `spikes/api-performance/verify-QbexUn/` remain
  evidence and are intentionally not rewritten. Two other independent spikes
  are already unbuildable for reasons that predate this change and are report-
  only: `spikes/owner-transitions` points at the missing
  `crates/fava-event-store-memory/Cargo.toml`; `spikes/app-construction` first
  fails on the missing `crates/fava-queries/Cargo.toml` and also points at the
  removed `crates/fava-event-store-memory` and `crates/fava-event-store-redb`
  crates. Do not migrate or otherwise edit either spike. Report any other hit
  in `spikes/` or `experiments/`; update those only where they are workspace
  members or break the build.

## 6. Correct the documentation that carries the old contract

- [x] 6.1 Rewrite `docs/architecture/publications.md` "Routing and
  destinations" and "Terminality" in routed/unrouted terms with no
  `WriteRelays` names, and remove the stale claim at `:101-102` that the Fava
  boundary rejects an empty explicit set.
- [x] 6.2 Update `docs/architecture/API.md` at every publication site, not
  one line:
  - `:57-58`, the facade door `fn publish(&self, publication: impl
    Into<PublicationInput>)`, becomes `impl Into<EventInput>`;
  - `:260-262`, the `Publications` door (`publish`/`publish_as`), becomes the
    single `publish(event, PublishOptions)`;
  - `:270-273`, the `impl PublicationInput` block, is replaced by the
    relay-free `EventInput` with its `From<EventBuilder>`/`From<Event>`;
  - `:274`, `pub enum WriteRelays` — itself already stale, listing two
    variants where the code has three — is replaced by the `PublishOptions`
    fields, and `PublicationState::routing()` is added to the state block;
  - `:293,310-314`, `Publication::route()` is `None` when `routing` is false;
    `routing = true` opens a route that can add destinations, while
    `routing = false` retains exactly the admitted destinations and runs no
    router; both terminal predicates remain false while routing, with no bare
    retired `Routed`/`To` variant contract;
  - `:412-413`, `pub fn apply(group: &SimpleGroup, input: PublicationInput)
    -> Result<PublicationInput, ApplyGroupError>`, becomes the infallible
    `apply(group: &SimpleGroup, event: EventBuilder) -> EventBuilder` plus
    `scope<'a>(groups: impl IntoIterator<Item = &'a SimpleGroup>) -> Scope`.
- [x] 6.3 Update `docs/architecture/persistence.md:89` to the routed/unrouted
  terminality reconstruction plus the note that stores written before this
  change do not decode.
- [x] 6.4 Update `docs/architecture/nip29.md:60-62`, which states that
  `apply(&group, input)` "does both things that bind it to the group", and the
  surrounding group-publication narrative: binding is now `apply` on the
  builder for the `h` tag plus `fava_simple_groups::scope` for the host
  destination.
- [x] 6.5 Update `docs/architecture/routing.md` where it describes publication
  destinations: `:45` on `sources.on_relays` for publications, `:209-211` on
  what Publications stores from `RouteState::destinations()`, and `:216-222`,
  whose `publication.route()` example must say a route exists exactly when the
  operation resolved `routing` true.
- [x] 6.6 Correct the three places that state the removed exclusivity
  contract in prose: `crates/fava/README.md:64-67` ("`exclusive_relays`
  restricts both accepted read provenance and final publication
  destinations"), `crates/fava-scope/README.md:10` ("`exclusive_relays`
  filters read provenance and publication destinations"), and
  `docs/architecture/routing.md:245-247` ("`exclusive_relays` intersects
  publication destinations and filters admitted read provenance"). All three
  must say it constrains admitted event sources only. The neighbouring
  sentence at `:246-247` — that an empty final publication destination set is
  valid and performs no relay delivery — stays true and is kept.
- [x] 6.7 Correct the same claim in the `exclusive_relays` doc comment at
  `crates/fava-scope/src/lib.rs:56` ("Relay sources admitted by reads and
  destinations admitted by writes"). This is the only `fava-scope` source
  edit in this change: no `fava-scope` type, field, or behavior changes.
- [x] 6.8 Fix `examples/e2e/publication-progress/README.md:8`, which claims
  `to([])` returns `PublishError::EmptyDestinations`, and
  `examples/e2e/README.md:44`, which describes terminality in
  `WriteRelays::To` terms. Update `crates/fava-publications/README.md` for the
  new input and publish door.
- [x] 6.9 Update `docs/architecture/issues/publication-admission-serialization.md:32`,
  which analyses `Publications::publish_as` and links it as
  `[Publications::publish_as](../../../crates/fava-publications/src/lib.rs#L1258)`.
  Both the name and the line link die with task 1.4. Retarget the prose and
  the link to the single `Publications::publish`; the admission serialization
  the issue describes is unchanged by this change, so only the name and
  anchor move.

## 7. Verify the whole workspace and reconcile before archiving

- [x] 7.1 `tools/cargow build --workspace --all-targets --locked --offline`
  and `tools/cargow nextest run --workspace --locked --offline`.
- [x] 7.2 `npx openspec validate remove-write-relays --strict`.
- [x] 7.3 After merging this change's delta requirements into the canonical
  requirements, and before moving this change directory to the archive,
  confirm no canonical requirement makes `exclusive_relays` act on
  publication destinations: `git grep -n 'intersect' -- openspec/specs` must
  not hit `scoped-fava-defaults`.
- [x] 7.4 **Blocking before archive — `unified-fava-event-observation`.** Read
  the canonical `openspec/specs/scoped-fava-defaults/spec.md` requirement this
  change removes. If that change archived first, its pre-signature admission
  paragraphs and their two scenarios must be carried into this change's
  re-added "Exclusive relays constrain admitted event sources" requirement —
  minus the intersection sentence and the "Publication destinations are
  constrained" scenario — before archiving. If it has not archived, tell that
  change's owner to drop those two items and retarget the new requirement
  name.
- [x] 7.5 **Blocking before archive — `stop-publishing`.** Read the canonical
  `openspec/specs/observable-states/spec.md`. If `stop-publishing` archived
  first, a stopped routed publication is terminal, so `is_terminal` must be
  `(!routing || stopped) && ...` rather than the bare `!routing && ...` this
  change's tasks write, and task 1.3 must be reworked to that guard before
  archiving. If it has not archived, tell that change's owner that
  `is_terminal` will key on `routing` rather than on `WriteRelays::To`. This
  change adds no terminality requirement of its own, so no spec text needs
  merging either way.
- [x] 7.6 **Blocking before archive — `scoped-operations`.** If it archived
  first, `Publications::publish_as` is already gone; confirm task 1.4 removed
  nothing twice and that no `publish_as` remains under another name.
