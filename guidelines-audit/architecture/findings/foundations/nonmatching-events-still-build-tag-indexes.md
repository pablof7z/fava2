# A one-off filter can index tags on an event it already rules out

**Confirmed from source.** For a filter with a tag condition, `matches_filter` builds the full
searchable tag map and then checks whether the event's ID, author, kind and time match. If the
kind or author already rules out the event, none of the tag indexing was needed. When matching
several alternatives through the one-off operation, each tag-bearing alternative can build the
same index independently. Some actual callers do this when testing pending records or simulated
relay recipients. `fava-observations` already prepares once on its repeated-matching path.
[Matcher and full tag preparation](../../../../crates/fava-primitives/src/filter.rs#L231-L290) ·
[Pending record matching](../../../../crates/fava-event-store/src/lib.rs#L340-L351) ·
[Mock recipient matching](../../../../crates/fava-transport-mock/src/lib.rs#L368-L374) ·
[Prepared candidate matching](../../../../crates/fava-observations/src/lib.rs#L171-L179)

**Keep or cut.** Reject header mismatches before preparing tags in the one-off path. Where a
caller evaluates several alternatives against the same event, use the existing prepared matcher
once if at least one remaining filter needs tags. Keep exact filter semantics in
`fava-primitives`; the store, observations and mock should not grow their own header tests.
No performance delta was measured.
