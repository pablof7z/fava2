# Executed measurements

This is a limited executed research result, not completion of the original experiment contract
or approval of a production architecture. The planned complete semantic fixture was not
delivered: replacement, supporting deletion, expiry, limits/refill, opening reconciliation and
read churn were omitted. Current/pending hash maps were measured; the proposed immutable `Live`
snapshots' construction, update and read costs were not. Admission was outside communication
timing. Full-product capacity, total sustainable ingress and application workload frequency
remain unmeasured.

Raw results and the compact numerical rollup are in this directory; `summary.json` contains
16 final measured processes. Two preliminary smoke processes are retained separately, for 18
raw process reports in all. Every fava-events receiver has exact input accounting. All fully drained
fava-events receivers' missing input-key counts equal their reported skipped counts. The exact source
groups and all artifact hashes are in [provenance](PROVENANCE.md).

One representative layout ran on an Apple M3 Max shared host: 1,000 reads, seven filter mixes,
49 canonical filters, four runtime workers, one ordered writer and 4,096 slots. Each representative
process sent 11,000 ordinary facts: 50/s sustained, a two-second 5,000/s burst, then 50/s sustained.
Achieved burst rates across cache comparisons were 4,999.37–5,012.87/s. This is synthetic assumed
load, not observed application traffic.

| Case | Repetitions | fava-events skipped | Max sampled fava-events cursor | Reader-drain p99 ms | Timed user + system CPU s | Peak RSS through drain MiB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Cache off | 3 | 0 | 18–31 | 0.793–0.918 | 1.791–2.081 | 113.219–119.484 |
| Ten-ms slow cache | 3 | 0 | 19–20 | 0.720–0.760 | 1.679–1.783 | 114.750–119.719 |
| Fast cache | 1 | 0 | 30 | 1.024 | 1.989 | 115.719 |

Every representative fava-events result has all 176,276 expected current read entries and all 317,078
qualifying transient deliveries, with no wrong source/target state and no pending work left. There
were 77,000 canonical full checks, 1,917,030 event-matched read offers, 327,931 scope rejections,
1,589,099 qualifying input/read pairs and 1,510,584 actual selected updates per process. Repeated
unchanged persistent facts did not create updates. Reader drains varied slightly with scheduling
and persistent collapse. The separate one-input allocation probe offered to 1,000 actual read
states; every current/pending entry held the same `Arc<Event>` allocation.

The expected log scans full filters independently of the indexed matcher and received stream,
but repeats the fixture's source/scope rules. Agreement does not independently verify those rules
against complete product selection semantics.

The deliberately paused reader peaked at 1,501–1,509 pending entries and 6,944,768–6,961,152 referenced
content bytes. Those events were shared; this is not 6.6 MiB of private event copies. Its one-second pause
produced reader-drain maxima of 1,000.227–1,001.748 ms. All its qualifying transient occurrences
remained observable. No replacement/limit/deletion/expiry or opening-query cost is included.

Both cache variants use a synchronous in-memory neutral-fact map; "fast" means no added delay,
and "slow" means an awaited ten-ms sleep after each receipt. No production backend, disk/CPU
storage cost, durability or normal reconnect behavior was measured. This comparison measures
independent receiver isolation and deliberate omission, not backend throughput.

Each slow cache independently skipped 5,726–5,727 inputs and ended with 3,526–3,534 unread plus one
received-but-unapplied input at its five-second deadline. Its saved state was short 878–894 rows,
with 42–58 wrong source/target rows. Those deadline differences combine loss and unfinished work.
fava-events still completed correctly in these same processes. The fast cache received/processed all
11,000 inputs, including 2,200 transient inputs intentionally processed without persistence,
with no saved-state difference.

Those counts use distinct units: 11,000 ordinary inputs were received/processed by the fast
cache; 2,200 transient inputs were processed without persistence, and the remaining 8,800 inputs
updated 1,100 unique persistent event rows. Repeated events, source additions, target changes and
withdrawals update rows rather than each creating a new stored event. "Saved-state difference"
compares final neutral source/target rows; it is not a count of event writes or durable commits.
Raw latency distributions include sample counts and describe observed receives, completed applies
or selected drains only. Skipped, unread and received-but-unapplied work does not contribute to
those completed-work percentiles.

