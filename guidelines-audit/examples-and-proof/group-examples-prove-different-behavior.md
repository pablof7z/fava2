# The group examples prove different things

The terminal management example sends signed requests and checks their acceptance on ordinary
fixture relays. Those fixtures do not enforce group permissions or apply the requests to group
state. The iPhone example used a relay that did enforce membership. It verified public reads,
member-only posts and open joins on that setup. The saved results explicitly leave authenticated
private reads, invite-only joining, moderation and phone performance outside the run.
[Terminal management example](../../examples/fava-repl/showcase/simple-groups-management/README.md#L3)
[Terminal test fixture](../../examples/fava-repl/modules/fava_simple_groups/tests/scripts.rs#L26)
[iPhone test results](../../docs/measurements/nip29-iphone-proof.md#simulator-results)
[Limits of the iPhone run](../../docs/measurements/nip29-iphone-proof.md#scope)

**Advice.** When describing group support, name the exercised group policy and the visible outcome.
Use the ordinary relay runs for event construction and delivery claims. Use the enforcing relay
run for the membership cases it actually checked. If another group rule becomes required, check
it against a relay that applies the rule. This keeps example evidence at the scope the
constitution's review section gives it.
