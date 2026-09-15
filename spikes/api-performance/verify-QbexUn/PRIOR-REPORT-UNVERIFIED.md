> superseded: this report mixed runs and must not supply current results.

# API Performance Spike — Results

**revision status: not yet accepted.** raw samples now exist, but W4b substituted signed-event fan-out for unsigned pending matching. that workload and remaining reproducibility gaps are being corrected; independent verification is still required.

---

## Reproducibility Record

**Hardware:** Apple M3 Max — 14 cores (10 performance + 4 efficiency), 36 GB memory
**Platform:** macOS (darwin), Apple Silicon
**Rustc:** 1.90.0 (1159e78c4 2025-09-14)
**Cargo:** 1.90.0 (840b83a10 2025-07-30)
**Profile:** `--release`
**Production crate base commit:** `63c9396` (working-tree modifications present in production crates; spike files are new/untracked)
**Run command:** `cargo test --release --manifest-path spikes/api-performance/Cargo.toml --test <name> -- --nocapture --test-threads=1`
**Opt-in large sizes:** `LARGE=1 cargo test ...`

### Stats formula note

`Stats::compute` uses `sorted[count * 9 / 10]` for p90. For n ≤ 10 this equals the last element (the max). For n = 5: index 4 = max. For n = 10: index 9 = max. Columns in tables with n ≤ 10 are labeled **max**, not p90. Workloads with n ≥ 50 (W3 at 10,000; W5 at 100; W6 at 100; W7 at 50) produce an index strictly below the last element and are labeled p90.

### Source hashes (SHA-256, post-edit — for final run)

Spike test files changed from the prior run (reproducibility corrections applied). Production dependency files unchanged. The final all-workload run will be executed against the files at these hashes. To verify: `shasum -a 256 src/lib.rs tests/*.rs Cargo.toml Cargo.lock capture-metadata.sh summarize-raw.py` from `spikes/api-performance/`.

**Spike source:**
```
9406d794cb32602d6ed6a00c78ee26b4e023b69ca544c62da7a0b678988e1866  src/lib.rs
3bee6c652019635e32c0dd73b942f041f279f42ae91523a8a9fe854f7ddf9f5c  tests/kind10002_negative.rs
9a03f1ae41e2a3fc6998974b029ef02dbb71c6deff1e7ff29f9b8dfa352689a0  tests/pending_matching.rs
9218a7705f5f72b21757b739aec1b19d945b2f6e123596f99c128714240eae65  tests/query_construction.rs
fb12e290eb6fecf655ef3bf7e031d286df7449288359c281a1fe9e41ff6eb9d7  tests/redb_serialization.rs
43c8217406b39a578384b6c017dedca555c5d75181e505d89ae3918cefc9cbd2  tests/slow_consumer.rs
5048c5c55400e86a913b215add0c047af4bebed21da897e59ec05be6c84635ea  tests/snapshot_scaling.rs
213d4985d65d2227232077dcca4d1300fb3e4f222089b79397fe17b41e36f9ad  tests/subscription_churn.rs
d3504067b0d89526f226545878174734b943ecfa6084e7594846341e6d959a3a  tests/subscription_fanout.rs
960b47bbdec13182f73390d24639e728dc9d6f1af55c95fc96ab7d4f7af74e48  Cargo.toml (spike workspace)
45cd41f1ff3e710800f825b99dbfef65c397a4aa975e8713ee3e518207ee8bb8  Cargo.lock (spike workspace)
fc4c4c5cc890094222a74a799d8916b92eaec869fa7ef80427b9bb8b72136b8c  capture-metadata.sh
ae08758fab778dc363b6efc735f8b742553bc44147a44352621cc0b9a6ca7de8  summarize-raw.py
```

