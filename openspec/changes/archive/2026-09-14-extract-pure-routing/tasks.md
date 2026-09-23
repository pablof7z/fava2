## 1. Typed pure routing boundary

- [x] 1.1 After `extract-query-descriptions` and its relay-I/O prerequisite have been integrated, with sole ownership of the shared subscriptions/Fava edits for this packet, implement `RouteRequest` and the Router associated-input contract using exactly `Query<T>` / `QueryResult<T>`. Verify pure declaration/calculation outside an executor, multiple ordered result slots, zero supporting queries and one custom typed-input router.
- [x] 1.2 Extract pure destination composition with request-wide ordinary-before-fallback selection and full selected attribution. Verify duplicate relays merge reasons, suppressed fallback remains only a proposal, and composition produces no aggregate publication-completion decision.
- [x] 1.3 Preserve accepted applicable-list, no-applicable-relay and not-seen-in-responses distinctions without converting failure or interruption to successful emptiness. Verify factual source-outcome fixtures, including fallback selection alongside failed discovery.

## 2. Move execution and vocabulary together

- [x] 2.1 Move retained route registrations, supporting query handles, revision assignment and recomputation from routing to subscriptions. Move routing value definitions to routing and reverse the dependency in the same buildable migration. Verify workspace compilation without a routing-to-subscriptions edge and without compatibility re-exports or route-state type-parameter workarounds.
- [x] 2.2 Have the retained owner execute supporting queries through its ordinary path, preserve declaration/result correlation, and validate explicit/local-only support before opening it. Verify rejection of recursive routed support, normal local-only support and shared ordinary query execution.
- [x] 2.3 Adapt retained route observation to the common live primitive and discard obsolete evaluation generations. Verify independent observers retain one route, input changes recompute it, and shutdown closes views without keeping execution alive.

## 3. Consumers and adapters

- [x] 3.1 Migrate app, hints, outbox and fallback router crates to the pure typed boundary, removing subscription imports and obsolete split read/publication methods. Verify each router's destination tests plus a heterogeneous configured router list.
- [x] 3.2 Migrate Fava's existing publication routing adapter to selected destinations from the subscription-owned route. Preserve current durable-delivery behavior and app explicit-empty restrictions; add no new completion or discovery-success requirement. Verify explicit bypass and staged route-change publication tests.
- [x] 3.3 Remove duplicated pure aggregate settlement/target summaries and superseded imports. Replace tests asserting absence from complete relay contents or old public aliases with the explicit response/proposal/selection checks. Verify new tests cover the contract rather than relying only on old tests passing.

## 4. Whole-boundary verification

- [x] 4.1 Verify routing owns no subscription handles, task spawning, watch loops or store reads; inspect direct/transitive owner dependencies without demanding the absence of transitive notification packages. Run pure calculations without a runtime.
- [x] 4.2 Update Cargo/Bazel declarations and run focused router tests, `tools/cargow test --workspace --all-targets`, formatting, `tools/bazelw test //:all` and build parity. Record unrelated failures separately.
- [x] 4.3 Update implemented architecture/API documentation to distinguish contributions, selected destinations, retained initial work and publication policy. Verify query/result definitions, routing vocabulary and retained execution each have their designated single home.
