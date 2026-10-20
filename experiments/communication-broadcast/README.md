# Communication baseline experiment

A synthetic fixture for the communication baseline proposed for fava2:

```
writers  ->  one bounded Tokio broadcast  ->  one fava-events input worker  ->  many readers
(relay EVENT/OK,    (4,096 ordinary changes)   (indexed matcher, scope       (shared selected
 local input,                                   check, per-read selected      current/pending,
 publication facts)         |                   current + pending)            collapsing wakes)
                            |
                            +------------------>  independent cache worker
                                                  (own thread, batching SQLite,
                                                   free to fall behind)
```

It takes measurements on four questions:

1. Does the fava-events worker miss ordinary input at a given offered rate?
2. How long after a writer enqueues a change does a reader hold it?
3. What do the matcher and the per-read selected state cost in processor
   time and memory as reads and fan-out grow?
4. Can a consuming router decide "no relay list exists", or act on an
   older list, because a completion report overtook the event it was
   reported for?

**What it is not.** Not product code, not a proposed public interface,
not wired into any crate, and not a measurement of the product. It
measures a partial fixture on a shared host; `FINDINGS.md` opens with
what that does and does not support, and the list below says what is
left out. Capacity figures from this fixture are not comparable with
another implementation's.

It borrows two files from `fava-events` by path, so the matching it
measures is the product's:

- `crates/fava-events/src/matcher.rs`, the indexed filter matcher.
- `crates/fava-events/tests/support/workload.rs`, the filter mixes and
  the deterministic corpus.

## Running it

From the repository root:

```sh
cargo run --release -p communication-broadcast -- \
    --out experiments/communication-broadcast/artifacts/some-run.json
cargo run --release -p communication-broadcast -- --list
cargo run --release -p communication-broadcast -- --only baseline-R1000
cargo run --release -p communication-broadcast -- --only baseline-R100 --quick
cargo test --release -p communication-broadcast
```

Release mode matters: a debug build measures the allocator, not the path.

Every run is seeded (`20261009`), so the corpus, the filter mixes, the
source assignment and the fact mix repeat exactly. Measured times do not.
Each report carries a `source` block: the content hash of every file in
the measured path, the commit, and whether the tree was dirty. Each run
also records the host load average before and after, because this
machine runs other work and processor time and delay move with it.

`artifacts/PROVENANCE.md` says which source version produced which file,
including the raw, unedited results of runs made before a scope-rule
correction.

### What the tests do and do not establish

`selection_matches_a_linear_reference` replays a mixed fact stream
through the measured selection path and through a reference that matches
every filter against every surviving event with no index and no
incremental delivery, and requires the two to agree read for read. That
catches index and incremental-delivery mistakes: a worker that quietly
dropped deliveries would otherwise report the same zero loss and better
delays.

It does not verify the rules themselves. The reference restates the
version, withdrawal and scope rules rather than deriving them
independently, so a wrong rule passes. One did: the first version of this
fixture admitted any local source to a restricted read, the reference
agreed, and the test passed. `a_local_source_alone_does_not_qualify_a_restricted_read`
and `intended_targets_qualify_a_restricted_read_without_attributing_the_event`
pin that rule directly against the contract instead.

Running the tests also runs the matcher's own tests, because the matcher
file is compiled into this crate.

## What one run does

| Phase | Offered rate | Length |
| --- | --- | --- |
| `sustained` | 50 ordinary changes/sec | 10 s |
| `burst` | 5,000/sec | 2 s |
| `settle` | 50/sec | 3 s |

These rates are assumptions carried from the design packet, not measured
application behaviour. The scenarios vary one thing each: read count (100,
1,000), fan-out (realistic mixes against 1,000 reads sharing one broad
filter), the cache (local SQLite, a cache 20 ms slower per batch, none),
the ring (4,096 and 256 slots), the burst rate (5k, 10k, 20k, 30k, 40k,
100k/sec, and writers with no pacing) and when the completion probe runs.

Writers offer four kinds of ordinary change, each carrying a shared body
reference and the fact that changed, never serialized bytes per receiver:

- 74% a fresh event body with its source (one in ten local, the rest from
  one of eight relays),
- 20% a relay-known addition for an event already delivered (a duplicate
  EVENT or a successful OK),
- 5% intended destinations for an event fava-publications holds,
- 1% a local withdrawal of one source's contribution.

Half the reads are restricted to two of the eight relays. A restricted
read admits relay sources in its admitted set, and retained intent naming
one of them; **a local source alone does not qualify it**, matching
`admitted_relays().map(Source::Relay)` in
`crates/fava-subscriptions/src/lib.rs:515` and read admission in
`docs/specs/scope.md`. Intended destinations qualify such a read without
making the event attributed to that relay. Each report states this rule
in `settings.scope_rule`.

