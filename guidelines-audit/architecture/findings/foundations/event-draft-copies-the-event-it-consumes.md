# An owned event is copied when it becomes a draft

**Confirmed from source.** `From<Event>` consumes the event but delegates by borrowing it.
That conversion copies each tag and the content string. Those exact buffers are already owned
by the consumed event. The new draft deliberately clears author, creation time, identifier
and signature but needs the original unmodified tags and content.
[Both conversions](../../../../crates/fava-event-builder/src/lib.rs#L288-L306) ·
[Owned tag storage and extraction](../../../../crates/fava-primitives/src/tag.rs#L221-L240)

This owned conversion is usable through `Signer::sign(event)`. Copying is needed for
`Signer::sign(&event)` because the caller keeps its input. It is not needed simply to share the
decision about which fields are kept. The rule to derive a fresh event is a human decision. The
use of borrowing to implement both cases is an engineering choice.
[Public signing convenience](../../../../crates/fava-signer/src/lib.rs#L47-L72) ·
[User's rule and agent choice](../../../../docs/specs/event-builder.md#L406-L413)

**Keep or cut.** Move the tags and content out of the owned value. Let the two conversions
share one small construction step if needed to keep the kept and cleared fields in one place.
The borrowed conversion should continue to protect the caller's original event.
