# Request planning repeats its coverage walk

**Confirmed duplicate rule.** When `fava-relay` plans a request, it walks candidate filters,
accepts a full cover, subtracts any partial overlaps from the remainder, and stops when none is
left. When it checks that a replacement request can take over from several existing requests,
`covered` repeats that same walk. Both call the same `covers` and `subtract` helpers, yet each
chooses when to consume and stop. The planner also keeps the distinct policy of preferring one
complete match before it combines partial ones. The replacement check only needs a yes or no.
[Replacement coverage walk](../../../../crates/fava-relay/src/requests.rs#L40-L55) ·
[Planning coverage walk](../../../../crates/fava-relay/src/requests.rs#L245-L297) ·
[Replacement caller](../../../../crates/fava-relay/src/requests.rs#L480-L495)

**Advice.** Keep the wire-request rule in `fava-relay`. Use one remainder walk that can also
report which candidates supplied the coverage. Leave the planner's preference for one complete
match at the call site. A check on one request does not establish that a set of candidate
filters will answer it under the same time-window and limit rules.
