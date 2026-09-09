# app API implementation plan

**construction feasibility independently verified; production adoption deferred.** four tests passed, including actual event publication and typed reads through all four memory/Redb store pairings; locked offline Clippy and formatting passed on unchanged source. the four foundations and all nine E2E apps retain their accepted results, which do not establish owner-transition safety. the earlier integration proposal below remains disputed; neither its unchecked tasks nor its old names are a backlog to execute blindly.

the user-approved resource model is [resource demand and ownership](docs/architecture/resource-demand.md). treat it as the architectural target, not a claim that shared connections, compatible REQ sharing or routed filter fragments already exist. the current transition correction must support that model; broader adoption is tracked separately in `fava2.plan-resource-demand-adoption`.

## verified construction feasibility

an app chooses its stores and routers without assembling Fava's internal owners or carrying backend types through its code.

the current `Fava<P, S, C>` constructor takes already-built Accounts, Events and Publications. this is a concrete construction burden, independent of the unresolved pending-result and publication-retirement policies. preserve accepted app behavior and ownership boundaries, not unsafe transition mechanics. do not replace existing owners with façade-owned copies.

1. check feasibility in the isolated `spikes/app-construction/` workspace against actual memory and Redb stores, current owners and typed queries/publications.
2. test private erasure at storage/clock boundaries. preserve the full `EventStore::transact<T>` contract: borrowed or non-Send results and closures remain valid; backend errors need not implement Clone, Debug or `std::error::Error`. retain abort versus indeterminate outcomes.
3. expose any public signature leaks and describe dispatch, allocation and migration costs. do not hide adapters behind a new app registration exercise or fabricate handles to obtain a green compiler result.
4. keep production adoption a separate decision. OWN-01 through OWN-03 now meet the original audit's closure criteria; the construction spike still establishes feasibility, not an approved construction signature, consumer migration or whole-Fava lifecycle guarantee.

the production transition correction is accepted against OWN-01 through OWN-03: complete state installation precedes unlocked notification and signer retirement; publication admission freezes after an indeterminate commit; Events acceptance executes outside Publications serialization and its returning result is validated. successful storage results carry installed revision/expiry metadata, and expiry errors report stored truth without silently restarting work.

ten original public-API regressions and four Events error regressions failed before correction; a fifteenth case exposed a candidate-only expiry-policy mistake. all fifteen now run in ordinary owner-crate tests, with independently reviewed assertion parity. the default workspace nextest run, Cargo doctests, formatting, Clippy and build parity passed, followed by 35/35 uncached Bazel targets including all nine apps and the shared fixture-safety checks. the lifecycle example now waits for actual Events revisions and independently proves that relay progress may wake a subscription without changing its records; the earlier global-silence assertion was not a valid subscription guarantee.

the [original ten-issue audit](docs/architecture/issues/README.md) is the closure reference. OWN-01..03 are closed after the missing failure/closure, controlled admission and repeated-acceptance checks were added. the broader payload review also reproduced and corrected direct routing-policy and retained-route retirement bugs. `7d2b51d`, `4b1936a` and `2a39a75` contain the final additional tests/corrections; historical before proofs are preserved in Git. the earlier narrower closure was premature, not erased by later passing results. OWN-04..10 remain unimplemented by this work.

the runtime correction is committed in `5eb8bfb`, shared native test defaults in `e0ee1e6`, normal regression integration in `7cc72f2`, and ordinary fixture-safety coverage in `d89425b`. use the [ordinary testing workflow](docs/testing.md), not private acceptance scripts. prior failed runs and historical research remain preserved; these passing checks add no shutdown-completion, automatic healing, resource-sharing or performance guarantee.

owned defects: `fava2.make-owner-notifications-safe-to-reenter`, `fava2.serialize-publication-admission-and-fail`, and `fava2.release-publications-lock-before-events`. subscription demand ordering remains a queued investigation; shutdown completion requires an explicit resource-release decision. shared private AUTH states remain a later candidate, not a demonstrated defect or an approved framework. these follow-ups are separately tracked, not silently included in the current fix.

