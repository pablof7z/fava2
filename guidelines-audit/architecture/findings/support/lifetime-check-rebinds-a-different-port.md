---
audit_concern: Verification
audit_crates:
  - e2e-support
audit_subsystem: Process Cleanup Checks
audit_violation: verification-gap
audit_summary: "Two cleanup checks bind an arbitrary port instead of proving that the child’s actual port was released."
audit_severity: Low
---

# Two cleanup checks rebind an arbitrary port instead of the one the child used

Two cleanup checks ask the child to bind `0`, then try the requested port in `RESISTANT_READY`
instead of the actual port recorded by the child. In a bounded witness run at `c64ee034`, rebinding
`0` succeeded while the child still held port `50230`. The PID checks and separate exited-leader
port check still exercise their intended behavior.

Report the actual `getsockname()` port in the readiness line.

[Witness reports two values](../../../../examples/crates/e2e-support/live/resistant-process-tree.py#L20-L34) ·
[Cancelled spawn check](../../../../examples/crates/e2e-support/live/check-supervisor-lifetime.py#L63-L111) ·
[Terminal cancellation check](../../../../examples/crates/e2e-support/live/check-supervisor-lifetime.py#L221-L276) ·
[Bind assertion and PID check](../../../../examples/crates/e2e-support/live/check-supervisor-lifetime.py#L41-L60) ·
[Exited-leader witness](../../../../examples/crates/e2e-support/live/check-supervisor-lifetime.py#L138-L176)
