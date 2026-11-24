# A wider observation can keep an old version

**Source-confirmed path.** A saved event can have a newer version. An observation for the old event's
exact ID can show it. A broader observation is meant to show the current version. When an observation
first opens by exact ID after both versions are already saved, the cache returns the old event
without saying it has been replaced. The observation only remembers replacement if it heard that
change while it already held the event. When the same observation changes to a broad filter, it
adds previously held IDs back to the candidates and can keep the old event alongside the current
one. A fresh broad cache query uses the current version.
[Version selection](../../crates/fava-event-store/src/lib.rs#L401)
[Keeping held IDs when the filter changes](../../crates/fava-observations/src/lib.rs#L290)
[Selecting candidates](../../crates/fava-observations/src/selection.rs#L49)
[Rule for replaced events](../../docs/specs/observations.md#L765)

For example, open a saved profile's older version through an exact link, then change that same
view to show the profile normally. If the profile already had an update when the link was opened,
the old event can stay. The existing retained-version test opens its observation *before* the
replacement arrives, so the observation receives the change it needs in that test.
[Existing test](../../crates/fava-observations/src/tests/observations.rs#L518)

**Advice.** Prove the case through one ordinary subscription whose filter changes. Ask the owner
of stored version selection for the missing selection information or keep that decision inside its
query. Avoid another version comparison inside the observation. This serves principles II and III.
