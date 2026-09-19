# API performance stress-test plan

Bounded plan for exposing hidden costs in the converged API before they become
structural debt. Each workload targets a real mechanism already present in the
implementation or proposed in the combined API-contract spike; type-only mocks
are insufficient because the costs live in cloning, indexing, matching, and
contention.

## Real mechanisms available now

these mechanisms were found in the current working checkout, which contains uncommitted changes. not every mechanism below is publicly callable; the reviewed execution constraints below distinguish public measurements from unavailable internal counters:

| mechanism | crate | what it does |
|---|---|---|
| `EventsSnapshot` clone + `rebuild_indexes` | `fava-events` | full-snapshot clone on every `decide_accept`; index rebuild is O(N) visible events |
| `EventStore::transact` decision closure | `fava-events` | called inside a `Mutex` serialization guard |
| `EventsSnapshot::query` (indexed vs full-scan) | `fava-events` | filter evaluation over BTreeMap indexes |
| `encode_events_snapshot` / `decode_events_snapshot` | `fava-events` | JSON serde round-trip of the complete level |
| `Subscriptions::consume_change` fan-out | `fava-subscriptions` | per-change: reads one snapshot, selects candidate subscriptions, re-evaluates each |
| `evaluate` / `evaluate_closed` | `fava-subscriptions` | full filter evaluation per retained subscription |
| publication-level refresh + subscription evaluation | `fava-subscriptions` | maps retained publication Events to `EventRecord`, merges them into the one result level, and re-evaluates affected subscriptions |
| `Registry::candidates` change-narrowing | `fava-subscriptions` | narrows which subscriptions re-evaluate after a change, via by_id / by_author / by_kind indexes |
| `ClosedNode` reactive evaluation | `fava-subscriptions` | `evaluate_values` + `evaluate_family` tree walk, potentially recursive |
| `sync_closed_demand` selection reconciliation | `fava-subscriptions` | diff wanted vs existing selections, open/replace routes |
| redb `EventStore` read/transact | `fava-event-store-redb` | full-blob read and atomic replace of the serialized snapshot |

## Mechanisms needing a small isolated spike

These are proposed in the converged API but have no exercisable production
mechanism yet:

| mechanism | why it matters | spike required |
|---|---|---|
| `Scope` construction and cloning | every `scoped()` call clones a `Scope`, every `Query<T>` carries one; at scale a feed page may construct hundreds | cost spike: measure `Scope::clone` and `Query<Event>` construction at scale vs reuse |
| `Live<T>` snapshot representation | the combined spike is a type-only placeholder, not the proposed runtime | an optional candidate-representation comparison only; do not report placeholder contention as Fava reactive performance |
| `PublishQueue` snapshot growth | queue `Vec<Publication>` cloned on every `snapshot()` call | cost spike: measure clone cost at 100/1k/10k queued items |
| Recent-check memory budget and eviction | converged API describes a shared bounded cache; no implementation exists | cost spike: prototype a filter-coverage cache, measure insertion/lookup/eviction at scale |

---

## Workloads

### W1. Snapshot clone + index rebuild scaling

**Target cost**: `decide_accept` clones the entire `EventsSnapshot` (line 1064
of fava-events), then calls `rebuild_indexes` which iterates all events to
rebuild `visible`, `global`, `by_author`, `by_kind`, `by_tag`.

**Controlled inputs**:
- N accepted events: 100, 1_000, 5_000, 10_000, 50_000
- mix: 80% kind-1, 10% replaceable (kind-0/kind-3/kind-10002), 10% addressable (kind-30023)
- 3 tags per event average
- single author (worst case for `by_author` index density) and 100 distinct authors

**Counters**:
- end-to-end wall time of public `Events::accept`, including verification, decision, commit, and notification as actually executed; `decide_accept` itself is private and is not the commit
- wall time of `current.clone()` alone
- isolated `rebuild_indexes` time: unavailable through the public API unless a separately approved measurement seam is identified; do not invent a number
- peak RSS delta

**Scaling expectation (proposed budget, not measurement)**:
- clone + rebuild at 10k events < 5ms on a single core
- clone + rebuild at 50k events < 30ms
- these are budgets to verify or invalidate

**Reproducible command**:
```sh
cargo test -p fava-api-perf-spike --test snapshot_scaling -- --nocapture
```

**Implementation notes**: use `fava-events` directly with `MemoryEventStore`.
pre-populate through public operations in a separately measured setup phase, then measure public acceptance of an additional event. report actual stored and visible counts, since replacement affects them differently. repeated acceptance during setup can itself be quadratic; large sizes are opt-in and must not make the default smoke run unbounded. snapshot cloning can be measured directly, but private index rebuilding cannot be presented as an isolated measurement.