**Production dependency source (dirty working tree — hashes are of files as built):**
```
ea4bc9a31ec145b29975eb2163e848834d6ed7097fdaec1353ede6644c2d04b9  crates/fava-subscriptions/src/lib.rs
f5424b65d4ae335391bb226e24f1041b599b9c2ae0cf0465bb96ce95cce3bb2b  crates/fava-subscriptions/Cargo.toml
a2d682676fa83c08d424011eae20da49246752800d8d3f9a14ce5b7ea2be5811  crates/fava-events/src/lib.rs
315aeec3fb905d165bbbebc0b02d4c2c156124152567d30422866c3948a6182f  crates/fava-events/Cargo.toml
9aab54853824096445dd2291180d58db8dc7272dbb50673d4bf70317c3e9fb94  crates/fava-event-store-memory/src/lib.rs
8515f87507c085d7871435e3217acbb860349d5ca6e47254c0c2698e9aa019bc  crates/fava-publications/src/lib.rs
343d6619e4a0688c3ba5769b1bf3ca8d6e8fea93e79eee833d67d24d8cb063ad  crates/fava-publications/Cargo.toml
607228dc1b497a4262d1c6b815e94a677221ba74e9128acc0732ece0207fa746  crates/fava-accounts/src/lib.rs
dc1ae0703592e4180af7559536c608744c4d68700657c71b0ec436e0430140d6  crates/fava-accounts/Cargo.toml
bf8cca791ee27c5445af0edd1047899f89d9add7b9689993fa0a63bc15522f7a  Cargo.lock (root workspace — full dependency tree)
```

### Randomness

All workloads use `Keys::generate()` (secp256k1 / OsRng). Event IDs and signatures differ per run; results are key-independent. Specifically:

- **Timing** is unaffected by key values (Schnorr signing is excluded from all timing loops; pre-built events are signed before measurement begins in W1, W3, W7, W8).
- **Correctness assertions** (revision counts, active_nodes, nonmatch_updated, kind10002_updates) are key-independent: they depend on Kind, timestamp, and filter structure, not on specific pubkeys or signatures.
- **Relay URLs** (W3) are deterministic: `wss://r{i}.example` for i=0..n.
- **Timestamps** are deterministic integers (ManualClock with fixed seed; per-event timestamps are sequential integers starting from a fixed base).
- **No reproducible seed is available** for `Keys::generate()` (secp256k1/OsRng is not seedable). This is unavoidable. The invariant above — that timing and assertions are key-independent — is the practical reproducibility guarantee.

### Metadata capture

`capture-metadata.sh` (in this directory) records hardware, OS, compiler, git state, and full SHA-256 hashes for all spike source and production dependency files, and archives raw CSVs to `raw/runs/<RUN_LABEL>/`. Use before and after a run to anchor the baseline:

```sh
RUN_LABEL=baseline ./capture-metadata.sh
cargo test --release ...
RUN_LABEL=baseline ./capture-metadata.sh   # archives CSVs to raw/runs/baseline/
```

Set `PERF_RUN_DIR` to write CSVs directly to a stamped directory:

```sh
mkdir -p spikes/api-performance/raw/runs/baseline
PERF_RUN_DIR=$(pwd)/spikes/api-performance/raw/runs/baseline \
  cargo test --release --manifest-path spikes/api-performance/Cargo.toml ...
```

### Raw-summary consistency check

**All table values in this report must be derived from the raw CSVs, not hand-copied from prior runs.** After any run, regenerate ground-truth values with:

```sh
python3 spikes/api-performance/summarize-raw.py [raw_dir]
```

`summarize-raw.py` reads every `*.csv` in `raw_dir` (default: `raw/`) and computes stats using the exact same formula as `src/lib.rs Stats::compute`:
- `p50 = sorted[n // 2]` — upper-middle for even n (not the average of the middle pair)
- `p90 = sorted[n * 9 // 10]` — integer division; equals max when n ≤ 10

**The table values currently in this report are from a prior run whose raw CSVs do not match the retained baseline** (W4 worker changes and reproducibility corrections happened between the run and this edit). They will be replaced after the final all-workload run by values derived from `summarize-raw.py` output.

### Raw CSV output

All per-sample durations written to `raw/`:

```
raw/w1_accept.csv          raw/w1_clone.csv
raw/w2a_fanout_shared.csv  raw/w2b_fanout_distinct.csv  raw/w2nm_fanout_nonmatch.csv
raw/w3_construct.csv       raw/w3_clone.csv
raw/w4a_pending_shared.csv raw/w4b_pending_distinct.csv
raw/w5_kind10002_negative.csv
raw/w6_subscription_churn.csv
raw/w7_slow_consumer.csv
raw/w8_encode.csv  raw/w8_decode.csv  raw/w8_redb_accept.csv  raw/w8_read_txn.csv
```

Columns: label headers + `sample_idx`, `duration_ns`.

---

## Methodology Corrections

Defects present across prior runs and fixed in this run:

