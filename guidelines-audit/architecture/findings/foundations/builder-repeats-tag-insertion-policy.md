# Event construction repeats one tag insertion rule

**Confirmed duplicate procedure.** The builder already has `tag_unless_referenced` to check the
tag name and first value and append only an absent row. Its reply builders use that operation.
The content mention setter, the public-key tag helper, and the event tag helper each reimplement
the same check-then-append sequence. They use the same predicate now. A change to how an accepted
tag is inserted would still need edits in several places.
[Existing insertion operation](../../../../crates/fava-event-builder/src/lib.rs#L479-L494) ·
[Mention setter](../../../../crates/fava-event-builder/src/lib.rs#L569-L588) ·
[Key and event tag setters](../../../../crates/fava-event-builder/src/lib.rs#L609-L642)

The user's rule is to avoid duplicate semantic tags. Raw tag setting and preserving incoming
tags are distinct jobs: those paths keep precisely what the caller or event supplied.
[User examples](../../../../docs/specs/event-builder.md#L55-L60) ·
[Semantic and raw behavior](../../../../docs/specs/event-builder.md#L499-L502)

**Keep or cut.** Let the existing private builder operation own both the comparison and insertion
and use it from all semantic paths. Keep the separate logic for deciding which rows a mention,
reply or reference requires. The raw methods can continue appending without a check.
