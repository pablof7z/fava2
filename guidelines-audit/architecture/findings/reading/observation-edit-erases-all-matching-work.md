# One observation edit forgets matching work for every relay scope

**Confirmed from source.** `fava-observations` remembers matching work by event ID and relay
admission context. A context holds the filters for all observations with the same admitted relay
set. Adding, changing or removing one observation clears the entire shared 16,384-entry memory
under the registry lock. Changing an existing observation clears it in both the removal and
insertion paths. Matching in unrelated contexts only reads the index for those contexts, so the
second relay's next repeated event does matching work again even when the first relay's
observation was the only thing that changed.
[Context and capacity](../../../../crates/fava-observations/src/routing.rs#L52-L80) ·
[Registration edits](../../../../crates/fava-observations/src/routing.rs#L97-L179) ·
[Per-context lookup](../../../../crates/fava-observations/src/routing.rs#L182-L227) ·
[Registry lock](../../../../crates/fava-observations/src/lib.rs#L275-L289)

For example, a close in a view restricted to relay A erases the work retained for all views
restricted to relay B. The bounded memory keeps this from growing without limit. Its cost under
frequent registration changes was not measured here.

**Advice.** Keep exact matching in the observation owner and preserve unrelated completed work
if the existing memory earns its cost. First measure repeated events across separate contexts
while unrelated observations repeatedly change. Compare keeping the memory with narrow
invalidation against removing the memory. Preserve invalidation when event admission changes.
[Reason for the memory](../../../../docs/specs/observations.md#L589-L603)
