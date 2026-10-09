# Communication baseline experiment

Measures the communication baseline proposed for fava2:

```
writers  ->  one bounded Tokio broadcast  ->  one Events input worker  ->  many readers
(relay EVENT/OK,    (4,096 ordinary changes)   (indexed matcher, scope       (shared selected
 local input,                                   check, per-read selected      current/pending,
 publication facts)         |                   current + pending)            collapsing wakes)
                            |
                            +------------------>  independent cache worker
                                                  (own thread, batching SQLite,
                                                   free to fall behind)
```

It answers four questions with numbers instead of assumptions:

1. Does the Events worker ever miss ordinary input, and at what offered rate?
2. How long after a writer enqueues a change does a reader see it?
3. What do the matcher and the per-read selected state cost in processor
   time and memory, as reads and fan-out grow?
4. Can a consuming router decide "no relay list exists" because a
   completion report overtook the event it was reported for?

Nothing here is product code or a proposed public interface. It is not
wired into any crate; it borrows two files from `fava-events` by path so
the numbers cannot drift from the code they describe:

- `crates/fava-events/src/matcher.rs`, the real indexed filter matcher.
- `crates/fava-events/tests/support/workload.rs`, the realistic filter
  mixes and the deterministic corpus.

## Running it

From the repository root:

```sh
cargo run --release -p communication-broadcast -- \
    --out experiments/communication-broadcast/artifacts/run-1.json
cargo run --release -p communication-broadcast -- --list
cargo run --release -p communication-broadcast -- --only ramp-20k-R1000
cargo run --release -p communication-broadcast -- --only baseline-R100 --quick
cargo test --release -p communication-broadcast
```

The tests are the reason to believe the measurements. The headline one,
`selection_matches_a_linear_reference`, replays a mixed fact stream
through the measured selection path and through a reference that matches
every filter against every surviving event with no index and no
incremental delivery, and requires the two to agree read for read. A
worker that quietly dropped work would report the same zero loss and
better delays. Running the tests also runs the matcher's own tests,
because the matcher file is compiled into this crate.

Every run is seeded (`20261009`): the corpus, the filter mixes, the
source assignment and the fact mix repeat exactly. Measured times do not,
so `artifacts/` holds two independent runs of the same matrix.

Release mode matters: a debug build measures the allocator, not the path.

## What one run does

| Phase | Offered rate | Length |
| --- | --- | --- |
| `sustained` | 50 ordinary changes/sec | 10 s |
| `burst` | 5,000/sec | 2 s |
| `settle` | 50/sec | 3 s |

The scenarios vary one thing each: read count (100, 1,000), fan-out
(realistic mixes against 1,000 identical filters), the cache (local
SQLite, a cache 20 ms slower per batch, no cache at all), the ring
(4,096 and 256 slots), the burst rate (5k, 10k, 20k, 40k, 100k/sec, and
writers with no pacing at all) and when the completion probe runs (quiet
phase or mid-burst).

Writers offer four kinds of ordinary change, all carrying a shared body
reference and the fact that changed, never serialized bytes per receiver:

- 74% a fresh event body with its source (one in ten local, the rest from
  one of eight relays),
- 20% a relay-known addition for an event already delivered (a duplicate
  EVENT or a successful OK),
- 5% intended destinations for an event Publications holds,
- 1% a local withdrawal of one source's contribution.

Half the reads are restricted to two of the eight relays, so selection
has to check scope per matched read, and intended destinations have to
qualify a restricted read without making the event attributed to that
relay.

## What the numbers cover

The input worker does, per ordinary change: the indexed filter match,
duplicate-source merging, replaceable and addressable version comparison
with removal of the version it supersedes, withdrawal of one source's
contribution, the per-read scope and intended-target check, and the
per-read selected `current` insert plus `pending` entry plus one
collapsing wake. Readers drain `pending` on each wake and are timed from
the writer's enqueue.

It leaves out, and these are not small:

- **Expiry and `limit`.** No selection work for expiring events and no
  per-read result bound. A bounded read has to decide what leaves the
  selection when a new event enters it; that cost is absent here.
- **Cross-source answers.** One in-memory worker is the only source. No
  neutral source query, no reconciliation of a read being opened against
  live input, no cache-off rule.
- **NIP-09 deletion.** Local withdrawal is driven; signed deletion is
  not. The selection shape is the same (remove an id from every read
  holding it) plus a lookup of the deletion's targets.
- **Support state is unbounded.** The worker keeps every event it has
  admitted, to answer version and duplicate questions without I/O. The
  product bounds the same state with a 4,096-entry LRU and asks the store
  beyond it, which puts a store read in the matching path. `bodies_retained`
  and `rss_peak_bytes` are what the unbounded choice costs; the bounded
  choice's cost is not measured here.
- **No signature work.** Events are admitted once, by the writers. The
  cache hands held records back (`VerifiedEvent::from_held`) and never
  re-checks a signature.

## Reading a report

Times are microseconds, in a log histogram accurate to 6% below the true
value. Per run:

- `worker.lost_messages` — ordinary changes the broadcast overwrote
  before the Events worker read them. Anything above zero is the
  baseline failing its own requirement.
- `worker.backlog_after_recv` — unread ring depth seen after each
  receive. `max` at the ring size means it was lapped.
- `worker.enqueue_to_matched_us` — writer enqueue to selection complete.
- `readers.enqueue_to_reader_us` — writer enqueue to the reader holding
  the change. This is the number an app sees.
- `worker.matched_reads_per_change` / `delivered_reads_per_change` — the
  fan-out the filter index found, and how much of it survived the scope
  check.
- `cache.lost_messages` — what the independent cache missed. The baseline
  allows this; it must not appear on the worker.
- `completion_probe` — a relay-list EVENT is enqueued and the completion
  report is set immediately after, as EOSE would be. A router waits for
  the report and asks for the list. `missing_at_completion` and
  `stale_at_completion` count the times it would have decided on state
  that predates the event completion was reported for;
  `window_to_visible_us_on_miss` is how long it would have had to wait to
  be right. `probes_observed` is below `probes_offered` because a live
  value collapses intermediate answers.
