# first-run review

status: not accepted; corrected runs are required before performance conclusions or Task #3 completion. this record concerns the original harness, not a verification of subsequent edits.

## confirmed defects

- W2 varied handles while retaining one normalized query node. it did not measure independent-query scaling or independently constructed equivalent queries.
- W4 also retained one wildcard node. its timing does not establish the cost of 200 pending items across 50 distinct queries.
- W7 polled one receiver in each configuration. both configurations left 19 receivers unpolled; there was no all-polled baseline.
- W2/W4 timers started before accept/publish despite labels saying after return. W7 included event construction/signing and a notification wait, not accept alone.
- ignored timeout results, discarded revision checks and yields used as settling assumptions do not establish that the measured work finished.
- the report attributed transaction cost to fsync without measuring that stage. encoding and transaction measurements must remain separate; their independent medians do not reveal internal durations or prove which internal stage dominates.
- raw machine-readable samples and required reproducibility details were not delivered with the first report. corrected records must include setup, warmups, sample counts, seed/input generation, compiler, hardware and actual source hashes.
- the percentile implementation selects the maximum at both 5 and 10 samples. this is an empirical convention, not a reliable tail estimate; report max explicitly for these small samples or collect more bounded samples.

## review boundaries

Opus independently confirmed the shared-node, timing, provenance, fsync and percentile findings. the parent rejected two proposed conclusions from that review: W7's extra signing cost does not rescue its identical controls, and independent encoding/transaction medians cannot establish a causal storage-stage breakdown.

W5 kind filtering is not a test of absent-metadata check reuse, EOSE suppression or eviction. report these as unmeasured unless separately exercised. active-node cleanup is not proof of no memory leak. smoke timings do not establish production viability or untested budgets.

Sonnet owns corrections and bounded reruns inside this isolated workspace. no production instrumentation or implementation changes are authorized. independent reproduction and review remain required.

## subsequent audit corrections

- the raw CSVs and report tables were found to contain different runs. final summaries must be generated from one retained run using the same percentile convention as the harness.
- W8 times redb-backed `Events::accept`, not only a store transaction. label the whole timed operation; do not infer internal durations.
- the proposed W6 same-query churn objection was withdrawn after reading production teardown: the next subscription removes the dead weak entry and creates a new node. no churn redesign is needed for that objection.
- W4b's signed-event substitution was rejected. the replacement uses distinct kind sets that all match unsigned kind-1 publications and asserts trigger inclusion in every pending snapshot.
- random keys change author/event-ID index ordering. fixed inputs or recorded seed variation are needed for reproducibility. Nostr event IDs exclude signatures; the review's claim that signatures enter the event-ID hash was incorrect.
- `ManualClock` controls the Events clock, not an `EventBuilder` timestamp. inspect explicit `custom_created_at` use rather than assuming event timestamps are fixed.
