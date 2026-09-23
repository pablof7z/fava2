## Why

Routing on master (`ad2edd6`) still carries routing-only machinery: the engine splits every request per author or role, routers report checking/succeeded/failed, fallback is a configured role gated by an engine rule, the engine caps read relays, and routers reach `Subscriptions` through APIs that exist only for them (`Subscriptions::support`, `execution_clone`). That machinery stops a router from seeing a whole request — so Outbox cannot pick relays that serve several authors at once — and makes routers special code instead of ordinary fava users.

## What Changes

- **BREAKING** Routers receive the whole request untouched (complete filters, or the event) and answer synchronously from memory with the relays they pick, given what the routers before them picked in the same pass. They signal when they learn more.
- **BREAKING** Each picked destination says which pubkeys it covers; an empty set means "covers no one specific, include anyway".
- **BREAKING** The engine only runs the app's routers in order and adds what they pick. It no longer splits requests, caps relays, assigns fallback roles or treats reads and publications differently. A route only grows while it is held.
- **BREAKING** Fallback is the last router in the app's list, not a role. It covers pubkeys nothing earlier covers, immediately, for reads and publications alike. A fallback relay stays after a pubkey's own relays turn up.
- **BREAKING** Routers are listed when `Fava` is built, through a closure that receives the otherwise complete `Fava`. Router crates depend on `fava` and use its public API like an app. `Fava::with_routing` and `Fava::install_routers` are removed.
- **BREAKING** Router-only APIs are removed: `Subscriptions::support`, `SupportingSubscription`, `SupportingState`, `SupportError`, `Subscriptions::execution_clone`, and the router crates' private `support` runtimes.
- **BREAKING** Removed from `fava-routing`: `RouterOutput`, `InitialCheck`, `RoutePortion`, `PublicationRole`, `RouteRequest::portions`, `MAX_SELECTED_RELAYS_PER_READ_PORTION`, `Routers::fallback`.
- A publication route request carries the event (author, kind, tags, content); routers read recipients from its `p` tags.
- Outbox keeps a 1000-entry LRU of parsed relay lists fed by one cache-only kind-10002 subscription, asks the indexers only about pubkeys with no cached list, and picks relays across all authors of a request.
- Not in this change: how subscriptions deliver individual changes (a separate effort), ranking relays by live relay state (kept possible), refreshing relay lists by age.

## Capabilities

### New Capabilities

- `ordered-routing`: app-ordered routers that see whole requests, answer from memory, declare coverage, and feed an add-only route shared by reads and publications; includes the built-in Outbox, relay-hint, app-relay and fallback routers.

### Modified Capabilities

None: `openspec/specs/` holds no main specifications. This change supersedes these requirements of the completed, not yet archived `direct-resource-composition` change (`specs/retained-routing-resources/spec.md`): "Routers own live discovery", "Fallback waits for successful empty checks per portion", "Discovery never recursively routes" and "Startup and release have no ownership cycles". Its relay grouping, active coverage and sharing requirements are unchanged.

## Impact

- Crates: `fava-routing` (contract, engine, tests), `fava` (construction, shutdown, unit tests that use routers move to integration tests), `fava-subscriptions` (router-only APIs removed), `fava-publications` (publication route request), `fava-router-outbox`, `fava-router-hints`, `fava-router-app`, `fava-router-fallback` (rewritten; the first two gain a `fava` dependency), `fava-publications-redb` tests.
- Build: router crates' Cargo and Bazel deps gain `fava`.
- Examples: `publication-progress`, `reactive-feed`, `relay-query-routing-explorer`, `replaceable-update`.
- Docs: `docs/architecture/routing.md`, `docs/architecture/resource-demand.md`, router and `fava` crate READMEs.
- Behavior: reads to authors with no known relays reach fallback relays at once instead of waiting for discovery to finish; app relays no longer suppress fallback.