---

### W2. Subscription fan-out cost

**Target cost**: `Owner::consume_change` reads one `EventsSnapshot`, calls
`Registry::candidates` to narrow affected subscriptions, then calls `evaluate`
for each candidate. The cost is O(candidates * filter_evaluation).

**Controlled inputs**:
- N retained subscriptions: 1, 10, 50, 100, 500
- subscription shapes: wildcard (all kind-1), author-scoped (1 author), kind-scoped, tag-scoped
- events in store: 1_000 (the evaluation itself is per-subscription, not per-event, but the event count affects `evaluate`)
- one event accepted per measurement (triggers fan-out)

**Counters**:
- wall time from `accept` call to all subscription `signal` wakes completing
- number of subscriptions that actually re-evaluated (candidates vs total)
- wall time of `evaluate` per subscription (sample 10)

**Scaling expectation (proposed budget)**:
- 100 subscriptions, one event change, < 10ms total fan-out
- candidate narrowing should exclude > 80% of non-matching subscriptions

**Reproducible command**:
```sh
cargo test -p fava-api-perf-spike --test subscription_fanout -- --nocapture
```

**Implementation notes**: use `fava-subscriptions` with `MemoryEventStore`. Open
N raw subscriptions with varying `Query` shapes. Accept one event and measure
total time until all relevant subscription revisions advance. The
`Registry::candidates` narrowing is the mechanism under test — verify it
actually skips non-matching subscriptions rather than re-evaluating all.

---

### W3. Query construction: fresh vs cloned

**Target cost**: the converged API constructs queries via `fava.query().kinds([1]).authors([...])`.
Each call creates a new `Query<Event>` with `Scope::default()`, populates kind/author
vectors, and may clone `Live<T>` handles. Compare this against cloning a pre-built query.

**Controlled inputs**:
- query with 0, 1, 5, 20 author branches
- query with 0, 1, 5, 20 kind values
- `Scope` with `None` relays vs `Some(vec![relay; 10])`

**Counters**:
- wall time of fresh `Query` construction
- wall time of `Query::clone`
- allocation count and allocated bytes, only if obtained from an actual allocation counter/profiler; RSS is a separate process-memory measurement, never an approximation of allocation count

**Scaling expectation**:
- fresh construction < 1us per query up to 20 authors
- clone < 500ns for a query with 5 author branches and scope with 5 relays

**Reproducible command**:
```sh
cargo test -p fava-api-perf-spike --test query_construction -- --nocapture
```

**Implementation notes**: use the combined API-contract spike types directly.
Measure in a tight loop (10_000 iterations, divide). This workload is cheap
enough to run without external tooling.

---

### W4. One-event-level publication matching

**Target cost**: a Publications revision is read as `EventRecord` values and
merged with accepted Events into each subscription's single result level. The
work includes refreshing the retained publication level, matching its Events
against the affected requests, and publishing the resulting revisions.

**Controlled inputs**:
- complete signed Events already retained in Publications: 0, 10, 50, 200,
  1_000 (the largest size is opt-in)
- shared wildcard handles: 10, 50
- distinct matching requests: 5, 20, 50
- one warmup Event followed by five measured Events per cell

**Counters**:
- wall time from `Publications::publish(Event)` until the shared request signals,
  or until every distinct request signals
- publication count before and after each cell
- number of handles whose revision advanced
- number of `EventRecord` values in the observed result level

**Scaling expectation (proposed budget)**:
- 200 queued Events × 50 subscriptions < 5ms
- 1_000 queued Events × 50 subscriptions: discover the actual cost shape

**Reproducible command**:
```sh
cargo test --release --manifest-path spikes/api-performance/Cargo.toml --test event_level_matching -- --nocapture --test-threads=1
```

**Implementation notes**: use `fava-subscriptions` + `fava-publications` with
their public operations and a real Event owner. Retain complete signed Events
in Publications, publish the measured Event through the same operation, and
assert that every relevant result exposes the exact Event as an `EventRecord`
with `Source::Local`. Report end-to-end latency; do not claim private matching
or refresh time from that measurement.

---

### W5. Kind-10002 discovery as negative check

**Target cost**: Outbox routing queries kind-10002 (relay list) events as
supporting reads for each routed subscription. When an author has no kind-10002
event, the supporting query returns empty. The question is: does this empty
result re-evaluate on every Events change, or does the candidate-narrowing
index skip it?

**Controlled inputs**:
- 20 routed subscriptions for 20 distinct authors
- 10 of those authors have kind-10002 events, 10 do not
- 100 unrelated kind-1 events accepted in sequence