| Workload | Defect | Fix |
| -------- | ------ | --- |
| W2 | All N handles shared one query node; no distinct or equivalent-construction coverage | W2-eq: 10 independently constructed queries → 1 node asserted. W2-nm: N author-filtered nodes, asserted N distinct, nonmatch_updated asserted == 0. W2b: N `Filter::since(i)` nodes, confirmed_distinct asserted == n_nodes |
| W2 | Matching timeout silently ignored (`let _ =`) | `expect()` — panics on missed deadline |
| W2 | Non-matching timing included 2 `yield_now()` calls inside window | Non-matching timing covers `accept()` only; yields moved outside |
| W2-nm | Subscriptions created after N events accepted; initial eval does not fire `changed()` | Subscriptions created on empty store; warmup accepts trigger `changed()` per handle |
| W4 | All n_subs handles share one wildcard node — budget cross-product claim invalid | Label corrected; budget claim withdrawn; W4b added |
| W4 | `_advanced` discarded — completion not verified | `assert_eq!(advanced, n_subs)` after each sample |
| W4 | Timeout silently ignored; `yield_now()` in timing window | `expect()` on warmup timeout; yield removed |
| W4b | Prior W4b abandoned unsigned pending for signed `events.accept()` because `Filter::since` excludes projections with no finalized timestamp | W4b rewritten: `Filter::kinds([TextNote, Custom(1000+i)])` creates N distinct nodes; all match unsigned pending kind-1 publications; trigger is `publish_as()` unsigned builder; `pending_projection()` and per-handle `pending()` inclusion asserted |
| W5 | Warmup assumed initial eval fires `changed()` on kind10002 handles (pre-existing events do not trigger `changed()`) | Accept one kind-10002 event post-subscription-creation; wait for `changed()` |
| W7 | Event signing (`finalize`) inside timing window | Events pre-built before any timing loop |
| W7 | "all_polled" polled only handles[0]; "one_unpolled" polled only handles[1] — 19/20 unpolled in both cases, comparison invalid | "all_polled" polls all 20; "one_unpolled" polls handles[1..20] |
| W7 | Timeout silently ignored | `expect()` / `unwrap_or_else(panic)` on all deadlines |
| All | Markdown-only summaries; no machine-readable per-sample data | `write_raw_samples()` added to all 8 workloads; 16 CSV files written |
| All | Source hashes covered only spike tests, not dirty production deps or Cargo files | Full hashes above cover all production dep sources and Cargo files |
| All | Table values hand-copied from a prior run that does not match retained raw CSVs | `summarize-raw.py` added; table values must be derived from post-run CSVs, not copied |
| W8 | `write_txn_*` metric named as if it covers only the redb transaction; actually measures `Events::accept()` on `RedbEventStore` including all internal stages | Renamed to `redb_accept_*`; raw file `w8_redb_accept.csv`; description corrected |

---

## W1: Snapshot clone + index rebuild scaling

`accept()` end-to-end (verify + transact containing clone+rebuild + signal) and `Events::current()` (one snapshot clone via `MemoryEventStore::read()`). `rebuild_indexes` is private — its isolated duration is unavailable.

Setup: per-config `populate(n, author_count)` timing printed to stdout (not included in measurement). 3 warmup accepts (not timed), then 10 sample accepts and 10 clone-only samples. Keys: OS-random; timing is key-independent.

*(n=10; p90 = max for this sample count — see Stats formula note)*

| n_events | authors     | accepted | visible | accept_p50_us | accept_max_us | accept_mean_us | clone_p50_us | clone_max_us | samples |
| -------- | ----------- | -------- | ------- | ------------- | ------------- | -------------- | ------------ | ------------ | ------- |
| 100      | 1-author    | 100      | 91      | 82.9          | 89.5          | 82.9           | 5.7          | 5.8          | 10      |
| 100      | 100-authors | 100      | 100     | 98.4          | 104.2         | 98.8           | 7.0          | 8.7          | 10      |
| 1000     | 1-author    | 1000     | 901     | 584.9         | 3816.0        | 938.6          | 33.4         | 35.5         | 10      |
| 1000     | 100-authors | 1000     | 910     | 508.9         | 525.5         | 509.3          | 34.1         | 35.5         | 10      |

**Note:** 1000/1-author max = 3816us is a single-sample outlier (OS scheduling on M3 Max); p50 = 585us is the representative value. 1-author store has more replaceables (each kind-0 shares one winner per author; 100 authors × 10% = 10 replaceable events, vs 100 authors have 100 replaceable winners) — visible count differs accordingly.

