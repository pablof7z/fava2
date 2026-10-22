# fava-observations burst measurements

Measured 2026-10-21 on an Apple M3 Max (arm64, 14 logical cores, 38,654,705,664 bytes
RAM), Rust `1.90.0 (1159e78c4 2025-09-14)`, Cargo `1.90.0`, release profile.
The scan and indexed cases ran sequentially in one binary, with no concurrent
repository builds during the captured run. These are individual captured cases,
not confidence intervals or a service-level guarantee.

Both paths obey the corrected contract: event results, backfill-only limits, growing
live lists and no relay-only publications. The previously capped measurements cannot
establish throughput under these semantics and are replaced by this comparison.

## Reproduce

From the commit containing this report, in an otherwise idle checkout:

```sh
tools/cargow test -p fava-observations --release observation_burst -- \
  --ignored --nocapture --test-threads=1
```

The diagnostic needs no network, database or downloaded corpus. Raw output is in
[aggregate results](observation-burst.csv) and [steady phases](observation-burst-steady.csv).

The test-only scan baseline considers every view and checks every filter. The indexed
path uses production candidate routing. Both use the same selection, held-event state,
ordering, publication and event-only output implementation. The scan case discards unused
routing registrations before measuring registration memory; both retain the same holder
indexes. This comparison isolates routing, rather than contrasting different result semantics.

## Workload and metric definitions

The corpus contains 640 stored text notes plus 1,024 distinct live text notes, with
32 authors, 64 topic tags, an additional shared tag and ascending timestamps. Signing
and backfilling happen before burst timing. Each live note arrives from relay A, then relay
B, then relay B again with unchanged metadata: 3,072 arrivals per case.

- **Partitioned:** each observer selects one of 32 authors and text-note kind, with
  backfill limit 20. Each view starts with 20 events and ends with 52.
- **Overlap/broad:** each observer also selects one of 64 topic tags, with backfill limit
  20. Every sixteenth observer has an unconstrained filter with backfill limit 20.
  The tag selection overlaps that observer's author selection. Broad views start with
  39 or 40 events across their filters and grow to 1,063 or 1,064.
- **Candidate views:** distinct views reached before residual predicate checks.
  The scan considers every open view.
- **Predicates:** complete filter matches evaluated, rather than anchor lookups.
- **Held checks:** events examined for relationship effects. This ordinary-event corpus
  needs none.
- **View updates:** calls applying a change to an affected view, including relay-only
  duplicates. **Published changes** counts actual live result revisions during the burst.
- **Latency:** synchronous update time, including routing, matching, held-state work
  and any result publication. Aggregate elapsed time also includes arrival construction
  and measurement bookkeeping. Arrivals are driven as fast as this path permits;
  throughput is 3,072 divided by elapsed time, including duplicate relay arrivals.
- **Observer bytes:** requested live allocation increase across registration, including
  held backfill events and excluding the prebuilt corpus.
- **Peak burst bytes:** maximum requested live allocation bytes during the timed burst,
  minus the preburst live baseline. It includes retained state and temporary work.
  Neither metric is RSS or cumulative allocation; allocator bookkeeping/fragmentation
  is excluded.

The private test-only allocation counter adds common measurement overhead. Correctness
checks run after timing and peak capture. Every case verifies equal ordered event IDs
between paths, growth beyond backfill limits and exactly one published change per matching
new-event arrival. Both relay-only phases produce zero publications.

## Aggregate results

Burst times are milliseconds; p99 is microseconds. These rates include both relay-only phases.

