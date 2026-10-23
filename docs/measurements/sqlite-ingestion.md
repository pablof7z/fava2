# File-backed SQLite ingestion measurements

Baseline captured 2026-10-23 on an Apple M3 Max, 14 logical CPUs, 38,654,705,664 bytes RAM,
Rust `1.90.0 (1159e78c4 2025-09-14)`, Cargo `1.90.0`, release profile. Other repository builds
were stopped during the capture. The SQLite rewrite has not been measured yet; these values
establish the before case, rather than an improvement claim.

## Scope and reproduction

Run the baseline command at integrated revision `1ccf785`; its runtime and diagnostic source is
identical to the captured tree. Its additional changes are target documentation. Production
behavior is the baseline at `8e894e5`. The diagnostic feeds preconstructed, signed events
through `FavaEvents::accept`, its actual worker, `EventStore`, file-backed `SqliteStoreBackend`
transactions and `FavaObservations` callbacks. This includes cache visibility/metadata decisions,
pending-write bookkeeping, physical writes, matching, held-event changes and callback delivery.
It excludes relay transport, wire decoding, edge validation, signing and application rendering.
The callbacks update diagnostic clocks/counters rather than an application-owned collection.

```sh
tools/cargow test -p fava-observations --release sqlite_ingestion -- \
  --ignored --nocapture --test-threads=1
```

Run alone, with `ps` available for untimed RSS samples. The diagnostic creates a fresh SQLite file
in the OS temporary directory per case, commits its initial state, and removes the database after
verification. It needs no network or external database service. [Raw baseline output](sqlite-ingestion-baseline.txt)
contains all phase, query, allocation, RSS and storage values. These are single captured cases;
filesystem and scheduling variation are visible across cases, not confidence intervals. Bursts use
one producer, a small warm local database and explicit phase drains; they do not establish results
for concurrent producers, sustained disk saturation or databases larger than memory.

## Workload and completion points

Each case uses 2,048 initially stored text notes and 32 fixed authors. Notes carry a topic tag
from 64 topics, a shared tag and 128 padding characters in their content. The newest 128 stored
events initially lack their signatures. Initial records are associated with relay A. Construction,
signing, schema creation and the initial physical commit occur before timed ingestion.

There are 128, 1,024 or 4,096 main observations. Each selects an author/kind filter and a topic
filter, each with backfill limit 20. Every sixteenth also has an unconstrained filter. Admission
cycles through unscoped, A+B and B-only observations, so relay B makes previously unadmitted
events eligible. Another 64 exact-ID observations start with `limit(0)` and keep older coordinate
versions once received. One observation watches only completion markers. Actual registrations
therefore total 193, 1,089 and 4,161.

Four bursts run in order, draining each burst before the next:

1. **Ordinary:** 1,024 distinct notes, each from A, then B, then unchanged B again: 3,072 inputs.
2. **Signatures:** the newest 128 initially unsigned stored events arrive signed from B.
3. **Replacements:** old/new pairs for 64 addressable coordinates: 128 inputs. Exact-ID views
   retain the old versions; other matching views follow the new versions.
4. **Deletions:** 32 deletion events each target an already received event by their author,
   an event by another author, and an as-yet-unreceived event by their author. Those 32 late
   targets then arrive. Eight coordinate deletions remove old exact-ID-held versions while
   preserving the newer versions past the cutoff: 72 inputs total.

All workload filters exclude timestamps above 20,000. Each burst ends with an ordinary event at
timestamp 50,000 or later, selected only by the completion-marker observation. The actual
`fava-events` FIFO worker reaches this marker after all preceding observation callbacks finish.
A test-only `StoreBackend` delegate independently records the marker after the real SQLite
`write` returns. The physical writer is FIFO, so that commit follows all preceding writes.
These are separate endpoints; neither is inferred from a sleep or from a read-visible cache query.

The baseline performs 3,404 timed physical transactions: 3,400 workload inputs and four markers.
The one initial preload transaction is excluded. Marker overhead is included in drain times;
throughput input counts exclude the marker. No journal, synchronous or checkpoint settings are
overridden. The observed database journal mode is `delete`; the adapter uses SQLite defaults.
Physical completion means the SQLite transaction returned successfully, not a power-loss experiment.

## Baseline delivery and physical completion

All times are milliseconds. Producer submission includes cloning each record and diagnostic
bookkeeping; the individual handoff percentiles time only `accept`. Visible completion is the
marker callback; physical completion is the marker transaction's return. The difference can be
negative if writes finish before observation delivery.

