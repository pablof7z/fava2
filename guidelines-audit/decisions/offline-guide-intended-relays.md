# The offline guide teaches the replaced relay-visibility rule

The offline guide promises that a read limited to a named relay shows an outgoing event only
after one of its named relays accepts it. Pablo approved a change on November 9. Once the
library has processed the event, an exclusive read can also show it while a matching relay
is an intended destination. The cache implements this distinction and the publication
specification describes it. Confirmed relay history still means that a relay really accepted
or showed the event. [Offline guide](../../docs/internals/offline-first.md#2-publishing-as-durable-intent) ·
[Approval](../../docs/specs/observations.md#optimistic-reads-restricted-to-relays) ·
[Current cache contract](../../crates/fava-event-store/src/lib.rs) ·
[Current visibility specification](../../docs/specs/publications.md#visibility)

**Example.** A person writes a note for relay A while offline. A view limited to A may show that
note once A is an intended destination. A view limited to B has no basis to show it. The relay
history remains empty until a relay really accepts or shows the note.

**Advice.** Point the guide at the current visibility rule and teach intended destinations and
confirmed delivery as two different facts. Keep the time caveat: returning from `publish` does
not mean the live view has already received the event.
