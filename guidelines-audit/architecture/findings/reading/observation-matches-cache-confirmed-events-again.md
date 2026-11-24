# Observation backfill repeats the cache's filter decision

**Confirmed from source.** `fava-event-store` owns the limited backfill query, including
predicates, expiry and current-version selection. `fava-observations` first gets that answer,
then adds old held events that the query did not return. It merges the two groups before
checking the current filters again. Every fresh answer already passed that check. A held event
obtained by ID or from a live holder still needs it. Combining the inputs makes the observation
pay for matching twice in the ordinary initial backfill, when it has no held events to rematch.
[Cache's final filter pass](../../../../crates/fava-event-store/src/lib.rs#L421-L475) ·
[Owner's event query](../../../../crates/fava-events/src/lib.rs#L158-L176) ·
[Joining fresh and held reads](../../../../crates/fava-observations/src/lib.rs#L290-L308) ·
[Second predicate pass](../../../../crates/fava-observations/src/selection.rs#L41-L97)

Live event matching still belongs in `fava-observations`, as does retaining eligible held
events after a filter change. The repeated predicate uses the same primitive and adds no separate
filter semantics. The burden is making one owner repeat another owner's already-completed
decision because the implementation loses which group supplied each record. No extra cost was
measured in this review.

**Advice.** Preserve which event came from the already-selected backfill and which came from
held-ID retention. Let the observation trust the first result and rematch the second. Handle
restored or superseded exact-ID records through the existing version owner before changing the
projection. [Backfill and live responsibility](../../../../docs/specs/observations.md#L599-L618)
