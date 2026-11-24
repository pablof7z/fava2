# Reading documents describe two sources of pending publications

**Documentation conflict.** The current design in fava-observations says fava-events combines
queries from the cache and fava-publications. The newer user decision puts an unpublished event in
the cache immediately, so the ordinary read gets it from there. The current fava-events query
calls only the shared cache and fava-observations calls that query. An app publishing offline
gets an event through the ordinary reading path.
[Observation design text](../../docs/specs/observations.md#L728)
[User's offline publication example and superseded decision](../../docs/specs/events.md#L989)
[Events query](../../crates/fava-events/src/lib.rs#L158)
[Observation query](../../crates/fava-observations/src/lib.rs#L140)

This document conflict could lead a future edit to restore a second query path or move the merge
to fava-observations. The current code follows the newer decision.

**Advice.** Update the current observation description and link to the event-store decision. Leave
the older behavior in its dated decision history. This serves principles I and III.
