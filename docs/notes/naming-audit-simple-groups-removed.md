# fava-simple-groups recommendations are moot

2026-10-16. Settles remove-or-consolidate items 3, 5 and 6, and slice 3 of "First coherent
slices" (formerly "First three coherent slices"), of the naming audit.

At the audit's `0ab7cce` baseline, `crates/fava-simple-groups` existed and these items recommended,
respectively: taking `SimpleGroupMetadata` directly in `edit_metadata` instead of the duplicate
`MetadataEdit` type (item 3); one shared `host_scope` helper instead of three inline copies (item
5); using pinned nostr's `Kind::Group*`/`SimpleGroups`/`Comment`/`Repost`/`GenericRepost` instead of
redundant local constants (item 6); and planning items 5+6 together as the third of three
"coherent slices" to implement.

`crates/fava-simple-groups` does not exist in the current workspace (`ls crates/` finds no such
directory, and it is absent from `.symbol-gate/policy.toml`'s current 18-entry root list). None of
the three recommendations' targets remain to act on, and the planned slice's Bazel targets
(`//crates/fava-simple-groups:{tests,doc}`) cannot exist either.

Whatever change removed `fava-simple-groups` happened as part of other, unrelated work, not this
one; there is nothing left here to remove or consolidate, and no claim is made about when or why
that happened. The audit's separate "Deliberately retained and rejected changes" section still
names `SimpleGroupState` as a name to keep; that section is this document's own historical
position statement, not an open recommendation, and is left to whichever pass next reconciles the
whole document against current source — it is not re-litigated here.
