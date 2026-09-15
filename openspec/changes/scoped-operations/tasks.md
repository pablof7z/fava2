Commands run from the repository root. This change lands after `event-cache-stores` and `event-ingest-matching`.

Public API removals and their caller migrations must land together. After the first workspace `Cargo.toml` change, run the first Cargo command without `--locked` to update `Cargo.lock`; use `--locked --offline` thereafter.

## 1. Scope model

- [x] 1.1 Create the `fava-scope` leaf crate and register it with Cargo, Bazel, `//:all`, and the build-parity checks. Implement immutable partial `Scope` plus explicit `CachePolicy`, `NetworkPolicy`, and `VisibilityPolicy` states. The crate depends on `nostr` only and contains no runtime, owner, store, or `fava-live` dependency.

  Test root defaults, every constructor, three-level inner-over-outer merging, empty explicit relay sets, and independence of network and visibility. Verify with:

  - `tools/cargow nextest run -p fava-scope --offline`
  - `tools/cargow tree -p fava-scope --offline` (no Tokio and no other Fava crate)
  - `tools/check-build-parity.sh`

- [x] 1.2 Add the fixed-value conversion needed for `scoped(Scope)` to `fava-live` and a test proving it never revises. Add live-scope composition tests proving an inner live partial scope replaces only its set axes. Verify with `tools/cargow nextest run -p fava-live -p fava-scope --locked --offline`.

## 2. Narrow owner inputs

- [ ] 2.1 Add the single mapping from `VisibilityPolicy` to the source selection established by `event-cache-stores`:

  - `Any` maps to unrestricted;
  - `Only(relays)` maps to those relay sources plus `Source::Local`;
  - `LocalOnly` maps to `Source::Local` only.

  Keep `EventStore::query(filters, sources)` and `count(filters, sources)` unchanged; stores do not receive `Scope`. Add unit tests for all mappings, including empty `Only`. Verify the event-model and sqlite store suites. (Revised Sep 14: the memory and redb store crates are deleted; SQLite is the only engine.)

- [ ] 2.2 In `fava-events`, accept narrow live source-selection/opening inputs rather than `Scope`. Make watches follow visibility revisions, add/remove rows using all known delivery sources, and preserve `Source::Local` as “accepted locally,” not “authored by the current account.”

  Carry explicit cache-admission intent on accepted batches. Deliver all admitted batches to watches, but call the cache sink only when admission permits. Test regular, replaceable, addressable, and deletion events; known events later delivered by an allowed relay; a shrinking and growing live source set; and locally accepted foreign-authored events. Verify with `tools/cargow nextest run -p fava-events --locked --offline`.

- [ ] 2.3 In `fava-relay` and `fava-relay-pools`, add scoped relay access carrying only resolved allowed targets, optional required account, and cache/replay policy.

  Enforce `Off` and explicit-target membership before acquiring a relay. Return distinct typed errors for network-disabled and target-outside-scope. Carry an explicit account on REQs and counts into `AuthenticationPolicy::required_account`; keep unscoped work policy-selected; reuse the existing per-account connection behavior for a second explicit account.

  Make physical REQ sharing depend on replay/cache compatibility. A late cache-off consumer must get a complete replay, opening fresh work when the existing wire cannot replay. Accepted batches cache only while they answer compatible cache-using work.

  Test every `relay-access` scenario, including zero connection attempts on rejection, two challenged accounts, declined authentication, a cache-off request starting before and after EOSE, and the last cache-using consumer leaving. Verify with `tools/cargow nextest run -p fava-relay -p fava-relay-pools -p fava-transport-websocket -p event-samples --locked --offline`.

- [ ] 2.4 In `fava-routing`, carry only the route context needed to preserve scoped account and acquisition policy. Update routers that perform relay work to use the enforcing scoped relay access. Test that `NetworkPolicy::Off` never invokes routing or discovery and explicit selection bypasses routers. Verify the routing, outbox, hints, and fallback package suites.

## 3. Scoped publications and subscriptions

- [ ] 3.1 In `fava-publications`, replace the public `publish`/`publish_as` split with one publication entry point receiving resolved signing, destination, and cache-admission inputs.

  Implement and test:

  - unsigned builders use the explicit account or current-account fallback;
  - signed events are unchanged;
  - routed, explicit, and network-off destinations;
  - `no_relays` accepts locally with no destinations;
  - explicit empty sets and destination-bearing inputs retain their existing errors; and
  - cache-off publications reach live watches without being persisted.

  Verify with `tools/cargow nextest run -p fava-publications -p fava-publications-redb --locked --offline`.

- [ ] 3.2 In `fava-subscriptions`, remove relay/source selection from `Request` and accept the live resolved policy from the facade. Remove `Request::from`, `Request::only_from`, and `Where`.

  Reconcile every policy revision across source visibility, cache opening, routing/account context, and relay work. Open newly required work before closing obsolete work where possible. Implement cache provenance or an equivalent reopening mechanism so Use -> Skip removes cache-only rows and performs a complete fresh relay replay; Skip -> Use adds store and pending matches. Preserve passive delivery from work acquired by other scopes.

  Test every `event-subscriptions` scenario plus `via([])`, `only([])`, `only(hosts).no_relays()`, routed-to-explicit, explicit-to-off, account revision, and both cache transitions. Assert no routing or connection attempt for relay-off work. Verify with `tools/cargow nextest run -p fava-subscriptions --locked --offline`.

