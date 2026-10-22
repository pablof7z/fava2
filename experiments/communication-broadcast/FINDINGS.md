# Research notes on the broadcast communication baseline

## Standing

These are measurements of one synthetic fixture, not an assessment of the
product and not an architecture decision. Specifically:

- Nothing here establishes full-product capacity. The fixture leaves out
  admission, expiry, result limits, cross-source answers, opening
  reconciliation and signed deletion (see **Exclusions**).
- Nothing here establishes how often anything happens in a real
  application. The workload rates, the fact mix and the completion
  ordering are constructed inputs, not observations of normal use.
- No number here justifies new protective machinery, and none is
  proposed.
- Capacity figures from this fixture cannot be compared with another
  prototype's. Fan-out, scope rules, selected-state data structures,
  wake and snapshot work, event sizes, scheduling and drain periods all
  differ between implementations, and each is a plausible contributor.
- The host runs other work, including other agents' benchmarks. Load
  average is now recorded with every run; it was not recorded for the
  earlier runs. Processor time and delay are not comparable across runs
  taken under different load.

## Provenance

`artifacts/PROVENANCE.md` says which source version produced which file.
In short: the five files under `artifacts/pre-scope-correction/` were
produced by commit `3d98866`, whose scope rule was wrong; 
`artifacts/corrected-baseline-R1000.json` was produced after the fix and
carries a `source` block with the content hash of every file in the
measured path. Event terminology in source, report keys and prose was updated on 2026-10-22
without rerunning the experiment or changing any measurements. Recorded source hashes identify
the original measured source.

## Corrections to the first report

Each of these was stated as a finding and is withdrawn or restated.

**The scope rule was wrong, and the differential test could not catch
it.** `qualifies` admitted any local source to a restricted read. A
restricted read's admission set holds relay sources only
(`crates/fava-subscriptions/src/lib.rs:515`,
`docs/specs/scope.md`): a local event reaches one only through retained
intent naming a relay it admits. The test's reference repeated the same
rule, so the check confirmed the bookkeeping, not the rule. Both are
fixed, and `a_local_source_alone_does_not_qualify_a_restricted_read` now
pins the corrected behaviour — but a reference that shares rule logic
with the thing it checks cannot independently verify those rules, and
this one still shares the version and withdrawal rules.

**"Loss follows a closed form, confirmed within 6%" is false.** The 6%
came from comparing each prediction against the most favourable end of
its measured range. Against the measured values the relative errors are:

| Case | Predicted | Measured | Error |
| --- | --- | --- | --- |
| Worker, 1,000 mixed reads, 30,000/sec | 7,900 | 6,203 and 7,294 | +27% and +8% |
| SQLite cache, 20,000/sec | 17,900 | 16,443 and 17,048 | +9% and +5% |
| Cache 20 ms slower per batch, 5,000/sec | 2,900 | 1,781 and 1,842 | +63% and +57% |

Three loss observations, one fitted on a receiver rate that is not a
constant per-message rate — the cache's cost is a batch service time,
which moves with batch size — are not a model. The arithmetic is
withdrawn as a predictor and kept only as the description of those three
cases. Any ring-size rule derived from it is withdrawn with it,
including the forecast that a 256-slot ring would have lost 1,500–2,000
changes in the shared-filter case: that configuration was never run with
a 256-slot ring.

**"The capacity of this path is about 750,000 deliveries per second" is
withdrawn.** Three fan-out points on one fixture do fall near a line —
mean selection time 5.7 and 6.2 µs at 2.8 deliveries per change, 49.0 and
52.2 µs at 28, and 204.7 and 244.9 µs at 180, all under unrecorded host
load — and cost clearly grew with delivery multiplicity. That is the
finding. It is not a ceiling, not a product property, and not a figure to
compare across implementations.

**"The cache losing is the normal case on a reconnect burst" is
withdrawn.** The default SQLite cache lost nothing at the stated
workload in every run. The losses measured came from a cache deliberately
slowed by 20 ms per batch, or from offered rates of 20,000/sec and above.
Those are induced conditions, not measured normal reconnect behaviour.
Cache-loss tolerance remains accepted as a design position; this fixture
neither threatens nor supports it.

