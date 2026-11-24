# The phone scroll checks are incomplete

The Swift spec asks for two physical-iPhone runs, each reaching 3,000 Home rows, with hitch
figures, the slow end of update and row times, and the number of profile requests per row. The
corrected phone run reached 3,000 rows in both tests. Only the empty-cache run yielded a hitch
figure. A reported average row creation time cannot establish the limit for the slowest five
percent of rows. The feed update timings and request-per-row count are also missing.
[Phone pass criteria](../../docs/specs/swift-bindings.md#L1252)
[Corrected phone run and results](../../docs/measurements/swift-showcase-scroll-device.md#run-2-2026-11-07-fling-cannot-tap-metrics-in-the-test)

The measured behavior is worth keeping. The simulator measurements helped establish the harness
and identify scrolling problems. Neither result settles the full performance claim in the spec.
[Simulator measurements](../../docs/measurements/swift-showcase-scroll-simulator.md)

**Advice.** Use the existing device harness to capture the missing measures. Keep the verified
row counts and hitch result distinct from still-open performance marks. Principle IV calls for
weighing performance using evidence from the decision's actual setting.
