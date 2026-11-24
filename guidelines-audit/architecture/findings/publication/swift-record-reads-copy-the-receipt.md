# Reading a publication record from Swift copies its retained receipt

`PublicationState` is already a read-only shared snapshot when Swift receives it. Each call to
`record()` wraps a fresh clone of the contained receipt in a new allocation. The clone copies the
destination set, relay answer map, and relay messages even when the caller reads just one field.
Both sample iPhone apps call `record()` while drawing current progress. They already get a shared
event when they ask for the event itself. No device run measured this cost.
[Live progress owner](../../../../crates/fava-publications/src/lib.rs#L709-L717) ·
[Record and field types](../../../../crates/fava-publications/src/lib.rs#L135-L159) ·
[Projection](../../../../crates/fava-publications/src/uniffi.rs#L39-L50) ·
[Record copy](../../../../crates/fava-publications/src/uniffi.rs#L96-L107) ·
[Group app reader](../../../../examples/fava-groups/ios/Sources/GroupScreen.swift#L218-L244)

**Advice.** Let a language binding hold the same immutable receipt when that can use the existing
snapshot. Compare that approach with leaving a small record copy in place. Avoid a second
mutable receipt or another set of delivery rules to save an allocation.
