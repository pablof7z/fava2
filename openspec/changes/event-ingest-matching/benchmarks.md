# Benchmarks

> **Historical, pre-reconciliation.** The Before/After data below was measured
> before `one-event-level` landed; its "Task 6.1" is now task 3.1 in
> `tasks.md`. The batch-head p99 regression recorded below (12.3-16.6 ms
> against the 10 ms ceiling) was explicitly accepted by Pablo as a known
> limit and is not to be chased.

Machine core count: 14.

The `Before` data is carried from the read-only `ef6e1f5` worktree. The
`Before, on master` data was measured in this checkout at `e393409`
(branch `integration`), after save-before-delivery and
relay-subscription-sharing landed.

## Before

Command:

```sh
FAVA_BENCH_EVENTS=tmp/bench/signed-1m.jsonl \
  tools/cargow test -p fava --release --test multiplexing --locked --offline \
  -- --ignored --nocapture fan_in fan_out observer_latency
```

The carried run used the harness's reduced defaults: 5,000 distinct events
for each `fan_in` row, 20 events per `fan_out` k over 1,000 decoys, 20
single-event observer trials, and bursts of 100 and 500. R, k, and W keep
decision 9's structural values. All three measures passed; no threshold was
asserted.

### fan_in

| R | copies | distinct events/s | frames/s | deliveries | frames |
| -: | :----- | ----------------: | -------: | ---------: | -----: |
| 1 | without | 180.9 | 144.9 | 217,344 | 4,006 |
| 1 | with | 192.8 | 350.2 | 216,808 | 9,081 |
| 10 | without | 7,228.1 | 439.5 | 26,513 | 304 |
| 10 | with | 5,097.8 | 549.5 | 21,143 | 539 |
| 50 | without | 15,698.4 | 15.7 | 176 | 5 |
| 50 | with | 2,787.9 | 36.2 | 1,816 | 65 |

### fan_out

Direct accept path:

| k | accept p50 | accept p99 | accept-to-last-next p50 | accept-to-last-next p99 | non-matching max |
| -: | ----------: | ----------: | -----------------------: | -----------------------: | ---------------: |
| 1 | 0.306 ms | 0.632 ms | 0.953 ms | 3.959 ms | 2.654 ms |
| 100 | 0.387 ms | 0.878 ms | 1.630 ms | 8.846 ms | 1.709 ms |
| 10,000 | 14.418 ms | 30.027 ms | 49.444 ms | 90.995 ms | 3.904 ms |

Cost per extra holder from k=100 to k=10,000: 4.83 us/holder.

### observer_latency

| W | R | run | p50 | p99 | max/result |
| -: | -: | :-- | --: | --: | ---------: |
| 10 | 1 | single, n=20 | 0.209 ms | 4.940 ms | 4.940 ms |
| 1,000 | 1 | single, n=20 | 0.362 ms | 1.031 ms | 1.031 ms |
| 10,000 | 1 | single, n=20 | 2.170 ms | 187.974 ms | 187.974 ms |
| 10,000 | 10 | burst=100 | - | - | 4.260 s window, 51,360 pairs |
| 10,000 | 10 | burst=500 | - | - | 11.553 s window, 1,589 pairs |

## Before, on master

Current-world adaptations used for this run:

- SQLite is the only landed event store, so every assembly creates
  `Events<SqliteEventStore>` at a unique temporary path.
- The removed source-bearing facade acceptance path is measured through direct
  accepted-owner ingestion.
- `Events::watch` opening matches and current `Subscription::next` status
  items are consumed by the landed subscription APIs.
- Timed corpus loading excludes replaceable, addressable, deletion, and
  expiring Events so this baseline isolates accepted delivery from the
  combined-level reduction now owned by `one-event-level`.
- The frame path records only the identical mix, as task 1.2 requires.

The release command above passed: 3 passed, 0 failed, in 291.98 s.

### fan_in

Each row sent 5,000 distinct events to W=1,000 watches.

| R | copies | distinct events/s | delivered pairs/s | frames/s | frames/distinct | deliveries | frames |
| -: | :----- | ----------------: | ----------------: | -------: | --------------: | ---------: | -----: |
| 1 | without | 99.4 | 8,895 | 157.7 | 1.587 | 447,634 | 7,935 |
| 1 | with | 107.3 | 9,609 | 170.3 | 1.587 | 447,634 | 7,935 |
| 10 | without | 121.7 | 10,367 | 164.3 | 1.350 | 425,765 | 6,749 |
| 10 | with | 88.0 | 7,894 | 207.2 | 2.355 | 448,747 | 11,776 |
| 50 | without | 175.0 | 9,344 | 111.0 | 0.634 | 266,954 | 3,171 |
| 50 | with | 96.5 | 8,400 | 133.5 | 1.384 | 435,467 | 6,922 |

