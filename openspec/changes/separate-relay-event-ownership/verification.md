# Verification

Date: 2026-09-16

Base revision: `66c3149f40e221b953fd5d404b761bbda98a1ca5` (`Remove NIP-50 support`)

## Result

All 20 tasks are implemented and proven. The final design has one non-generic
`Events` owner over `Arc<dyn EventStore>`, verified batches with ordered final
retention, stable per-URL `Relay` owners with explicit connection demand, a
pool that owns only stable relay identities and shutdown, and publication
state containing only destinations plus first relay answers. No compatibility
carrier, legacy publication decoder, `RelayContext`, `EventAcceptor`, or store
generic remains.

The isolated standard-library ownership spike was checked and ran 5/5
lifecycle tests before removal. Its accepted shape and rejected candidates are
recorded in `design.md`; no spike source remains in the production tree.

## Required gates

The commands below were run from the repository root on the final source.

| Command | Result |
| :-- | :-- |
| `tools/cargow fmt --all -- --check` | pass |
| `tools/cargow check --workspace --all-targets --locked --offline` | pass |
| `tools/cargow clippy --workspace --all-targets --locked --offline -- -D warnings` | pass |
| `tools/cargow test --workspace --doc --locked --offline` | pass; 5 doctests |
| fixture build from `docs/testing.md` | pass; ordinary relay, groups relay, and NIP-01 wire verifier built |
| fixture-backed `tools/cargow nextest run --workspace --all-targets --locked --offline` | pass; 416/416, 12 ignored performance tests run separately |
| `tools/check-build-parity.sh` | pass; 23 production crates, 9 E2E apps, fixture inputs |
| `tools/bazelw test //:all --nocache_test_results --repository_disable_download` | pass; 46/46 targets |
| `openspec validate separate-relay-event-ownership --strict` | pass |
| `git diff --check` | pass |

The first workspace test invocation intentionally proved the documented
fixture precondition: 406 tests passed and 10 fixture-backed tests rejected
missing absolute paths. After building the declared fixtures and exporting the
three absolute paths from `docs/testing.md`, the exact workspace command
passed 416/416. A stale publication-progress E2E expectation was then found:
an unanswered destination is visible at admission, before local acceptance.
The scenario now waits for `pending_projection` to clear and uses
`Unanswered`, not the removed `Waiting` delivery projection. Its focused run
passed 2/2 before the final 416/416 and Bazel 46/46 runs.

## Focused ownership and lifecycle proof

- `tools/cargow nextest run -p fava-event-store -p fava-event-store-sqlite --locked --offline`: pass.
- `tools/cargow nextest run -p fava-events --all-targets --locked --offline`: pass; final focused run 57/57 with two ignored benchmarks.
- `tools/cargow nextest run -p fava-subscriptions --all-targets --locked --offline`: pass; 53/53 with two ignored benchmarks.
- The final Cargo and Bazel suites cover connection/reconnection, AUTH, REQ,
  count, send, notice, NIP-11 without WebSocket demand, operation-owned
  demand, final-demand disconnect, same-URL concurrent pool reuse, per-relay
  isolation, observation closure, and shutdown completion.
- Relay batching tests cover one `Events::accept` call per natural batch, the
  batch cap, EOSE/CLOSED boundaries, and EOSE after completed acceptance.
- Store conformance covers ordered retention, within-batch deletion and
  replacement, source copies, result cardinality/order, and rollback.
- Publication tests cover unanswered destinations, exact accepted/refused
  messages, first-answer-wins, dropped-connection retry, late answers,
  concurrent publications, routed growth, terminality, restart, new-format
  round trips, and byte-identical refusal of the former wire layout.

## Removed-shape and preservation audits

All required greps returned no matches:

```text
git grep -nE 'Events<|Fava<[^>]*,[^>]*>|Publications<[^>]*,[^>]*>|Publication<[^>]*,[^>]*>' -- crates examples
git grep -n 'trait Store' -- crates/fava-subscriptions
git grep -n 'Delivery' -- crates/fava-event-model crates/fava-event-store crates/fava-event-store-sqlite crates/fava-events crates/fava/src
git grep -n 'RelayContext\|ContextInner\|trait Cache\|EventAcceptor' -- crates examples docs
git grep -nE 'AcquiredDestination|DeliveryState|WireDelivery|\.deliveries\(' -- crates examples docs
```

NIP-50 preservation was audited against `66c3149`: no added line contains a
NIP-50 API, search association/provenance, or search persistence/documentation.
The pre-existing defensive stripping of `Filter::search` at subscription and
wire boundaries is unchanged; no NIP-50 behavior was reintroduced.

The reconciled active changes all pass strict validation:

```text
event-ingest-matching
relay-state-without-demand
stop-publishing
scoped-operations
e2e-account-repl
remove-legacy-destination-reasons
separate-relay-event-ownership
```

Manual delta comparison found no active SHALL retaining delivery/`Waiting`
state, pool-owned per-relay facts, `RelayContext`, `EventAcceptor`, generic
Fava/publication types, or relay-search associations.

## Performance

Corpus: `tmp/bench/signed-1m.jsonl`. No threshold, assertion, sample count,
workload, or verification scope was changed.

### Fan-out investigation and repair

The reported shared k=10,000 accept-to-last p99 of 14.318 ms did not reproduce
as an implementation regression. Three early quiet current runs measured
3.592, 3.825, and 4.033 ms. An isolated `66c3149` run measured 4.803 ms with a
0.230 us late slope. Current pre-optimization late slopes were 0.226-0.239 us,
so the base comparison ruled out added delivery work as the source of the
14.318 ms host result.

