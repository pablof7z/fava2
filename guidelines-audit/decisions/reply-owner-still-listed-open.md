# The working questions still reopen the reply owner

The questions pad says the reply, repost and tag helpers are absent and asks which part
should own generic construction and reply interpretation. The boundary specification records
the October 27 direction assigning event and key tagging to `fava-event-builder`, and the
reply helper exists there. Repost construction and the multi-relay hint choice remain open.
One combined question now obscures the difference and can cause a second reply design to be
created for a job that already has an owner.
[Owner discussion](../../docs/specs/boundaries.md#assumptions) ·
[Current reply helper](../../crates/fava-event-builder/src/lib.rs) ·
[Construction specification](../../docs/specs/event-builder.md)

**Local evidence.** `pads/questions`, revision 24, asks about the “appropriate owner for
generic event construction and NIP-10/NIP-22 reply interpretation” in its construction block.

**Advice.** Close the question for tagging and replies and link the existing behavior. Keep
the unresolved repost and hint questions narrow enough to discuss without reopening ordinary
event construction.