### fan_out

Direct `Events::accept` path:

| k | accept p50 | accept p99 | accept-to-last-next p50 | accept-to-last-next p99 | non-matching max |
| -: | ----------: | ----------: | -----------------------: | -----------------------: | ---------------: |
| 1 | 0.271 ms | 2.594 ms | 1.215 ms | 2.847 ms | 1.086 ms |
| 100 | 0.300 ms | 2.506 ms | 2.047 ms | 3.109 ms | 0.622 ms |
| 10,000 | 13.123 ms | 29.862 ms | 72.085 ms | 112.077 ms | 3.408 ms |

Direct cost per extra holder: 8.411 us/holder from k=1 to 100, and
7.075 us/holder from k=100 to 10,000.

Identical-mix relay frame path:

| k | frame-to-last-next p50 | frame-to-last-next p99 |
| -: | ---------------------: | ---------------------: |
| 1 | 0.236 ms | 0.865 ms |
| 100 | 1.010 ms | 1.404 ms |
| 10,000 | 70.384 ms | 92.290 ms |

### observer_latency

These are frame-to-`Item::Event` samples per delivered pair.

| W | R | run | pairs | p50 | p99 | max |
| -: | -: | :-- | ----: | --: | --: | --: |
| 10 | 1 | single events | 40 | 0.267 ms | 0.586 ms | 0.586 ms |
| 1,000 | 1 | single events | 2,860 | 0.788 ms | 3.314 ms | 3.627 ms |
| 10,000 | 1 | single events | 28,580 | 3.886 ms | 10.400 ms | 11.406 ms |
| 10,000 | 10 | burst=100 | 135,806 | 499.317 ms | 1,005.647 ms | 1,091.270 ms |
| 10,000 | 10 | burst=500 | 609,125 | 3,248.451 ms | 8,576.207 ms | 8,762.527 ms |

No task 1.2 threshold is asserted. With the fixed `a50` below, the recorded
decision-9 ceilings for these reduced burst rows are 166.360 ms at D=100 and
721.896 ms at D=500; these baseline rows exceed them and remain comparison
data for the later implementation.

### accept baseline

Command:

```sh
FAVA_BENCH_EVENTS=tmp/bench/signed-1m.jsonl \
  tools/cargow test -p fava --release --test multiplexing --locked --offline \
  -- --ignored --nocapture accept_baseline
```

The SQLite store held 50,000 removal-safe signed events; the following 10,000
new-note `Events::accept(Delivery)` return times were measured with no watch
open. The test passed in 132.33 s.

- `a50` (p50): **155.542 us**
- `s99` (p99): **77,955.833 us**
- Since `a50 > 75 us`, **`MAX_BATCH = floor(4,800 us / 155.542 us) = 30`**.
- Since `s99 > 225 us`, this is recorded as a save-before-delivery regression
  note for event-ingest-matching's design. Per the current-world instruction,
  work continues and the 10 ms shared fan-out threshold is not loosened.

### matcher before

Command:

```sh
tools/cargow test -p fava-events --release --lib matcher::tests::bench \
  --locked --offline -- --ignored --exact --nocapture
```

The decision-9 linear oracle checked 10,000 filters against 1,000 events in
30.507 ms. The indexed matcher checked the same workload in 3.274 ms; both
reported 156,256 matching watch/event pairs. This linear time is the matcher's
before number for the later measurement pass.

### subscription before and structural thresholds

Command:

```sh
tools/cargow test -p fava-subscriptions --release --lib \
  tests::subscription_bench --locked --offline \
  -- --ignored --exact --nocapture
```

With 10,000 current results, the former full-rebuild oracle used by the
pre-incremental implementation took **1.453750 ms p50**. This is the
subscription "before" number. The incremental implementation's one-event
update took **9.417 us p99**, below the fixed 50 us threshold, and a results
read took **167 ns p99**, below the fixed 1 us threshold. The release test
passed: 1 passed, 0 failed.

## After

