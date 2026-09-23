## 1. Query vocabulary

- [ ] 1.1 Add `fava-queries` and its Cargo/Bazel declarations; move the immutable types listed in design decision 1 without compatibility re-exports. verify the crate compiles and its direct dependencies exclude routing, subscriptions, publications, relays, and Tokio.
- [ ] 1.2 Introduce accepted `QueryResult` and source knowledge values; leave pending publication identity in subscription snapshots. verify accepted/pending separation and absence of a query/publication cycle with compile tests.
- [ ] 1.3 Migrate query construction and simple-group consumers; verify value extraction, malformed tags, set operations, occurrence restrictions, and relay-author qualification retain their existing behavior.

## 2. Pure routing

- [ ] 2.1 Replace paired routing methods and request descriptions with `RouteRequest`, `Router::reads`, and `Router::choose`; verify deterministic calculations from supplied complete inputs with no tasks or runtime subscriptions in routing.
- [ ] 2.2 Establish one destination/reason vocabulary and one composition function; verify exact router/target attribution, fallback replacement, and the complete source-resolution matrix.
- [ ] 2.3 Migrate app, fallback, hints, and outbox routers; verify recipient inbox versus author outbox reasons, accepted-list-only discovery, explicit empty local support, and indexers not becoming destinations.

## 3. Retained execution

- [ ] 3.1 Move live routes into subscriptions and expose one retained `Route` for read and publication requests; verify publications do not depend on subscriptions and routing does not depend on either runtime.
- [ ] 3.2 Execute router support through the ordinary query registry; verify app/two-route sharing, exact contributor teardown, and rejection of every routed supporting selection before attachment.
- [ ] 3.3 Unify raw/typed subscription lifecycles and implement identity-preserving read replacement; verify distinct projections share evaluation, immutable publication route requests remain fixed, failed preparation retains old work, and late generations cannot overwrite it.
- [ ] 3.4 Implement revisioned `current()`/`subscribe_changes()` for queries and routes; verify attachment races, coalesced wakes, independent observers, represented input revisions, and closed watches on shutdown.
- [ ] 3.5 Preserve incremental evaluation and owner-triggered progress; verify unrelated changes do not reevaluate all nodes, account changes update reactive values, and accepted publication transitions replace pending display without duplicates.

## 4. Retained relay work

- [ ] 4.1 Add retained concrete `RelayRead` and `RelaySend` APIs and explicit snapshot phases; verify compatible sharing, stable identity across reconnects, authentication waiting, and transport failure distinct from relay refusal.
- [ ] 4.2 Move relay frame vocabulary/codec to relays, define its socket contract, and invert the WebSocket crate dependency; verify round-trip codecs and compile the directed dependency graph.
- [ ] 4.3 Connect autonomous socket and relay-document HTTP execution; verify a real local HTTP/WebSocket fixture completes reads/sends without app-drained effects or completion callbacks.
- [ ] 4.4 Move NIP-42 construction into relays and connect existing account signing; verify consent, exact-account waiting, separate account-compatible connections, and stale socket/challenge completion rejection without entering publications or ordinary event acceptance.
- [ ] 4.5 Integrate incoming event acceptance with initial-result completion; verify delayed acceptance prevents false EOSE convergence while unrelated connections progress and invalid events do not become query results.
- [ ] 4.6 Implement revisioned relay watches and final-consumer cancellation; verify slow I/O occurs outside locks, reconnect deadlines stop with demand, late completions cannot resurrect work, and task/handle reference cycles do not retain work.
- [ ] 4.7 Keep terminal send outcomes readable for retained handles; verify observer clone drops cannot discard Fava's retained outcome and final-handle drop releases work without a separate acknowledgement API.

## 5. Fava and publication integration

- [ ] 5.1 Replace publication routing trait/adapters with Fava's snapshot-driven retained-route attachment; verify recovered intents attach immediately, explicit destinations including empty sets bypass routers, and acquired destinations remain durable after route changes.
- [ ] 5.2 Replace demand translations with retained send associations keyed by publication and relay; verify no numeric identity coercion remains and relay outcomes are released only after durable delivery commit.
- [ ] 5.3 Test failure and restart ordering across accepted event, relay acknowledgement, and publication commit; verify storage failure is visible, pending durable intent survives restart, and no exactly-once network claim is introduced.
- [ ] 5.4 Remove old public demand/effect pumping, route adapters, duplicate reasons, and subscription lifecycle APIs; verify a repository-wide symbol search finds no active consumer or compatibility alias for removed APIs.

## 6. Cutover verification

- [ ] 6.1 Update affected Cargo/Bazel consumers, runnable examples, SPEC.md and architecture/API documents; verify examples use only intent, snapshots, and notifications rather than protocol pumping, and exclude unrelated account/event-construction changes.
- [ ] 6.2 Add integration coverage for Alice relay-list discovery, fallback-to-ordinary replacement, group relay-author changes, concurrent authenticated publications, and last-consumer teardown; verify all scenarios run through the single retained-query and real transport path.
- [ ] 6.3 Run `cargo test --workspace`, `cargo check --workspace --all-targets`, and the repository's affected Bazel tests; record commands/results and resolve failures attributable to this change without reverting unrelated work.
- [ ] 6.4 Review the final public export inventory and dependency graph against design.md; verify no reverse runtime dependencies, duplicate type aliases, app polling loops, persisted-format resets, or undocumented public lifecycles remain.
