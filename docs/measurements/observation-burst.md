# fava-observations burst measurements

Measured 2026-10-21 on an Apple M3 Max (arm64, 14 logical cores, 38,654,705,664 bytes
RAM), Rust `1.90.0 (1159e78c4 2025-09-14)`, Cargo `1.90.0`, release profile.
The before and after runs used the same signed inputs and observer registrations,
sequentially on the same machine, with no concurrent repository builds during the
recorded runs. Latencies remain machine/load dependent; these are individual captured
runs, not confidence intervals or a service-level guarantee.

## Reproduce

The baseline is commit `0e447f02e2a61a6c7b4cc2a55d15c24698315de8`
(branch `observation-burst-baseline`), which adds only diagnostic counters and an
ignored release measurement to the prior implementation. The optimized revision is
the commit containing this report. Use separate worktrees and their own target
directories; run one measurement at a time:

```sh
tools/cargow test -p fava-observations --release observation_burst -- \
  --ignored --nocapture --test-threads=1
```

No network, corpus download or database is involved. The test signs its corpus
before timing. The raw data is in [before](observation-burst-before.csv),
[after](observation-burst-after.csv), [steady before](observation-burst-steady-before.csv)
and [steady after](observation-burst-steady-after.csv).

## Workload and metrics

Each case starts with empty seeds and 128, 1,024 or 4,096 observers. There are 1,024
distinct text notes, 32 authors, 64 topic tags, an additional shared tag and ascending
timestamps. Each note arrives from relay A, then relay B, then relay B again with
unchanged metadata: 3,072 arrivals per case.

- **Partitioned:** each observer selects one of the 32 authors and text-note kind,
  with limit 20.
- **Overlap/broad:** each observer additionally selects one of 64 topic tags with
  limit 20. Every sixteenth observer also has an unconstrained filter with limit 20.
  Those broad filters deliberately require delivery on every arrival.
- **Candidate views:** distinct views reached by candidate routing, before residual
  predicate checks. The baseline considers every open view.
- **Predicates:** complete filter matches evaluated, rather than anchor lookups.
- **Held checks:** held bodies examined for replacement/deletion effects. This
  ordinary-text-note corpus needs none; it exposes the baseline's irrelevant scans.
- **View updates:** calls applying a change to an affected view, including unchanged
  duplicates. This measures fanout, not the number of published snapshots.
- **Latency:** synchronous `FavaObservations::update` time, including routing,
  matching, selection, snapshot construction and live-value publication. Aggregate
  elapsed time also includes arrival construction and measurement bookkeeping.
  Throughput is 3,072 divided by aggregate elapsed time; input is driven as fast as
  the synchronous path permits, with no artificial source rate.
- **Observer bytes:** increase in requested live allocation bytes across observer
  registration, excluding the prebuilt corpus.
- **Peak burst bytes:** maximum requested live allocation bytes during the timed
  burst, minus the preburst live baseline. It includes retained records and
  temporary selection/routing work. It is neither process RSS nor cumulative
  allocated bytes; allocator bookkeeping/fragmentation is excluded.

Counters and allocation instrumentation are private test-only diagnostics. The same
allocator bookkeeping runs in both revisions and adds measurement overhead.

## Aggregate results

Times are milliseconds; p99 values are microseconds. Rate includes duplicate relay
arrivals, rather than distinct event bodies.

| Mix | Observers | Burst before → after | Arrivals/s before → after | p99 before → after |
| --- | ---: | ---: | ---: | ---: |
| Partitioned | 128 | 91.982 → 22.430 | 33,398 → 136,959 | 60.750 → 24.542 |
| Overlap/broad | 128 | 467.991 → 99.841 | 6,564 → 30,769 | 229.084 → 74.083 |
| Partitioned | 1,024 | 794.811 → 180.849 | 3,865 → 16,987 | 413.792 → 169.125 |
| Overlap/broad | 1,024 | 4,427.850 → 890.961 | 694 → 3,448 | 2,518.750 → 738.042 |
| Partitioned | 4,096 | 3,654.249 → 869.053 | 841 → 3,535 | 2,135.458 → 848.500 |
| Overlap/broad | 4,096 | 21,880.984 → 4,568.285 | 140 → 672 | 12,210.375 → 3,803.375 |

| 4,096-observer work | Partitioned before → after | Overlap/broad before → after |
| --- | ---: | ---: |
| Candidate views | 12,582,912 → 393,216 | 12,582,912 → 1,155,072 |
| Complete predicates | 12,582,912 → 393,216 | 25,534,464 → 1,376,256 |
| Held checks | 167,608,320 → 0 | 169,839,360 → 0 |
| View updates | 393,216 → 393,216 | 1,155,072 → 1,155,072 |

The partitioned case eliminates 31 of 32 predicate checks; overlap/broad reduces
complete checks about 18.55 times. View fanout is unchanged: indexing removes
unrelated work, while genuinely matching observations still receive their updates.

## Steady-state phases

After 640 distinct notes, each author's 20-event limit is full. The remaining 384
notes supply one sample per phase: new body, additional relay, unchanged duplicate.
The full phase CSVs include all observer counts. At 4,096 observers:

| Mix / phase | p50 before → after (µs) | p99 before → after (µs) |
| --- | ---: | ---: |
| Partitioned / new body | 1,795.459 → 712.417 | 3,147.791 → 1,033.125 |
| Partitioned / new relay | 1,528.000 → 362.375 | 2,709.709 → 509.084 |
| Partitioned / unchanged duplicate | 1,501.625 → 26.541 | 2,701.334 → 44.458 |
| Overlap/broad / new body | 9,865.708 → 2,986.708 | 13,592.542 → 4,861.833 |
| Overlap/broad / new relay | 9,582.625 → 2,578.000 | 13,319.209 → 4,130.542 |
| Overlap/broad / unchanged duplicate | 9,307.458 → 133.375 | 11,566.000 → 255.583 |

Unchanged duplicates still perform candidate routing and matching. Their held
records and live revisions stay unchanged, avoiding snapshot construction.
New-body and additional-relay phases still pay the cost of producing changed
snapshots for matching views.

## Memory tradeoff and limits

Decimal MB below are requested live bytes divided by 1,000,000, rounded.

| Mix | Observers | Registration MB before → after | Peak burst MB before → after |
| --- | ---: | ---: | ---: |
| Partitioned | 128 | 0.288 → 0.432 | 3.821 → 4.797 |
| Overlap/broad | 128 | 0.388 → 0.676 | 5.288 → 6.505 |
| Partitioned | 1,024 | 2.305 → 3.422 | 28.119 → 35.956 |
| Overlap/broad | 1,024 | 3.103 → 5.272 | 38.189 → 47.975 |
| Partitioned | 4,096 | 9.217 → 13.676 | 111.359 → 142.854 |
| Overlap/broad | 4,096 | 12.411 → 21.016 | 150.749 → 189.995 |

Routing postings and per-filter ordered memberships consume more memory than the
scan. One immutable selected-record snapshot is shared by the view's internal state
and its published live value; changed records use temporary overlays. This avoids
retaining two full relay-association maps per selected event, while preserving old
snapshots held by consumers.

This proves bounded routing/selection improvements, not end-to-end relay or
`fava-events` latency, cache scale, live-filter churn or deletion-heavy throughput.
The mixed 4,096-observer case reaches about 672 arrivals/s here, so the evidence does
**not** establish thousands of arrivals/s for every observer mix. Its unavoidable
fanout and changed-snapshot construction remain significant. The next useful
experiment would measure publication cost/coalescing for that broad mix before
adding policy or structures. Interning, cross-arrival memoization and sharding remain
deferred.