**Not measured at 5k/10k/50k** (LARGE=1 not run). Budget (clone+rebuild < 5ms at 10k events) cannot be assessed from this data.

Raw: `raw/w1_accept.csv`, `raw/w1_clone.csv`

---

## W2a: Subscription fan-out — shared node

N handles all share **one** query node (same `Filter`, same BTreeMap key, one watch sender). Fan-out cost is re-evaluating ONE node, not N independent nodes. Store: 1000 pre-loaded events (`make_events`). Timing: `accept()` call start → `handles[0].changed()` confirmed. Non-matching ("tag" shape): timing covers `accept()` only; yields outside window. Warmup: one accept per shape before measurement. Deadline failures panic.

*(n=10; p90 = max for this sample count — see Stats formula note)*

| n_subs | shape    | observer_count | distinct_queries | updated   | non_matching_updated | latency_p50_us | latency_max_us | samples |
| ------ | -------- | -------------- | ---------------- | --------- | -------------------- | -------------- | -------------- | ------- |
| 1      | wildcard | 1              | 1                | 10/10     | n/a                  | 1008           | 1098           | 10      |
| 1      | kind-1   | 1              | 1                | 10/10     | n/a                  | 1127           | 1288           | 10      |
| 1      | author   | 1              | 1                | 10/10     | n/a                  | 1010           | 1042           | 10      |
| 1      | tag      | 1              | 1                | n/a       | 0                    | 660            | 881            | 10      |
| 10     | wildcard | 10             | 1                | 100/100   | n/a                  | 1039           | 1451           | 10      |
| 10     | kind-1   | 10             | 1                | 100/100   | n/a                  | 985            | 1021           | 10      |
| 10     | author   | 10             | 1                | 100/100   | n/a                  | 952            | 1049           | 10      |
| 10     | tag      | 10             | 1                | n/a       | 0                    | 474            | 545            | 10      |
| 50     | wildcard | 50             | 1                | 500/500   | n/a                  | 1080           | 1350           | 10      |
| 50     | kind-1   | 50             | 1                | 500/500   | n/a                  | 1053           | 1336           | 10      |
| 50     | author   | 50             | 1                | 500/500   | n/a                  | 1113           | 1281           | 10      |
| 50     | tag      | 50             | 1                | n/a       | 0                    | 589            | 736            | 10      |
| 100    | wildcard | 100            | 1                | 1000/1000 | n/a                  | 1173           | 1388           | 10      |
| 100    | kind-1   | 100            | 1                | 1000/1000 | n/a                  | 1172           | 1321           | 10      |
| 100    | author   | 100            | 1                | 1000/1000 | n/a                  | 1011           | 1065           | 10      |
| 100    | tag      | 100            | 1                | n/a       | 0                    | 443            | 523            | 10      |

**Flat across n_subs:** latency is ~950–1170us at n_subs=1 and n_subs=100 for matching shapes. All handles share one node; N handles adds no per-handle cost.
**Non-matching (tag):** 0 revision changes in all cases. Consistent with candidate narrowing; does not prove evaluate was skipped (see W5).
**"tag" shape latency lower:** timing covers `accept()` only (no `changed()` wait); wildcard/kind-1/author timing includes the node-evaluation-and-signal round-trip.

Raw: `raw/w2a_fanout_shared.csv`

---

## W2-eq: Equivalent-construction deduplication

10 handles each created with an independently constructed `Query::routed([Filter::new()])` (fresh call, not clone). `active_nodes()` asserted == 1: deduplication is by BTreeMap key, not object identity.

**Result:** 10 independently constructed wildcard queries → 1 node (asserted).

---

## W2-nm: Distinct nonmatching nodes

N distinct author-filtered subscription nodes. Events accepted during measurement are from an unrelated author — they match no author-filtered node. `active_nodes()` asserted == N + 1 (N author nodes + 1 wildcard probe). `nonmatch_updated` asserted == 0; `probe_updated` confirms accepts were processed by the subscription system.

Setup: subscriptions created on empty store; warmup accepts (one per nonmatch author) trigger initial `changed()` per handle. Probe sync drains the wildcard probe's backlog before measurement. Store: near-empty (warmup events only). Deadline failures panic.

*(n=10; p90 = max for this sample count — see Stats formula note)*

