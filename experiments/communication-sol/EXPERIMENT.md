# Ordinary event communication experiment

This is the original measurement contract, retained to show what was planned. The executed
fixture delivered only part of it: replacement, supporting deletion, expiry, limits/refill,
opening reconciliation and read churn were not implemented or measured. The planned complete
semantic fixture and full workload matrix were not delivered. Immutable `Live` snapshot work
was also omitted. [Executed measurements](results/MEASURED.md) and
[provenance](results/PROVENANCE.md) state the current, limited result; requirements below are
not evidence that those costs ran.

The contract changes no production behavior and chooses no recovery, ordering, cache, or completion
mechanism. The runner belongs under this directory; it must publish its exact command, source
revision and raw results.
The companion [manifest](manifest.json) is the unchanged planned workload, not an executed-case
inventory.

## Question and outcome

Can one bounded broadcast input feed one indexed fava-events worker and an independent cache while
fava-events delivers shared selected results promptly and without missed input at the stated workloads?
Separately: what can a consumer conclude when Relay reports EOSE or a successful send before
fava-events has processed the corresponding ordinary facts?

A useful result identifies actual receiver loss, actual selected-result consequences and the
workload at which they happened. The documented possibility of broadcast overwrite is not a
result. A fast empty receiver is not evidence for this path.

## Grounding and scope

The working proposal is `/tmp/fava2-communication-design-context.md`, including its exclusions.
[`boundaries.md`](../../docs/specs/boundaries.md) requires one owner per fact, one event-reading
path, admission once, and no cache or workflow duties on consumers.
[`product.md`](../../docs/specs/product.md) makes fan-in, fan-out and observer latency the important
performance measures. These documents and current code supply context; they do not approve the
proposed interfaces.

Useful current code is the canonical indexed matcher in
[`matcher.rs`](../../crates/fava-events/src/matcher.rs), the per-reader current/pending state in
[`fava-events`](../../crates/fava-events/src/lib.rs), shared events in
[`fava-event-model`](../../crates/fava-event-model/src/lib.rs), selection costs in
[`level.rs`](../../crates/fava-subscriptions/src/level.rs), and existing filter mixes in
[`workload.rs`](../../crates/fava-events/tests/support/workload.rs). Reusing pure code is allowed.
Calling current `Events::accept` would measure its existing coupled saving path, not this proposal.