**The completion-order claim is split and narrowed.** The question asked
was whether a consuming router could prematurely decide *no list
exists*. Separated out, that case never exceeded **2 probes** in any of
the 28 pre-correction scenario runs, and was **0 of 99** in the
corrected run — while the other case, the router finding an *older*
version than the one completion was reported for, rose with offered rate
from 0 to 97 of ~100 probes in the same runs. The missing-list count does
not grow with load, which is consistent with it being the first probe or
two before any version existed; the fixture does not record probe
indices, so that attribution is inference, not measurement. The first
report summed the two cases and presented the sum as "decided on
pre-event state", which overstated the hazard actually asked about.

**The completion probe's observed-versus-offered gap is not evidence
about per-request answers.** One shared live value carried every probe's
answer in this fixture. That is not the proposed per-request answer
handle, so its coalescing says nothing about whether a per-request
terminal answer can be lost. The earlier claim that "a slow router
misses completions outright" is withdrawn.

**The probe frequencies are a constructed worst case.** The completion
report is set immediately after the enqueue, by design, to maximize the
gap. The percentages show the gap is reachable; they are not its
frequency in a product, and no synthetic consumer here shows whether real
routing or publication work survives a premature completion.

**Memory per-entry figures are estimates.** 124 bytes per selected
per-read entry came from two scenario points plus an inferred intercept.
It is not a measured object size.

**Cache counts were conflated.** "Saved" mixed together ordinary
messages received, event-save attempts and distinct events. They are now
four separate counters, and the fourth matters most: this fixture's cache
stores events only. Attribution-only and withdrawal facts are received,
counted, and applied by nothing — so the SQLite timing measures a
event-save workload, not a cache applying every ordinary fact it would
have to.

## What the corrected run shows

One run, the representative case: 1,000 mixed reads, 50 ordinary
changes/sec sustained for 10 s, a 5,000/sec burst for 2 s, then 3 s
quiet; 4,096-slot ring; local SQLite cache; half the reads restricted to
2 of 8 relays. Host load 9.48 before, 8.79 after, on 14 hardware
threads. Source hash `ecdbeac0a0cb7b65`.

**Nothing was lost on the fava-events input path.** 10,750 ordinary changes
offered, 10,750 processed, 0 skipped — the three balance. Ring backlog
after a receive reached 14 of 4,096 slots. The cache, reading the same
broadcast, also skipped nothing.

**The scope correction reduced delivery, as it should.** The filter index
matched a mean 42.32 reads per change in both the pre-correction runs and
this one. That the two stored means round to the same two decimals does
not by itself prove the two runs matched against the same input, or that
nothing besides the scope rule changed between them: a rounded average is
a weak basis for either claim, and no additional precision survives in
the stored metric to strengthen it. The actual evidence is the fixture's
fixed seed (`20261009`), which repeats the corpus, filter mixes, source
assignment and fact mix exactly across runs, and the source: `git diff
3d98866..9304cba -- crates/fava-events/src/matcher.rs
crates/fava-events/tests/support/workload.rs` is empty, so the matcher
and the deterministic corpus the pre-correction and corrected runs used
are byte-identical, and the same diff against `run.rs` shows the only
behavioural change is `qualifies()`, the scope-admission rule. (The
pre-correction JSON files predate the `source` hash block — see
`PROVENANCE.md` — so this is a source-level comparison, not a hash
comparison inside the artifacts.) Deliveries after the scope check fell
from 29.51 to 27.59 per change: the corrected rule withholds about 6.5%
of what the earlier fixture delivered, and the scope check now removes
35% of matched reads rather than 30%. This says nothing about processor
time; the increase reported separately above is not attributed to the
rule change for the same reason — host load was not recorded on the
pre-correction runs, so the two cannot be compared on that axis either.

