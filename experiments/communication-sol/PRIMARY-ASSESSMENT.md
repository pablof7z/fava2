# Primary assessment of the comparative experiment review

The independent Opus review is advisory. Both experiments ran and balance offered = processed + skipped. Neither proves full-product capacity or normal-app workload frequency. No production implementation is authorized.

## Findings accepted

- Both synthetic mixed 1,000-read, 5,000/sec burst paths processed fava-events input without loss. This supports retaining broadcast as the evaluation baseline; it neither guarantees all workloads nor justifies new protective machinery.
- Their different fan-out, scope rules, current/pending data structures, wake/snapshot work, scheduling, event sizes and drain periods prevent treating capacity figures as interchangeable. Delivery multiplicity matters; no universal 750,000-deliveries/sec ceiling follows.
- Opus's 'each within 6%' prediction claim is false. Relative-to-observed errors are approximately 8–27%, 5–9%, and 57–63%. Its 256-slot shared-filter forecast is unmeasured. Cache batch service rate is not a constant per-message rate. Withdraw the fit/forecasts or state their actual limited support.
- Opus admits bare Local under restricted scope, contrary to the proposed scope contract; its reference repeats this. Correct the fixture and obtain one correctly scoped representative run. Preserve old raw evidence and identify which source version produced which results.
- The shared Value carrying 100 different probe answers is not the proposed per-request handle. Coalescing it does not demonstrate loss of per-request terminal answers. Separate missing-current-list from stale-list results, and disclose sample counts/censored percentiles.
- Both completion probes deliberately place reporting immediately after enqueue. They demonstrate possible visibility gaps, not their product frequency. SOL's separate answer handles and refusal controls are useful evidence. Neither synthetic consumer establishes that actual fava-router-outbox/publication work survives premature completion.
- The default Opus SQLite receiver lost no broadcast messages at the stated synthetic workload; delayed-cache loss is deliberately induced, not measured normal reconnect behavior. SOL cache timing uses an in-memory map plus per-item sleep, not a production backend.
- IMPORTANT additional primary qualification: Opus cache_loop saves only Fact::Event. It explicitly ignores attribution-only/withdrawal facts (src/run.rs approximately 1113–1132). The SQLite result measures this event-save workload, not applying every required ordinary cache fact. Distinguish real backend timing attribution from completeness of stored event attribution.
- Align offered/saved units: ordinary messages, event-save attempts, unique stored events and skipped broadcast messages differ. State transient inputs were received/processed without persistence.
- SOL completion result uses a different source hash from its other runs. Document it. Preserve raw result bytes.
- SOL's lossy-run missing/extra/wrong-state/transient accounting is measured selected-output consequence; Opus measured lossy runs lack equivalent consequence accounting. Differential tests sharing rule logic do not independently verify those rules.
- Neither measures admission inside communication timing, nor full support/deletion/expiry/limit/opening selection. State these exclusions prominently; SOL's planned complete semantic fixture was not delivered.
- Memory per-entry figures derived from two points plus an intercept are estimates, not universal measured object sizes.

## Reviewer claims not adopted as stated

- Different prototype throughput is not itself a logical contradiction; quote measured paths separately with their costs/omissions rather than choose one because it resembles master. Existing representation is not design authority. Data structures are a plausible major contributor, not an experimentally isolated sole cause; host effects were not eliminated by assertion.
- HashMap-based SOL does not pay for the proposed immutable Live snapshots. This limits applicability; it does not mandate imbl::OrdMap as the eventual implementation.
- The review's ~100 microsecond signature cost is not measured here. High-rate rows cannot be declared categorically unreachable: one admission implementation/owner does not require one serial executor, and copies/trusted paths may differ. Simply state admission cost was excluded and total sustainable ingress remains unmeasured.
- Cache-loss tolerance stays accepted. No new queues/replay/resync/barriers, no guarantee of full-product capacity, no changes to cache-off meaning follow from this review.

## Artifact correction scope

Correct reports, fix the wrong restricted-scope fixture, run one corrected representative case, retain provenance and raw evidence, and commit only experiment artifacts in the isolated branches. Do not expand to an exhaustive benchmark campaign or product implementation. These artifacts can land as research, not approved architecture.
