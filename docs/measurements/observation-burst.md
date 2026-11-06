# fava-observations incremental delivery measurements

Measured 2026-10-22 on an Apple M3 Max (arm64, 14 logical cores, 38,654,705,664 bytes
RAM), Rust `1.90.0 (1159e78c4 2025-09-14)`, Cargo `1.90.0`, release profile. No other
repository builds ran during either capture. These are single captured runs, not confidence
intervals or network/application throughput guarantees.

The comparison is the previous **snapshot-producing indexed implementation** against incremental
delivery. Both apply backfill-only limits and let subsequent matching events grow membership.
The earlier full-scan/index comparison is replaced here; it does not measure this change.

## Reproduce

The captured runs used this command in their historical trees:

```sh
tools/cargow test -p fava-observations --release observation_burst -- \
  --ignored --nocapture --test-threads=1
```

Run the current diagnostic through Bazel in an otherwise idle worktree:

```sh
tools/bazelw test -c opt //crates/fava-observations:tests --nocache_test_results --test_output=streamed \
  --test_arg=observation_burst --test_arg=--ignored --test_arg=--nocapture --test_arg=--test-threads=1
```

The snapshot baseline is commit `5e19fce`; historical captures used the Cargo release profile.
The command above runs the current diagnostic through Bazel. Incremental production source
is `77a7a15`; the commit containing this report supplies its adapted diagnostic and correctness
checks. The diagnostic generates its corpus and uses an in-memory SQLite cache; it needs no
network or external services. Captured values are in [aggregate results](observation-burst.csv)
and [steady phases](observation-burst-steady.csv).

## Workload

There are 640 stored text notes and 1,024 distinct live text notes: 32 authors, 64 topic tags,
one additional shared tag and ascending timestamps. The first 100 stored events initially lack
their signatures; all other events are signed. Event construction/signing and backfill happen
before arrival timing.

Each live event arrives from relay A, then relay B, then relay B again: 3,072 arrivals per case.
All observations are unscoped in this diagnostic; separate behavioral regressions cover shared
A+B scopes, B-only admission, negative matches, memo eviction and invalidation.

- **Partitioned:** one author/kind filter per observation, backfill limit 20. Every view starts
  with 20 events and grows to 52.
- **Overlap/broad:** also one topic filter with backfill limit 20; every sixteenth observation
  also has an unconstrained filter with backfill limit 20. Filters can overlap. Backfill cardinalities
  range from 20 to 40, grown cardinalities from 52 to 1,064. Broad observations begin at 39 or 40
  and grow by all 1,024 live events, crossing 1,000 held events.
- **Signed resubmissions:** after the arrival phase, the first 100 stored events arrive signed.
  This upgrades signatures where already held and admits matching events excluded by the initial
  backfill limit. It exercises both early held-ID handling and ordinary new admission.
- **Removals:** the same 100 IDs are removed from held selections afterward. Separate regressions
  exercise removal after cache eviction.

The old output is a retained sorted event snapshot; its output count is the number of changed
snapshot revisions. The new callback increments a counter without retaining a client collection.
Its output count is the number of delivered event changes. On this workload each arrival affects
at most one selected ID per view, so those counts are directly comparable. Final IDs are checked
against the same plain membership oracle; every held event is signed after the signature phase.
Signing, initial selection and final checks are outside the timed intervals.

## Arrival results

Times are milliseconds; p99 is microseconds. Arrivals/s includes both relay-only arrivals for each
distinct event. The distinct live-event rate is therefore one third of that value.

| Mix | Observations | Snapshot → incremental ms | Arrivals/s snapshot → incremental | p99 snapshot → incremental µs |
| --- | ---: | ---: | ---: | ---: |
| Partitioned | 128 | 9.287 → 3.261 | 330,785 → 942,042 | 10.666 → 3.208 |
| Overlap/broad | 128 | 198.840 → 7.847 | 15,450 → 391,487 | 372.417 → 6.375 |
| Partitioned | 1,024 | 68.206 → 17.122 | 45,040 → 179,418 | 123.125 → 16.958 |
| Overlap/broad | 1,024 | 1,614.921 → 56.756 | 1,902 → 54,126 | 2,992.750 → 47.250 |
| Partitioned | 4,096 | 464.655 → 98.925 | 6,611 → 31,054 | 548.292 → 107.416 |
| Overlap/broad | 4,096 | 7,897.051 → 309.361 | 389 → 9,930 | 16,428.792 → 292.792 |

For 4,096 overlap/broad observations, this is about 3,310 distinct live events/s including the
cost of their two additional relay arrivals. It is an owner-path measurement with a minimal
callback: transport, persistence, application rendering and application-owned collections are
not timed. Backfill registration is also outside arrival timing.

| 4,096-observation arrival work | Partitioned snapshot → incremental | Overlap/broad snapshot → incremental |
| --- | ---: | ---: |
| Candidate views needing full predicates | 393,216 → 131,072 | 1,155,072 → 385,024 |
| Complete filter predicates | 393,216 → 131,072 | 1,376,256 → 458,752 |
| View applications, including duplicates | 393,216 → 393,216 | 1,155,072 → 1,155,072 |
| Output changes | 131,072 → 131,072 | 385,024 → 385,024 |
| Relay-only output changes | 0 → 0 | 0 → 0 |

The 256 broad observations necessarily receive every new event: 262,144 of the 385,024 additions.
Memoization removes repeated candidate matching, not this required output fanout. Held-ID lookups
still run on relay-only repeats to detect signature updates; a cold memo can still prepare tags
and look up candidates before excluding holders. This is not a claim of zero duplicate work.

