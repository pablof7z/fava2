# Executed representative communication path

This runner delivered a limited fixture, not the complete semantic fixture or workload matrix
planned in [the contract](../EXPERIMENT.md). The executed result and interpretation are in
[MEASURED.md](../results/MEASURED.md); exact source groups and raw artifact hashes are in
[PROVENANCE.md](../results/PROVENANCE.md). Replacement, supporting deletion, expiry, limits/refill,
opening reconciliation and read churn were omitted. The proposed immutable `Live` snapshots'
construction, update and read costs were also omitted: current/pending state uses hash maps.

This standalone Rust package runs one broadcast receiver through the unchanged indexed matcher
in `crates/fava-events/src/matcher.rs`, merges neutral source and intended-target facts, updates
shared per-read current/pending state, and wakes/drains relevant readers. An optional cache receives
the same broadcast directly and applies its own neutral fact map. fava-events never awaits the cache.

The measured layout has 1,000 reads, seven filter mixes and 49 canonical filters. Scope is 50%
unrestricted, 40% relay-A-restricted and 10% local-source-only. There is one ordered writer, four
Tokio runtime workers and 4,096 broadcast slots. Representative runs pause read 6 for one second
at the burst; the same pause occurs in all cache comparisons.

Each ten-input fixture cycle contains one persistent signed event: local addition, intended-A,
intended-B, relay-B addition, relay-A addition, local withdrawal, repeated relay-A arrival, and a
separately allocated duplicate relay-B arrival. Two transient occurrences then share one signed
transient event. Event allocations are 90% 2,048-byte, 9% 16,384-byte and 1% 131,072-byte content.
All distinct allocations are admitted before communication timing. Event IDs, filterable fields,
fact order, sizes and scopes are deterministic; Schnorr auxiliary randomness makes signatures
differ across fresh processes. The numeric seed labels the fixed fixture, not a captured workload.

The representative profile sends 500 inputs at 50/s, 10,000 at 5,000/s over two seconds, and 500
at 50/s. The producer offers every intended input even if late; JSON records achieved rates and
deadline lateness. Sweep profiles offer the requested rate for two seconds. Both fava-events and cache
get five seconds after end of input to drain. The slow cache delays ten milliseconds after receipt
before applying its item. It saves partial results on its deadline.

Build command executed:

```sh
cargo build --release --offline --manifest-path experiments/communication-sol/runner/Cargo.toml
```

Representative commands executed, in this order:

```sh
for spec in off-1 slow-1 slow-2 off-2 off-3 slow-3 fast-1; do
  cache_mode=${spec%%-*}
  experiments/communication-sol/runner/target/release/communication-sol representative "$cache_mode" "experiments/communication-sol/results/representative-$spec.json"
done
```

Sweep and boundary commands executed, in this order:

```sh
experiments/communication-sol/runner/target/release/communication-sol sweep off 5000 experiments/communication-sol/results/sweep-5000-1.json
experiments/communication-sol/runner/target/release/communication-sol sweep off 10000 experiments/communication-sol/results/sweep-10000-1.json
experiments/communication-sol/runner/target/release/communication-sol sweep off 20000 experiments/communication-sol/results/sweep-20000-1.json
for point in 10000-2 20000-2 20000-3 10000-3; do
  rate=${point%%-*}
  experiments/communication-sol/runner/target/release/communication-sol sweep off "$rate" "experiments/communication-sol/results/sweep-$point.json"
done
experiments/communication-sol/runner/target/release/communication-sol stall off experiments/communication-sol/results/forced-events-stall.json
```

After the performance runs, the completion fixture was corrected from a generic matching event
to a signed kind-10002 relay list with an `r` write-relay tag. Matching, source merging and delivery
code did not change. The rebuilt completion command executed was:

```sh
experiments/communication-sol/runner/target/release/communication-sol smoke off experiments/communication-sol/results/completion-real-relay-list.json
```

The performance source is retained in `../results/measured-source.rs`, original SHA-256
`af600481b983be9e1ca19b6f1c81d7852eddc4e74d57c9b6bf1d798ea9d76d0f`. The original completion-corrected
source SHA-256 is `e20acd68e3bb40c149a863551f27d9e96108453b827a9a07cf2ab32559fe3db0`.
Event names and result labels were updated on 2026-10-22 without rerunning measurements;
current file hashes are in `../results/SHA256SUMS`.
All final raw JSON reports and `smoke-final.json` record source, executable and lockfile hashes,
repository revision, dirty status, dependency versions, command, host information and before-run
process activity. Preliminary `smoke.json` lacks source, executable and lockfile hashes; its exact
source version cannot be established from the retained artifacts. The raw preliminary
`smoke.json` and `smoke-final.json` are retained; their generic-event completion observations are
replaced by `completion-real-relay-list.json`.

Implemented: exact indexed event filters; source union and duplicate arrivals; scope changes;
intended versus actual relay attribution; source-only withdrawal; shared event references;
persistent pending collapse; individually retained transient occurrences; reader wake/drain;
cache off/fast/slow; allocation identity in 1,000 actual read current/pending entries; and
separate completion-output visibility observations.

Unmeasured: replacement, deletion support, expiry, per-filter limits/refill, history opening and
its reconciliation, refilter/close churn, unsigned-to-signed changes, cache policy/LRU, real storage
durability, four concurrent writers, application-captured load, allocator live bytes, component
memory, phase current RSS and candidate-entry counts. The manifest's full matrix is not executed.
The result describes this representative path; it does not establish complete fava-events throughput,
normal application load, a public completion contract or a production communication choice.
The expected-answer log avoids indexed matching and receiver delivery, but repeats the same
source/scope rules in a separate implementation; it does not independently establish those rules.

The cache is a synchronous in-memory neutral-fact map, with no separate private cache input queue.
The ten-ms awaited per-item delay is synthetic; it measures isolation and induced omission, not
a real backend's service rate, disk/CPU storage cost or durability. Transients are deliberately
not persisted. At the slow-cache deadline, its saved-row differences include both overwritten
inputs and unfinished inputs; the report does not call unfinished work loss.

Receiver distance is sampled inside the receiver before receive and after processing. It includes
overwritten unread items and can miss peaks during suspension. The 100 ms sent-minus-processed
counter is separate outstanding-work telemetry. Aggregate selected-drain latency includes the
intentionally paused reader, explaining its roughly one-second maximum. Persistent pending
overwrites are coalescing, not receiver loss; transient keys are checked individually.

CPU timing covers sending, matching, reader work and cache drain; fixture/admission, expected-answer
construction and final comparison/serialization are outside it. `getrusage` peak RSS is sampled
after matching/cache drain and before final comparisons/distribution sorting/serialization, so it
is a peak through that point. The baseline contains the corpus, oracle, matcher and empty reads.
Post-drain memory retains the corpus, oracle, current/cache state and latency samples. These values
do not measure reclaimed memory or attribute allocation cost to an individual component. Referenced
pending content bytes count shared references, not physical event copies.

Each completion probe owns its separate answer handle and exposes it immediately after enqueue.
Its observed visibility gap is possible under that scheduling; its frequency in normal use is
unmeasured. The probe does not run real fava-router-outbox or publication work or prove that work survives
premature completion. Fixture/admission time combines event construction, signing and verification;
it does not supply an isolated signature cost or total sustainable ingress rate.

The shared host was active throughout. Load/counter samples and the observed host CPU snapshot
are under `../results/`; no quiet-host or controlled-contention result is claimed.
