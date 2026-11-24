# A running publication can miss a newly added relay

**Confirmed from source.** The app and fallback routers listen for changes to their relay lists.
They also say they are finished on their first answer. The routing owner passes that answer on
but can still add relays while someone holds the route. The publication owner takes “finished”
to mean the list is final. It stops listening even while it is still waiting for a relay to reply.
[App router](../../crates/routers/app/src/lib.rs#L103)
[Fallback router](../../crates/routers/fallback/src/lib.rs#L143)
[Route refresh](../../crates/fava-routing/src/lib.rs#L323)
[Publication stops listening](../../crates/fava-publications/src/lib.rs#L966)
[Publication stores the finished flag](../../crates/fava-publications/src/lib.rs#L1145)

For example, start a publication with only the app router and relay A. Once the send to A has
started, keep its reply waiting and add relay B to the app router. The publication is still
running, but it has already dropped its route and will not send to B. The routing design says
added relays reach open routes. An earlier publishing discussion says that work still running
should react to live relay changes, in the context of a different way to supply a relay list.
These directions leave a question about where a publication's relay list should stop growing.
[Live router lists](../../docs/specs/routing.md#L960)
[Route completion](../../docs/specs/routing.md#L1149)
[Earlier decision about live lists](../../docs/specs/publications.md#L877)

## Advice

Settle what “finished” means for a list that can still grow. Use a relay with a delayed reply to
check whether the ordinary publish operation should pick up relay B. If it should, keep the
meaning of the route's updates with the routing owner, and let the publication owner decide when
delivery has ended. The same completion flag should carry the same meaning to both owners.
Constitution I and II apply.
