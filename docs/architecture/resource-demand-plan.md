# Resource demand implementation plan

> **Historical.** This plan records the design before streaming subscriptions.
> That transition is archived in
> [`2026-09-11-streaming-subscriptions`](../../openspec/changes/archive/2026-09-11-streaming-subscriptions/proposal.md).
> The current event-level design is in [subscriptions](subscriptions.md), with
> resource lifetime in [resource demand and ownership](resource-demand.md).

Status: milestones 1–6 and direct resource composition implemented. OWN-04–OWN-11
are closed on ownership criteria. [OWN-11](issues/publication-uncertainty-authority.md)
retains the existing uncertainty policy under the correct Publications owner.
Contract: [resource demand and ownership](resource-demand.md). Tracker:
[OWN-04–OWN-10](issues/README.md). Settled input: routed-REQ Pad revision 14,
`fava2/2026-09-routed-req-resource-ownership`. This repository plan and its linked
issues are the execution/evidence tracker; the Pad remains the design discussion.
Pad revisions 16–30 also reconcile baseline wording, consumer/provider identity,
bounded selection, shared reads, fixed grouping deadlines and release/AUTH/shutdown contracts; they do
not mark the whole implementation complete.

## Final integrated acceptance

Runtime commits: `380716b` shared connections, `3e38315` shared Redb reads, and
`04df027` the dependency-coherent routing/grouping/withdrawal/shutdown integration.
The last commit contains the exact frozen runtime/test/build inputs tested below;
subsequent documentation edits do not change them.

- `tools/cargow nextest run --workspace --all-targets --locked --offline --no-fail-fast`:
  **283/283**, 52 binaries, zero skipped; run
  `bac7c61b-979e-4780-84db-d9513ddcea53`.
- `tools/cargow test --workspace --doc --locked --offline`: **6/6**.
- Workspace strict Clippy (`-D warnings`), `fmt --check`, build parity and
  `git diff --check`: passed. Parity includes 20 production crates, all nine E2E
  apps and declared fixtures. Existing sqlx-core future-incompatibility notice remains.
- `tools/bazelw test //:all --nocache_test_results --repository_disable_download`:
  **38/38**, invocation `dc506e4b-64d5-4111-99be-6305d394230a`.

Cargo's 208-input source/build manifest matched before/after both commands,
SHA256 `ecadf255c71c156d6a3efac89773f66fe30dd7a60336889fa4ecc8a3cc10626c`.
Bazel's source/build/script digest matched before/after,
`0adb5f660e09c57fcd79681d96da362f2e0b10f4b5fd732f3f26f9d35128ac7a`,
2026-09-10 06:17:24–06:17:54 UTC. Declared local fixture binaries were prepared and
resolved explicitly; optional external relay endpoints were disabled. These are
real local fixture/E2E runs, not public-relay deployment verification.

### Closure evidence by responsibility

| Issue | Concrete acceptance witnesses |
| --- | --- |
| OWN-04 | `fava-subscriptions/tests/admission.rs`: stale-before-physical-acquisition, close during delayed evaluation, and admitted old REQ withdrawn after discarded projection. All three passed 60/60 stress executions; independent proof review passed. Route tests cover failed preparation, supersession, reentry and close. Retained tests cover newly discovered input's lost wake. |
| OWN-05 | Relay tests share two REQs and a send, release independent claims, join pending connect and original backoff deadline, cancel final demand, isolate ambiguous send identities, and expose bounded overflow. Shutdown tests witness actual task/transport destruction. |
| OWN-06 | Controlled 5-ms/20-ms/offline/5-second grouping, covering reuse, immutable sent filters, held REQ-before-CLOSE; real Alice/Carol cache with Alice-only occurrence-qualified late result; terminal no-reopen and fresh execution identity. Public Fava replacement preserves another Alice consumer and exact cleanup, including 20 repeat runs. |
| OWN-07 | Public Fava loopback trace: cache before handshake, exact author fragments, grouped 10002 support, successful-empty fallback, later ordinary route plus positively observed live fallback, and final cleanup. Ordinary/failure/empty explorer cases and all reactive-feed stages pass. |
| OWN-08 | Real Redb acceptance/AUTH jobs hold completion Pending; after completion and final independent owner release, both stores reopen immediately without intervening await. Closed views remain readable, durable Waiting survives, and owner-specific task/destructor/admission tests pass. |
| OWN-09 | One connection AUTH exchange; stale challenge/signature and held-write resumption tests; pooled default decline ends live dependents without AUTH/replay, preserves already-Accepted state, and releases the shared socket. Custom consent remains isolated, not silently shareable. |
| OWN-10 | Actual Publications store failure withdraws held send; physical release precedes held completion. Exact ACK-between-check-and-release survives with immutable outcome and owner-drop witnesses. Neighboring same-socket REQ still processes EOSE; UI handle drop preserves durable intent. |

