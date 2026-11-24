# Merging feed sources can replace a signed event with an unsigned copy

**Confirmed from source.** `fava-feed` merges selected events by ID. When another observation
provides the same ID as a different shared pointer, the feed always uses the incoming event and
emits an update. Two builders passed to the feed can come from different instances of `fava`.
Each instance has its own `fava-events` interner, so one can have a signed relay copy and the
other a locally prepared unsigned copy. If the unsigned copy arrives second, it replaces the
signed event in the merged list. The behavior contradicts the feed's description of updates as
signature upgrades. The review did not run a mixed-instance feed to reproduce it.
[Feed merge](../../../../crates/fava-feed/src/lib.rs#L1830-L1868) ·
[Builders start independently](../../../../crates/fava-feed/src/sources.rs#L19-L32) ·
[One interner per event owner](../../../../crates/fava-events/src/lib.rs#L31-L56) ·
[Interner construction](../../../../crates/fava-events/src/lib.rs#L88-L109) ·
[Feed update contract](../../../../docs/specs/feed.md#L439-L447)

The selection rule for one event ID already exists in `fava-events`: preserve a signed copy
when a weaker copy arrives. Feed owns which sources select that ID and where it appears in
the list. The proposed fix needs a shared merge rule or a verified guarantee about what
builders can be combined. It does not need a new event source.

**Advice.** Establish the supported behavior for two independently constructed builders. If
the feed can merge them, reuse the existing event-copy preference at the boundary where it
has to reconcile their disagreeing copies. Test the arrivals in both orders and preserve
membership from both sources.
