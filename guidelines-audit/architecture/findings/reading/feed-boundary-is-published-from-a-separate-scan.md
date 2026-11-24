# The feed publishes a boundary from a separate read of the same paging state

**Confirmed extra work and a source-level ordering risk.** The feed announces a possible
change in relay rows, then scans all sources and their per-relay paging state to assign a
separate live boundary. Reading the relay rows later scans those sources again. A plain
feed event change also runs the boundary scan, although the cursor is read from the head and
page answers. Updates can come from multiple request and connection watchers. One updater can
compute an old boundary, pause, and publish it after another has published a newer one. The
equality check compares the computed value with the last publication, without ordering it
against the paging state that produced the value.
[Row derivation](../../../../crates/fava-feed/src/lib.rs#L181-L195) ·
[Progress and connection watchers](../../../../crates/fava-feed/src/lib.rs#L489-L520) ·
[Feed event path](../../../../crates/fava-feed/src/lib.rs#L446-L462) ·
[Revision and boundary publication](../../../../crates/fava-feed/src/lib.rs#L1736-L1768)

The older-page operation recomputes the boundary before it asks relays, so this concern is
about the separate public boundary value and repeated work. The review did not measure scanning
cost or reproduce an out-of-order publication.

**Advice.** Keep one ordered publication of the feed's paging facts. Derive both the boundary
and the row view from those facts while preserving their different reductions. A row combines
its heads for display, while the boundary compares eligible individual head requests. Check
that ordinary event arrivals that do not change paging state do not force a whole-feed rescan.
