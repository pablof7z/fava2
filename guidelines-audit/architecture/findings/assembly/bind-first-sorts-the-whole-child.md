# A query sorts every child result to use its first value

**Confirmed from source.** A bound query asks for the first child value under an existing
order. Each row computes an ordered vector by copying and sorting the entire child's result,
then reads its first entry. It does this inside a calculation that also reacts to supporting
events from the parent. A parent-only evidence change can therefore pay for ranking its
unchanged child again. The cached projection avoids repeating the app closure when the same
first value wins, but it does not avoid the sort that determines the winner.
[Row inputs and sort](../../../../crates/fava/src/live_query/bind.rs#L110-L155) ·
[Shared order and tie rule](../../../../crates/fava-observations/src/mapped.rs#L37-L64) ·
[Public bound-query contract](../../../../crates/fava/src/live_query/bind.rs#L197-L208)

**Keep or cut.** Reuse the observation owner's existing ordering rule for first selection.
Compute the winning child from child evidence, then join its result with the parent's evidence.
Keep the same tie order and avoid ranking all rows when the caller uses one. No runtime cost was
measured, and a one-value child has little work to save.
