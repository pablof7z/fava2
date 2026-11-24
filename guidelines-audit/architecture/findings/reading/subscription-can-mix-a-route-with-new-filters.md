# A subscription can combine new filters with an old route

**Source-confirmed interleaving.** `fava-subscriptions` watches two inputs: the filter value
and the current route. The background task uses the selected wake to decide whether to rebuild
the route, then reads the filter value on either kind of wake. If both inputs changed and the
route wake wins, the task combines the new filters with relay destinations and filters selected
for the old ones. It reconciles those demands before processing the filter wake. The next pass
can correct them, but the intermediate `Req` changes can be sent to a relay.
[Task selection and refresh](../../../../crates/fava-subscriptions/src/lib.rs#L583-L610) ·
[Explicit and routed demand](../../../../crates/fava-subscriptions/src/lib.rs#L629-L653) ·
[Applying request edits](../../../../crates/fava-subscriptions/src/lib.rs#L720-L780)

If the read changes from Alice to Bob while a router finds a new relay for Alice, the task can
move the explicit relay work to Bob and ask the newly found relay about Alice in the same pass.
The explicit and routed filters are different sources of demand and both are needed. The fault
is allowing the two to refer to different generations of the read. No timed transport run was
used to establish how often the intermediate request is actually sent.

**Advice.** Keep the filter snapshot that opened the current route next to that route. A route
wake can apply only that pair. Before applying newer filters, pair them with their own route and
arm its wake. Verify against an arrangement in which both inputs are ready in the same turn.
[Responsibility for fixed and live demand](../../../../docs/specs/subscriptions.md#L1488-L1512)