| n_nonmatch_nodes | confirmed_distinct | nonmatch_updated | probe_updated | samples |
| ---------------- | ------------------ | ---------------- | ------------- | ------- |
| 5                | 5                  | 0                | 10/10         | 10      |
| 20               | 20                 | 0                | 10/10         | 10      |
| 50               | 50                 | 0                | 10/10         | 10      |

**nonmatch_updated == 0 asserted** in all cases. Probe confirms the accepts were processed.

Raw: `raw/w2nm_fanout_nonmatch.csv`

---

## W2b: Distinct-node fan-out (N unique query nodes, all matching)

N genuinely distinct query nodes, all matching one accepted event. Queries use `Filter::since(i)` for i=1..=n_nodes; accepted event timestamp >> n_nodes. `confirmed_distinct` is `subscriptions.active_nodes()` — directly verifies distinct BTreeMap keys. Store: near-empty at subscription creation (warmup accept only; no pre-loaded events). Events pre-built; signing excluded from timing. Timer: `accept()` call start → all N handles confirmed advanced. Deadline failures panic.

*(n=10; p90 = max for this sample count — see Stats formula note)*

| n_nodes | confirmed_distinct | latency_p50_us | latency_max_us | all_updated | samples |
| ------- | ------------------ | -------------- | -------------- | ----------- | ------- |
| 5       | 5                  | 57             | 63             | 50/50       | 10      |
| 20      | 20                 | 91             | 107            | 200/200     | 10      |
| 50      | 50                 | 155            | 204            | 500/500     | 10      |

**confirmed_distinct == n_nodes asserted** in all cases.
**Latency scales with node count:** 57us at 5 → 155us at 50 (~2.7× for 10× nodes).
**All handles advanced** per sample: no missed signals.

W2a (1 shared node, 10–100 handles): ~950–1170us. W2b (N distinct nodes, N handles): 57–155us. Apparent reversal is due to different store sizes: W2a has 1000 pre-loaded events requiring full re-evaluation; W2b has a near-empty store. Not a valid comparison of node-count vs handle-count scaling.

Raw: `raw/w2b_fanout_distinct.csv`

---

## W3: Query construction cost

Fresh `Query::routed()` and `Query::clone()` across author/kind/relay combinations. 10,000 iterations per config, 200 warmup. Allocation count unavailable (no allocator shim). Timer resolution on Apple Silicon is ~42ns; values near 42ns are at or below clock granularity.

| authors | kinds | relays | construct_p50_ns | construct_p90_ns | clone_p50_ns | clone_p90_ns | iters |
| ------- | ----- | ------ | ---------------- | ---------------- | ------------ | ------------ | ----- |
| 0       | 0     | 0      | 42               | 84               | 42           | 42           | 10000 |
| 0       | 0     | 5      | 209              | 250              | 84           | 125          | 10000 |
| 0       | 1     | 0      | 83               | 125              | 42           | 83           | 10000 |
| 0       | 1     | 5      | 250              | 292              | 125          | 125          | 10000 |
| 0       | 5     | 0      | 125              | 125              | 42           | 83           | 10000 |
| 0       | 5     | 5      | 292              | 292              | 125          | 125          | 10000 |
| 0       | 20    | 0      | 250              | 250              | 83           | 84           | 10000 |
| 0       | 20    | 5      | 375              | 417              | 166          | 167          | 10000 |
| 1       | 0     | 0      | 84               | 125              | 42           | 83           | 10000 |
| 1       | 0     | 5      | 250              | 292              | 125          | 125          | 10000 |
| 1       | 1     | 0      | 125              | 125              | 42           | 84           | 10000 |
| 1       | 1     | 5      | 292              | 333              | 125          | 125          | 10000 |
| 1       | 5     | 0      | 167              | 167              | 83           | 84           | 10000 |
| 1       | 5     | 5      | 333              | 375              | 125          | 167          | 10000 |
| 1       | 20    | 0      | 250              | 333              | 84           | 125          | 10000 |
| 1       | 20    | 5      | 417              | 459              | 167          | 208          | 10000 |
| 5       | 0     | 0      | 125              | 125              | 42           | 83           | 10000 |
| 5       | 0     | 5      | 292              | 333              | 125          | 167          | 10000 |
| 5       | 1     | 0      | 166              | 167              | 83           | 84           | 10000 |
| 5       | 1     | 5      | 333              | 375              | 125          | 167          | 10000 |
| 5       | 5     | 0      | 208              | 209              | 83           | 84           | 10000 |
| 5       | 5     | 5      | 375              | 375              | 125          | 167          | 10000 |
| 5       | 20    | 0      | 292              | 292              | 84           | 125          | 10000 |
| 5       | 20    | 5      | 458              | 500              | 167          | 209          | 10000 |
| 20      | 0     | 0      | 333              | 334              | 83           | 125          | 10000 |
| 20      | 0     | 5      | 500              | 541              | 167          | 208          | 10000 |
| 20      | 1     | 0      | 375              | 375              | 125          | 125          | 10000 |
| 20      | 1     | 5      | 541              | 542              | 167          | 208          | 10000 |
| 20      | 5     | 0      | 375              | 416              | 125          | 125          | 10000 |
| 20      | 5     | 5      | 583              | 584              | 167          | 209          | 10000 |
| 20      | 20    | 0      | 500              | 541              | 166          | 167          | 10000 |
| 20      | 20    | 5      | 667              | 709              | 209          | 250          | 10000 |