**Delay, writer enqueue to reader holding the change,** over 283,231
deliveries to 1,001 readers: p50 304 µs, p90 864 µs, p99 1.73 ms, max
4.57 ms. Worker enqueue-to-selected was p50 232 µs, p99 1.60 ms. Per-read
`pending` peaked at 7 entries, and wakes did not collapse (1.0 changes
per wake over 282,617 wakes), so the delay is time in the ring and in
selection, not readers falling behind.

**Processor time and memory, both load-contaminated.** Worker thread
0.957 s for 10,750 changes and 283,231 deliveries; cache thread 1.889 s.
Resident size 25 MiB after setup to 96 MiB at peak, with 230,853 selected
entries across reads and 7,746 distinct events retained at a mean 381
bytes. The pre-correction runs of the same scenario reported 0.52–0.55 s
of worker time for *more* deliveries, under load that was not recorded.
The corrected fixture does strictly less per-read work, so the
correction cannot account for the increase; host contention is the
plausible remaining cause, and this fixture cannot separate the two.
That is why load is now recorded and why processor time and delay are not
compared across runs.

**Cache, in four units.** 10,750 ordinary messages received; 8,036
event-save attempts; 8,036 distinct events among them; 2,714 facts
received and applied by nothing; 0 messages skipped. Batch service time
p50 448 µs, p99 12.8 ms over 1,321 batches; enqueue to stored p50 6.9 ms,
p99 36.9 ms. The 2,714 are the attribution-only and withdrawal facts: the
worker processed them, the cache persisted nothing for them.

**Completion ordering.** 100 probes offered, 99 observed. The router
found the current list 49 times, an older list 50 times, and no list 0
times. None reached the two-second ceiling, so no percentile here is
censored. Where it found an older list, it would have had to wait p50
6 µs, p90 19 µs, max 345 µs.

## Exclusions

State these with any number above.

- **Admission is outside the measured path.** Signature and id checking
  happen in the writers, before the broadcast. The cost of admission is
  not in any figure here, and total sustainable ingress is unmeasured.
  Nothing here says a high offered rate is unreachable: one admission
  owner does not imply one serial executor.
- **Selection is partial.** No expiry, no per-read `limit`, no
  cross-source answers, no reconciliation of a read being opened against
  live input, no cache-off rule, no signed NIP-09 deletion (local
  withdrawal is driven instead). A complete semantic fixture was not
  built.
- **Lossy runs have no consequence accounting.** Where the earlier runs
  lost messages, they counted the skipped messages and nothing about what
  the resulting selections were missing, held wrongly, or never saw. The
  loss figures are not statements about selected-output correctness.
- **Support state is unbounded here, and is not the same state master
  bounds.** This worker's `Support` retains every event
  it has admitted, plus its sources and intended destinations, in an
  unbounded map, so version and duplicate questions need no I/O
  (`experiments/communication-broadcast/src/run.rs:216-225`). Master's
  `fava-events` bounds a narrower thing: the best-known `(created_at,
  id)` per replaceable/addressable coordinate in a 4,096-entry LRU, and
  recent ephemeral event ids in a second 4,096-entry LRU
  (`VERSIONS_CAPACITY`, `RECENT_CAPACITY`,
  `crates/fava-events/src/lib.rs:23-24`); neither LRU holds an event
  (`crates/fava-events/src/lib.rs:388-391`), so master's bound does
  not cover what this prototype's `Support` holds unbounded, and master
  asks the store when a coordinate falls out of its LRU, not when an event
  is needed. A separate proposal to bound support per read instead of
  per worker has been raised and is not approved; it is not master's
  current design and not what this fixture measures either.
- **The cache is not a complete cache**, as above, and the slow-cache
  variant is a sleep, not a slower backend.
- **One host, under other load.** No repetition under controlled
  conditions, and one run of the corrected fixture.

## What would make these numbers mean more

A quiet host and repeated runs, so processor time and delay become
comparable. Admission inside the measured path, so an ingress figure
exists. A reference that does not share rule logic with the
implementation it checks. Consequence accounting on lossy runs, so loss
has a meaning in selected output rather than in skipped messages. And
per-request answer handles in the completion fixture, so the question
about terminal answers can be asked at all.
