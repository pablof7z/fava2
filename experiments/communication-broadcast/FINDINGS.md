# What the measurements say

Measured on this machine: Apple aarch64, macOS, 14 hardware threads, 12
of them given to the readers. Release build, two full runs of the same
matrix (`artifacts/run-1.json`, `artifacts/run-2.json`) plus three
single-scenario runs for memory (`artifacts/memory-*.json`, each in its
own process, because resident size does not come back down between
scenarios). What the harness does and does not cover is in `README.md`;
read that before quoting any number here.

## The one number that decides everything

Per ordinary change, the Events worker costs

```
service time ≈ 3.3 µs + 1.34 µs × (reads the change is delivered to)
```

a straight line through all three fan-outs measured: 2.8 deliveries per
change → 5.7–8.6 µs, 28 deliveries → 38–52 µs, 180 deliveries → 191–245
µs. The matcher's own work is the 3.3 µs; everything above it is the
per-read selected state.

So the capacity of this path is about **750,000 deliveries per second**,
and the rate of ordinary changes it can carry depends entirely on
fan-out:

| Deliveries per change | Predicted ceiling | Measured |
| --- | --- | --- |
| 2.8 (100 mixed reads) | 140,000 changes/sec | no loss at 100,000/sec |
| 28 (1,000 mixed reads) | 24,000 changes/sec | no loss at 20,000/sec; loss at 30,000/sec |
| 180 (1,000 reads, one broad filter) | 4,100 changes/sec | at the boundary at 5,000/sec |

The question "how many changes per second can this carry" has no single
answer. The measure is deliveries, and the read population sets it.

## Backlog and loss

Nothing was lost at the stated workload — 50 changes/sec sustained with a
5,000/sec burst for two seconds — in any configuration, at 100 or 1,000
reads, with or without a cache, with a 4,096-slot ring or a 256-slot one.

The margin is not uniform:

| Scenario | Offered | Worker backlog, max | Worker lost |
| --- | --- | --- | --- |
| 1,000 mixed reads, stated workload | 10,750 | 5–6 of 4,096 | 0 |
| 1,000 mixed reads, 256-slot ring | 10,300 | 5 of 256 | 0 |
| 1,000 reads on one broad filter | 10,750 | 268 and 2,224 of 4,096 | 0 |
| 1,000 mixed reads, 10,000/sec burst | 20,250 | 14–15 | 0 |
| 1,000 mixed reads, 20,000/sec burst | 40,250 | 141–365 | 0 |
| 1,000 mixed reads, 30,000/sec burst | 60,250 | 4,110 (lapped) | 6,203–7,294 |
| 1,000 mixed reads, 40,000/sec burst | 80,250 | 4,119 (lapped) | 24,045–26,335 |
| 100 mixed reads, 100,000/sec burst | 200,250 | 178–190 | 0 |
| writers unpaced | 17.4–18.6 million | lapped | 17.4–18.5 million |

Two things follow.

**Overwriting is not hypothetical, and the ring depth is what prevents
it in the one case that comes close.** With 1,000 reads all holding one
filter that matches about a quarter of the load, the worker's own ceiling
is about 4,100 changes/sec and the burst offers 5,000. It loses nothing
only because the ring absorbs the overshoot: backlog reached 2,224 of
4,096 in one run. By the arithmetic below, a 256-slot ring would have
dropped 1,500 to 2,000 changes there — that part is arithmetic, not a
measurement. The 4,096 figure is not over-provisioned; it is the thing
standing between that read population and loss.

**That configuration is also where the numbers stop being
reproducible.** The same scenario gave backlog 268 and reader delay p99
of 63 ms in one run, and backlog 2,224 and p99 of 459 ms in the other.
At the capacity boundary the outcome is decided by scheduling, not by the
design. Anything within ~20% of the ceiling should be treated as
unpredictable rather than as a measured value.

A backlog figure above the ring size (the unpaced run) is not a queue
depth: a lagged receiver counts from a position that has already been
overwritten.

### What a receiver loses, in closed form

Every loss measured here, on either receiver, is

```
lost ≈ (offered rate − that receiver's rate) × burst seconds − ring slots
```

whenever that is positive. Three independent checks, each within 6% of
the measured figure:

| Receiver | Offered | Its rate | Burst | Predicted | Measured |
| --- | --- | --- | --- | --- | --- |
| Worker, 1,000 mixed reads | 30,000/sec | 24,000/sec | 2 s | 7,900 | 6,203–7,294 |
| SQLite cache | 20,000/sec | 9,000/sec | 2 s | 17,900 | 16,443–17,048 |
| Cache 20 ms slower per batch | 5,000/sec | 1,500/sec | 2 s | 2,900 | 1,781–1,842 |