| Mix | Observers | Burst scan → indexed | Arrivals/s scan → indexed | p99 scan → indexed |
| --- | ---: | ---: | ---: | ---: |
| Partitioned | 128 | 21.435 → 8.700 | 143,317 → 353,103 | 16.167 → 9.333 |
| Overlap/broad | 128 | 213.965 → 189.860 | 14,357 → 16,180 | 371.000 → 383.208 |
| Partitioned | 1,024 | 153.249 → 59.008 | 20,046 → 52,061 | 104.209 → 62.000 |
| Overlap/broad | 1,024 | 1,715.036 → 1,538.273 | 1,791 → 1,997 | 3,099.292 → 3,153.292 |
| Partitioned | 4,096 | 802.996 → 311.235 | 3,826 → 9,870 | 646.916 → 324.583 |
| Overlap/broad | 4,096 | 9,083.189 → 7,368.670 | 338 → 417 | 15,418.792 → 14,383.167 |

| 4,096-observer work | Partitioned scan → indexed | Overlap/broad scan → indexed |
| --- | ---: | ---: |
| Candidate views | 12,582,912 → 393,216 | 12,582,912 → 1,155,072 |
| Complete predicates | 12,582,912 → 393,216 | 25,952,256 → 1,376,256 |
| Held relationship checks | 0 → 0 | 0 → 0 |
| View updates | 393,216 → 393,216 | 1,155,072 → 1,155,072 |
| Published changes | 131,072 → 131,072 | 385,024 → 385,024 |
| Final selected event references | 212,992 → 212,992 | 471,936 → 471,936 |

Partitioned predicates fall 32 times; overlap/broad predicates fall about 18.86 times.
Actual output fanout is equal. These work reductions do not imply an equivalent
throughput gain: matching new events still change many growing lists.

## Steady phases

The final 384 live notes provide 384 samples per phase, after another 640 live notes
have already grown the results. At 4,096 observers:

| Mix / phase | p50 scan → indexed (µs) | p99 scan → indexed (µs) |
| --- | ---: | ---: |
| Partitioned / new event | 510.833 → 286.875 | 734.875 → 350.333 |
| Partitioned / new relay | 165.292 → 31.750 | 264.292 → 39.875 |
| Partitioned / unchanged duplicate | 148.750 → 24.084 | 225.459 → 32.125 |
| Overlap/broad / new event | 12,717.375 → 11,710.125 | 16,633.125 → 15,599.084 |
| Overlap/broad / new relay | 723.916 → 254.958 | 1,123.084 → 392.750 |
| Overlap/broad / unchanged duplicate | 387.917 → 88.167 | 740.417 → 138.416 |

Relay-only contributions still route and match, but preserve event-list revisions.
The new-event phase dominates the mixed case. Tail improvements are inconsistent across
observer counts; the raw CSV records higher indexed p99 in some smaller mixed cases.
The new-event phase includes selection and immutable-list publication,
which were not timed separately, so the measurements establish no exact division of
cost between them.

## Memory and practical limits

Decimal MB are requested live bytes divided by 1,000,000, rounded.

| Mix | Observers | Registration MB scan → indexed | Peak burst MB scan → indexed |
| --- | ---: | ---: | ---: |
| Partitioned | 128 | 1.284 → 1.325 | 0.967 → 0.967 |
| Overlap/broad | 128 | 1.523 → 1.600 | 3.081 → 3.081 |
| Partitioned | 1,024 | 9.756 → 10.046 | 6.859 → 6.853 |
| Overlap/broad | 1,024 | 11.635 → 12.125 | 22.765 → 22.762 |
| Partitioned | 4,096 | 38.866 → 40.015 | 27.163 → 27.142 |
| Overlap/broad | 4,096 | 46.363 → 48.256 | 90.093 → 90.085 |

Routing postings add registration memory. The view stores event Arcs and memberships,
sharing its immutable event-Arc snapshot with the published value. It retains no
relay-association maps. Required live growth also increases held state and list sizes.

This measures local observation dispatch and publication, not network, database,
`fava-events`, live-filter churn or deletion-heavy throughput. The indexed broad
4,096-observer case reaches about 417 arrivals/s here; it does not establish thousands
of arrivals/s for every mix. Stage timings of the new-event path would be the next
useful experiment before changing publication/coalescing behavior. No new coalescing
policy, interning, cross-arrival memoization or sharding is selected by this result.
