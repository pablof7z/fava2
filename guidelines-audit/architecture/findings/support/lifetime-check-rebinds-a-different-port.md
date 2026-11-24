# Two cleanup checks rebind an arbitrary port instead of the one the child used

**Reproduced with the actual witness.** The cleanup witness listens on the port it is given. The two launch
paths under test give it `0`, which asks the operating system to select a free port. The witness
writes the actual bound port next to its PID in a temporary file, but its `RESISTANT_READY` line
prints the requested port. The checks read that line and try to bind its value after cleanup.
Binding `0` asks for another free port, so this part can pass without checking the original port.
[Witness reports two values](../../../../examples/crates/e2e-support/live/resistant-process-tree.py#L20-L34) ·
[Cancelled spawn check](../../../../examples/crates/e2e-support/live/check-supervisor-lifetime.py#L63-L111) ·
[Terminal cancellation check](../../../../examples/crates/e2e-support/live/check-supervisor-lifetime.py#L221-L276)

In a bounded loopback run at `c64ee034`, the `child 0` witness printed `RESISTANT_READY=0`
and recorded actual port `50230`. Binding the announced value succeeded on a different port while
the witness still held `50230`. The audit terminated and waited for its own witness afterward.

The same paths also verify that the recorded process IDs exited. The separate exited-leader
test passes the actual bound port through its structured notification. Those checks still supply
useful evidence about cleanup. [Bind assertion and PID check](../../../../examples/crates/e2e-support/live/check-supervisor-lifetime.py#L41-L60) ·
[Exited-leader witness](../../../../examples/crates/e2e-support/live/check-supervisor-lifetime.py#L138-L176)

**Advice.** Report the actual `getsockname()` port in the readiness line. Both checks can then use
the same bound address and prove its reuse without adding a new fixture owner.