construction verification: `/Users/pablofernandez/.pi/architect/delivery-records/fava2/app-construction/20260909T075156Z/`. transition before-fix verification: `/Users/pablofernandez/.pi/architect/delivery-records/fava2/owner-transitions/positive-before-parent-20260909T122609Z/`. audit: `/Users/pablofernandez/.agents/home/juno-codex/research/fava2/2026-09-09-transition-audit/index.md`.

this feasibility work does not settle builder field names, rename sessions, alter signing or pending-query semantics, introduce completion/removal policy, resume performance work, or promise whole-Fava shutdown/reopen. examples in the spike are illustrative, not an approved replacement API.

## remaining design work

- reconcile session/login vocabulary and operation-specific signer support with the actual author-capture and unavailable-signer behavior already proved.
- decide scopes and pending-result composition without losing public unsigned-pending visibility or feeding unsigned drafts into accepted-value transformations.
- decide publication retirement, interruption and reopen semantics before introducing automatic completion or queue removal.
- assess recent-check reuse separately; it is not a prerequisite for construction or permission to resume the frozen performance investigation.
- reassess the old Mosaico integration milestone against current user intent before restarting it. the stale Accounts Tracker slice has been reconciled as done; the historical Mosaico integration item is dormant, not delivered or cancelled.

## earlier integration proposal — requires reconciliation

implement one app-facing contract over one retained query path, without adding app-side routing, storage or recovery plumbing.

the following proposal predates the completed foundations and nine-app integration. some work it describes is already delivered, while other choices remain unresolved in `API-CONTRACT-PROPOSAL.md`. `unify-query-routing-lifecycle` is superseded planning, not a second implementation to run alongside the delivered primitives.

## decisions to approve with this plan

1. complete-value scope replacement, the default table, the `from_stores` spelling, and explicit-only origin restrictions.
2. match pending publications only on known constrained fields; use committed intended-destination overlap for relay-restricted pending eligibility.
3. exact-filter reuse, including limited filters, separated from conservative broader containment; no inferred broader coverage through known limits or extensions, no reuse of explicitly truncated responses, and finite weighted retention without a cooldown guarantee.
4. successful current discovery before automatic completion; revision-checked cutoff, durable removal, explicit resume, and visible commit uncertainty.
5. three independently observable crypto operations; unknown versus unsupported signing admission; one registered session/signing binding per public key, deliberately replaceable through re-login.

these are new proposed choices. scopes, reactive composition, captured authors, local-first publishing, one completion function, and shutdown/reopen rather than in-place store repair were already recorded directions. compiler-checked prototype names are not automatically approved merely because they compiled.

## existing OpenSpec revision preview

use the existing concrete artifact paths returned by `openspec status --change unify-query-routing-lifecycle --json`. after approval, revise them together; do not mark existing implementation tasks done from spike results.

| artifact | proposed revision | why |
| --- | --- | --- |
| `proposal.md` | state the agreed app-facing forms and the intended breaking cutover; preserve the core single-executor goal. distinguish app-owned session persistence and unchanged signer backends from the public session/operation API work below. | the current exclusions say no new account/signing APIs, while the full app contract includes them; that scope difference must not be hidden. |
| `design.md` | replace public `current()`/`subscribe_changes()` with `snapshot()`/`live()`; define immutable scope capture, pending-capable subscription snapshots, reuse decisions, routing completion, publication cutoff and failure recovery. keep accepted query values independent of publication handles. | current observation vocabulary and separate pending presentation no longer describe the proposed app contract. internal derived records are not app-constructed handles. |
| `specs/unified-query-routing-lifecycle/spec.md` | revise explicit-empty acquisition and restricted pending requirements; add scope independence, store-disabled attachment membership, recent-check coverage, publication admission, default completion, removal, resume and cutoff scenarios. | it currently permits an empty publication relay set and categorically excludes unsigned pending items under occurrence restrictions. those are actual conflicts, not merely missing method names. |
| `specs/retained-relay-work/spec.md` | preserve autonomous I/O, readable outcomes, authentication isolation and cancellation; align observation names and exact session choice; cover stale work after publication cutoff and acceptance-before-EOSE ordering. | network work must uphold the same public observation and failure rules without absorbing publication policy. |
| `tasks.md` | replace outdated names and acceptance cases, add the missing app-contract tests, and order integration around the ownership boundaries below. | current task 3.4 explicitly mandates the superseded observation methods; tasks 5.1 and related scenarios still allow empty explicit publication destinations. |

