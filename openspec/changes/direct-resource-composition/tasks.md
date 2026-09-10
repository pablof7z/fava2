## 1. Test existing behavior and record deletions

- [x] 1.1 Map capability scenarios to existing or required tests and record the dependency/API baseline from design.md; verify coverage includes offline routing, grouping, AUTH, signing, repeat sends, persistence and release.
- [x] 1.2 Test stopped/accepted/waiting durable records and receipt-versus-recording failure; verify real-store fixtures reopen without reset and identify the current attachment dependency.

## 2. Publications owns sends first

- [x] 2.1 Add the direct Publications-to-Relays dependency and per-publication send handles, keeping existing routing and signing paths; verify the import graph stays acyclic and explicit-destination publishing progresses without Fava after durable admission and local event acceptance.
- [x] 2.2 Consume actual relay outcomes inside Publications and remove public `record_delivery`; verify event/relay matching, accepted/refused/uncertain outcomes, readable original results and unchanged stop-on-unconfirmed behavior.
- [x] 2.3 Delete `SendDemand`, `PublicationsSnapshot::send_demand()`, the Fava delivery attachment, its maps/observers and shutdown channel; verify there is no relocated global scan and composed routed publications still progress through the existing routing adapter.
- [x] 2.4 Keep final results readable while releasing relay demand and report recording failures truthfully; verify result-during-release races, last connection release and real-store restart without resending accepted deliveries.

## 3. Accounts owns wait-and-sign

- [x] 3.1 Add an observable wait-and-sign request to Accounts, reusing its signer lookup and signature validation with fixed event/author input; verify unavailable-then-available, rejection, wrong-author protection and independent slow-signing behavior without adding a crate.
- [x] 3.2 Migrate Publications to Accounts signing handles and remove its duplicate signing scheduler; verify recovered unsigned work resumes without another publish, while keeping materialization types, candidate encoding and persisted event identity.
- [x] 3.3 Migrate relay AUTH to the same Accounts operation and delete Fava's `AccountsAuthenticationSigner`; verify stale challenge/session results cannot send AUTH and signing creates no ordinary publication.
- [x] 3.4 Update owner construction, manifests and shutdown composition; verify Cargo/Bazel parity and that shutdown covers actual blocking signer work, not only its wrapper.

## 4. Relay-owned prerequisites and ordinary repeat sends

- [x] 4.1 Share read/send AUTH waiting while keeping protocol-specific completion rules separate; verify held-original-write/new-AUTH ordering, resumption after authorization, no replay on repeated readiness and no implicit read-author authentication.
- [x] 4.2 Remove `send_episodes`, historical capacity admission and same-event connection isolation; verify repeated/concurrent same-event sends use ordinary response dispatch without receipt caching, deduplication or shared-flight machinery.
- [x] 4.3 Make Relays directly use Events and remove Fava's `EventsAccess`; verify one acceptance per shared incoming frame, EOSE after prior acceptance, storage-failure outcomes and bounded cross-REQ progress.
- [x] 4.4 Preserve grouping and connection independence; verify Alice/Bob at 0/5 ms sends once at the original 20 ms deadline when ready, sends at 80 ms when connected late, and Bob at 5 seconds does not rewrite Alice's sent REQ.
- [x] 4.5 Verify active Alice/Carol coverage, narrow Alice results, last-consumer CLOSE and REQ-before-CLOSE ordering under held writes; confirm unrelated REQ/send claims keep the connection alive.

## 5. Router-owned work and the shared engine

