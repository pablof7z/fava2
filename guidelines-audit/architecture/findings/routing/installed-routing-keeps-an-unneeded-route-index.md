# Opening a route scans an index used only during setup

**Confirmed from source.** `FavaRouting::route` takes its shared owner lock, removes expired
entries from `OwnerState.routes`, and appends a weak reference for the new route. It does that
even after the routers have been installed. The only reader of the index is `install`, which
can run once. Installing leaves the index populated, so every newly opened route still visits
all earlier entries under the same lock. Reads also open another route when their filters
change. With many active reads, the scan grows with the number of active routes and serializes
their creation. No latency or memory impact was measured.
[Owner and installation](../../../../crates/fava-routing/src/lib.rs#L407-L412) ·
[Only index reader](../../../../crates/fava-routing/src/lib.rs#L481-L501) ·
[Every opening](../../../../crates/fava-routing/src/lib.rs#L514-L543) ·
[Refilter opens a route](../../../../crates/fava-subscriptions/src/lib.rs#L598-L609)

**Keep or cut.** Keep the weak queue for routes opened by a router recipe during setup. Drain it
at installation and stop recording new routes thereafter. Existing route and live handles own
their work independently, so there is no separate requirement for a permanent route registry.
Holding the lock only to choose between the queue and installed routers preserves the setup
boundary. [Why early routes exist](../../../../docs/specs/fava.md#L863-L867) ·
[What retains live route work](../../../../crates/fava-routing/src/lib.rs#L244-L249)