scope decision: keep `unify-query-routing-lifecycle` responsible for shared query/routing/relay execution and publication integration, including admission outcomes, waiting on signing availability, removal and resume. a proposed follow-on change named `app-session-operations` owns public operation inspection, direct crypto method signatures, session re-login/logout binding rules and their adapters to existing signer backends. the first change consumes signing outcomes; the second exposes and binds them for the app. both conform to this one contract and must pass the combined app acceptance cases before cutover. the stages below are implementation order, not independently shippable intermediate APIs. no new OpenSpec change or artifact is created by this plan.

## implementation sequence and acceptance

### 1. establish the public vocabulary and dependency boundary

- preserve non-generic app-facing `Fava`, grouped routers/stores/auth policies, explicit `Scope`, ordinary query inputs, and `snapshot()`/`live()`.
- query descriptions and accepted-value operations must not import publication runtime types. pending-capable `QuerySnapshot<T>` and `QueryItem<T>` belong at the retained-subscription boundary that can reference `Publication`.
- keep custom routers, stores, signers and async auth policies possible. private erasure is an implementation technique, not a registration exercise for the app.
- remove old names at the cutover rather than expose both APIs. preserve unrelated dirty work and stored publication identity; a format reset is not a migration.

acceptance: the combined app example works against the real public crates; direct keys, live session inputs and follows queries retain distinct meanings. ordinary callers need no public projection/scalar machinery or boxed-future signatures.

### 2. implement scoped retained reads

- materialize scope values on query construction; keep nested scopes independent and scope/session view composition orthogonal.
- normalize query descriptions while preserving explicit-empty inputs as match-none where appropriate; validate acquisition only at the operation boundary.
- share underlying evaluation and relay work without conflating attachment-specific store-disabled membership.
- make live attachment, snapshots, clone/drop, explicit resume of failed acquisition, and shutdown obey the same observation rules. router discovery uses that same resume operation. no callback or watch history becomes the source of truth.

acceptance: default and local-only reads, replacement scopes, empty relay sets, missing selected sessions, typed empty author inputs, attaching after earlier receipts, independent consumers and closed old handles are all exercised through the public entry point.

### 3. connect pure routing and recent-check reuse

- routing declares supporting queries and calculates destinations; subscriptions retain those queries and the route. supporting reads use the ordinary executor with explicit/non-circular acquisition.
- distinguish pending, successfully finished and failed current discovery. retain contributor attribution and input revisions. accepted discovery values alone select destinations.
- implement exact-check matching separately from broader containment, with bounded retention outside Events' accepted-event truth. an identical limited filter may reuse a check; known effective limits and search/extensions prevent broader coverage. explicit truncation and incompatible authentication do not qualify.
- connection/authentication/input changes signal their dependents. no periodic cache refresh, polling reconciliation or automatic request when an age expires.

acceptance: app/router sharing; failed versus empty discovery; recent-check attachment and input-change decisions; limited/truncated requests; all containment dimensions; eviction; no request under qualified reuse; continued incoming observation without own acquisition.

### 4. integrate actual pending publications

- the publish queue supplies a derived readable pending collection from its own committed state. expose already-owned intended destinations; do not introduce another destination lookup.
- subscriptions match known fields and intersect intended destinations for restricted pending eligibility. do not materialize timestamps merely to satisfy a query.
- preserve publication identity across signing and Events acceptance, and merge by the fixed candidate ID so notification ordering cannot display duplicates.