Measured on the same 14-core machine from the task checkout at `c62df02` plus
the event-ingest-matching working-tree changes. All release runs used
`FAVA_BENCH_EVENTS=tmp/bench/signed-1m.jsonl`, `--locked --offline`, and the
design's full sample counts. The fetched `tmp/bench/real.jsonl` contains only
1,076 lines, so it cannot supply the 100,000 distinct fan-in events or the
5,000-event ingest/observer cells. Those real-corpus cells are **not run** and
are not presented as comparable numbers.

Final commands:

```sh
FAVA_BENCH_EVENTS=tmp/bench/signed-1m.jsonl \
  tools/cargow test -p fava --release --test multiplexing --locked --offline -- \
  --ignored --nocapture
FAVA_BENCH_EVENTS=tmp/bench/signed-1m.jsonl \
  tools/cargow test -p fava-events --release --lib matcher::tests::bench \
  --locked --offline -- --ignored --nocapture
FAVA_BENCH_EVENTS=tmp/bench/signed-1m.jsonl \
  tools/cargow test -p fava-events --release --test ingest_bench \
  --locked --offline -- --ignored --nocapture
FAVA_BENCH_EVENTS=tmp/bench/signed-1m.jsonl \
  tools/cargow test -p fava-subscriptions --release --test sync_bench \
  --locked --offline -- --ignored --nocapture
```

The multiplexing measures were also run individually after the final hot-path
edits; the tables below are those final runs. The combined command found and
helped isolate an instrumentation-only slope failure before those edits.

The final exact combined command was run once more after all hot-path edits.
`fan_out` passed completely, including shared k=10,000 at **2.394 ms p50 /
3.928 ms p99** and the identical relay-frame path at **2.693 ms p50 / 4.044
ms p99**. `observer_latency` then passed every single-event and burst bound,
but its 100-trial batch-head row failed verbatim:

```text
observer_latency batch head D=1000: p50=1.912ms p99=16.575ms max=16.867ms (n=100)
observer_latency batch head p99 16.575 ms exceeds 10.000 ms
```

That contrasted with the fresh-process final standalone row already in the
table below: **1.595 / 8.757 / 9.162 ms** p50/p99/max over 100 trials. To test
whether this was only combined-run process contamination, one timeboxed
isolation experiment raised the fresh-process batch-head sample count to 500:

```sh
FAVA_BENCH_EVENTS=tmp/bench/signed-1m.jsonl \
  FAVA_BENCH_BATCH_HEAD_TRIALS=500 \
  tools/cargow test -p fava --release --test multiplexing --locked --offline -- \
  --ignored --nocapture observer_latency
```

It still failed in isolation, verbatim:

```text
observer_latency batch head D=1000: p50=1.881ms p99=12.302ms max=20.809ms (n=500)
observer_latency batch head p99 12.302 ms exceeds 10.000 ms
```

This rejects a combined-run-only explanation: preceding fan-out state made the
tail worse, but is not the whole cause. Per the timebox, no second isolation
experiment or threshold change was made. **Task 6.1 remains incomplete** even
though the originally failing shared fan-out bound is fixed.

### Root-cause profile

- `accept` was already sub-millisecond; the old latency was after acceptance.
- Every awakened reader called `Core::sync` again and contended on the shared
  mutex, while an empty `ReaderQueue` discarded its reusable slab allocation.
- A reader pop updated an `OrdMap` under the Core lock, making burst drains
  allocating and non-O(1).
- `run_watch` replaced its change cursor after each wake. An event landing
  between drain and cursor reattachment could be missed at a burst tail.
- Per-reader channels woke tasks while the Core lock was held. The final direct
  slot stores one waker per blocked reader, batches all pushes in one lock
  pass, and dispatches the wakers after unlock.
- The shared readers themselves were walked through a `BTreeMap`; a reusable
  reader slab removes that pointer-chasing hot path and keeps lookup, insert,
  removal and iteration O(1).
- The direct-path benchmark observer looked up a relay-frame timestamp for
  every reader even though `Fava::accept` has no relay frame. At k=10,000 that
  added 10,000 contended fixture locks. Direct runs now skip only that
  inapplicable instrumentation. Known relay workloads publish their frame
  instants through an immutable per-run registry, avoiding one shared lookup
  lock per delivered pair while preserving the same timestamps.

### fan_in

The main cells use four Tokio worker and four blocking threads. Every row
waited for the workload's precomputed delivered-pair total.