That is what the ring is for and how to size it: slots buy
`slots ÷ (offered − rate)` seconds of overshoot. It is also why the cache
lost nothing at a 10,000/sec burst and a third of its input at 20,000/sec
— at 10,000 the overshoot fits inside 4,096 slots and drains during the
quiet phase that follows.

## Delay

Writer enqueue to the reader holding the change, across all 1,001
readers:

| Scenario | p50 | p99 | max |
| --- | --- | --- | --- |
| 100 mixed reads, stated workload | 29–31 µs | 96–104 µs | 473–621 µs |
| 1,000 mixed reads, stated workload | 152–160 µs | 640–704 µs | 1.03–1.04 ms |
| 1,000 mixed reads, 10,000/sec | 224–256 µs | 0.96–1.1 ms | 1.6 ms |
| 1,000 mixed reads, 20,000/sec | 0.6–1.9 ms | 5.6–16 ms | 7.3–18 ms |
| 1,000 reads on one broad filter | 8–221 ms | 63–459 ms | 73–470 ms |
| 1,000 mixed reads, 30,000/sec, losing | 115–131 ms | 172 ms | 177–187 ms |

Delay is dominated by waiting in the ring, not by the readers. Per-read
`pending` never held more than 3 entries at 1,000 reads, and at most 16
at 100 reads under a 40,000/sec burst: once the worker has selected a
change, its readers take it almost immediately. The 459 ms above is the
worker working through 2,224 ring slots, not a reader falling behind. The collapsing wake does not collapse
anything at these rates either — 1.0 changes per wake, measured over 1.9
million wakes. Collapsing is a correctness property here, not a saving.

## Processor time and memory

Worker thread processor time, measured on that thread alone:

| Scenario | Changes | Deliveries | Worker CPU | Per change | Per delivery |
| --- | --- | --- | --- | --- | --- |
| 100 mixed reads | 10,750 | 30,000 | 0.09 s | 8.3 µs | 2.9 µs |
| 1,000 mixed reads | 10,750 | 303,000 | 0.52–0.55 s | 50 µs | 1.8 µs |
| 1,000 reads, one broad filter | 10,750 | 1,936,000 | 2.06–2.43 s | 208 µs | 1.2 µs |

Memory, each measured in its own process, from after setup to peak:

| Scenario | Selected entries across reads | Growth |
| --- | --- | --- |
| 100 mixed reads | 24,689 | 28 MiB |
| 1,000 mixed reads | 246,445 | 72 MiB |
| 1,000 reads, one broad filter | 1,576,001 | 229 MiB |

The marginal cost between the two 1,000-read points is **124 bytes per
selected per-read entry**, with about 25–43 MiB of fixed cost (runtimes,
1,000 tasks and wakes, SQLite, the ring).

Shared bodies are not the cost. All three runs retained 7,746 distinct
bodies averaging 381 bytes: 2.9 MiB in total, pointed at by up to 1.58
million per-read entries costing about 196 MiB at the marginal rate.
Sharing the body works, and the remaining per-read bookkeeping is roughly
seventy times what the bodies themselves occupy. If a read population
needs a bounded result, that bound is a memory decision, not a
convenience.

The ring's own retention, by arithmetic from the measured mean body size:
4,096 slots × 381 bytes ≈ 1.6 MiB here, and ≈ 8 MiB at the 2 KiB average
body the design packet assumes. That matches the packet's estimate.

## The independent cache

It behaves exactly as the baseline says it may, and it does so routinely:

| Cache | Offered | Saved | Cache lost | Worker lost |
| --- | --- | --- | --- | --- |
| Local SQLite, stated workload | 10,750 | 8,036 | 0 | 0 |
| 20 ms slower per batch, stated workload | 10,300 | 6,380 | 1,781–1,842 | 0 |
| Local SQLite, 10,000/sec | 20,250 | 15,022 | 0 | 0 |
| Local SQLite, 20,000/sec | 40,250 | 17,668 | 16,443–17,048 | 0 |
| Local SQLite, 100,000/sec (100 reads) | 200,250 | 19,357 | 174,052 | 0 |

While it is saving, the local SQLite cache does 6,100–7,900 events/sec,
batching 38 at a time (`batches × mean save time` against events saved;
the wall-clock figure is lower only because the cache idles between
bursts). Since about three quarters of ordinary changes carry a body to
save, that is a ceiling of roughly **9,000 ordinary changes/sec** — about
a third of the matcher's ceiling at 1,000 mixed reads. **The cache is the
first part of this path to break.** With a backend 20 ms slower per batch
its ceiling falls to about 1,500 changes/sec and it breaks at the stated
5,000/sec burst, losing about 17% of what it was offered.

In every one of those runs the worker lost nothing. Two independent
receivers of one broadcast do isolate the matcher from cache speed
completely; that part of the baseline is confirmed, not merely assumed.

