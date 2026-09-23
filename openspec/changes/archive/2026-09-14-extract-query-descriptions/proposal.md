## Why

apps, protocol packages and routers need one inert typed query language, not an exported copy of the old selection/template machinery beneath a future app API. pure routing also needs the accepted values and factual source outcomes from ordinary query execution without importing subscription handles or unsigned publications.

## What Changes

- **BREAKING** introduce `fava-queries` with one `Query<T>` language: event queries, fixed/reactive inputs, and typed `filter_map` / `flat_map` transformations. replace the separate public raw/reactive/typed construction languages; do not re-export `EventSelection*`, `ValueSet`, `ValueField`, `ScalarKind`, `Projection` registration or template binding as the new API.
- retain native Nostr filters and each nested query's captured source choices. direct keys mean authors; mixed author-producing inputs union and deduplicate; an absent selected key empties only its branch. construction starts no execution.
- define `QueryResult<T>`, the accepted-value and source-outcome view needed by pure calculations. it excludes pending publications but preserves event/source associations, failed and unfinished reads, actual initial-response endings, and later interruptions. it is a view of ordinary retained execution, not a separate reader.
- migrate subscription evaluation and protocol-package constructors to consume the new descriptions. preserve the existing public subscription snapshot's pending behavior during this packet; its accepted part supplies `QueryResult<T>`. this does not select the final mixed accepted/pending presentation.
- migrate the current router input boundary to the same query/result types. route vocabulary stays out of `fava-queries`; `extract-pure-routing` subsequently moves routing vocabulary and retained route execution to their proper owners.
- preserve valid filter contents in descriptions. do not elevate legacy search/empty-construction refusals into new requirements. this packet adds no search implementation and does not permit unsupported execution to return an unfiltered answer.
- **BREAKING** migrate consumers and remove superseded public construction names without compatibility aliases. private lowering during the migration is not a second public language.

## Capabilities

### New Capabilities

- `query-descriptions`: one inert typed description language and an accepted-result contract shared by ordinary query execution and pure routing.

### Modified Capabilities

none. unarchived specifications and the compiled API spikes are reference material, not approval of every old name or behavior.

## Impact

new `crates/fava-queries`; changes to subscriptions, the current routing input boundary, four router crates, simple-groups, Fava, their consumers and Cargo/Bazel declarations. `fava-queries` uses `fava-live`, native Nostr types and accepted-record types from `fava-events`; it does not depend on subscriptions, publications, accounts, relays or routing. notification packages may be transitive dependencies: inert construction is a behavioral property, not a claim that Tokio is absent from the dependency tree.

prerequisites: `uniform-live-observation` and `autonomous-relay-io`. the latter supplies retained document reads and factual initial-response/acceptance history; adapters must not reconstruct lost history from notifications. integrate relay I/O before this packet in subscriptions/Fava. this packet supplies the concrete `Query<T>` / `QueryResult<T>` boundary to `extract-pure-routing`; there is no unnamed later executor prerequisite. the routing crate still owns its old retained implementation until that subsequent packet lands. public `Scope` names/defaults, receipt-only attachment policy, pending origin matching and whole-app publication/session integration remain deferred.
