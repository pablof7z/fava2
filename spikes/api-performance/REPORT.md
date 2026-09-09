# performance spike — independently verified bounded run

all eight workloads passed in release mode, with formatting passing and no recorded source changes during execution. this verifies the harness assertions and one run, not production performance guarantees or completion of every experiment in PLAN.md.

run: [`verify-QbexUn`](verify-QbexUn/). this report supersedes earlier mixed-run tables, retained only as an [unverified historical report](verify-QbexUn/PRIOR-REPORT-UNVERIFIED.md).

## measured results

| measured operation | samples | median (ms) | maximum (ms) |
| --- | ---: | ---: | ---: |
| memory accept; 1,000 initial events, one author | 10 | 0.471 | 0.525 |
| unsigned publish through 50 queries; 200 initial pending | 5 | 0.646 | 0.767 |
| redb-backed accept; 1,000 initial short events | 5 | 10.030 | 10.056 |
| redb-backed accept; 1,000 initial 5 KB events | 5 | 21.888 | 22.458 |

values above are generated directly from this run's CSVs. median uses sorted[n // 2], the harness's upper-middle convention. five samples do not establish tail latency. the pending test adds one warmup publication, then five measured publications: its 200-item cell has 202–206 pending items after successive triggers. it asserts distinct nodes and inclusion of each unsigned trigger in every query's pending snapshot.

W8 measures full redb-backed `Events::accept`, not an isolated transaction, serialization stage or fsync. the durations do not identify which internal stage dominates. W2's shared-node case starts around 1,000 stored events; its distinct-node case starts near empty, so those cases are not directly comparable.

## retained records

- [test log](verify-QbexUn/tests.log): all eight workloads, setup output and assertion results; roughly two minutes of test execution.
- [status](verify-QbexUn/status.txt): format and test exit codes both zero.
- [all generated raw summaries](verify-QbexUn/SUMMARY.md), [raw samples](verify-QbexUn/raw/) and [raw SHA-256 hashes](verify-QbexUn/raw-sha256.json).
- [compiler and OS](verify-QbexUn/environment.txt), [source hashes before](verify-QbexUn/before.json), [after](verify-QbexUn/after.json), and [comparison](verify-QbexUn/source-changes.json): no differences.
- W2 also exercises equivalent construction and distinct nonmatching queries; W5 checks observable kind-filter updates; W6 checks churn; W7 compares polling all receivers with leaving one unpolled. their detailed limits remain in the test source and review record.

## limits

this is a bounded smoke run, not the large stress grid. large-store behavior, allocation/retained-memory counts, negative-check reuse/eviction and network EOSE suppression remain unmeasured. an unpolled receiver is not a held borrow or a slow application callback. API-only prototypes do not establish runtime costs; these measurements use the current production components, not the proposed API runtime.

keys remain OS-random; no seeded input replay was established. timing can vary with index ordering, signing randomness and machine load. source identity and raw results are retained, but this is not exact input replay. small sample populations grow during the run rather than staying fixed. private-stage durations and complexity classes are not inferred from these measurements.

## reproduce without overwriting this run

```sh
RUN="$(mktemp -d "$PWD/spikes/api-performance/verify-XXXXXX")"
mkdir -p "$RUN/raw"
cargo fmt --manifest-path spikes/api-performance/Cargo.toml -- --check
LARGE=0 PERF_RUN_DIR="$RUN/raw" cargo test --release --locked --offline \
  --manifest-path spikes/api-performance/Cargo.toml \
  -- --nocapture --test-threads=1 > "$RUN/tests.log" 2>&1
python3 spikes/api-performance/summarize-raw.py "$RUN/raw" > "$RUN/SUMMARY.md"
```

no production code changes or implementation approval are part of this spike. remaining gaps are disclosed rather than extending this verification indefinitely.
