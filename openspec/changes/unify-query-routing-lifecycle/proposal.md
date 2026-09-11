> **Superseded** by `openspec/changes/streaming-subscriptions`, which replaces the query language this change made the shared vocabulary (`fava-queries`, `Query<T>`) with event subscriptions over the cache and live values. None of this change's tasks were started, and it should not be applied.

## Why

routing and subscriptions currently depend on each other's behavior, with route vocabulary housed in subscriptions, separate live read/publication routes, and demand translations in Fava. one retained-query runtime should execute app and router queries while relays owns network progress, with no caller-driven pumping or duplicate mutable truth.

## What Changes

- **BREAKING** introduce `fava-queries` for immutable query descriptions, projection inputs, and query results, without dependencies on subscriptions, publications, relays, or a task runtime; accepted-event values remain supplied by `fava-events`.
- **BREAKING** make `fava-routing` pure: supporting-query declarations, destination calculations, and one composition rule for reads and publications; remove its subscription-owning runtime.
- **BREAKING** make `fava-subscriptions` the single executor of retained queries and routes, with readable snapshots and Tokio change notifications.
- **BREAKING** expose retained concrete read/send work from `fava-relays`; integrate WebSocket, relay-document fetching, authentication, and event acceptance without an app-drained effect queue.
- **BREAKING** use one routing vocabulary and remove duplicate demand types, routing adapters, raw numeric identity conversions, and obsolete public names rather than retain aliases.
- migrate Fava, publication routing/delivery, router implementations, simple-group query construction, tests, runnable examples, build declarations, and architectural documentation together.
- preserve current query semantics, observable routing uncertainty, local-first publication behavior, authentication isolation, and durable acknowledgement ordering.
- exclude account persistence, signer redesign, event construction cleanup, and unrelated storage changes.

## Capabilities

### New Capabilities

- `unified-query-routing-lifecycle`: query vocabulary, pure routing, retained execution, and shared read/publication routing.
- `retained-relay-work`: concrete network work handles, autonomous execution, snapshots, cancellation, and integration with events/publications.

### Modified Capabilities

none. `openspec/specs/` currently has no main specifications. existing unarchived change specifications remain reference material; these capabilities describe the replacement contracts without editing those changes.

## Impact

new `crates/fava-queries`; breaking changes to `fava-routing`, `fava-subscriptions`, `fava-relays`, `fava-transport-websocket`, `fava`, and publication integration. router crates and simple-group consumers migrate to the shared query vocabulary. Cargo and Bazel declarations and affected examples/docs must follow the new graph. no compatibility layer or persisted-publication format reset is authorized. existing uncommitted work outside this change is preserved.
