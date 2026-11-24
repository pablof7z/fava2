# A nested query cannot explicitly inherit everything except extra relays

**Confirmed representation limit.** The nested query records additive relays as a set. An unset
set and a deliberately empty set both look empty. The inheritance rule treats either as absent
and copies the parent's additive relays. For example, if an outer query adds relay A, an inner
query cannot use `on_relays([])` to keep ordinary routing while omitting A. Setting an exclusive
set would also suppress routers, so that accomplishes a different job.
[Settings shape](../../../../crates/fava/src/lib.rs#L72-L79) ·
[Inheritance and empty check](../../../../crates/fava/src/live_query.rs#L34-L69) ·
[Nested setter contract](../../../../crates/fava/src/live_query.rs#L273-L285) ·
[Router participation](../../../../crates/fava-scope/src/lib.rs#L190-L204)

**Keep or cut.** Settle what an explicit empty call means for a nested query. The merge comment
describes empty as absent. The public setter describes changing the option for this query. If
empty should replace an inherited set, record whether the builder received a value and resolve
it once. Keep additive and exclusive semantics independent. No caller using an empty nested
override was found by source search.