Direct resource composition resolves OWN-11's misplaced authority without
changing its inherited `Unconfirmed -> Stopped` product policy.
The intermediate checkpoints below are historical evidence, not remaining work
or claims that the accepted source is still changing.

## Baseline and direction

Inspected 2026-09-10 at `bdc0d1ee490329a53a1af043223d5340cfe4a379`.
At that baseline, runtime sources were unchanged from `2a39a75`; OWN-01–OWN-03
remain closed with their existing evidence. The initial planning pass ran no
runtime tests; candidate evidence is recorded separately below.

| Baseline source | Required change / removal |
| --- | --- |
| `fava-relays::run_read`, `run_send` each connect and retain AUTH state | One compatible-session owner; remove operation-local socket authorities, not hide pooling inside Transport. |
| `fava-subscriptions::read_id`, `RelayLevels::reconcile` use query identity for wire retention | Keep logical consumer attribution, move physical compatibility/grouping/identity to Relays. |
| `DestinationProposal`, `SelectedDestination`, `Node::read_demand` lose filter assignments | Carry attributed relay/filter fragments; remove relay-by-original-filter expansion. |
| `Node::recompute` mixes derivation and demand admission | Separate result evaluation from generation-safe retained acquisition; reduce/replace the bundled private `Node`, not rename it. |
| `fava::start_delivery_attachment` only starts sends | Reconcile disappearing demand and separate active claims from terminal outcome retention. |
| `Events::current` -> `RedbEventStore::read` fully decodes every read | Shared immutable Events-owned payload reads; remove repeated per-query full materialization. |
| `Fava::shutdown`, `Relays::shutdown` request cancellation only | Explicit completion witnesses for owned tasks and resources. |

No second query executor, app-facing pool, router pipeline DSL, generic demand
framework, compatibility alias, or duplicate accepted-event cache is required.
Crate splitting is justified by a real ownership/dependency boundary, not file
size. Execution flows registry/pool -> single-relay owner -> transport I/O;
the pool never becomes another owner of that relay's socket state. Rust dependency
direction differs: the concrete WebSocket adapter depends on the relay-owned
`Transport` contract, while assembly injects that adapter into the relay owner.