Tokio broadcast stores one value and clones it for each receiver. A lag error reports overwritten
messages and leaves that receiver attached. Receiver `len()` includes overwritten unread messages,
so it is cursor distance, not readable ring occupancy. Check these facts against the compiled
Tokio source; the workspace currently pins 1.53.1. The public references are
[broadcast](https://docs.rs/tokio/latest/tokio/sync/broadcast/index.html) and
[Receiver](https://docs.rs/tokio/latest/tokio/sync/broadcast/struct.Receiver.html).

No production implementation, Pad writes, replay, resync, acknowledgements, cache barriers,
global ordering, global event database, compatibility path or runtime feature flag is in scope.
Experiment sequence numbers and completion gates below are measurement tools only.

## Assumptions, not measured normal use

1. A capacity of 4,096 ordinary changes is the proposed initial setting to examine, not an event
   size cap or a demonstrated adequate capacity.
2. 50 changes/second sustained and 5,000/second for two seconds are illustrative settings from
   the handoff. Neither rate has been observed in a normal application.
3. 100 and 1,000 reads, 1% selective overlap, mixed overlap and 100% overlap are chosen probes.
   Read count, canonical filter count and actual qualifying deliveries must all be reported.
4. Synthetic payloads and operation proportions in the manifest are chosen fixtures. They are
   not a measured distribution of Nostr events or a bound on supported event size.
5. Four ordinary writers represent relay input, local retained input, signing and relay-known
   facts. Their names do not become input types; the fava-events worker sees neutral event facts.
6. A synchronous in-memory cache that applies facts is the minimal runnable cache backend.
   Awaited delay before applying a received item makes its receiver independently slow. This
   measures isolation and receiver omission, not SQLite throughput or disk durability.
7. A 1-second reader pause is a selected-delivery probe. A deliberately paused fava-events worker
   and controlled competing CPU workers are stress controls, not normal-use measurements.
8. A five-second drain deadline and a bounded rate sweep are experiment resource limits. A
   deadline records unfinished work; it must never be reported as lost or successful work.

Each result states `synthetic-assumed`, `application-capture`, `host-contended`, or `forced-stall`.
A quiet-host synthetic run remains `synthetic-assumed`. If a current application capture is
available, record its source, duration, actual rates, event sizes, filter shapes, source overlap and
read churn before replaying it. In its absence, report that normal application use is unmeasured.

## Path the runner must exercise

```text
admitted ordinary writers -> one broadcast ring -> one indexed Events worker
                                               -> optional independent cache worker
Events: filter + scope + result selection -> shared events in per-read current/pending state
                                          -> wake and selected drain by read consumers
```

There are one or two raw broadcast receivers regardless of read count. No app receives all input.
The cache owns its current cached facts. fava-events never awaits cache work or queries the cache while
matching live input. Cache-off has no cache receiver, history query or write.

All event-bearing inputs carry an owning shared event reference. Positive input must not depend on
finding an event by ID elsewhere. Changes to intended destinations, signatures and actual relay
knowledge carry the relevant neutral context. Withdrawal identifies only the contributing source.
Representation names in the harness are experimental; unsigned-event and source-query API choices
remain open. A signed event is independently immutable. Selected readers share its allocation.

The worker must perform candidate lookup, exact filter checks, scope admission, combined selection,
per-read current and pending mutation, and wake/drain. Count all of them. A source or target change
can change scope qualification even when event matching is unchanged. Intended destinations can
admit a restricted read but cannot add actual relay attribution. An EVENT and successful OK add
the same relay-known fact; refusal does not add or remove it.

Selection must include duplicates, replacement, deletion, expiry and a per-filter limit. A removed
winner or limited item must allow the next eligible supporting item to appear. A source withdrawal
must leave another source's contribution intact. Supporting facts must affect selection even when
they fail the output filter. Selection belongs in this one fava-events worker, not in read tasks or the
cache. Pure current rules may be reused without importing the current publication adapter.

Readers drain relevant pending changes on a wake. Persistent changes may collapse to the latest
selected state; count this separately from loss. Transient occurrences must remain individually
observable by qualifying readers, including the deliberately paused reader. Record its pending
memory cost. Do not require every intermediate persistent snapshot to survive.

Prebuild the synthetic fixture and an independent expected-answer log before timed sending. Admit
each distinct supplied event once outside this communication measurement. Report fixture/admission
cost separately; do not repeat signature checks in fava-events, cache or readers. The expected log is
an experiment oracle, never a production input/recovery source.

Opening a read queries the same synchronous source shape for each configured local source. Only
that read receives its history. During the churn probe, inputs continue while readers open,
refilter and close; compare the resulting view with the oracle. No history is rebroadcast globally.
If the runner omits any selection, opening or mutation cost, name it in `coverage.missing` and
restrict conclusions to the implemented path. It cannot claim complete fava-events throughput.

## Execution order

1. Run the small semantic fixture once. It demonstrates two receivers, shared event identity,
   scope changes, limited-result refill, supporting deletion/replacement/expiry, source-only
   withdrawal, cache-off, read-opening reconciliation, transient delivery and both completion
   probes. Repair the experiment if accounting or expected answers disagree.
2. Run the representative cases in the manifest in fresh processes, three repetitions each.
   Each includes ten seconds at 50/second, two seconds at 5,000/second, then ten seconds at
   50/second. Produce the fixed intended count even if the producer runs late; report actual
   phase duration, rate and lateness rather than presenting the target rate as achieved.
3. Run read churn and the independent slow-reader case. Compare the cache-off and slow-cache
   cases with the same seed, events, reads and scheduler settings. A slower cache may omit work;
   assess fava-events separately.
4. Sweep rates on the fixed 1,000-read mixed case with cache off, in fresh processes. Stop after
   the first measured fava-events loss, unfinished drain or the manifest's last rate. Rerun the
   nearest passing/failing points three times. This bounds observed headroom on this host.
5. Repeat one mixed case under controlled CPU contention and one deliberate fava-events stall.
   Keep these results distinct. The stall demonstrates detection and event consequences, not
   a prediction of application pauses. Do not increase capacity to conceal the first result.

A consumer closes only after senders close and it has drained the ring, or after the deadline has
been recorded as unfinished. End-of-phase counters are experiment observations, not acknowledgements
sent back to producers during the workload. The runner must exit and save partial results after
its deadline; it must not wait indefinitely for the deliberately slow cache.

## Measurements and accounting

Use monotonic timestamps. Output one summary JSON per fresh process and a bounded phase time series.
Include exact command, git revision and dirty status, manifest hash, dependency versions, seed,
build profile, OS/CPU, CPU count, runtime worker count, cache implementation, and coverage omissions.
Record host load and CPU activity before/during each run; concurrent Cargo builds or agent work
are host contention and must not be folded into a claimed quiet-host result.

| Measurement | Required observation |
| --- | --- |
| Offered input | Intended, successfully sent, send errors, first/last time, actual rates in 100 ms bins, producer deadline lateness |
| fava-events receiver | Successful receives, `Lagged` incidents and exact skipped count, final unread/unfinished count, maximum cursor distance, receive-to-processed delay |
| Cache receiver | Same receiver counters, applied count, policy omissions, write failures, received-but-unapplied items, saved-state differences |
| Selected delivery | Qualifying offers, scopes rejected, canonical checks, current/pending entries, wakes, drains, collapsed persistent changes, exact transient occurrences |
| Latency | Send-to-receive, send-to-processed, send-to-selected-offer, send-to-reader-drain, cache receive-to-apply: p50/p95/p99/max and sample counts |
| Event sharing | Distinct event allocations and live bytes, pointer identity for one event seen by 1,000 reads, separately created duplicate events, reference-bearing entries |
| Resources | Process user/system CPU seconds, peak RSS and phase RSS, baseline-after-fixture RSS, post-drain RSS, allocator live/peak bytes if available |
| Work remaining | End-of-input and end-of-deadline receiver distance, matching work, per-read pending state and cache unapplied state |
| Correctness | Per-read final selected state and source facts, expected/observed transient keys, concrete missing/extra/wrong-source consequences |

For a closed, fully drained receiver: `sent = successful receives + sum(Lagged skipped)`.
For a deadline-limited receiver, account for its cursor distance and its received-but-unprocessed
item separately. Corroborate skipped counts with sequence gaps in a single ordered writer control.
In multiple-writer runs, sequence assignment before concurrent `send` is not channel order;
compare exact delivered input keys and lag totals instead of inventing gaps from that assignment.
Loss, intentional policy omission, persistent collapse, scope rejection and unfinished work are
separate counts. No receiver result may be inferred from cache coverage alone.

Measure receiver distance inside that receiver task before/after receives; report the sampling
points. It can miss peaks while a task is suspended. An additional producer/processed counter is
outstanding work, not exact ring occupancy. Report both rather than calling either exact backlog.
Resource samples must distinguish prebuilt corpus, ring retention, fava-events/read state and cache state
where measured; total RSS alone cannot assign memory to one component.

## Completion and event consequences

Run each probe both without a forced delay and with fava-events gated before processing the decisive
item. The gate is a deterministic experiment control. First confirm zero overwrite for that probe.

* Relay-list EVENT: enqueue a matching relay-list event, then expose EOSE on a separate current
  request-state output. Wake a router-like consumer that reads its selected view at EOSE. Record
  whether it sees the list, whether it declares no list, and whether later selected delivery
  corrects or leaves that choice. Also run the no-list control. EOSE remains a fact about Relay;
  this probe chooses no meaning for a future combined completion API.
* Successful OK: enqueue the relay-known addition, then resolve the send answer separately.
  At answer observation, read the restricted selected view and actual attribution. Record
  visibility delay and any wrong immediate conclusion. Repeat with refusal and with already
  established knowledge; refusal must neither invent nor revoke attribution.
* Measured missing input: compare the observed stream with the oracle after all retained input
  drains. Report concrete stale rows, lost transient occurrences, absent relay knowledge, or
  lost removals. Later snapshots or another source can sometimes mask a missing change; count
  input loss even when final selected state happens to recover. Do not add a repair path.

The final report states the measured envelope and coverage: which actual rates/read counts/overlap
ran, whether fava-events missed input, how cache slowness changed fava-events latency/resources, and what
completion consumers saw. A finite clean run cannot prove impossibility of future overwrite.
Forced loss cannot establish a practical normal-use problem. Completion before visibility is a
separate issue even when no message was lost. Decisions about public completion semantics and any
different communication mechanism follow the evidence; they are not outputs of this contract.