## What the numbers cover

The input worker does, per ordinary change: the indexed filter match,
duplicate-source merging, replaceable and addressable version comparison
with removal of the version it supersedes, withdrawal of one source's
contribution, the per-read scope and intended-target check, and the
per-read selected `current` insert plus `pending` entry plus one
collapsing wake. Readers drain `pending` on each wake and are timed from
the writer's enqueue.

It leaves out, and these are not small:

- **Admission.** Signature and id checking happen in the writers, before
  the broadcast, so no figure here includes the cost of admitting an
  event and total sustainable ingress is unmeasured. The cache hands held
  records back (`VerifiedEvent::from_held`) and never re-checks a
  signature.
- **Expiry and `limit`.** No selection work for expiring events and no
  per-read result bound. A bounded read has to decide what leaves the
  selection when a new event enters it; that cost is absent here.
- **Cross-source answers.** One in-memory worker is the only source. No
  neutral source query, no reconciliation of a read being opened against
  live input, no cache-off rule.
- **NIP-09 deletion.** Local withdrawal is driven; signed deletion is
  not. The selection shape is the same (remove an id from every read
  holding it) plus a lookup of the deletion's targets.
- **Support state is unbounded, and is not the same state master bounds.**
  This worker's `Support` keeps the full body of every event it has
  admitted, plus its sources and intended destinations, in an unbounded
  map, to answer version and duplicate questions without I/O
  (`experiments/communication-broadcast/src/run.rs:216-225`). Master's
  `fava-events` bounds a narrower thing: the best-known `(created_at,
  id)` per replaceable/addressable coordinate in a 4,096-entry LRU, and
  recent ephemeral event ids in a second 4,096-entry LRU
  (`VERSIONS_CAPACITY`, `RECENT_CAPACITY`,
  `crates/fava-events/src/lib.rs:23-24`); neither LRU holds an event
  body (`crates/fava-events/src/lib.rs:388-391`), so master's bound does
  not cover what this prototype's `Support` holds unbounded, and master
  asks the store when a coordinate falls out of its LRU, not when a body
  is needed. A separate proposal to bound support per read instead of
  per worker has been raised and is not approved; it is not master's
  current design and not what this fixture measures either.
- **A complete cache.** This cache stores bodies. Attribution-only and
  withdrawal facts are received, counted in
  `facts_received_and_not_applied`, and applied by nothing, so its timing
  is a body-save workload rather than a cache applying every ordinary
  fact. The slow-cache variant is a sleep, not a slower backend.
- **Consequence accounting on lossy runs.** A run that loses messages
  reports how many were skipped and nothing about what the resulting
  selections then lacked, held wrongly, or never saw.
- **Per-request answer handles.** The completion probe uses one shared
  live value for every probe, which is not the proposed per-request
  handle, so nothing here bears on whether a per-request terminal answer
  can be lost.

## Reading a report

Times are microseconds, in a log histogram accurate to 6% below the true
value. Counts that look similar are deliberately separate units.

- `offered_total`, `worker.processed`, `worker.lost_messages` — ordinary
  messages offered, read by the fava-events worker, and overwritten before it
  read them. These three balance. Loss on this receiver is the baseline
  failing its own requirement.
- `worker.backlog_after_recv` — unread ring depth seen after each
  receive. `max` at the ring size means it was lapped; a value above the
  ring size is not a queue depth, because a lagged receiver counts from a
  position already overwritten.
- `worker.enqueue_to_matched_us` — writer enqueue to selection complete.
- `readers.enqueue_to_reader_us` — writer enqueue to the reader holding
  the change. This is the number an app would see.
- `worker.matched_reads_per_change` / `delivered_reads_per_change` — the
  fan-out the filter index found, and how much survived the scope check.
- `cache.*` — four different things: `ordinary_messages_received`,
  `body_save_attempts`, `distinct_bodies_offered`,
  `facts_received_and_not_applied` (received, persisted nothing), and
  `skipped_broadcast_messages` (overwritten before the cache read them).
  Received plus skipped balances against offered. The baseline allows
  loss here; it must not appear on the worker.
- `completion_probe` — a relay-list EVENT is enqueued and the completion
  report is set immediately afterwards, as EOSE would be. That ordering
  is constructed to maximize the gap, so these counts show the gap is
  reachable, not how often it occurs. `missing_current_list` (no list at
  all) and `stale_list` (an older version) are different consequences and
  are never summed; each has its own window histogram.
  `censored_at_two_seconds` counts probes that hit the polling ceiling,
  where a percentile is a floor rather than a value. `probes_observed`
  below `probes_offered` is this fixture's one shared live value
  coalescing, not evidence about per-request answers.
- `resources.host_load_*` — the host's one-minute load average around the
  run. Processor time and delay from runs at different load are not
  comparable.