What is not confirmed is that routine cache loss is harmless. A 2-second
reconnect burst through a slightly slow cache leaves about one in six of
those events unsaved, so a later read that opens against stored history
sees a different set from the one live selection produced, with no replay
to reconcile them. The design already permits this. The measurement says
it is the normal case on a reconnect burst, not a rare one.

## Completion order

A relay-list EVENT is enqueued and the completion report is set
immediately afterwards, as EOSE would be. A router waits for the report
and asks for the list.

| Scenario | Decided on pre-event state | Window it would have had to wait |
| --- | --- | --- |
| 100 mixed reads, quiet | 49–56 of 100 | p50 11–12 µs, max 57–114 µs |
| 1,000 mixed reads, quiet | 51–55 of 99–100 | p50 10–11 µs, max 160–256 µs |
| 1,000 reads, one broad filter | 48–55 of 100 | p50 11–12 µs, max 0.3–1.0 ms |
| 1,000 mixed reads, mid-burst at 5,000/sec | 59–63 of 100 | p50 104–176 µs, max 0.8–1.0 ms |
| 1,000 mixed reads, 20,000/sec | 94–98 of 100 | p50 0.8–1.8 ms, max 6.9–18 ms |
| 1,000 mixed reads, 30,000/sec, losing | 40–41 of 41–42 | p50 6.7–18 ms, p99 at the 2-second cap |
| 1,000 mixed reads, 40,000/sec, losing | 10–14 of 11–15 | p50 28–35 ms, p99 at the 2-second cap |

**Yes, a consuming router can decide prematurely, and at these rates it
is the majority outcome, not an edge case.** Half the time when the path
is quiet, and essentially always under load. The window is small —
microseconds when quiet, under a millisecond at the stated workload, a
few milliseconds at 20,000/sec — but a router that reads on the report is
reading state that predates the event the report was about.

Two things get worse than "late". Once the path is losing, the window
reaches the probe's own 2-second cap at p99: the relay-list EVENT was
overwritten in the ring, so the router is not early, it is waiting for an
answer that will never arrive. And the report itself is lossy — under
30,000–40,000/sec the router observed 11–42 of the 100 reports offered,
because a live value collapses intermediate answers. A slow router misses
completions outright rather than seeing them late. At the stated workload
it observed all of them.

## What this supports

1. **Keep the one bounded broadcast.** It carries the stated workload
   with no loss at every read count measured, and the single worker never
   lost a change while the cache beside it lost freely. Nothing here
   argues for a second input queue, a lossless channel or a replay path.

2. **Keep the ring deep, and say what it is for.** 4,096 slots are not
   slack: they are what absorbs a burst that exceeds the worker's own
   rate for a read population with high fan-out. 256 slots would have
   lost 1,500 to 2,000 changes in that case. The retention cost is ~1.6
   MiB at the measured body size and ~8 MiB at 2 KiB bodies. Size it from
   the closed form above, not from a round number.

3. **State capacity in deliveries, not in changes per second.** The
   ceiling is ~750,000 deliveries/sec here, and the only lever on it is
   how many reads a change is delivered to. A read population's fan-out
   is therefore a public, measurable property of a workload, and the
   right thing to cite in any limit.

4. **The cache needs a decision, and it is the user's.** Measured: it
   breaks before the matcher, and a slightly slow backend makes it break
   at the stated workload. The options the measurements distinguish are
   accepting routine gaps in stored history (which the design already
   allows, and which this says will happen on ordinary reconnects), or
   giving the cache something other than an overwriting ring to read
   from. No new machinery is proposed here.

5. **Completion needs stated semantics before anything is built.** The
   measurement answers the question that was asked: the router does see
   pre-event state, usually. One property worth weighing is that the
   broadcast already orders everything on it — a completion fact enqueued
   after its EVENT is necessarily observed after it by the single worker,
   at no measured cost — whereas a separate collapsing state output
   carries neither ordering nor delivery. That is a contract choice, not
   an implementation detail, and it is not resolved by adding
   acknowledgements, global ordering or cache barriers.

6. **Do not add machinery for overflow; do size the ring for it.** The
   stated workload sits 4.8× below the ceiling at 1,000 mixed reads and
   28× below it at 100. It sits at the ceiling only for 1,000 reads
   sharing one broad filter, and even there nothing was lost. Overflow
   needs 30,000 changes/sec with 1,000 reads, which is not a workload
   anyone has described. Nothing measured here justifies a guardrail, a
   barrier or a replay; the one thing worth deciding on numbers is the
   ring depth, and the closed form gives it.

## What would change these numbers

Everything in `README.md`'s exclusion list, and two in particular. Giving
the worker's support state a bound (as the product's 4,096-entry LRU
does) puts a store read in the matching path, and the store is the slow
part: the cache's own save latency was 0.3–4 ms at p50. And a per-read
`limit` adds work on every delivery, which is where all the measured cost
already is — the 1.34 µs per delivery is the number any such addition
would move.