**Counters**:
- number of times the kind-10002 supporting queries re-evaluate during the 100 accepts
- wall time per accept
- compare with 20 subscriptions where all authors have kind-10002 events

**Scaling expectation**:
- supporting queries for authors without kind-10002 should NOT re-evaluate on
  unrelated kind-1 accepts (candidate narrowing by kind should exclude them)
- if they do re-evaluate, this is the discovery: fan-out cost grows with author
  count even when nothing changed

**Reproducible command**:
```sh
cargo test -p fava-api-perf-spike --test kind10002_negative -- --nocapture
```

**Implementation notes**: use `fava-subscriptions` with the routing trait
installed. The `Registry::candidates` mechanism indexes by kind; verify that
kind-1 changes do not produce kind-10002-subscribing candidates. If they do
(e.g. because of wildcard matching or author overlap), measure the wasted work.

---

### W6. Subscription churn

**Target cost**: opening and dropping subscriptions. Each `subscribe_raw` call
acquires the registry lock, checks for existing nodes, creates routing,
evaluates the initial snapshot, builds source plans, and registers index
matchers. Dropping a subscription leaves a `Weak` that `cleanup` later removes.

**Controlled inputs**:
- open/drop cycles: 100, 1_000
- concurrent retained subscriptions during churn: 50 (half are stable, half churn)
- events in store: 1_000

**Counters**:
- wall time per open (from `subscribe` call to returned handle)
- wall time per cleanup cycle
- registry lock contention (measure by timing lock acquisition)
- memory after N open/drop cycles vs baseline (leak detection)

**Scaling expectation (proposed budget)**:
- open < 1ms per subscription at 1k events
- no memory leak after 1_000 open/drop cycles

**Reproducible command**:
```sh
cargo test -p fava-api-perf-spike --test subscription_churn -- --nocapture
```

---

### W7. Slow observer isolation (not callback isolation)

**Target cost**: if one subscription's signal consumer is slow, does it block
other subscriptions from receiving their updates? The current `consume_change`
iterates all candidate subscriptions under one `registry.lock()` call and
writes each node's state. The lock is held during the full fan-out.

**Controlled inputs**:
- 20 subscriptions
- one subscription's `watch::Receiver` is never polled (simulates a slow consumer)
- 50 events accepted in sequence

**Counters**:
- wall time per `accept` with the slow consumer present vs absent
- whether `watch::Sender::send_replace` blocks when the receiver is behind
  (it should not — `watch` is lossy — but verify)

**Scaling expectation**:
- an unpolled receiver alone should not introduce sender backpressure
- a held watch borrow can block a writer; do not generalize the unpolled-receiver result to every receiver state
- record end-to-end behavior through Fava; private registry lock duration is unknown unless directly instrumented

**Reproducible command**:
```sh
cargo test -p fava-api-perf-spike --test slow_consumer -- --nocapture
```

**implementation notes**: distinguish an unpolled watch receiver from a retained borrow/read lock and from an app callback that takes a long time. this workload proves only the case it actually exercises. real authentication/completion-callback isolation requires its own exercisable path; otherwise report it as not measured.

---

### W8. redb snapshot serialization scaling

**Target cost**: `encode_events_snapshot` serializes every event as JSON;
`RedbEventStore::transact` writes the full blob. This is the I/O cost per
accept.

**Controlled inputs**:
- N events: 100, 1_000, 5_000, 10_000
- event sizes: short (kind-1, 50 bytes content) and large (kind-30023, 5KB content)

**Counters**:
- wall time of `encode_events_snapshot`
- wall time of `decode_events_snapshot`
- serialized blob size in bytes
- redb write transaction time (including fsync)

**Scaling expectation (proposed budget)**:
- encode at 10k short events < 50ms
- blob size at 10k short events: discover actual size (informs whether the
  full-blob-per-commit model is viable at production scale)

**Reproducible command**:
```sh
cargo test -p fava-api-perf-spike --test redb_serialization -- --nocapture
```

**Implementation notes**: use `fava-event-store-redb` directly. Pre-build an
`EventsSnapshot` in memory, encode it, write to a temp redb, then decode. This
workload exposes whether full-snapshot serialization becomes a bottleneck and
at what event count.

---

## Spike structure

```
spikes/api-performance/
  PLAN.md               (this file)
  Cargo.toml            (independent workspace, depends on fava-events,
                         fava-subscriptions, fava-publications,
                         fava-event-store-memory, fava-event-store-redb,
                         fava-accounts, nostr, tokio)
  tests/
    snapshot_scaling.rs  (W1)
    subscription_fanout.rs (W2)
    query_construction.rs  (W3)
    event_level_matching.rs (W4)
    kind10002_negative.rs  (W5)
    subscription_churn.rs  (W6)
    slow_consumer.rs       (W7)
    redb_serialization.rs  (W8)
  src/
    lib.rs               (shared helpers: event generators, relay URLs, timing)
```