| Main observations | Burst | Inputs | Output changes | Producer submission | Visible completion | Physical completion | Physical minus visible |
| ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 128 | Ordinary | 3,072 | 12,032 | 0.868 | 12.578 | 530.623 | 518.046 |
| 128 | Signatures | 128 | 1,504 | 0.034 | 1.260 | 30.915 | 29.654 |
| 128 | Replacements | 128 | 1,624 | 0.031 | 45.817 | 46.549 | 0.732 |
| 128 | Deletions | 72 | 624 | 0.018 | 60.984 | 61.597 | 0.612 |
| 1,024 | Ordinary | 3,072 | 96,256 | 0.773 | 73.468 | 604.771 | 531.303 |
| 1,024 | Signatures | 128 | 12,032 | 0.053 | 8.376 | 32.359 | 23.983 |
| 1,024 | Replacements | 128 | 11,904 | 0.032 | 46.927 | 47.426 | 0.499 |
| 1,024 | Deletions | 72 | 4,736 | 0.019 | 60.865 | 61.381 | 0.516 |
| 4,096 | Ordinary | 3,072 | 385,024 | 0.919 | 383.061 | 524.291 | 141.230 |
| 4,096 | Signatures | 128 | 48,128 | 0.042 | 40.261 | 40.512 | 0.251 |
| 4,096 | Replacements | 128 | 47,296 | 0.029 | 49.685 | 50.031 | 0.347 |
| 4,096 | Deletions | 72 | 18,880 | 0.018 | 65.401 | 65.668 | 0.266 |

At 4,096 main observations, the ordinary burst completes visible work at about 8,020 arrivals/s,
and commits at about 5,859 arrivals/s. Each distinct note generates three arrivals, so the
corresponding distinct-note rates are 2,673/s and 1,953/s. The submillisecond producer handoff
does not establish either processing rate: queued work continues after producers return.

Per-input latency runs from the timestamp immediately before submission. For each input that
produces output, the diagnostic records its first and last affected callback. A/B admission
selects the correct causal input; removals are assigned to their replacement/deletion input.
Inputs with no output are excluded from visible-latency percentiles, while the marker endpoint
still includes their processing. The ordinary burst has 2,048 visible inputs and 1,024 unchanged
duplicate inputs. Deletions have 40 visible inputs and 32 suppressed late targets.

| 4,096-observation burst | Handoff p99 µs | First visible p50/p99 ms | Last visible p50/p99 ms | Commit p50/p99 ms | Backend write p50/p99 µs |
| --- | ---: | ---: | ---: | ---: | ---: |
| Ordinary | 0.333 | 189.226 / 377.463 | 189.332 / 377.576 | 265.649 / 518.445 | 221.583 / 353.583 |
| Signatures | 0.208 | 21.189 / 39.719 | 21.331 / 39.913 | 21.373 / 39.874 | 232.750 / 397.125 |
| Replacements | 0.208 | 25.351 / 48.864 | 25.474 / 49.091 | 25.570 / 49.122 | 313.708 / 409.375 |
| Deletions | 1.625 | 18.429 / 65.106 | 18.750 / 65.357 | 16.957 / 65.412 | 361.625 / 701.166 |

Backend-write duration surrounds the actual delegated SQLite call, including its connection-lock
wait and transaction work; completion bookkeeping follows that timed call. Queue metrics are
sampled counter gaps, not a new product queue API: submitted minus cache-accepted inputs, and
cache-accepted minus physically committed writes. At 4,096 observations the ordinary burst's
sampled maxima are 3,069 and 870 respectively. This diagnostic does not isolate exact time spent
in matching, encoding, lock contention or individual SQL statements.

## Backfill and filtered reads

Opening every observation is timed separately. Initial data is already physically committed;
backfill uses the actual `FavaEvents::query` path and includes selection and initial callbacks.

| Main observations | Actual registrations | Backfill/open ms |
| ---: | ---: | ---: |
| 128 | 193 | 311.682 |
| 1,024 | 1,089 | 2,510.959 |
| 4,096 | 4,161 | 10,031.457 |

After all physical writes drain, each one-shot shape runs 16 times through
`FavaObservations::query`, including cache reads, relationship decisions and final selection.
The result is checked after each timed query. These are warm, small-database reads; p99 of 16
samples is the maximum sample, not a stable tail estimate.