| R | copies/run | distinct events/s | delivered pairs/s | frames/s | frames/distinct | deliveries | frames |
| -: | :--------- | ----------------: | ----------------: | -------: | --------------: | ---------: | -----: |
| 1 | without 1 | 6,793.6 | 343,068.2 | 7,040.5 | 1.036 | 5,049,867 | 103,634 |
| 1 | without 2 | 5,330.0 | 269,160.1 | 5,523.7 | 1.036 | 5,049,867 | 103,634 |
| 1 | with | 6,657.0 | 336,171.9 | 6,899.0 | 1.036 | 5,049,867 | 103,634 |
| 10 | without 1 | 6,570.7 | 332,544.3 | 6,825.8 | 1.039 | 5,060,987 | 103,881 |
| 10 | without 2 | 6,400.4 | 323,921.6 | 6,648.8 | 1.039 | 5,060,987 | 103,881 |
| 10 | with | 6,072.9 | 307,346.9 | 10,208.0 | 1.681 | 5,060,987 | 168,092 |
| 50 | without | 4,815.4 | 242,988.6 | 4,981.6 | 1.034 | 5,046,040 | 103,450 |
| 50 | with | 4,583.1 | 231,265.4 | 7,678.1 | 1.675 | 5,046,040 | 167,530 |

R=50 without copies passes its 3,866.4 events/s baseline floor. R=10 with
copies passes its 5,983.9 frames/s baseline floor.

| R=1 workers/blocking | distinct events/s | delivered pairs/s | frames/s |
| --------------------: | ----------------: | ----------------: | -------: |
| 1 / 1 | 6,126.6 | 309,387.4 | 6,349.3 |
| 2 / 2 | 6,317.1 | 319,006.8 | 6,546.7 |
| 4 / 4 | 5,573.5 | 281,455.7 | 5,776.1 |

### fan_out

All rows are 1,000 samples with W=10,000. Decoy watches are drawn from mixes
1–7 and rejected if they match the probe event, as required by the workload.

| shape | held | k | accept p50/p99 | accept-to-last p50/p99 | nonmatch p99/max |
| :---- | :---: | -: | :------------- | :---------------------- | :---------------- |
| shared | no | 1 | 0.127 / 1.491 ms | 0.152 / 1.532 ms | 1.783 / 7.425 ms |
| shared | no | 100 | 0.114 / 1.700 ms | 0.159 / 1.739 ms | 1.331 / 5.501 ms |
| shared | no | 10,000 | 0.122 / 1.508 ms | 2.287 / **3.782 ms** | 1.414 / 5.135 ms |
| shared | yes | 1 | 0.122 / 1.830 ms | 0.147 / 1.848 ms | 2.217 / 7.082 ms |
| shared | yes | 100 | 0.122 / 1.632 ms | 0.168 / 1.695 ms | 1.866 / 3.860 ms |
| shared | yes | 10,000 | 0.119 / 1.354 ms | 2.329 / 4.602 ms | 2.132 / 5.290 ms |
| shared handle | no | 1 | 0.116 / 1.886 ms | 0.144 / 1.911 ms | 1.137 / 8.271 ms |
| shared handle | no | 100 | 0.117 / 1.496 ms | 0.164 / 1.537 ms | 1.722 / 2.830 ms |
| shared handle | no | 10,000 | 0.121 / 0.830 ms | 2.504 / **3.898 ms** | 1.819 / 6.388 ms |
| shared handle | yes | 1 | 0.126 / 1.239 ms | 0.154 / 1.274 ms | 1.652 / 9.427 ms |
| shared handle | yes | 100 | 0.132 / 1.376 ms | 0.188 / 1.430 ms | 1.730 / 20.642 ms |
| shared handle | yes | 10,000 | 0.129 / 1.303 ms | 2.494 / 3.901 ms | 2.276 / 16.200 ms |
| unshared | no | 1 | 0.125 / 1.769 ms | 0.152 / 1.793 ms | 1.730 / 4.769 ms |
| unshared | no | 100 | 0.283 / 2.045 ms | 0.464 / 2.220 ms | 1.597 / 3.856 ms |
| unshared | no | 10,000 | 15.355 / 33.151 ms | 26.517 / **50.500 ms** | 1.529 / 12.926 ms |
| unshared | yes | 1 | 0.118 / 1.617 ms | 0.146 / 1.643 ms | 1.535 / 24.494 ms |
| unshared | yes | 100 | 0.276 / 1.462 ms | 0.463 / 1.791 ms | 1.801 / 9.279 ms |
| unshared | yes | 10,000 | 15.545 / 22.249 ms | 24.598 / 33.459 ms | 1.943 / 6.655 ms |

