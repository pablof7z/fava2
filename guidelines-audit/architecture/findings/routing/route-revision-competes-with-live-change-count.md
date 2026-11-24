# Routes maintain a second number for each visible change

**Confirmed duplicated count.** A new `RouteState` starts with revision zero. Every changed
route increments that revision once and installs one value through `fava-live`, which starts
at zero and advances its own revision for each replacement. Both count the same route changes.
The separate routing counter is distinct from the private counter that orders concurrent refreshes.
[Route writes](../../../../crates/fava-routing/src/lib.rs#L350-L378) ·
[Initial state](../../../../crates/fava-routing/src/lib.rs#L519-L525) ·
[Live initial state and revision](../../../../crates/fava-live/src/lib.rs#L274-L310) ·
[Live replacement](../../../../crates/fava-live/src/lib.rs#L454-L485)

No current production operation inspected reads `RouteState::revision()`. The old
publication-progress app was the reason an earlier review kept it, and that app's file was
removed. The current test and README still exercise the API. Usage alone does not settle
whether a library contract has a job.
[Old keep rationale](../../../../docs/notes/resolution-reviews/routing.md#L232-L236) ·
[Current revision test](../../../../crates/fava-routing/src/tests.rs#L348-L379) ·
[Product rule for unused operations](../../../../docs/specs/product.md#L1313-L1315)

**Keep or cut.** Have the shared live value own the change count. If a real caller needs the
snapshot and count together, its existing `capture()` reads both atomically. Preserve route
wakes and the private counter that rejects an obsolete refresh.
[Atomic capture](../../../../crates/fava-live/src/lib.rs#L312-L345) ·
[Private refresh ordering](../../../../crates/fava-routing/src/lib.rs#L323-L348)
