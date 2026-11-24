# The delivery benchmark checks a total that cannot identify a missed observer

**Confirmed from source.** `fava-delivery-bench` describes timing an event until every interested
observer has received it. Each callback discards the event and observer identity and increments one
shared counter. A paced event waits for the counter to reach a cumulative target. An extra callback
from the wrong observer can make up for one that never came. In the burst path, the program prints
the actual and expected totals and exits normally even if they differ. The README says they must
agree, so this currently depends on the reader noticing the difference.
[Benchmark promise](../../../../crates/fava-delivery-bench/README.md#L3-L7) ·
[Callback and expectation](../../../../crates/fava-delivery-bench/src/main.rs#L303-L337) ·
[Paced wait](../../../../crates/fava-delivery-bench/src/main.rs#L345-L369) ·
[Burst result](../../../../crates/fava-delivery-bench/src/main.rs#L413-L476)

The separate forecast applies `fava-primitives::matches_filter` directly. It can expose missed
candidates in the observer registry, but it cannot independently prove the matching rule that both
paths deliberately share. If an observer is missed during a paced run without a balancing extra
callback, the benchmark has no deadline to turn that wait into a failure.

**Advice.** Keep fast counting for the timed run and fail an invalid total or overdue arrival.
Use a small, untimed run that records the event and observer pair when claiming complete delivery.
This keeps correctness checks out of the measured work without treating a total as proof of who
received what.
