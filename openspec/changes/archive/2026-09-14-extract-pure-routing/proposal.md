## Why

routing should declare supporting queries and calculate destinations, while subscriptions retain and execute those queries. the current routing crate owns subscription handles and tasks, making that dependency run in the wrong direction.

## What Changes

- **BREAKING** make `fava-routing` contain pure router declarations, destination calculations, contribution composition and routing vocabulary. move retained route execution into `fava-subscriptions` and remove routing's dependency on that owner.
- use the `Query<T>` and `QueryResult<T>` contract supplied by `extract-query-descriptions`, not a separately invented `QueryDescription`, `AcceptedSnapshot` or `RawSubscriptionState` input.
- use one `RouteRequest` for read/publication inputs and one pair of router operations: declare supporting reads, then choose from their supplied results. typed custom router inputs are supported; heterogeneous assembly is privately erased, not a public value schema.
- preserve contributor attribution and the established request-wide rule: use ordinary destinations when any exist; otherwise use fallback destinations. expose each contributor's proposals separately from the actual selected destination set.
- keep accepted-list interpretation and actual read outcomes distinct. a completed response without a list is not proof of a relay's full contents; failed or unfinished reads are not successful empty answers.
- remove pure composition's aggregate settlement policy. retained execution records current supporting work and its outcomes; neither pure routing nor this change decides publication completion. preserve the current publication adapter's delivery behavior while migrating it.
- **BREAKING** move routing vocabulary, migrate all consumers and remove old imports without compatibility re-exports. do not parameterize route-state types to hide a subscription dependency.

## Capabilities

### New Capabilities

- `pure-routing-calculation`: ordinary typed supporting queries and pure attributed destination calculation, with retained execution owned outside routing.

### Modified Capabilities

none. existing tests establish migration obligations only where their behavior agrees with this corrected contract.

## Impact

`fava-routing`, `fava-subscriptions`, the four router crates, Fava adapters, affected tests and Cargo/Bazel declarations. query descriptions/results belong to `fava-queries`; routing contributions and selected destinations belong to `fava-routing`; mutable retained route execution belongs to subscriptions. no storage-format change or new publication completion rule.

prerequisite: `extract-query-descriptions`, including its typed result contract and current router-input migration. no separately unresolved type name remains. autonomous relay I/O has already landed as a query-packet prerequisite; this packet adds no further transport work. integrate after query extraction, not concurrently in the same subscriptions/Fava files. publication retirement, session policy and recent-check reuse remain outside this change.
