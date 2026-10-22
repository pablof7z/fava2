# Measurement review

The original planning review below specifies the evidence sought from the isolated SOL
experiment. It is retained as a plan, not a current "no runs" verdict. The executed assessment
in this section and [measurement report](results/MEASURED.md) replace that planning-only
status. They select no production architecture. The design packet was
`/tmp/fava2-communication-design-context.md`; its capacities and rates are assumptions.
Source was inspected at `fd9e4d1c2df693317ec9445c21cd94de1612abe6`.

## Executed assessment

The mixed 1,000-read representative fixture processed all 11,000 fava-events inputs in each of
seven measured processes, including the two-second 5,000/s burst. Cache-off and ten-ms
timer-delayed in-memory cache each ran three times; the fast in-memory cache ran once. The
observed selected results matched the fixture's expected log. This supports keeping
broadcast as the evaluation baseline for this limited path. It does not establish complete
fava-events capacity or the frequency of these workloads in applications.

The full semantic fixture required by [the contract](EXPERIMENT.md) was not delivered.
Replacement, supporting deletion, expiry, limits/refill, opening reconciliation and read
churn were omitted. Current/pending hash-map updates and wakes were timed, but publishing
and reading the proposed immutable `Live` snapshots were not. Admission was outside the
communication timing. Neither full sustainable ingress nor a complete selected-result
implementation was measured.

The cache comparison measures an independent receiver with a neutral in-memory fact map
and an awaited sleep after each receipt. Its deliberate slowdown induced cache overwrite
and unfinished work while fava-events completed. It is evidence for this receiver isolation,
not for SQLite, disk/CPU storage cost, durability or normal cache service rates.

The 20,000/s point lost fava-events input once and passed twice; the lossy run has concrete
missing/extra/wrong-state and transient-output accounting. Host effects and representation
costs were not isolated, so neither a universal capacity ceiling nor a sole cause follows.
Different prototypes' fan-out, selection, snapshot and drain costs prevent exchanging their
throughput figures.

The separate per-request completion handles and refusal controls show a possible gap
between synthetic completion and selected visibility. Completion was deliberately exposed
immediately after enqueue. The corrected relay-list fixture used a different source hash
from the performance runs, as [provenance](results/PROVENANCE.md) records. It did not run the
real fava-router-outbox or publication workflow and establishes no application frequency or guarantee
that their work survives such a gap.

The expected log is independent of receiver delivery and uses full filter scans, but repeats
the fixture's source/scope rules. Agreement checks this implementation against that log;
it is not independent verification that those rules satisfy the complete product semantics.
The [primary assessment](PRIMARY-ASSESSMENT.md) supplies the accepted qualifications. Raw
measurements and their source snapshots are preserved without a new run.

## Original planning review

### What the experiment measures

One ordinary broadcast has one fava-events receiver and, when enabled, one independent cache
receiver. fava-events performs indexed filtering and scope admission, updates selected current and
pending state, and wakes relevant readers. App read count is not broadcast receiver count.
The cache receives the same shared event and may miss unread overwritten inputs. fava-events loss
is measured separately and is not authorized by cache loss tolerance.

The useful question is whether that entire path keeps pace at the stated workloads, and what
cost grows with actual matching overlap. Empty receivers measure only a channel lower bound.
Calling current `Events::accept` measures a different path: verification, store lookup/save,
matching, and delivery. Its persistent-event delivery follows synchronous `store.save`, so a
slow store directly delays it (`crates/fava-events/src/lib.rs:458`, `:620`). The existing ingest
benchmark times this operation (`crates/fava-events/tests/ingest_bench.rs:88`).

Current pure matching is useful experimental code: id/tag/author/kind indexes choose
candidates; canonical filters share full checks; registrations still fan out to matching
watches (`crates/fava-events/src/matcher.rs:81`, `:160`, `:295`). This code does not itself
perform proposed combined source selection or scope admission. The report must name every
omitted cost rather than treating a matcher-only result as the completed product path.

### Minimum evidence per run

| Evidence | What it distinguishes |
| --- | --- |
| Source revision, release command, Rust/Tokio versions, runtime worker count, CPU/core count, OS, corpus seed, event-size distribution, run order | Different binaries, workloads, and runtime budgets |
| Scheduled arrival timestamp and actual send timestamp; count/rate in time windows; pacing lateness p50/p95/p99/max | The requested rate from the rate the host actually offered |
| Send duration, receive timestamp, matching/selection completion, first selected delivery, reader drain timestamp | Channel send, queue residence, owner work, and consumer delay |
| Sent/received/processed counts and sequence ranges; separate fava-events and cache `Lagged` occurrences and lost-item totals | Matcher loss from permitted cache omissions |
| Maximum fava-events unread backlog and time to drain after input ends | Headroom during the burst, including tails averages conceal |
| Read registrations, distinct canonical filters, candidate/full-check counts, matched reads, selected updates, actual deliveries/wakes | Index efficiency from unavoidable overlap/fan-out work |
| Selected current size, pending entries/occurrences, stalled-reader peak and drained size | Where retained work lives after leaving the ring |
| Process CPU time and wall time, host CPU/load observations, scheduler deadline lateness during the run | Active work from off-CPU delay; these support attribution but do not prove it alone |
| Shared-event pointer identity and distinct live events, plus memory before/peak/after drain | Event sharing from metadata, queues, allocator retention, and unrelated RSS |

