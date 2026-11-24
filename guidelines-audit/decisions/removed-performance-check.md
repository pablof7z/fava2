# The performance page points to a removed benchmark

The product page says `crates/fava/tests/multiplexing.rs` measures how incoming events are
verified and delivered across many reads. That file is absent from the audited revision.
The verification specification correctly calls those targets historical. Its currently described
burst measurement covers the work of sending changes to observers, a narrower question. Those
two pages can leave a reader thinking the product's main performance concern still has a
repeatable, end-to-end measurement.
[Product performance goal](../../docs/specs/product.md#performance) ·
[Current diagnostic and historical limits](../../docs/specs/verification.md#benchmarks) ·
[Burst measurements](../../docs/measurements/observation-burst.md)

**Advice.** Keep the user-selected performance goal. Mark the broad measurement as missing and
link the narrower results with what they actually measured. When a design changes event delivery
across several parts of the library, compare it under the same multi-relay and multi-reader
workload before claiming an improvement there.
