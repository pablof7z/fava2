# Relay hints are described as a built-in router

**Confirmed documentation gap.** The routing specification lists `RelayHints` as a built-in
router and says read requests carry relay suggestions from event references. The current
`ReadRouteRequest` only carries filters. The tracked routers are `fava-router-app`,
`fava-router-fallback` and `fava-router-outbox`. The same specification later says references do
not reach routers.

An app developer cannot use the listed built-in router to reach a relay suggested in an event
reference. That gap is distinct from routing with an author's known relay list, which
`fava-router-outbox` can do when a filter names the author. An older question and a firmer
September correction exist in the specification. Treat the exact hint shape and the planned
router's interface as design rather than approved public behavior.
[Router table](../../docs/specs/routing.md#L1113)
[September correction](../../docs/specs/routing.md#L895)
[Open reference support](../../docs/specs/routing.md#L1153)
[Read request](../../crates/fava-routing/src/lib.rs#L50)

## Advice

Describe the current input and available routers plainly. Preserve the documented need for
suggestions and cached event locations as unfinished work. Decide how the ordinary read supplies
the facts before settling the proposed router interface. Constitution I and III apply.