Historical implementation checkpoint before direct resource composition: shared connection ownership is committed in
`380716b`; the peer-found AUTH resumption defect now has failing-before,
passing-after read/send regressions. REQ grouping and attributed routing have
focused composed proof; logical-input liveness and stable workspace acceptance
remain open. Publication withdrawal's peer-found terminal-fact release race is
fixed in the candidate with a controlled same-socket release witness
([OWN-10 evidence](issues/publication-demand-withdrawal.md#candidate-and-focused-evidence)),
not whole-foundation closure. Shared Events reads passed peer review and is committed in `3e38315`;
the remaining current-read index/metadata copying is explicitly not eliminated.

## Milestone ladder

Each row is an independently reviewable outcome; implementation can use smaller
PRs only if each removes its superseded path. Preserve existing public semantics
except the intentional sharing, grouping and additive-routing changes stated here.

```text
1 Shared connection ownership -> 2 Relay REQ aggregation -> 3 Routed acquisition
          |                             |                         |
          +-----------------------------+-------------------------+-> 6 Release proof
4 Publication withdrawal (parallel) -------------------------------+
5 Shared Events reads (parallel; coordinate Subscriptions edits) ---+
```

| Milestone | Scope and ownership | Public behavior that proves it | Stop point / exclusions |
| --- | --- | --- | --- |
| **1. Shared connection ownership** — OWN-05/09 | `fava-relays` and transport boundary: register generic demand before effects, one compatible pending/ready session, independent operation state, connection-scoped AUTH and dispatch. Remove duplicated read/send connect/retry authorities. | Two independent REQs and a different-event send share one compatible connection. First demand starts connect immediately. Completing/releasing one leaves others live. Final demand cancels connect/backoff or releases the session; late success does not revive work. | Ship without REQ merging if operation isolation, AUTH and reply attribution remain correct. Do not claim OWN-05/09 closed until their full criteria pass. |
| **2. Per-relay REQ aggregation** — OWN-06 | Relays owns independent registrations, active coverage, pending author union, original deadline, immutable sent filters and ordered CLOSE. Subscriptions retains claims, not physical keys. | Connected Alice at 0 and Bob at 5 ms -> one REQ at the illustrative 20-ms deadline. Disconnected -> connect starts at 0, send when due and ready. Bob at 5 s -> a second REQ on the same socket. Alice joins Alice/Carol without new wire work. First release preserves group; final release CLOSEs it. | Preserve narrow results, source qualification and provider-attributed history. No general overlap solver or active-filter rewriting. |
| **3. Additive routed acquisition and logical separation** — OWN-04/07 | `fava-routing`, built-in routers and `fava-subscriptions`: per-portion assignments/discovery, bounded selection, generation-safe accumulated claims, local result derivation separate from acquisition. Remove request-wide fragment reconstruction and preference-driven withdrawal. | One app Alice/Bob query: cached Alice results while offline; Alice route can start before EOSE; Bob fallback only after relevant ordinary initial checks; later Bob route adds a REQ while fallback stays. Final logical release cleans all claims. Controlled stale input/close rejects unadmitted work. | Same executor for app/support queries, explicit-relay bypass and publication routing preserved. Keep native limited filters indivisible. No app-side fragmentation. |
| **4. Publication demand withdrawal** — OWN-10, parallel | Historical slice: remove the `fava` attachment and `PublicationsSnapshot::send_demand`; Publications retains `RelaySend` resources directly while storing terminal facts separately. | Actual Publications store failure removes demand while a controlled send is held; active claim releases. Withdrawal/terminal race preserves exact event/relay/publication outcome and does not restart work. An unrelated read survives. | No new publication cancellation API or pool-owned abandonment policy. Durable intent survives a dropped UI view. |
| **5. Shared Events reads** — foundation companion | `fava-events`, Redb store and query read boundary: choose one coherent immutable read/payload mechanism under Events. Logical results retain membership and source metadata, not duplicate event caches. | Through real Redb-backed public queries, equal observers and distinct overlapping Alice/Alice-Bob queries reuse the selected payload/read layer. Count decoding/allocation separately from metadata; retained old snapshots remain valid through replacement/deletion/expiry. | No change to accepted truth, occurrence semantics or durable failure outcomes. State bounded residency and old-snapshot lifetime; no unbounded interning table. |
| **6. Composed release and acceptance** — OWN-08 plus cross-milestone proof | Every owner and `fava` assembly: admission stop, demand withdrawal, ordered cleanup, task completion and dependency release. Delete obsolete shutdown assumptions and update implemented-stage docs. | Bounded public completion proves tasks/resources released; real Redb reopens immediately with no external backend owner, sleep/yield workaround or lost durable intent. Retained final snapshots remain readable. Full Alice/Bob wire trace and shared publication/auth interactions pass. | Whole objective remains open until all contract rows and OWN criteria have adequate evidence; green isolated-operation tests are insufficient. |

### First executable slice

Start milestone 1 now inside the existing Relays boundary. Retained read/send
operations acquire generic connection claims; a single relay-session owner
alone performs physical connect, receive dispatch, retry and teardown. Keep
operation outcomes and cancellation separate. Introduce only the internal seam
needed to remove the old connection authorities, not a second public runtime.

Compatibility must be explicit before sharing. Arbitrary `AuthenticationPolicy`
must not become shareable merely because URL or `required_account` matches.
An explicitly non-authenticating profile can pool; unknown consent stays isolated
until the boundary represents it. Every physical session, including isolated
ones, uses the same connection owner path. Install expected AUTH identity before
write; old challenges/signatures/ACKs cannot affect a replacement session.
`Fava::new` must explicitly construct the default non-authenticating path; preserve
the custom constructor's opaque-policy isolation without downcasts or a public
pooling flag.

Independent delivery episodes for the same event cannot share a connection's
ambiguous event-ID-only OK correlation, including sequential reuse after an old
episode. Isolate those sessions unless a separate shared-delivery contract is
explicitly designed. Timer-based zero-demand retention and lookup restricted
to pending connections do not fulfill retained lifetime and active coverage.
Per-session send-ID history is finite. At capacity the session stops accepting
new sends while its existing reads/work continue; later sends acquire another
compatible session. Never evict a used ID or disconnect retained work merely to
reset that history.

Intentional send-policy correction: connect failures before EVENT writing may
retry; after write submission, write failure or connection interruption ends
Unconfirmed. `TransportError` cannot prove zero transmitted bytes. Both notification
orders must agree; completed-write/lost-ACK work is never replayed by connection
recovery. This replaces the baseline's write-error retry branch.

### Initial routing and shared-read policies

REQ grouping starts with a 20-ms engineering default, not a user-prescribed value.
The original deadline seals filters even while offline. Covered late demand may
attach to that provider; uncovered late demand gets another group. Connectivity
starts immediately and knows neither filters nor grouping deadlines.

Routed reads select up to two deterministic candidates per exact portion, with
separate lifetime budgets of two ordinary and two fallback acquisitions. Retain
acquired mode and reuse identical claims. Fallback cannot exhaust the capacity
needed by later ordinary discovery. Once its mode's budget fills, later preference
churn does not acquire more; explicit logical-request replacement starts a new
scope. These are engineering defaults, not user-selected numerical requirements.
Publication selection remains unchanged.

The Redb store clone family retains one current committed decoded Events level.
Successful transactions install the Events-produced next level and preserve
unchanged payload references; NoChange and proven NotCommitted preserve the
current proven level. Indeterminate invalidates it before a durable reread.
Old immutable snapshots do not retain the store. There is no second Events cache
or global intern table. One retained current level does not bound persisted event
history; metadata/index copying remains separately measurable.

## Proof and ratchets

Use real public methods with controlled transport/store/signing witnesses,
explicit barriers, write acknowledgements and drop/completion witnesses. Advance
a controlled clock for grouping/retry; elapsed sleeps are not ordering proof.
Integrate regressions into the ordinary Cargo/Nextest and Bazel targets.

| Ratchet | Baseline | Required evidence |
| --- | --- | --- |
| Connection policy locations | Separate `run_read` / `run_send` authorities | One production connection owner path, including isolated compatibility classes. |
| Physical REQ identity | Query-derived `read_id` governs retained operations | Different logical IDs share compatible physical work with independent release. |
| Route fragment fidelity | Destination × original-filter expansion | Exact selected author fragment on each wire; no alternate expansion path. |
| Demand lifetime | Router preference replacement; start-only publication attachment | Additive query acquisitions and two-way publication demand reconciliation. |
| Payload/read duplication | Redb full decode per `read`; no allocation benchmark yet | Real backend measurement and public overlapping-query sharing witness. |
| Release | Cancellation request, no composed completion guarantee | Joined task/resource witnesses and immediate real-backend reopen. |

Record source revision, exact command, exercised scenario and result. Run focused
tests, formatting, Clippy and build parity for each slice; run the documented
workspace Nextest, doctest and uncached Bazel gates on a stable source interval
before broad closure. Never weaken old acceptance tests to make sharing pass.
Metrics above are architectural counts; LOC totals alone cannot prove improvement.

### Shared Events reads: verified slice

Commit `3e38315`, independently reviewed. In the retained real-Redb overlap
scenario, full decodes fell from 39 to 1 and distinct simultaneously retained
Alice payload allocations from 34 to 1. These are scenario counts, not a general
allocation benchmark. Query membership, indexes and occurrence metadata still
clone; the current canonical level grows with persisted event history.

- `tools/cargow nextest run -p fava-events -p fava-subscriptions`, plus the two
  Event-store crates that backed this historical slice and have since been
  deleted in favor of `SqliteEventStore` (`event-ingest-matching` task 4.1):
  55/55, run `141abeda-0b7a-4af2-b5e4-816d67dcd890`.
- Strict Clippy (`-D warnings`, `--all-targets --no-deps`) on the (now-deleted)
  Redb-backed Event-store crate: passed.
- `tools/cargow test -p fava-events --doc`, plus the doctests of that
  now-deleted Redb-backed Event-store crate: passed.
- Bazel test of that now-deleted Redb-backed Event-store crate's `:tests`
  target: 8/8, invocation `61bc633f-4d16-4c1b-9770-1a5ab45953c5`.
- Formatting, diff and build-parity checks passed. Peer rerun: Redb Nextest 8/8,
  run `2588b2a5-0008-45e0-9954-c84e76615c75`.

Coverage includes store-clone/direct-transaction coherence, shared replacements,
old snapshots through occurrence/replacement/deletion/expiry, reopen with retained
values, and actual FileBackend sync failure invalidating the read level before a
fresh decode matching raw durable state. No global cache, Events API change or
per-query payload store was added. This is not whole-Fava shutdown proof.

### Shared connections: verified first slice

Commit `380716b` removes the separate read/send connect authorities. Explicit
no-auth work shares compatible sessions; opaque custom policy remains isolated
through the same owner. Session AUTH and operation resumption stay separate.
Controlled held-original-write/AUTH-success schedules failed before the peer fix
and now pass for REQ and EVENT, including a newer rejection during replay.

- Relay Nextest: 35/35, run `15c9ed64-93ac-41ef-be63-ff30e88ad7a7`.
- Strict scoped Clippy, formatting/diff checks and doctests passed.
- Uncached Bazel relay target passed, invocation
  `28da3940-31e9-4526-b3d9-4ce242c7964b`.

This commit does not include REQ grouping, composed shutdown, or the concurrent
Fava assembly changes. M2 must remove inferred CLOSE policy from connectivity:
the REQ owner supplies a finalizer; connectivity only orders that write or tears
down a zero-demand socket. OWN-05/09 remain open for composed acceptance.

### Composed shutdown: selected contract, implementation in progress

Each owner exposes one `shutdown(&self) -> impl Future<Output = ()> + Send + 'static`.
Calling stops admission synchronously; awaiting completes after tracked work and
its destructors finish. The future does not borrow the caller. Fava composes its
attachment, child owners and actual blocking acceptance/signing jobs, not merely
the cancelable async wrappers awaiting them. Preserve existing failure facts and
durable intent; repeated shutdown is safe.

Use private `tokio-util` 0.7.19 task tracking. Its close operation does not prevent
new spawn: the existing owner transition gate must linearize registration against
admission stop. Foreign callbacks, notifications and resource drops stay outside
the gate. Replaced waits retire promptly; transport completion follows actual
sink/stream destruction.

Proof retains immutable snapshots/results through shutdown, holds real blocking
work to demonstrate completion is still pending, then releases it and immediately
reopens real Redb files after owner handles drop. Independently retained
Events/Publications/Publication/store owners may still retain a backend; test that
negative control explicitly. No reopen guarantee while those owners remain.

### REQ grouping and relay completion: focused candidate proof

The uncommitted M2 + Relays/transport M6 candidate has source review and focused
proof, not yet integrated acceptance. `req.rs` owns independent consumers and
physical providers, fixed 20-ms pending compilation, active coverage and CLOSE
declaration. `RelayReadState` separates narrow consumer filters from physical
provider identity/filters; processed query response facts carry that provider.
Connectivity no longer infers read CLOSE policy.

- `tools/cargow nextest run -p fava-relays -p fava-queries -p fava-transport-websocket --no-fail-fast`:
  57/57, final run `00deb08b-b7db-4d06-8a48-0704d2d1dac7`.
- `tools/cargow clippy -p fava-relays -p fava-queries -p fava-transport-websocket --all-targets -- -D warnings`: passed.
- Doctests, formatting and diff checks passed.
- `tools/bazelw test //crates/fava-relays:tests //crates/fava-queries:tests //crates/fava-transport-websocket:tests --nocache_test_results`:
  3/3, final invocation `754de9ce-7412-488f-a10f-7cc227ae5258`.

Controlled cases include 5-ms union/original deadline, offline sealing, uncovered
5-second arrival, late covering attachment with old provider EOSE, native limits,
independent release, and held grouped REQ-before-CLOSE ordering. Relay completion
is held pending by a transport close barrier, then witnesses writer/destructor
and injected dependency release with final views retained. Unpolled stop,
concurrent admission, and real WebSocket/TCP release also pass. Whole-Fava Redb
evidence is below; Subscriptions stale-admission/reentry correction remains open.

The final rerun includes an exported-API regression: an external caller obtains
shutdown completion, drops Relays, then awaits. Rust 2024 implicit return-type
capture initially rejected that use despite the `'static` bound; precise capture
now makes the promised owned future usable across the actual crate boundary.

### Composed release: focused candidate proof

The Fava/Events/Publications candidate passes immediate real-Redb reopen after
completion and final independent-owner drop. Closed Subscription/Live and
RelayRead/Live views remain held alongside immutable results. A retained
Publication is the negative control: both databases remain locked until it drops.
No extra await intervenes between completion/owner release and the successful
opens; expected completed destruction is checked nonblockingly.

Separate witnesses hold an actual AUTH signing job and an actual Redb acceptance
job after its async wrapper is canceled. Shutdown cannot report their release
early. Publication signing cannot install a late result after closure; existing
Failed facts and durable waiting delivery survive shutdown/reopen. Replaced expiry
waits are actively retired and their destructor completion is checked immediately.

- `tools/cargow nextest run -p fava-events -p fava-publications -p fava --locked --offline`:
  82/82, run `55eeca40-0670-46d6-89b4-239abd8c28c3`.
- `tools/cargow clippy -p fava-events -p fava-publications -p fava --all-targets --locked --offline --no-deps -- -D warnings`: passed.
- `tools/cargow test -p fava-events -p fava-publications -p fava --doc --locked --offline`:
  3/3; formatting/diff and build parity passed.
- `tools/bazelw test //crates/fava:shutdown_release //crates/fava-events:tests //crates/fava-events:owner_transition_tests //crates/fava-publications:tests //crates/fava-publications:owner_transition_tests //crates/fava:tests //crates/fava:autonomous_relay --nocache_test_results --repository_disable_download`:
  7/7, invocation `6ce666fd-aaae-41b8-bc8f-48a5c87b4586`.
- Independent lifecycle review/rerun: 9/9 selected shutdown/reentry/cancellation
  tests, run `2293f9c0-3652-4da7-aeb0-c054e1aeac13`.

The new `shutdown_release` target is included in root `//:all`. A workspace
compile probe passes, but source is still changing for OWN-04. Neither these
focused passes nor that probe close integrated demand behavior or replace the
required stable-source workspace gates.

### Routed acquisition and composed wire behavior: focused candidate proof

Subscriptions now separates `Node::derive`, `NodeTransition` admission and a
single outside-lock `Node::run_admitted` runner. Existing route handles remain
retained during preparation; a still-current generation installs demand.
`RouteTransition` serializes replacement reservation, commit and close. Failed
replacement resumes the surviving route; obsolete preparation cannot reinstall
closed work. App attach/detach uses retained request facts, and query-derived
replacement preserves route identity.

The unchanged composed fixture exposed self-invalidation: acquiring Outbox
support changed the original captured relay revision and retried support creation
forever. The correction validates the authorizing revision at admission and the
resulting relay level at result projection, rather than requiring global
quiescence. The formerly hanging initial acquisition now completes.

- Subscriptions and routed-read Nextest: 44/44,
  run `d79fc0f7-0a98-48d7-89c2-985224fa97bf`.
- Uncached Subscriptions/routed-read Bazel: 2/2,
  invocation `505af7ad-a5dd-40c3-83a5-dc9cec5588fb`.
- `tools/cargow nextest run -p fava --test resource_demand --no-fail-fast`:
  2/2, run `580e1c78-d285-4522-a098-9f69687582a6`; adding
  `--stress-count 20` passed 40/40 executions, run
  `0348091a-b654-4014-bc87-f637d8e51874`.
- Strict composed-test Clippy passed. Uncached
  `//crates/fava:resource_demand` passed both tests,
  invocation `5b42b9b5-f7b3-4e34-a48f-5f166f0857bc`.

The public-Fava loopback fixture proves cached results before socket handshakes,
exact Alice/Bob fragments, grouped kind-10002 support, EOSE-gated fallback,
later ordinary discovery with a positively witnessed still-live fallback,
independent claim release and exact CLOSEs while unrelated keepers retain the
socket. Controlled app admissions at 5 ms and 5 s prove pending grouping versus
immutable active work. This is not precise operating-system wire timing, an OS
offline toggle, or all-nine external E2E execution.

One further peer finding has a candidate correction: a newly discovered live
input can advance during evaluation before its watcher is installed; rejecting
that evaluation must not consume its only wake and strand the query.
`Node::recompute` now retries rejected evaluations until admission or closure.
The controlled public regression
`newly_discovered_live_input_advanced_during_evaluation_is_retried` passes both
the worker's focused command and an independent locked/offline rerun (1/1 each).
Focused passes above do not close OWN-04.

### Integration acceptance checkpoint

Workers resumed after a service interruption. Runtime/test edits remain
uncommitted; M1 and M5 above are the committed runtime slices. Do not infer a
completed foundation from focused evidence or documentation commits.

After preparing all three declared fixtures, stable workspace Nextest run
`fcd24082-dc7f-470b-901d-869388e0eb38` reported 275/277 passed. Uncached Bazel
`71d85c5b-d483-43d3-8cf8-ffe7ae538787` reported 35/37 targets passed, including
all crate targets. Both failed the same two E2E assertions. Full workspace
doctests passed 6/6; strict workspace Clippy, formatting and build parity passed.
The 207-input Cargo source/build manifest was unchanged before/after, digest
`a28b3fad732acc382fb368aa3ebdd9956a05e693829f0b3d00da2440c7532bc2`.

The E2E failures were obsolete expectations, not failed data delivery:

- Reactive feed had exact expected results, successful source responses and
  replay, but expected two logical discovery demands instead of three after
  Alice/Bob fragmentation. Updating only the exact fragment counts preserves all
  result/source assertions; isolated six-stage E2E passed, Bazel
  `35bc8937-c20a-4f0b-94d0-8f71e2b66241`.
- Routing explorer expected failed discovery to authorize read fallback. It now
  requires unresolved/failed support, an inspectable fallback proposal, no
  selected destination and no fallback event. Ordinary and processed-empty
  assertions remain unchanged; isolated E2E passed, Bazel
  `47d7945e-02b5-4ff3-aa63-8c2f3eded23a`.

Closure review additionally requires interaction witnesses for shared default
AUTH decline, joining an existing connection backoff, broad-provider/narrow-result
history, terminal no-reopen, and one consumer's request replacement while another
retains shared work. These are identified proof gaps, not yet demonstrated runtime
defects. Complete those regressions, freeze, and rerun every gate in
[testing.md](../testing.md). Root `//:all` includes all 37 targets and new tests.
Then commit dependency-coherent changes and audit every OWN-04–OWN-10 criterion.
Candidate-stage architecture docs are updated separately. General authenticated
sharing and future discovery deadline/escalation policy remain explicit exclusions, not
implicit permissions.

The terminal no-reopen witness exposed a remaining identity defect: `read_id`
used only leaf/relay/filter, so a terminal handle from an older logical execution
shadowed a distinct newly admitted query. Claim identity now includes its owning
`Node` query identity, preserving leaf attribution and shared-node execution;
Relays still controls physical provider reuse. The fresh-request test failed
before and passes after, while an unrelated store wake does not reopen the old
terminal claim. Current retained tests pass 16/16, run
`02a9337d-616d-4d37-9b38-0cc0fe4f3ca6`; focused strict Clippy, formatting and
uncached retained Bazel passed (`31317531-b9f3-41b1-8cad-1e0844a85fcf`).
Source/test hashes:
`29ad0388bf5e1887cf5187e9e6305a93ffa23990768963f3ecd501a7d8c16dee` /
`a7bb95b56c06ae52018375c2541b5a64e12b8ffea8fce4a474429947552e5069`.

### Separate publication outcome-policy decision

Review found an inherited boundary mismatch, not an M4 regression:
The former Publications model mapped retained uncertain send endings to a
durable terminal outcome. The pre-composition Fava attachment did the same.
The earlier architecture text saying only AUTH could become Stopped was not
implemented. Local Released is now filtered before recording, but the broader
mapping still makes assembly choose a durable ending from transport uncertainty.

OWN-10's original claim-withdrawal and outcome-retention criteria can be verified
independently. Do not claim those fixes resolve this policy authority issue.
Pad `discussion.md` records the explicit decision pending: preserve that baseline
for separate follow-up, or keep uncertain intent unfinished with retry/abandonment
owned by Publications and no immediate automatic resend. No new durable API or
retry policy is authorized by implication.

## Explicit limits and future extensions

- Claim/group counts scale with retained application demand; no arbitrary global
  admission cap was added. Weak registries prune dead entries on acquisition.
  Network buffers, cleanup and send-identity history have finite bounds and honest
  overflow behavior. Any future claim cap must not evict retained work, delay
  connection demand, extend a deadline or rewrite sent filters.
- Future discovery deadline/escalation policy. The current read rule blocks
  fallback for failed/unfinished ordinary discovery; processed-successful-empty
  permits it. `SupportingWork::Observed` alone is not proof.
- General authenticated sharing consent. Registry, connection and REQ ownership
  are separated inside `fava-relays`; extra crate packaging is not required.
  Unknown compatibility cannot silently gain sharing.
- `Node` retains logical execution with separate admission/reconciliation
  transitions; it has no physical grouping authority. Remaining index/metadata
  copying is a measured optimization question, not duplicate event ownership.

These extensions are not silently enabled by this implementation. OWN-11's
ownership defect is closed: Publications now owns the unchanged uncertainty
policy. Changing that product policy remains an explicit follow-up, not unfinished
resource-composition work.
