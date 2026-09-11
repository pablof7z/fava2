> **Superseded in part by `ordered-routers`.** That change replaces these `retained-routing-resources` requirements: "Routers own live discovery", "Fallback waits for successful empty checks per portion", "Discovery never recursively routes" and "Startup and release have no ownership cycles". Routers now answer from memory given earlier picks and declare `covers`; `RouterOutput`, `InitialCheck`, `RoutePortion`, `Routers::fallback`, `Subscriptions::support`/`SupportingState`/`execution_clone` and `Fava::install_routers`/`Fava::with_routing` are removed; fallback is the last router and covers uncovered pubkeys immediately; routers take `&Fava` and `Routing::shutdown` drops them to break the ownership loop. Relay grouping, active coverage and sharing requirements are unchanged. Text below that describes the replaced mechanisms is historical.

## Why

Fava still executes other owners' work through adapters, exported demand snapshots and translated delivery states. Replace this second execution layer with consumers directly retaining routing, signing and relay resources, so each owner decides only its own progress.

## What Changes

- **BREAKING** make `fava` construction, delegation and composed shutdown only: remove runtime delivery orchestration and event/signing adapters.
- **BREAKING** make Publications retain its own route, signing request and per-destination relay publishes. Delete exported `SendDemand`, the global demand scan, attachment maps and arbitrary public `record_delivery` state assignment; do not relocate the same scheduler.
- Add wait-and-sign to `fava-accounts`, returning an observable request handle shared by Publications and relay AUTH. Reuse Accounts' signing and validation; do not add `fava-sign`.
- **BREAKING** put the Router trait and shared routing engine in `fava-routing`. App-installed routers own their lookups and may perform I/O through fixed-source Subscriptions. The engine combines live answers and decides fallback; consumers see only selected relays and applicable filters. Routing imports no router crate or Subscriptions. Keep the query engine in Subscriptions; no `fava-query-runtime`.
- Keep readiness, generic connection demand, filter grouping and AUTH eligibility inside Relays. Share duplicate read/send AUTH mechanics. Delete only the concrete APIs listed in design.md; keep existing read, document, materialization and owner-condition types initially.
- **BREAKING** treat repeated publication as ordinary sending: remove event-ID-history admission and same-event socket isolation; add no deduplication, receipt cache or shared-flight subsystem.
- **BREAKING** remove Publications' stored destination-reason taxonomy. Read and discard legacy reason fields; omit them in new writes. The explorer shows selected relays/filters and results, not router reasons.
- Preserve streamed fragments, independent cache results, original grouping deadlines, active coverage, retained fallback, source truth, durable intent and proven release behavior.
- Capture one immutable inherited execution context and the proposed `scoped(...)` verb in a follow-up section of the design. Defer that public API and new cache/relay options; do not add competing context setters or make descendants depend on ambient mutable account selection.

## Capabilities

### New Capabilities

- `direct-resource-ownership`: direct consumer/resource lifetimes, construction-only assembly.
- `retained-signing`: Accounts-owned wait-and-sign requests.
- `retained-routing-resources`: a shared engine, router-owned discovery, router-blind consumers and preserved REQ behavior.
- `publication-owned-execution`: direct publication progression, ordinary repeat sends and truthful durable results.

### Modified Capabilities

None: `openspec/specs/` has no main capability specifications. Earlier unarchived changes are historical inputs, not files to overwrite. This proposal supersedes their conflicting assembly, router-purity, route-execution-placement, publication fallback timing and independent-send-episode prescriptions only within the boundaries described in design.md.

## Impact

Start with Publications owning relay sends through a direct `fava-publications -> fava-relays` dependency. Existing routing and signing paths remain usable during this first slice; routing migration is not a prerequisite. Follow with Accounts signing, relay simplification, then router-owned discovery and the shared engine.

Production owners, consumers, Cargo/Bazel declarations, fixtures and architecture docs migrate with each slice. No query runtime is extracted. Router crates may add a Subscriptions dependency; Routing must not. Keep existing records readable through the narrowly scoped destination-reason codec migration; no store reset, speculative retry policy or unspecified type cleanup. Publication fallback now waits for successful empty ordinary checks, as reads already do. Public scoping remains a follow-up. This proposal changes no implementation.
