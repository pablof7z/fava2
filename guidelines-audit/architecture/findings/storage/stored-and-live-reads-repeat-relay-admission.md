# Stored and live reads have separate relay admission rules

**Confirmed duplicate decision.** For a relay-restricted read, the user agreed to admit an event
if any confirmed or current intended relay is in the requested set. The cache implements that
boolean rule in `EventStore::query`. `fava-observations` implements the same rule in `admits` for
live arrivals and intention changes. The two current expressions agree. A change to what counts
as relay admission must reach both reads, or the same event can be selected by one route and
missed by the other.
[Agreed rule](../../../../docs/specs/event-store.md#L921-L930) ·
[Stored check](../../../../crates/fava-event-store/src/lib.rs#L434-L445) ·
[Live check](../../../../crates/fava-observations/src/selection.rs#L220-L230)

Keeping a live record of prior confirmed membership is a different job. A current intention going
away must not erase a confirmation the observation already saw. That history belongs to
fava-observations. It is separate from the pure question of whether the relay facts available for
this event currently qualify.
[Live membership](../../../../crates/fava-observations/src/selection.rs#L152-L186) ·
[Approved behavior](../../../../docs/specs/observations.md#L326-L337)

**Keep or cut.** Give the pure rule one existing shared home such as fava-event-model. Let
fava-event-store and fava-observations select the facts they already own and call it. Preserve the
distinction between confirmed and intended relays.