Use low-cost counters and buffered samples. Printing each event, scanning every read for a
backlog sample, or verifying signatures inside the timed matcher distorts the measured path.
Prepare and admit immutable input outside the communication timing region. If admission is
also measured, report it separately. CPU time is not interchangeable with elapsed service
time: descheduling can occur inside a timed matching operation.

A global input count cannot establish delivery correctness. Selected state may coalesce
successive facts for one id, while transient occurrences need distinct pending delivery.
Compare the produced selected result and pending deliveries with the fixture's expected
filter-and-scope outcomes outside the timed region. Show that 1,000 relevant reads hold the
same `Arc<Event>` allocation, rather than merely showing 1,000 successful receives.

### Smallest useful comparisons

Start with one representative burst, then expand once the harness reports correct counts.
Use 4,096 slots; 100 and 1,000 registered reads; 50 changes/sec sustained and 5,000/sec for two
seconds; sparse, partial, and high matching overlap. Include identical filters as a distinct
case because their shared matching checks can conceal per-read delivery work. Record actual
overlap; labels such as "sparse" cannot replace observed delivery counts.

For each selected comparison, keep inputs, read/filter layout, scope, and runtime budget
identical and pair cache absent, fast cache, and deliberately slow cache. Alternate order and
repeat the important pairs at least three times; retain every run, median, range, and maxima.
Do not run the experiment variants concurrently. Record concurrent builds/benchmarks and
other substantial host activity; repeat a suspect pair when that activity changes. Do not
modify or stop unrelated processes to obtain a favorable run.

Delay immediately inside the cache worker after receiving an item; keep the worker's next
receive independent of fava-events. A timer sleep or explicit pause answers whether fava-events waits
for cache completion. It does not model disk/CPU cost. A synchronous sleep or write occupying
a Tokio runtime worker can add scheduler contention; record where the cache runs and the
worker count. Any CPU-heavy or real-write cache run should be labeled separately, with
fava-events still consuming the same broadcast directly and no second private cache input queue.

Include a few ordinary fact changes as well as new events: repeated arrival of one event with
new relay attribution, signature/version change, and intended-target change. State exactly
which combined selection costs the harness implements. Deletion, replacement, expiry,
limits, opening queries/reconciliation, and filter changes that are absent remain unmeasured;
no full-product performance claim follows from their omission.

### Reading the result

- No fava-events lag, bounded backlog, complete expected selected delivery, and unchanged fava-events
  timing across cache pause/slowdown support cache independence for that workload.
- Cache lag alone is an expected measurement outcome for a slow cache. Report omission and
  retained events; do not infer that fava-events lost data or requires replay.
- Rising matching/selection CPU and backlog as overlap grows, repeated under similar host
  conditions, identify owner work to inspect. Shared canonical checks do not erase delivery
  or selected-state cost.
- High pacing or scheduler lateness with similar CPU work per processed input, especially in
  cache-absent controls, supports shared-host contention. Without such controls, the cause
  remains unresolved. A lower actual offered rate can also hide overload.
- A reproducible fava-events gap is practical evidence at the measured rate/runtime/workload.
  Explain its stage and observed conditions before proposing a communication change.

4,096 / 5,000 is about 0.819 seconds of complete receiver stoppage. It is neither a measured
stall nor a forecast. Zero loss at this rate is evidence for the measured fixture; it is not
a universal losslessness claim. Forced matcher pauses can calibrate loss accounting but must
be separated from the representative workload result.

EOSE/send-answer visibility is a separate question. An isolated ordering probe must show
whether an owner completion becomes observable before the preceding ordinary input reaches
selected state, and whether a caller makes a wrong decision as a result. Ring-loss numbers do
not settle this contract and do not justify an acknowledgement or cache barrier by themselves.

### Source limits

`AGENTS.md` requires the smallest coherent product and rejects speculative safety machinery.
`docs/specs/boundaries.md` requires one owner per fact and keeps generic replacement decisions
out of consuming routers. The design packet keeps cache completion out of reader delivery.
These constrain this experiment; they do not choose its result.

The current implementation demonstrates real costs a lightweight harness can miss:
`WatchShared` maintains persistent current and pending maps plus ephemeral occurrences
(`crates/fava-events/src/lib.rs:113`); subscription selection tracks candidates, winners,
deletions, expiry, and limit promotion (`crates/fava-subscriptions/src/level.rs:221`);
subscription sync applies scope and pushes shared selected results into reader queues
(`crates/fava-subscriptions/src/lib.rs:514`, `:669`); reader delivery coalesces unread ids and
keeps separate transient items (`crates/fava-subscriptions/src/reader.rs:153`).
`EventRecord` already shares an `Arc<Event>` and source set
(`crates/fava-event-model/src/lib.rs:76`), but source sharing does not prove the experimental
read/cache path actually preserves that sharing.

The repository has an existing warning from measurements on a busy host: timings and growth
ratios changed materially across runs (`docs/specs/verification.md:654`). That record is
historical evidence, not a measurement of this experiment or a reason to disregard a result.