| Offered-rate probe | Actual rate/s | Repetitions | fava-events skipped | Max sampled cursor | Reader-drain p99 ms |
| --- | ---: | ---: | ---: | ---: | ---: |
| 5,000/s, two seconds | 4,997.78 | 1 | 0 | 13 | 0.849 |
| 10,000/s, two seconds | 9,993.14–10,010.47 | 3 | 0 | 66–74 | 1.602–2.038 |
| 20,000/s, two seconds | 20,005.04–20,020.61 | 3 | 6,633 once; 0 twice | 592–4,154 | 29.008–212.348 |

The first 20,000/s run lost 6,633 of 40,000 inputs. After its receiver fully drained, 422 reads
were wrong: 40,940 expected current entries were missing, 13,903 extra entries were present and
95,409 entries had wrong source/target state. The net current-entry deficit was 27,037, and 285,153
qualifying transient deliveries were missing. The neutral held facts were missing 54 rows and had
789 wrong source/target rows. Concrete IDs and missing occurrence keys are in
`sweep-20000-1.json`. The repeated point passed twice;
20,000/s is therefore variable under these observed host conditions, not a sharp established
capacity threshold. The sweep stopped at the first observed loss; no 50,000/100,000/s run occurred.

The forced one-second fava-events pause during a 5,016.60/s burst skipped 939 inputs. After full drain,
404 reads were wrong: 14,952 expected current entries were missing, 18 extra entries were present
and 78 entries had wrong source/target state. The net current-entry deficit was 14,934, and 27,094
qualifying transient deliveries were missing. Held facts were missing 93 rows and had one wrong
source/target row. Maximum sampled receiver distance was 5,035. This forced control demonstrates
detection and event consequences;
it does not measure normal application stalls.

The corrected completion probe uses a signed kind-10002 event listing `wss://relay.example/` as
a write relay. Each of the five modes ran 100 times without a gate and 100 with fava-events gated before
processing the decisive fact. No completion probe skipped input.

| Consumer observation | At separate completion | After selected processing |
| --- | --- | --- |
| Relay-list EVENT then EOSE | No selected list/destination in 100/100 for each mode | Expected destination in 100/100 |
| Successful OK then send answer | Restricted selected view absent; relay attribution absent in 100/100 for each mode | Both present in 100/100 |
| EOSE with no list | No selected list | No selected list |
| Refusal with no knowledge | No selected event/attribution | No selected event/attribution |
| Refusal after established knowledge | Existing selected event/attribution retained | Retained |

The first two probe consumers make an immediately wrong absence conclusion if they equate the
separate completion with selected visibility. A later selected observation corrects their choice;
the ungated relay-list probe's later observation was within 41 microseconds in this fixture. That
time is measured at the later observation after worker completion, not a public API guarantee.
These are synthesized operation outputs and router-like read decisions, not a real Relay/router
integration. Each probe has its own answer handle, deliberately resolved immediately after
enqueue. The result demonstrates a possible visibility gap, not its frequency in normal use.
Actual fava-router-outbox and publication work were not exercised; preservation of that work after premature
completion remains unmeasured. The preliminary generic-event completion observations in
`smoke.json` and `smoke-final.json` are replaced by this corrected relay-list probe.

Performance and `smoke-final.json` used source SHA-256
`af600481b983be9e1ca19b6f1c81d7852eddc4e74d57c9b6bf1d798ea9d76d0f`, preserved as
`measured-source.rs`. The corrected completion report used source SHA-256
`e20acd68e3bb40c149a863551f27d9e96108453b827a9a07cf2ab32559fe3db0`, preserved as
`../runner/src/main.rs`. Their outputs must not be attributed to one identical source version.

Coverage limitations, executed commands, precise source snapshots and resource accounting are
documented in `../runner/README.md`. `HOST-OBSERVATION.md` records the active shared host. No result
establishes complete fava-events throughput, an application traffic envelope or a production mechanism.
The clean representative runs support retaining broadcast as the evaluation baseline for this
fixture. Different prototypes' fan-out, state/snapshot work, scheduling, events and drain periods
prevent a universal delivery ceiling or interchangeable capacity figures. The variable 20,000/s
point does not isolate host effects or a single representation cost. Cache-loss tolerance stays
accepted; no queue, replay, resync or barrier follows from these results.