acceptance: offline kind/author queries show unsigned work; unknown timestamp/ID predicates do not; intended overlap changes eligibility without fabricated receipt; pending follows do not change routing or accepted author inputs; delayed/reordered owner notifications do not duplicate an item.

### 5. implement publication admission, cutoff and recovery

- keep the publish queue independent of the subscription runtime. Fava owns each publication's retained routing/delivery attachment; losing that publication's permission ends its execution even if app observers remain.
- commit intent before accepted work progresses, destinations before sends, and delivery outcomes before releasing the retained terminal result needed for that commit.
- evaluate completion against current publication/routing revisions. reserve cutoff before retirement; stale routing, signer or send results cannot start further work or resurrect entries.
- expose queue removal and explicit resume with the contract's meanings. commit persistent stop/resume decisions before renewed work. interrupted prepared signing requires explicit resume of the same candidate, not restoration of a signing request. no generic retry generates a replacement signed event or guesses whether an uncertain admission occurred.
- freeze failed owners, preserve readable uncertainty, and rebuild the graph only after shutdown and store reopen. the build-supplied completion function applies to recovered entries.

acceptance: author capture before polling; exact signed input without a session; fallback progress while discovery waits; automatic one-relay noncompletion; changed/failed discovery; default/custom completion; races among completion, removal, signing, sends and writes; proven abort versus uncertain commit; no republish inferred from absence.

### 6. finish session and crypto operation APIs

this stage belongs to the proposed `app-session-operations` follow-on. publication admission and availability-driven progress remain acceptance requirements of the routing/publication change; this stage supplies their app-facing inspection, action and session-binding APIs.

- expose the three named operation states and direct ephemeral calls over existing signer backends. do not invent new signer protocols or a generic capability registry.
- implement readonly, unknown, unavailable and rejected outcomes at the correct admission boundary. wait on availability signals for already-admitted work.
- preserve one signing binding per identity, deliberate re-login replacement and app-owned session restoration; selection changes never retarget queued authors.
- retain ordered asynchronous authentication decisions and explicit session choice. NIP-42 signing neither enqueues publications nor inserts authentication events into Events.

acceptance: operation-specific support/availability, user rejection without automatic reprompt, logout/re-login, restored author access, exact signed candidate preservation, async policy ordering, and signature/content verification failures.

### 7. verify the whole app and cut over

run an app using only the public API with a real local relay fixture and real stores. demonstrate session switching, independently scoped follows/feed queries, offline unsigned publishing, signer reconnection, authentication on one relay without stopping others, queue inspection/removal, and shutdown/reopen with unresolved work.

verify all affected Cargo/Bazel consumers and update canonical API/architecture documents only after the contract and artifact revisions are approved. remove obsolete names, duplicate execution paths and compatibility aliases with a repository-wide search. implementation tests must enforce this contract rather than merely preserve old behavior.

this stage is functional integration, not another broad performance investigation. redb acceptance performance remains a separate concern unless investigation shows that a contract forces the costly behavior.

## known costs and limits

- the cutover changes callers and examples; no compatibility layer hides that migration cost.
- receipt membership, pending matching and retained source snapshots consume memory/work. ownership and lifetimes must be explicit; payload duplication and execution cost are implementation questions, not reasons to add public plumbing.
- strict successful-discovery completion can retain partly delivered publications after discovery failure. the app can inspect, resume or remove them; it cannot silently call them completed.
- conservative pending matching can omit a draft from a time/ID-filtered view until those fields are fixed.
- one signing binding per identity declines simultaneous alternative signer selection for that identity; different identities can still act concurrently.
- recent-check reuse is an optimization, not completeness, minimum retention, or a guaranteed interval between requests.

## status

the current request to plan and advance the remaining work starts the bounded construction feasibility milestone above. whole-app integration still requires a coherent reviewed contract; no other deferred choice is silently settled by that request. the foundations and nine-app delivery remain accepted. do not reapply the old monolithic change or treat its obsolete implementation sequence as current work.
