# File-backed SQLite ingestion measurements

Before/after captured 2026-10-23 on an Apple M3 Max, 14 logical CPUs, 38,654,705,664 bytes RAM,
Rust `1.90.0 (1159e78c4 2025-09-14)`, Cargo `1.90.0`, release profile. Other repository builds
were stopped during each capture. The parsed/indexed schema improves backfill and selective reads,
but exact-ID reads, broad kind reads and several physical-write phases regress. Storage grows
28.8%. One repeat per source confirms those directions; ordinary app-visible delivery varies
enough that these runs do not establish an improvement there.
The later [direct-candidate read followup](#direct-candidate-read-followup) removes a redundant
event-row lookup; its separate capture preserves the original comparison below. The later
[compact event-sequence schema](#compact-event-sequence-schema) cuts the file 39.2% and
reports per-table bytes.

## Scope and reproduction

The baseline was captured at integrated revision `1ccf785`; its runtime and diagnostic source is
identical to the captured baseline tree. Its additional changes are target documentation.
Production behavior is the baseline at `8e894e5`. The after revision is `96f2a2d`, including the
parsed schema and coherent read transaction. The diagnostic source, dependency declarations,
corpus and callbacks are unchanged. The diagnostic feeds preconstructed, signed events
through `FavaEvents::accept`, its actual worker, `EventStore`, file-backed `SqliteStoreBackend`
transactions and `FavaObservations` callbacks. This includes cache visibility/metadata decisions,
pending-write bookkeeping, physical writes, matching, held-event changes and callback delivery.
It excludes relay transport, wire decoding, edge validation, signing and application rendering.
The callbacks update diagnostic clocks/counters rather than an application-owned collection.

The captured runs used this command in their historical trees:

```sh
tools/cargow test -p fava-observations --release sqlite_ingestion -- \
  --ignored --nocapture --test-threads=1
```

Run the current diagnostic through Bazel from the repository root:

```sh
tools/bazelw test -c opt //crates/fava-observations:tests --nocache_test_results --test_output=streamed \
  --test_arg=sqlite_ingestion --test_arg=--ignored --test_arg=--nocapture --test_arg=--test-threads=1
```

The command above runs the current diagnostic through Bazel; historical captures used the Cargo
release profile. Run alone, with `ps` available for untimed RSS samples. The diagnostic creates a fresh SQLite file
in the OS temporary directory per case, commits its initial state, and removes the database after
verification. It needs no network or external database service. The [baseline](sqlite-ingestion-baseline.txt),
[after](sqlite-ingestion-after.txt), [baseline repeat](sqlite-ingestion-baseline-repeat.txt) and
[after repeat](sqlite-ingestion-after-repeat.txt) contain the phase, query, allocation, RSS and
storage values. Filesystem and scheduling variation are visible across these two captures per
source; they are not confidence intervals. Bursts use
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
overridden. Both observed database journal modes are `delete`; journaling/synchronous defaults
remain unchanged. The new schema enables foreign keys for related-row deletion.
Physical completion means the SQLite transaction returned successfully, not a power-loss experiment.

## Delivery and physical completion

All times are milliseconds. Producer submission includes cloning each record and diagnostic
bookkeeping; the individual handoff percentiles time only `accept`. Visible completion is the
marker callback; physical completion is the marker transaction's return. The difference can be
negative if writes finish before observation delivery.

The first captures below use `before → after`. Input and output counts match in all four runs.

| Main observations | Burst | Inputs | Output changes | Visible completion ms | Physical completion ms |
| ---: | --- | ---: | ---: | ---: | ---: |
| 128 | Ordinary | 3,072 | 12,032 | 12.578 → 12.610 | 530.623 → 1,037.847 |
| 128 | Signatures | 128 | 1,504 | 1.260 → 1.285 | 30.915 → 53.466 |
| 128 | Replacements | 128 | 1,624 | 45.817 → 99.655 | 46.549 → 100.616 |
| 128 | Deletions | 72 | 624 | 60.984 → 55.441 | 61.597 → 59.914 |
| 1,024 | Ordinary | 3,072 | 96,256 | 73.468 → 71.793 | 604.771 → 781.174 |
| 1,024 | Signatures | 128 | 12,032 | 8.376 → 8.264 | 32.359 → 36.205 |
| 1,024 | Replacements | 128 | 11,904 | 46.927 → 72.871 | 47.426 → 73.977 |
| 1,024 | Deletions | 72 | 4,736 | 60.865 → 48.548 | 61.381 → 49.523 |
| 4,096 | Ordinary | 3,072 | 385,024 | 383.061 → 342.017 | 524.291 → 770.936 |
| 4,096 | Signatures | 128 | 48,128 | 40.261 → 43.108 | 40.512 → 43.488 |
| 4,096 | Replacements | 128 | 47,296 | 49.685 → 75.334 | 50.031 → 75.978 |
| 4,096 | Deletions | 72 | 18,880 | 65.401 → 51.377 | 65.668 → 52.226 |

At 4,096 main observations, the first ordinary capture completes visible work at about
8,020 → 8,982 arrivals/s, but commits at 5,859 → 3,985 arrivals/s. Each distinct note generates
three arrivals, so distinct-note rates are one third of those values. Producer submission is
0.919 → 0.712 ms; that handoff does not establish either processing rate, since queued work
continues after producers return.

The immediate paired repeat retains the physical-write regressions. Its ordinary visible
endpoint reverses the first run's small apparent gain, so this is not evidence of consistently
faster app-visible ordinary delivery:

| 4,096-observation repeat | Visible completion ms before → after | Physical completion ms before → after |
| --- | ---: | ---: |
| Ordinary | 314.854 → 323.803 | 500.697 → 898.409 |
| Signatures | 37.007 → 35.531 | 37.762 → 35.966 |
| Replacements | 53.213 → 70.418 | 53.506 → 70.965 |
| Deletions | 63.151 → 48.067 | 63.475 → 48.871 |

Per-input latency runs from the timestamp immediately before submission. For each input that
produces output, the diagnostic records its first and last affected callback. A/B admission
selects the correct causal input; removals are assigned to their replacement/deletion input.
Inputs with no output are excluded from visible-latency percentiles, while the marker endpoint
still includes their processing. The ordinary burst has 2,048 visible inputs and 1,024 unchanged
duplicate inputs. Deletions have 40 visible inputs and 32 suppressed late targets.

| 4,096-observation burst | Last visible p50 ms before → after | Last visible p99 ms before → after | Commit p99 ms before → after | Backend write p50 µs before → after |
| --- | ---: | ---: | ---: | ---: |
| Ordinary | 189.332 → 170.928 | 377.576 → 337.670 | 518.445 → 762.359 | 221.583 → 215.583 |
| Signatures | 21.331 → 19.547 | 39.913 → 42.745 | 39.874 → 42.759 | 232.750 → 250.334 |
| Replacements | 25.474 → 36.983 | 49.091 → 74.097 | 49.122 → 74.682 | 313.708 → 551.916 |
| Deletions | 18.750 → 29.717 | 65.357 → 51.338 | 65.412 → 51.788 | 361.625 → 679.833 |

Backend-write duration surrounds the actual delegated SQLite call, including its connection-lock
wait and transaction work; completion bookkeeping follows that timed call. Queue metrics are
sampled counter gaps, not a new product queue API: submitted minus cache-accepted inputs, and
cache-accepted minus physically committed writes. At 4,096 observations the ordinary burst's
sampled maxima are 3,069 → 3,071 and 870 → 1,734 respectively. These counters include markers.
The larger physical backlog is consistent with the longer ordinary commit interval. This
diagnostic does not isolate exact time spent
in matching, encoding, lock contention or individual SQL statements.

## Backfill and filtered reads

Opening every observation is timed separately. Initial data is already physically committed;
backfill uses the actual `FavaEvents::query` path and includes selection and initial callbacks.

| Main observations | Actual registrations | Backfill/open ms before → after |
| ---: | ---: | ---: |
| 128 | 193 | 311.682 → 77.239 |
| 1,024 | 1,089 | 2,510.959 → 615.720 |
| 4,096 | 4,161 | 10,031.457 → 2,516.276 |

The repeated 4,096-observation case is 9,459.314 → 2,368.710 ms, also about four times faster.

After all physical writes drain, each one-shot shape runs 16 times through
`FavaObservations::query`, including cache reads, relationship decisions and final selection.
The result is checked after each timed query. These are warm, small-database reads; p99 of 16
samples is the maximum sample, not a stable tail estimate.

| 4,096-observation case query | Returned | First p50 µs before → after | Repeat p50 µs before → after |
| --- | ---: | ---: | ---: |
| Exact ID | 1 | 6.333 → 9.125 | 6.250 → 9.042 |
| Author + kind, limit 20 | 20 | 3,591.042 → 292.667 | 3,628.667 → 286.583 |
| Topic tag, limit 20 | 20 | 3,859.209 → 184.959 | 3,848.167 → 183.625 |
| Kind, limit 20 | 20 | 5,592.375 → 9,591.458 | 5,633.333 → 10,829.500 |

The selective author/kind and topic reads improve about 12–13× and 21×. Exact-ID latency increases
about 44–45%, approximately 2.8 µs per call. Broad kind reads are 72–92% slower in these captures.
At `96f2a2d`, single-ID reconstruction executes four SELECTs plus a read transaction, versus one
record SELECT before. A broad kind read still hydrates most stored events before final selection
applies its limit; the new representation loads event fields, tag fields and relay associations
separately. These are source-level cost differences, not measured attribution of each slowdown.

## Storage and memory context

All three cases end with the same 3,204 readable event records, including four markers. Reopening
the file verifies that set independently of pending cache state. The baseline database occupies
2,416,640 → 3,112,960 bytes: 590 → 760 pages of 4,096 bytes, zero freelist pages, and no WAL
file. That is 696,320 additional bytes, a 28.8% increase on this corpus. The new representation
and indexes trade more storage and write work for selective reads:

| Stored data | Before | After |
| --- | ---: | ---: |
| Event rows | 3,204 `records` | 3,204 `events` |
| Coordinate rows | 64 | 64 |
| Author-qualified deleted-ID rows | 96 | 96 |
| Tag-field rows | Embedded in record JSON | 12,848 `event_tags` |
| Relay-association rows | Embedded in record JSON | 4,320 `event_relays` |

The existing test allocator counts **requested Rust allocation bytes** across threads. It excludes
native SQLite allocations, allocator headers/fragmentation and retained free allocator capacity.
Peak growth is the highest requested live-byte count since the phase began. Retained deltas are
signed and include all Rust state alive at the sample, including observation membership, queued
records and diagnostic sample buffers. Allocation traffic sums successful requested allocation/
reallocation sizes; a realloc counts its full new size, not only its growth. This is not bytes copied.

| 4,096-observation burst | Rust growth after visible marker MB before → after | Rust growth after physical marker MB before → after | Peak Rust growth MB before → after | Allocation traffic MB before → after |
| --- | ---: | ---: | ---: | ---: |
| Ordinary | 60.820 → 62.457 | 59.173 → 59.173 | 60.850 → 62.485 | 290.458 → 276.193 |
| Signatures | −3.421 → −3.418 | −3.421 → −3.421 | 0.196 → 0.196 | 17.908 → 17.221 |
| Replacements | 17.270 → 17.270 | 17.266 → 17.267 | 17.293 → 17.293 | 41.676 → 41.240 |
| Deletions | −0.117 → −0.129 | −0.121 → −0.133 | 1.750 → 0.136 | 101.761 → 11.661 |

MB means 1,000,000 bytes. Registration in the 4,096 case adds 93.057 → 93.072 MB of live Rust
allocations, measured after corpus/preload construction and including registry, cache/delegate
setup, held backfill and diagnostic registrations. The much larger deletion allocation traffic
than retained growth is temporary work, not 101 MB permanently added to the database or application.
That deletion allocation traffic falls about 89%; ordinary post-drain growth is effectively
unchanged, while its higher pre-drain peak accompanies the larger physical backlog.
Live-byte samples run on the measurement thread immediately after each marker is received; they
can lag the endpoint timestamp recorded on the worker. Handoff measurements near 0.041 µs are
close to this clock/instrumentation floor.

Process RSS is sampled using `ps` only outside timed work, after physical completion. It includes
native SQLite memory and allocator retention, but is neither exclusive ownership nor peak RSS.
Cases run in one process in increasing size, so earlier cases' allocator retention can remain.
Across registration in the first 4,096 case, RSS is 94,432 → 159,568 KiB before and
99,840 → 166,672 KiB after. Post-ordinary-drain RSS is 212,224 → 218,144 KiB; final query/inventory
RSS is 236,672 → 243,280 KiB. The repeated final sample is 237,296 → 244,128 KiB. These absolute
samples provide context for the same ordered workload; they do not measure a clean per-observer
footprint or isolate native SQLite memory from allocator retention.

## Correctness and limits

The diagnostic independently combines the limited initial backfill with later arrivals, applies
pure replacement/deletion/filter rules and compares every held ID. Matching live arrivals retain
unlimited growth; exact-ID-held older versions survive replacement and disappear under their
author's deletion/cutoff. Wrong-author targets remain, deletion-before-target events are suppressed,
and every finally held event has a signature. Physical FIFO IDs, committed-input count, zero cache
failure counters, reopened records and one-shot query results are checked as well.

All event fields/IDs, observation definitions, phase ordering, database initial state and diagnostic
callbacks must remain the same for the after run. Any changed durability setting, retained-state
cost or regression must be reported explicitly. All four captures pass the same oracles and match
input/output cardinalities. The evidence supports improved backfill/selective reads and reduced
temporary deletion allocations, alongside slower physical ordinary/replacement writes, slower
exact-ID/broad-kind queries, and a larger database. It does not support a blanket ingestion-speed
claim or identify the exact SQL/index contribution without further profiling.

## Direct-candidate read followup

Captured the same command once at `bd38279d319837109c0660aa544d4b957efd97da`, with no other
repository builds running. The harness is unchanged. This bounded change reads event fields
directly from candidate queries, deduplicates those events, then hydrates their tags and relay
associations. Single-ID reconstruction therefore uses three SELECTs instead of four, with the
same coherent read transaction, schema, filters, API and write path. [Raw output](sqlite-ingestion-direct-candidates.txt)
retains all phases and correctness results.

| Backfill/open | Initial parsed capture ms | Parsed repeat ms | Direct-candidate capture ms |
| --- | ---: | ---: | ---: |
| 128 main observations | 77.239 | 76.094 | 72.859 |
| 1,024 main observations | 615.720 | 599.858 | 567.707 |
| 4,096 main observations | 2,516.276 | 2,368.710 | 2,319.898 |

| 4,096-observation query | Initial parsed p50 µs | Parsed repeat p50 µs | Direct-candidate p50 µs |
| --- | ---: | ---: | ---: |
| Exact ID | 9.125 | 9.042 | 8.625 |
| Author + kind, limit 20 | 292.667 | 286.583 | 289.208 |
| Topic tag, limit 20 | 184.959 | 183.625 | 158.708 |
| Kind, limit 20 | 9,591.458 | 10,829.500 | 10,159.917 |

The single capture records a modest exact-ID reduction and lower topic/backfill times. Author/kind
and broad-kind times remain within the earlier parsed captures' range; this does not demonstrate
a broad-kind speedup. Against the original JSON baseline, exact-ID and broad-kind regressions
remain: 6.333 → 8.625 µs and 5,592.375 → 10,159.917 µs respectively. These are captured values,
not confidence intervals or isolated attribution to the removed SQL statement.

All input/output/visible-input cardinalities and semantic/reopen oracles still pass. File size
remains 3,112,960 bytes, with the same 3,204 events, 12,848 tag fields, 4,320 relay associations,
64 coordinates and 96 deletion markers. Final process RSS is 241,136 KiB; the process-sampling
limits described above still apply.

The write path and durability settings are unchanged. This capture's ordinary visible/physical
endpoints are 396.884 / 1,143.143 ms and its replacement endpoints are 80.762 / 81.178 ms.
There is no demonstrated write improvement; the original physical-write regressions remain
unresolved. No storage reduction or overall ingestion-speed gain is claimed for this followup.

## Compact event-sequence schema

Captured the same command once for each side on 2026-10-23, same machine, nothing else running
(run alone, back to back). The "before" side is the parsed schema at `af0136e` (direct-candidate
reads) with only a `dbstat` printout added to the diagnostic; the "after" side is the compact
schema in this change. [Before](sqlite-ingestion-compact-before.txt) and
[after](sqlite-ingestion-compact-after.txt) hold all phases. The corpus, callbacks, filters and
oracles are unchanged; one capture per side, so differences of a few percent are noise.

Change: `events` has an explicit `seq INTEGER PRIMARY KEY`, `id BLOB UNIQUE`, and a `tags` JSON
column with the full ordered tags. The three secondary indexes drop the trailing `id` (SQLite
appends `seq`). `event_tags` becomes `(name, value, event_seq)` `WITHOUT ROWID`, only single-letter
names and first values, no positions and no second index. `event_relays` keys on `event_seq`.
The tag filter is `seq IN (SELECT event_seq FROM event_tags WHERE name = ? AND value IN (...))`;
the self-join is gone, and reads need one fewer SELECT because tags arrive with the event row.
Result order is unchanged: the backend returns records ordered by event ID in Rust, and no index
supplies order, so dropping `id` from the indexes costs no semantics. `event_tags` has no foreign
key; removal deletes its rows from the event's stored tags, because a cascade needs a lookup
by `event_seq` that the `(name, value, event_seq)` key cannot serve (a table scan per removal).

File: 3,112,960 → 1,892,352 bytes (−39.2%; 760 → 462 pages). That is also 21.7% below the
original JSON baseline of 2,416,640 bytes. The zero-freelist, no-WAL layout is unchanged.

| Table or index (`dbstat`, bytes) | Before | After |
| --- | ---: | ---: |
| `events` | 1,081,344 | 1,093,632 |
| `sqlite_autoindex_events_1` (`id` unique) | n/a (id was the primary key) | 151,552 |
| `events_author_kind_time` | 294,912 | 184,320 |
| `events_kind_time` | 176,128 | 65,536 |
| `events_time` | 176,128 | 61,440 |
| `event_tags` | 663,552 | 143,360 |
| `event_tags_value` | 364,544 | removed |
| `event_relays` | 327,680 | 163,840 |
| `coordinates` | 12,288 | 12,288 |
| `deleted_ids` | 12,288 | 12,288 |
| `sqlite_schema` | 4,096 | 4,096 |

Rows: `event_tags` 12,848 → 6,424; `event_relays` 4,320 unchanged; `events` 3,204. The `events`
table grows 12 KB because it now holds the JSON tags; its content (128 padding characters per
note) dominates, so it is now 58% of the file.

| Backfill/open ms | Before | After |
| ---: | ---: | ---: |
| 128 main observations (193 registrations) | 79.880 | 52.206 |
| 1,024 main observations | 617.933 | 396.436 |
| 4,096 main observations | 2,522.433 | 1,607.265 |

| 4,096-observation query | Before p50 µs | After p50 µs |
| --- | ---: | ---: |
| Exact ID | 8.583 | 8.167 |
| Author + kind, limit 20 | 293.375 | 176.542 |
| Topic tag, limit 20 | 157.208 | 104.708 |
| Kind, limit 20 | 10,803.000 | 6,118.792 |

No query regresses. Broad-kind reads are still slower than the JSON baseline (5,592.375 µs);
the exact-ID read is still above its JSON baseline of 6.333 µs.

| 4,096-observation burst | Visible ms before → after | Physical ms before → after | Write service p50 µs before → after |
| --- | ---: | ---: | ---: |
| Ordinary | 397.268 → 408.785 | 1,200.302 → 1,040.685 | 241.208 → 227.875 |
| Signatures | 39.651 → 38.047 | 40.575 → 71.915 | 288.209 → 299.375 |
| Replacements | 85.552 → 99.733 | 86.191 → 100.155 | 552.583 → 474.459 |
| Deletions | 54.926 → 57.331 | 55.584 → 57.864 | 647.333 → 578.083 |

Ordinary physical drain improves 13% in this pair, but ordinary physical times in the earlier
captures ranged 500–1,200 ms for the same code, so this is not a demonstrated write gain. The
signature physical figure doubles on a 128-input burst in one sample (writer queue max 58 versus 9
before); replacement visible/physical times rise about 15% while their per-write service p50 falls.
Neither is attributed to the schema without a repeat. Final process RSS is 242,352 → 238,416 KiB.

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
dbstat,main_observations,table_or_index_name,bytes,pages
final_rss_kib,main_observations,rss_kib
```