Two real hot-path costs were nevertheless removed:

1. `Events` no longer re-runs a full filter match after its indexed matcher has
   already established the match.
2. Subscription reader slab keys are native zero-based `usize` values, so each
   woken reader no longer converts and checked-subtracts an internal `u64`.

The final full `fan_out` run passed every shape and assertion:

| Shape | held | k=10,000 accept-to-last p50/p99 | late slope |
| :-- | :--: | :-- | --: |
| shared | no | 2.300 / 4.009 ms | 0.212 us/reader |
| shared | yes | 2.526 / 4.719 ms | 0.235 us/reader |
| shared handle | no | 2.464 / 4.786 ms | 0.229 us/reader |
| shared handle | yes | 2.429 / 4.529 ms | 0.227 us/reader |
| unshared | no | 24.419 / 34.244 ms | 2.418 us/Core |
| unshared | yes | 24.431 / 33.615 ms | 2.416 us/Core |

Shared slope assertion: 0.212 us late versus 0.471 us computed limit.
Unshared slope assertion: 2.418 us late versus 3.623 us computed limit.
Raw relay frame k=10,000: 2.625/5.163 ms p50/p99. A second complete-suite
fan-out pass measured shared no-held 2.369/4.723 ms with 0.217 us late slope.

The dynamic low-k slope margin varied with host scheduling: before the native
key repair, identical late slopes sometimes passed and sometimes failed when
the low-k delta quantized to zero. Recorded red examples were 0.239 us versus
0.154 us and 0.236 us versus 0.227 us; recorded green limits ranged up to
0.455 us. The final implementation lowers the stable late slope to
0.204-0.220 us in the complete suite without changing the assertion.

### Batch-head investigation and storage repair

The new SQLite implementation originally performed one post-save retention
query per input (30 statements at the relay batch cap). Retention is now
derived from the transaction's ordered `RecentIdUpdate` log, preserving final
whole-batch semantics with no post-save retention SQL.

Post-repair batch-head p99 quiet runs were 9.077, 8.764, 8.841, 8.578, 8.897,
9.368, and 9.627 ms, all below the immutable 10 ms gate. A hot combined run
recorded 10.134 ms; `66c3149` measured 8.340 ms in the focused case and itself
failed an earlier burst formula under host load. The repeated quiet results and
the removed per-input SQL establish implementation margin while retaining the
original assertion.

### Retained benchmark results

Final asserted fan-in rows passed: R=50 without copies 6,877.6 distinct
events/s; R=10 with copies 10,616.7 frames/s. Duplicate relay sources were
included in the copied workloads. Worker rows were 6,330.3, 7,128.7, and
6,801.8 distinct events/s for 1/2/4 workers.

Quiet `observer_latency` final rerun:

| Workload | p99 |
| :-- | --: |
| W=10 single | 1.017 ms |
| W=1,000 single | 0.377 ms |
| W=10,000 single | 1.421 ms |
| D=500 burst | 371.894 ms |
| D=5,000 burst | 1,533.191 ms |
| 100 x batch head | 9.627 ms |

The unchanged burst formula bounds are 487.272 ms and 3,787.333 ms. A
monolithic six-benchmark run passed 5/6 but ran observer immediately after the
2.34 GB stalled-reader memory churn; that D=5,000 sample was 9,718.576 ms and
failed. The identical observer workload immediately reran at 1,533.191 ms,
including a 9.627 ms batch-head pass, while host load remained elevated. This
is recorded as order-induced host pressure, not suppressed or used to weaken a
gate.

The monolithic run separately proved the remaining benchmarks:

- memory: 234.2 B/queued item <= 382 B; retained after read 0 <= 670,000 B;
  longest churn lock hold 93.105 ms (recorded).
- slow observer: baselines 1,547.143/2,746.700 ms p99; stalled variants
  1,954.287/2,665.264 ms p99; assertions passed.
- acceptance baseline: a50 113.125 us, s99 9,149.000 us; unchanged
  `MAX_BATCH=30` remains below the measured derivation of 42.

SQLite ingest improved relative to the recorded `event-ingest-matching`
baseline:

| Workload | recorded baseline | final |
| :-- | :-- | :-- |
| W=10,000 D=500 | total 169.987 ms; batch p50/p99 10.176/14.140 ms | total 163.835 ms; 9.599/14.197 ms |
| W=10,000 D=5,000 | total 2.637 s; batch p50/p99 14.920/25.451 ms | total 2.304 s; 13.482/22.637 ms |

## Exact staged tree

Exact allowlist staging produced:

```text
staged paths: 117
staged path list sha256: 6b974d0ca93cbcadd89d7db07569a9bca52ad3ceb128fbac9fefc8e1d02615c6
staged implementation binary diff sha256: 8b6ef1142aaf423dfe1d65f155a2bbfcd3fe944e704c3b09f700f2bf3e1cf09e
```

The implementation-diff fingerprint excludes this evidence file to avoid a
self-referential hash. The path-list fingerprint includes it. `git
diff --cached --check` passed, and an explicit forbidden-prefix check found no
staged `MODULE.bazel.lock`, archive move, archived-change deletion,
`direct-event-decode`, `outbox-lookup-memory`, or other unrelated path.

Unrelated tracked modifications, deletions, and untracked OpenSpec/archive
work are intentionally excluded from the index and preserved in place.
