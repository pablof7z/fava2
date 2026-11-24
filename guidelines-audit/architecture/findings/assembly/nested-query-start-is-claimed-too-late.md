# Two readers can start the same nested query before either retains it

**Source-confirmed ordering gap.** The nested operation looks up a started query under its lock,
then releases the lock and starts it. Only after the start does it lock again to insert the
result. If two callers miss the same key, each can start actual observations and relay demand.
The second insertion keeps the first result and stops the duplicate after the fact. This
preserves one retained instance, but cannot undo a second initial callback or demand already
submitted. The source has this race path explicitly. Its frequency in app use was not measured.
[First check, start and second check](../../../../crates/fava/src/live_query.rs#L521-L585) ·
[Actual subscription startup](../../../../crates/fava/src/live_query.rs#L188-L238) ·
[Derived view computation can overlap](../../../../crates/fava-live/src/derived.rs#L163-L183) ·
[One start per operation](../../../../docs/specs/fava.md#L1247-L1251)

**Keep or cut.** Keep a single owner for who starts a query identity in a given operation.
If concurrent reads can arrive there, claim the start before opening the observation. Preserve
the ability to start other keys recursively and run user code outside the registry lock. A
focused proof should hold the first start in progress and check both demand and callback count.