The last 384 distinct live events of each arrival phase provide steady latency samples:

| 4,096-observation phase | Partitioned p50/p99 µs snapshot → incremental | Overlap/broad p50/p99 µs snapshot → incremental |
| --- | ---: | ---: |
| New event | 390.042/688.209 → 60.875/120.042 | 12,565.125/20,276.125 → 220.708/329.666 |
| New relay | 33.666/117.834 → 13.583/21.625 | 241.833/496.416 → 44.500/122.208 |
| Unchanged duplicate | 25.334/88.958 → 12.500/19.042 | 102.292/282.000 → 41.584/62.417 |

| 4,096-observation later phase | Partitioned ms snapshot → incremental | Overlap/broad ms snapshot → incremental |
| --- | ---: | ---: |
| 100 signed resubmissions | 50.716 → 9.194 | 1,840.574 → 25.922 |
| 100 removals | 40.470 → 5.209 | 1,594.830 → 16.267 |

Partitioned signed resubmissions perform zero full filter matches in the new path; all affected
events are held. Overlap/broad resubmissions perform 24,704 matches for previously unheld
candidates, down from 44,800. Each implementation delivers 37,504 changes in that phase and
37,504 removals in the final phase.

## Memory and allocation traffic

All values below use decimal MB (1,000,000 bytes). A test-only process-wide allocator counts
requested live bytes, successful allocation/reallocation sizes and calls. It excludes allocator
headers, fragmentation and reserved address space; **it is not RSS**. Background cache work can
contribute to these process-wide counts. The same instrumented allocator is used on both paths.

- **Registration:** live-byte increase from before cache/registry creation through limited
  backfill, including filters, indexes, held membership and retained library output state.
  The prebuilt corpus is excluded. Application-owned output collections are excluded.
- **Retained growth:** live bytes at the end of the phase minus its starting live baseline.
- **Peak growth:** highest live-byte count during the phase minus that same baseline, including
  retained state and temporary routing/output work.
- **Allocation traffic:** sum of requested sizes for successful allocations and reallocations
  during the phase. A realloc counts its full new requested size. This is neither retained
  memory nor bytes physically copied.

Negative retained/peak differences are reported as zero. Timing and allocation counters are
captured before output-count sampling or final correctness checks. Latency sample storage is
preallocated before its phase. Aggregate time includes constructing each input projection and
measurement bookkeeping; per-arrival latency starts after input construction and includes routing,
matching, held-state work, output delivery and input destruction. No stage timings isolate any
single mechanism's contribution to the overall improvement.

| Mix | Observations | Registration MB snapshot → incremental | Arrival retained MB snapshot → incremental | Arrival peak MB snapshot → incremental | Arrival allocation traffic MB snapshot → incremental |
| --- | ---: | ---: | ---: | ---: | ---: |
| Partitioned | 128 | 2.734 → 2.881 | 0.963 → 0.754 | 0.967 → 0.756 | 17.871 → 6.890 |
| Overlap/broad | 128 | 3.233 → 3.370 | 3.061 → 2.165 | 3.081 → 2.167 | 112.328 → 14.268 |
| Partitioned | 1,024 | 21.283 → 18.539 | 6.848 → 4.775 | 6.853 → 4.779 | 103.481 → 24.411 |
| Overlap/broad | 1,024 | 25.188 → 22.362 | 22.738 → 15.166 | 22.762 → 15.175 | 848.290 → 75.532 |
| Partitioned | 4,096 | 84.962 → 72.311 | 27.126 → 18.664 | 27.142 → 18.675 | 400.190 → 87.059 |
| Overlap/broad | 4,096 | 100.509 → 87.526 | 90.041 → 59.579 | 90.085 → 59.610 | 3,368.115 → 283.520 |

For 4,096 overlap/broad observations, arrival allocation calls fall from 4,438,343 to 1,175,367.
Signed-resubmission allocation traffic falls from 527.195 MB to 12.165 MB; removal traffic from
512.323 MB to 6.356 MB. Incremental delivery removes retained snapshot arrays and their live
reconstruction, while held event references and membership/index nodes still grow with selected
events. The measurements combine that change with timestamp-free input projection, direct holder
handling and bounded matching memoization; they do not attribute exact timing percentages.

The memo is finite disposable computation state: 16,384 `(event ID, admission-context ID)` keys,
with no retained events, timestamps or per-event relay histories. An isolated allocator diagnostic
measured 557,176 requested live bytes for an empty routing registry including its preallocated LRU
table. One two-relay zero-filter context added 6,648 bytes, including scope/posting/registration
structures. Filling 16,384 entries brought that routing instance to 1,481,328 bytes total. Each
ordinary benchmark case ends its arrival phase with 1,024 completed keys in one unscoped context.
The fixed memo cost increases registration memory in the 128-observation cases; it is not free.

## Behavioral evidence

Focused regressions cover complete held-filter justification despite an exact-ID `limit(0)`,
older live arrivals, unlimited live growth, no deletion refill, replacements and signatures after
cache eviction, scoped admission, bounded memo eviction/recomputation, new/refilter invalidation,
stale routed generations, and registration before the initial source read finishes. Callback
regressions exercise query/new-observation/filter changes, self-close during multi-item effects,
and callback-triggered registration invalidation. Signature and removal delivery bypass memoized
match results.