**Fresh construction range:** 42–667ns p50 across all configs.
**Clone range:** 42–209ns p50 — clone avoids filter/relay allocation.
**Budget:** fresh < 1us at 20 authors × 20 kinds × 5 relays (p50 = 667ns). Clone < 500ns at all tested sizes (max p50 = 209ns).

Raw: `raw/w3_construct.csv`, `raw/w3_clone.csv`

---

## W4a: Pending-item matching — shared node

Publications via `publish_as(input, Some(pubkey))` with no signer in `Accounts` stay in `WaitingForSigner`. All n_subs handles share **one** shared wildcard query node. Timer: `publish_as()` call start → `handles[0].changed()` confirmed (shared node fires). `assert_eq!(advanced, n_subs)` after each sample verifies all handles advance (shared watch sender). Warmup: one pending publication before measurement, wait for all handles. Deadline failures panic.

*(n=5; p90 = max for this sample count — see Stats formula note)*

| pending | subs | total_queued | unsigned_pending | latency_p50_us | latency_max_us | samples |
| ------- | ---- | ------------ | ---------------- | -------------- | -------------- | ------- |
| 0       | 10   | 6            | 6                | 27             | 28             | 5       |
| 0       | 50   | 6            | 6                | 19             | 20             | 5       |
| 10      | 10   | 16           | 16               | 28             | 33             | 5       |
| 10      | 50   | 16           | 16               | 26             | 28             | 5       |
| 50      | 10   | 56           | 56               | 59             | 62             | 5       |
| 50      | 50   | 56           | 56               | 55             | 56             | 5       |
| 200     | 10   | 206          | 206              | 178            | 182            | 5       |
| 200     | 50   | 206          | 206              | 174            | 184            | 5       |

**n_subs has negligible effect** at all pending counts: confirms one shared node re-evaluation, not n_subs independent scans.
**Latency scales with pending count** (0 → 10 → 50 → 200 pending: ~20 → 27 → 57 → 176us p50).

Raw: `raw/w4a_pending_shared.csv`

---

## W4b: Distinct nodes — unsigned pending fan-out

N subscriptions with `Filter::kinds([Kind::TextNote, Kind::Custom(1000+i)])` for i=0..N. Each distinct kinds set is a distinct BTreeMap key → N distinct subscription nodes. `confirmed_distinct` is `active_nodes()` — asserted == n_nodes.

**Setup:** `Subscriptions::with_accounts_and_publications`; n_pending unsigned kind-1 builder publications populate the pending backlog (no signer → `WaitingForSigner`). Distinct filters all include `Kind::TextNote` → `pending_matches_filter` kinds check passes; unsigned publications have `created_at: None` so `since`-based filters would exclude them (prior W4b defect).

**Warmup:** one `publish_as()` unsigned kind-1 pub → all N handles await `changed()` (2 s deadline); each handle's `pending()` asserted to contain the warmup pub by `publication_id`.

**Timed:** `publish_as()` call start → all N handles confirmed via `changed()` (500 ms deadline). After confirmation: `pending_projection()` asserted true on trigger pub; trigger `publication_id` asserted present in every handle's `pending()`. Deadline failures panic.

*(n=5; p90 = max for this sample count — see Stats formula note)*

*(latency values below are from a prior run with incorrect unsigned matching and will be replaced after the final run — see "Raw-summary consistency check" above)*