Each test file prints a markdown table of results to stdout. No criterion or
external benchmark framework; `std::time::Instant` and iteration counts are
sufficient for the order-of-magnitude discovery this spike requires.

## reviewed execution constraints — these take precedence

- implement only an isolated workspace under `spikes/api-performance/`; preserve production crates, root manifests/lockfile, and unrelated work. use public operations or external store wrappers, not copied internals or production instrumentation patches. where private counters cannot be measured, label them unavailable rather than infer zero.
- record the checkout revision and dirty-source hashes, Rust version, build profile, hardware, workload sizes and seed. benchmark the actual checkout, not an asserted committed baseline.
- use release builds, consumed results, warmups and repeated samples. report sample counts and latency distributions rather than one debug-build stopwatch result. timing and allocation instrumentation overhead must remain identifiable.
- keep deterministic smoke cases small. large grids are explicit opt-ins; record setup time separately and report skipped/timed-out cases honestly. no shell polling/sleep loops or timer-based settling. use change notifications and explicit completion conditions, with honest deadlines to detect stalled work.
- split W2 into identical cloned queries, independently constructed equivalent queries, and genuinely distinct matching/nonmatching queries. report observer count separately from distinct query shapes and any observable retained-work count. do not assume 500 handles imply 500 retained evaluations.
- W3 must distinguish existing real query construction from the candidate combined type-spike representation. a fast empty snapshot or placeholder `Live` is not proof of cheap reactive execution. same caveat applies to candidate queue-snapshot measurements.
- private `decide_accept`, `rebuild_indexes`, `Registry::candidates`, `consume_change`, publication-level refresh, and `evaluate` cannot be called or timed directly by an external crate. use reachable end-to-end measurements and explicitly name what they include. public snapshot cloning and codecs can be measured separately.
- memory reporting must distinguish allocations, allocated bytes, retained/live bytes, process RSS, and serialized bytes. peak RSS is neither allocation count nor proof of a leak. churn must account for intentionally retained caches and allocator high-water marks.
- kind-10002 absence requires a completed initial read (EOSE or a valid remembered check), not merely an empty current result. actual repeated-network suppression and bounded check eviction are separate from whether unrelated events re-evaluate a support query. implement a bounded weighted-cache candidate only as an explicitly separate experiment if no real reuse path exists; never claim a type-only mock proves suppression.
- W7's unpolled receiver case is not slow-callback isolation. add real callback isolation only where an actual public path is available; otherwise list the missing measurement. do not hold a raw watch borrow and call a resulting lock wait an API defect unless that borrow can escape the relevant Fava boundary.
- distinguish encode-only, decode-only, and end-to-end store/accept timing. do not label a combined serialization/transaction measurement as fsync-only or subtract independent medians to invent an internal stage duration.
- commands must address the isolated manifest, for example `cargo test --release --manifest-path spikes/api-performance/Cargo.toml --test snapshot_scaling -- --nocapture --test-threads=1`, not assume the package belongs to the root workspace.
- deliver reproducible commands, raw machine-readable results, and a concise report separating observed scaling, proposed budgets, unavailable measurements, and candidate-only experiments. no library performance guarantee follows from the old illustrative millisecond budgets.

## What is a proposed budget vs a measurement

Every "scaling expectation" above is a **proposed budget** — a number the author
considers acceptable for production use. None are measurements. The spike's job
is to produce measurements and compare them against these budgets. A budget
violation does not mean the design is wrong; it means the cost must be
understood and either accepted, mitigated, or acknowledged as a known limit.

## What this spike does not cover

- Network latency, relay protocol overhead, or WebSocket framing cost.
- Async runtime scheduling overhead (the mechanisms under test are synchronous
  decision closures or short lock-held sections).
- `Live<T>` reactive wakeup chains (no reactive executor exists yet).
- Concurrent multi-threaded accept contention (the `transition` Mutex
  serializes accepts; the question is single-threaded throughput).
- Real routing cost (Router::choose with live relay data).

## Execution order

W1 and W8 are independent and can run in parallel. W2 depends on the event
store being populated (shares setup with W1). W3 is independent. W4 requires
publications + subscriptions. W5 requires routing + subscriptions. W6 and W7
require subscriptions.

Recommended: W1 first (validates the core snapshot mechanism), then W8, then
W2/W4/W5 together, then W3/W6/W7.