| 4,096-observation case query | Returned | p50 µs | Maximum µs |
| --- | ---: | ---: | ---: |
| Exact ID | 1 | 6.333 | 49.541 |
| Author + kind, limit 20 | 20 | 3,591.042 | 3,665.208 |
| Topic tag, limit 20 | 20 | 3,859.209 | 4,249.334 |
| Kind, limit 20 | 20 | 5,592.375 | 6,446.166 |

## Storage and memory context

All three cases end with the same 3,204 readable event records, including four markers. Reopening
the file verifies that set independently of pending cache state. The baseline database occupies
2,416,640 bytes: 590 pages of 4,096 bytes, zero freelist pages, and no WAL file. Its tables contain
3,204 `records` rows, 64 `coordinates` rows and 96 author-qualified `deleted_ids` rows. Later
schema/index comparisons must report physical size and row inventories alongside latency.

The existing test allocator counts **requested Rust allocation bytes** across threads. It excludes
native SQLite allocations, allocator headers/fragmentation and retained free allocator capacity.
Peak growth is the highest requested live-byte count since the phase began. Retained deltas are
signed and include all Rust state alive at the sample, including observation membership, queued
records and diagnostic sample buffers. Allocation traffic sums successful requested allocation/
reallocation sizes; a realloc counts its full new size, not only its growth. This is not bytes copied.

| 4,096-observation burst | Rust growth after visible marker received MB | Rust growth after physical marker received MB | Peak Rust growth MB | Allocation traffic MB |
| --- | ---: | ---: | ---: | ---: |
| Ordinary | 60.820 | 59.173 | 60.850 | 290.458 |
| Signatures | −3.421 | −3.421 | 0.196 | 17.908 |
| Replacements | 17.270 | 17.266 | 17.293 | 41.676 |
| Deletions | −0.117 | −0.121 | 1.750 | 101.761 |

MB means 1,000,000 bytes. Registration in the 4,096 case adds 93.057 MB of requested live Rust
allocations, measured after corpus/preload construction and including registry, cache/delegate
setup, held backfill and diagnostic registrations. The much larger deletion allocation traffic
than retained growth is temporary work, not 101 MB permanently added to the database or application.
Live-byte samples run on the measurement thread immediately after each marker is received; they
can lag the endpoint timestamp recorded on the worker. Handoff measurements near 0.041 µs are
close to this clock/instrumentation floor.

Process RSS is sampled using `ps` only outside timed work, after physical completion. It includes
native SQLite memory and allocator retention, but is neither exclusive ownership nor peak RSS.
Cases run in one process in increasing size, so earlier cases' allocator retention can remain.
RSS is 94,432 → 159,568 KiB across registration for the 4,096 case, 212,224 KiB after its ordinary
physical drain and 236,672 KiB after final queries/inventory. These absolute samples provide
context for the same ordered before/after run; they do not measure a clean per-observer footprint.

## Correctness and limits

The diagnostic independently combines the limited initial backfill with later arrivals, applies
pure replacement/deletion/filter rules and compares every held ID. Matching live arrivals retain
unlimited growth; exact-ID-held older versions survive replacement and disappear under their
author's deletion/cutoff. Wrong-author targets remain, deletion-before-target events are suppressed,
and every finally held event has a signature. Physical FIFO IDs, committed-input count, zero cache
failure counters, reopened records and one-shot query results are checked as well.

All event fields/IDs, observation definitions, phase ordering, database initial state and diagnostic
callbacks must remain the same for the after run. Any changed durability setting, retained-state
cost or regression must be reported explicitly. The current baseline establishes no rewrite gain.

## Raw record schemas

The `ingestion` header in the raw file defines its phase rows. Other row layouts are:

```text
backfill,main_observations,actual_registrations,elapsed_ms
registration_memory,main_observations,rust_live_growth_bytes,rss_before_kib,rss_after_kib
phase_memory,main_observations,phase,rust_visible_growth_bytes,rust_physical_growth_bytes,rust_peak_growth_bytes,rust_allocation_traffic_bytes,rust_allocation_calls,rss_after_physical_kib
query,main_observations,shape,repetitions,result_count,p50_us,p99_us
database,main_observations,database_file_bytes,wal_file_bytes
sqlite_layout,main_observations,journal_mode,page_count,page_size_bytes,freelist_pages
table_rows,main_observations,table_name,row_count
final_rss_kib,main_observations,rss_kib
```