Shared p99 passes 10 ms; unshared p99 passes 136 ms. Shared early-slope
baselines were 0.072 and 0.219 us/reader, giving a 0.366 us margin limit;
later was 0.215 us. Unshared early baselines were 3.156 and 4.097 us/Core,
giving a 5.038 us limit; later was 2.632 us.

| relay frame k | frame-to-last p50 | p99 |
| ------------: | -----------------: | --: |
| 1 | 0.267 ms | 1.385 ms |
| 100 | 0.304 ms | 1.509 ms |
| 10,000 | 4.243 ms | 9.313 ms |

### observer_latency

| W | R | run | pairs | p50 | p99 | max |
| -: | -: | :-- | ----: | --: | --: | --: |
| 10 | 1 | single | 40 | 0.307 ms | 0.863 ms | 0.863 ms |
| 1,000 | 1 | single | 2,860 | 0.276 ms | 0.416 ms | 0.445 ms |
| 10,000 | 1 | single | 28,580 | 0.551 ms | 1.158 ms | 1.322 ms |
| 10,000 | 10 | D=500 | 374,501 | 171.257 ms | 296.976 ms | 346.755 ms |
| 10,000 | 10 | D=5,000 | 2,749,623 | 2,553.503 ms | 3,078.248 ms | 3,220.576 ms |
| 10,000 | 1 | batch head, 100x1,000 | 100 | 1.595 ms | 8.757 ms | 9.162 ms |

The D=500 and D=5,000 fixed-formula bounds are 487.272 ms and 3,787.333 ms,
respectively; both pass. Single and batch-head p99s pass 10 ms.

The no-watch accept baseline was sampled again after the subscription rewrite:
`a50=120.708 us` and `119.125 us` in two runs. The rewrite cannot affect that
path, and decision 9 deliberately fixes the burst input to the pre-change
`155.542 us` so a run cannot redefine its own bound. The formula and its fixed
input therefore remain unchanged.

### slow_observer

| run | other observers p99 | max | distinct events/s | deliveries |
| :-- | -------------------: | --: | ----------------: | ---------: |
| a1 baseline | 1,810.056 ms | 1,847.026 ms | 2,690.5 | 2,749,708 |
| a2 baseline | 2,709.735 ms | 2,748.286 ms | 1,813.0 | 2,749,708 |
| b stalled reader + unread flat-map | 1,778.307 ms | 1,803.301 ms | 2,642.8 | 2,749,708 |
| c 100 ms reader | 2,365.705 ms | 2,426.122 ms | 1,826.4 | 2,749,708 |

Both slow-reader variants pass the baseline spread/10% margins.

### memory

| shape | open bytes | bytes/subscription | one-event bytes | bytes/reader |
| :---- | ---------: | -----------------: | --------------: | -----------: |
| shared | 11,453,784 | 1,145.4 | 6,364,588 | 636.5 |
| unshared | 383,029,064 | 38,302.9 | 29,891,740 | 2,989.2 |

The 1,000 stalled readers plus 1,000 unread flat-maps over 5,000 changes held
2,344,929,136 bytes more than the keeping-up twin at peak: **234.5 B per
queued item**, below the 382 B bound. After all readers caught up, retained
bytes over the twin were **0 B**, below 670,000 B. The longest instrumented
Core lock hold during churn was **69.696 ms**.

### Secondary benchmarks

| measure | result | threshold |
| :------ | :----- | :-------- |
| matcher, 10,000 watches x 1,000 events | linear 30.815 ms; indexed 3.108 ms; 156,256 pairs | indexed probe assertion passed |
| SQLite ingest W=10,000, D=500, MAX_BATCH=30 | total 169.987 ms; batch p50/p99/max 10.176/14.140/14.140 ms | recorded |
| SQLite ingest W=10,000, D=5,000, MAX_BATCH=30 | total 2.637 s; batch p50/p99/max 14.920/25.451/26.677 ms | recorded |
| subscription update at 10,000 results | p99 10.209 us | <= 50 us |
| cached results read | p99 375 ns | <= 1 us |
