# Reading a derived value checks the same sources again for closure

**Confirmed from source.** A derived snapshot first materializes the current source map and walks
it to build the list of source revisions. On a memo hit it then materializes the source map again
to ask whether all sources are closed. On a miss it walks once before computing, once afterward,
and again for closure. The first two passes protect the value if its inputs move. The additional
pass re-enters dynamic topology collection under the memo lock. That collection may call another
derived view's `snapshot` and execute its computation. A caller that only asks for the value
still takes the same path and discards closure and revision.
[Source collection and closure](../../../../crates/fava-live/src/derived.rs#L90-L129) ·
[Memo read and capture](../../../../crates/fava-live/src/derived.rs#L162-L225) ·
[Value-only read](../../../../crates/fava-live/src/lib.rs#L907-L960)

The read path returns both a capture and the revisions it already used to validate it. The only
production caller takes the capture and drops the returned revisions. This audit found repeated
work and code executed under the lock. It did not measure throughput or reproduce a deadlock.
[Read interface](../../../../crates/fava-live/src/derived.rs#L17-L24) ·
[Only read call](../../../../crates/fava-live/src/lib.rs#L953-L961)

**Keep or cut.** Let `fava-live` use one source observation for the revisions and closure facts
it can read together. Keep before/after validation for computed values, and keep dynamic input
work outside the memo lock. Remove the unused returned stamp before adding another layer for
reading. If a value-only path is valuable, establish that with the real composed-query workload.
[User's CPU report and approved traversal goal](../../../../docs/specs/live-values.md#L398-L425)