## 4. FavaHandle and lifecycle

- [ ] 4.1 In `fava`, add cloneable `FavaHandle` holding shared owners and `Live<Scope>`. Put each scope-sensitive operation on `FavaHandle` once. Add `scoped` plus `account`, `via`, `only`, `no_relays`, `no_cache`, and `local_only` on both `Fava` and `FavaHandle`; each convenience method constructs a partial scope and delegates to the same merge.

  Do not implement `Deref` from `Fava` to `FavaHandle`. Forward ordinary operations explicitly from `Fava`. Do not expose raw owner accessors that bypass policy; `FavaHandle::relays()` returns enforcing scoped relay access.
  - `watch(filters)` is sugar for `no_relays().subscribe(filters)`: same code path, same subscription semantics; the facade's direct-to-`Events::watch` delegation is DELETED. API tests assert the two forms resolve identically (one shared Core via the holders map).
  - DECOUPLING CONTRACT (the point, not a side effect): the subscription's two responsibility clusters — results machinery (cache watch, results map, reader queues, unsigned overlay) and fetch machinery (routing, REQ holding, relay reply state) — SHALL be distinct stages composed per scope, not one monolith with flags. `NetworkPolicy::Off` means the fetch stage is not constructed for that subscription — there is no route pass to skip, no network task to not spawn, no relay-state fields left empty. The cost-equivalence test (a no-relay subscription opens with no route computation and no network task) is the observable proxy; the structural requirement is that a review of the code shows the fetch machinery as a separately-owned stage (its own struct/task, composed in by the resolved scope), absent when the scope demands no relay work. A flag-checked monolith that merely skips the work FAILS this contract even if the benchmark passes.
  - `query(filters)` and `count(filters)` take no sources argument; the handle's VisibilityPolicy projects to the internal sources restriction. The interim `sources` parameters are removed and their callers migrate.

  Add API tests showing the concise and explicit forms resolve identically and chained modifiers return one `FavaHandle` type.

- [ ] 4.2 Keep `Fava` as the unique non-clone shutdown owner and keep shutdown-on-drop behavior. Give `FavaHandle` no shutdown method and no lifecycle `Drop` behavior.

  Add compile-fail tests that `Fava` cannot be cloned and `FavaHandle` cannot shut down. Extend the redb/router lifecycle test so a router and a live subscription retain cloned handles, then drop `Fava` without explicit shutdown and assert:

  - router and subscription tasks stop;
  - every REQ and relay connection is released;
  - retained handle operations report closed; and
  - the SQLite store file opens again. (Revised Sep 14: the redb event store is deleted; the lifecycle test extends against the SQLite store.)

- [ ] 4.3 `FavaHandle::watch` (sugar for a no-relay subscription) retains and follows the handle's live scope on its non-network axes (account, cache, visibility) rather than snapshotting it. Add end-to-end tests through `Fava`/`FavaHandle` for live visibility growth/shrinkage, cache Use -> Skip reopening, relay Off transitions, direct relay rejection, passive cross-scope delivery, and locally accepted foreign-authored events.

## 5. Migrate callers and documentation

- [ ] 5.1 Remove `Fava::with_account`, `ActingAs`, `Fava::to`, `WriteAt`, `Publications::publish_as`, `Request::from`, `Request::only_from`, and `Where` with no compatibility layer.

  Migrate routers and protocol crates to accept or retain `FavaHandle`. Migrate simple groups so its unrestricted host acquisition uses `via(live_hosts)` and its host-restricted feed uses `only(live_hosts)`. Migrate follows, tests, examples, and benchmarks.

  Verify the legacy API grep is empty outside explicit migration history and run `tools/cargow nextest run --workspace --all-targets --locked --offline`.

- [ ] 5.2 Update `docs/architecture/API.md`, `routing.md`, `subscriptions.md`, `publications.md`, `relays.md`, `accounts.md`, `events.md`, crate READMEs, and e2e examples.

  Document:

  - `Fava` versus `FavaHandle` lifecycle;
  - the concise modifier table and `scoped` advanced form;
  - network acquisition versus source visibility;
  - passive cross-scope delivery;
  - complete cache-off replay;
  - unset signing versus authentication account behavior; and
  - `Source::Local` not being an authorship or security boundary.

  Verify with `tools/cargow test --workspace --doc --locked --offline`.

## 6. Gates

- [ ] 6.1 Run Cargo formatting, Clippy, workspace nextest, doctests, Bazel tests, dependency policy, build parity, and every gate required by `docs/testing.md`. Run `openspec validate scoped-operations --strict`. Record commands and results in `openspec/changes/scoped-operations/verification.md`.