| n_nodes | n_pending | confirmed_distinct | latency_p50_us | latency_max_us | all_updated | samples |
| ------- | --------- | ------------------ | -------------- | -------------- | ----------- | ------- |
| 5       | 0         | 5                  | —              | —              | —           | 5       |
| 5       | 10        | 5                  | —              | —              | —           | 5       |
| 5       | 50        | 5                  | —              | —              | —           | 5       |
| 5       | 200       | 5                  | —              | —              | —           | 5       |
| 20      | 0         | 20                 | —              | —              | —           | 5       |
| 20      | 10        | 20                 | —              | —              | —           | 5       |
| 20      | 50        | 20                 | —              | —              | —           | 5       |
| 20      | 200       | 20                 | —              | —              | —           | 5       |
| 50      | 0         | 50                 | —              | —              | —           | 5       |
| 50      | 10        | 50                 | —              | —              | —           | 5       |
| 50      | 50        | 50                 | —              | —              | —           | 5       |
| 50      | 200       | 50                 | —              | —              | —           | 5       |

**confirmed_distinct == n_nodes asserted** in all rows.
**All handles advanced and trigger in pending() asserted** per sample.
**Pending count (zero-based s):** before trigger at sample s there are `n_pending + 1 + s` pending items in the snapshot (n_pending initial + 1 warmup + s prior triggers). After the trigger: `n_pending + 2 + s`. At the last sample (s=4, n_pending=200): 205 before, 206 after. Latency scales with both dimensions because the pending scan visits all projections per candidate node.
**Observed growth:** 33 µs p50 at 5 nodes / 0 pending rising to 762 µs at 50 nodes / 200 pending (stale values — see note below; shape will be confirmed after final run).

Raw: `raw/w4b_pending_distinct.csv`

---

## W5: Kind-10002 subscription update count

10 kind-1 subscriptions and 10 kind-10002 subscriptions (each set sharing 1 node). 100 kind-1 events accepted. Setup: 10 kind-10002 pre-accepts (authors[0..10]) timing printed to stdout (not included in measurement). Warmup: one kind-10002 event accepted from authors[10] after subscriptions created (triggers kind10002 `changed()`); one kind-1 warmup event accepted (triggers kind1 `changed()`). Keys: OS-random; timing is key-independent. Timing: `accept()` call start → `kind1_handles[0].changed()`. Deadline failures panic.

| metric                         | value | expected |
| ------------------------------ | ----- | -------- |
| kind1_subscription_updates     | 1000  | ~100     |
| kind10002_subscription_updates | 0     | 0        |
| accept_p50_us                  | 99.2  | —        |
| accept_mean_us                 | 103.8 | —        |
| accepts_measured               | 100   | —        |

**kind-10002 subscriptions: 0 revision changes** across 100 kind-1 accepts. Asserted.
**kind1_subscription_updates = 1000:** 10 handles × 100 accepts (all 10 handles share one node; each accept advances the node; each handle sees each advance).
**Limitation:** cannot distinguish "evaluate skipped by candidate narrowing" from "evaluate called, same empty result." Both produce zero revision changes. `Registry::candidates()` and `evaluate` call counts are unavailable (private).

Raw: `raw/w5_kind10002_negative.csv`

---

## W6: Subscription churn

100 open/drop cycles with 50 stable wildcard subscriptions held throughout. Churn query is kind-1 (distinct from wildcard). `active_nodes()` checked after all churn. Setup: `populate_events(1000)` timing printed to stdout (not included in measurement). Warmup: none (first churn open is part of measurement). Keys: OS-random; timing is key-independent.

| churn_cycles | stable | events_in_store | open_p50_us | open_p90_us | active_after_cleanup | expected_active           |
| ------------ | ------ | --------------- | ----------- | ----------- | -------------------- | ------------------------- |
| 100          | 50     | 1000            | 481.0       | 554.6       | 1                    | 1 (wildcard node, stable) |

**active_nodes() = 1** after cleanup: wildcard node retained; kind-1 churn node cleaned up.
**RSS not measured** (no portable API). `active_nodes()` is the observable proxy for leaks.
**Budget:** open < 1ms per subscription at 1k events — p50 = 481us, within budget.

Raw: `raw/w6_subscription_churn.csv`

---

## W7: Slow observer isolation