- [x] 5.1 Replace the mandatory pure reads/choose contract with router-owned live request output and move route composition/lifetime into Routing; verify Routing imports no concrete router, Subscriptions or Publications and no query-runtime crate or second evaluator is introduced.
- [x] 5.2 Make engine selection consume accumulated candidates and per-portion checking/success/failed facts, with ordinary/fallback roles supplied at installation; verify staggered multi-router Alice/Bob checks, failed-then-recovered discovery, non-applicable routers and publication fallback blocked until successful empty completion.
- [x] 5.3 Preserve bounded streamed selections and acquired fallback after later ordinary hits; verify exact read fragments, author/recipient publication portions and no rewrite of already acquired or sent work.
- [x] 5.4 Move each built-in router's discovery into its own request, using Subscriptions' existing accepted-only fixed-source support path; verify cached/late kind-10002 results, shared app/support evaluation, pending-publication exclusion and static/dynamic routed-source rejection before I/O.
- [x] 5.5 Give configured routers non-owning Subscriptions access and break Node's strong owner back-reference in the existing evaluator; verify owner upgrades do not survive async waits, shared-node behavior remains intact, and both idle and active discovery graphs release without cycles.
- [x] 5.6 Enforce router-value -> wake -> engine-reread -> Route publication without cross-owner work under locks; verify coalesced route/completion updates, reentrant observers, close-during-start and obsolete updates after replacement.
- [x] 5.7 Make final Route release end each router request and its support claims; verify initial and post-EOSE cleanup, unrelated shared consumers surviving, and engine/router shutdown completing actual task/resource destruction.

## 6. Integrate consumers and remove router-reason persistence

- [x] 6.1 Assemble one initially unconfigured engine, Publications, Subscriptions and weakly linked routers, then install once and activate waiting requests; verify recovered routed publications wait without fallback before installation, both consumers share the engine, and shutdown during installation releases prepared work.
- [x] 6.2 Migrate Publications and Subscriptions to direct engine use; delete PublicationRoutes, PublicationRouting, the old Subscriptions route executor/registry and obsolete query-declaration adapters; verify routed reads/publications work without Fava runtime callbacks while the evaluator, pending projections and accepted-publication links remain in Subscriptions.
- [x] 6.3 Remove router enumeration/reason fields from consumer Route observations and the unused reason-derived read-demand flag; verify installing an unfamiliar router requires no consumer or storage changes and source/provider semantics remain intact.
- [x] 6.4 Remove AcquiredDestination reasons, its accessor, merge-only updates and Publications' DestinationReason import; accept optional legacy numeric reason fields only in the private decoder and omit them in new writes; verify all old 0-4 fixtures plus new reason-free records round-trip with identical IDs, relay sets and delivery states.
- [x] 6.5 Prove the lazy codec migration with real Redb open/ordinary commit/reopen and failed/indeterminate commit witnesses; verify opening alone does not rewrite the ledger, accepted/stopped deliveries do not replay, and document backup-based downgrade rather than promising old-binary compatibility.
- [x] 6.6 Update the relay-query-routing-explorer to display selected relay/filter assignments and actual query/source results; remove router-count/order/reason assertions and reason/attribution output, and verify controlled engine tests prove fallback timing without inspecting Publications storage or relying on sleeps.

## 7. Prove the completed foundation

- [x] 7.1 Check the exact delete/keep table in design.md against public APIs and consumers; verify named deletions are gone while read/document/materialization/condition types remain, with only the specified destination-reason codec migration and no catch-all type cleanup.
- [x] 7.2 Migrate remaining facade entry points, direct-owner examples and build declarations; verify Fava only constructs, delegates and composes shutdown, and unsigned routed publications work without it.
- [x] 7.3 Reconcile architecture docs, OWN-11 disposition and Pad with the implemented owner graph; verify docs explicitly supersede pure-router/Subscriptions-owned routing and unresolved publication fallback, distinguish unchanged delivery uncertainty policy, and require neither query extraction nor the deleted attachment.
- [x] 7.4 Run stable-source workspace Nextest/doctests, strict Clippy, fmt, build parity, diff checks and declared real-fixture Bazel gates; record source revision, results and any untested external relay behavior.
- [x] 7.5 Prove shutdown with readable immutable results and immediate Redb reopen, including legacy accepted/stopped/waiting fixtures and a negative control retaining an independent store owner; verify actual resource-drop acknowledgments rather than sleeps.

## 8. Scoped-context follow-up

- [x] 8.1 Deliver the follow-up contract from design.md section 8 with the nested follows/kind-0 example, immutable whole-graph inheritance and the remaining account/cache/relay decisions; verify this change adds no scope runtime, cache/relay flags or competing scope vocabularies.