20 handles on ONE shared wildcard node. Setup: 2×(warmup + n_accepts) = 110 events pre-built before any timing; signing cost reported to stdout (not included in measurement). Warmup: 5 accepts per config (not timed). Keys: OS-random; timing is key-independent. "all_polled": all 20 handles polled per accept, deadline asserted. "one_unpolled": handles[0] never polled throughout; handles[1..20] polled per accept, deadline asserted. Timer: `accept()` call start → last polled handle confirmed advanced.

| config       | handles_polled | accept_p50_us | accept_p90_us | accept_mean_us | samples |
| ------------ | -------------- | ------------- | ------------- | -------------- | ------- |
| all_polled   | 20             | 93.2          | 177.5         | 103.0          | 50      |
| one_unpolled | 19             | 90.2          | 212.9         | 112.9          | 50      |

**Distributions comparable:** p50 93.2 vs 90.2; mean 103.0 vs 112.9. Consistent with `watch::send_replace` being non-blocking regardless of receiver backlog.
**Note:** all handles share one node. Polling 20 vs 19 differs by one cheap `watch::Receiver` poll after the node fires. The structural difference is whether handles[0] accumulates unread notifications.
**Not measured:** held-borrow writer blocking (requires `borrow()` held across an await; no public path exercises this). Slow-callback isolation (no public callback path).

Raw: `raw/w7_slow_consumer.csv`

---

## W8: redb snapshot serialization scaling

`encode_events_snapshot()` (JSON only), `decode_events_snapshot()` (JSON parse + index rebuild), `Events::accept()` on `RedbEventStore` (`redb_accept` — end-to-end accept including read existing snapshot, verify, clone+rebuild+encode, write to redb, commit/fsync, and signal; no sub-stage timing), and `RedbEventStore::read()` (`read_txn` — decode + index rebuild). Isolated fsync unavailable (redb internal). `decode` includes `rebuild_indexes` (private, inseparable). Setup: `build_snapshot(n, large)` timing printed per config (not included in measurement). Warmup: 1 encode/decode cycle per (n, size_class). Keys: OS-random per config; timing is key-independent.

*(values below are from a prior run and will be replaced after the final run — see "Raw-summary consistency check" above)*

| n_events | size_class | blob_bytes | encode_p50_ms | decode_p50_ms | redb_accept_p50_ms | read_txn_p50_ms | samples |
| -------- | ---------- | ---------- | ------------- | ------------- | ------------------ | --------------- | ------- |
| 100      | short      | —          | —             | —             | —                  | —               | 5       |
| 100      | large_5kb  | —          | —             | —             | —                  | —               | 5       |
| 1,000    | short      | —          | —             | —             | —                  | —               | 5       |
| 1,000    | large_5kb  | —          | —             | —             | —                  | —               | 5       |

**Encode and accept costs reported separately.** No decomposition of `redb_accept` is possible; all internal stages (read, verify, clone, rebuild, encode, write, fsync, signal) are included in the timer.
**Not measured at 5k/10k events** (LARGE=1 not run). Budget (encode < 50ms at 10k) cannot be assessed from this data.
**redb_accept variance:** 5-sample runs on macOS exhibit fsync variance (OS-level buffering policy); single-run medians may not be stable. Raw CSVs provide per-sample data.

Raw: `raw/w8_encode.csv`, `raw/w8_decode.csv`, `raw/w8_redb_accept.csv`, `raw/w8_read_txn.csv`

---

## Unavailable counters (private API)

| Counter | Reason |
| ------- | ------ |
| `rebuild_indexes` isolated duration | Private; called inside `accept` and `decode` |
| `Registry::candidates()` duration | Private |
| `consume_change` duration | Private tokio task internal |
| `evaluate` call count per subscription | Private |
| Isolated fsync duration | redb internal |
| Allocator call count | No allocator shim |
| Per-author pending-publication timestamp | `WaitingForSigner` state — no finalized event |

---

## Gaps not covered

| Gap | Status |
| --- | ------ |
| Held-borrow writer blocking | Not exercised: requires `borrow()` held across an await |
| Slow-callback isolation | Not exercised: no public callback registration path |
| Network-level EOSE suppression | Not exercised: requires relay transport |
| W5 narrowing mechanism | Observable proxy only: zero updates consistent with narrowing but also with evaluate-called-same-result |
| W4 pending matching with since-filter | Not measurable: `Filter::since` does not match unsigned pending publications |
| W1/W8 at 5k/10k/50k | Not run (LARGE=1) |
| W2/W4/W6 at large sizes | Not run (LARGE=1) |
| RSS after churn | No portable API |
