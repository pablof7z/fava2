# Several people can cause separate metadata reads for the same group

**Confirmed source path.** `SimpleGroupQueries::with_metadata` uses the whole `(person, group)`
tuple as the parent value for `fava`'s `bind_first` operation. For each distinct tuple, `bind_first`
constructs a new child and starts it in a new child space. When Alice and Bob both save the same
group, their group metadata queries use the same group ID, event kind and relay selection. The
person is only used to label the output, yet the two logical children run separately. Relay-level
request sharing may combine the wire work. It does not remove the two observation and query
lifetimes. [Group enrichment](../../../../crates/fava-simple-groups/src/composition.rs#L64-L104) ·
[Metadata description](../../../../crates/fava-simple-groups/src/reads.rs#L40-L49) ·
[One child per parent row](../../../../crates/fava/src/live_query/bind.rs#L90-L112)

The content path already separates these two identities: it maps the attributed rows to group
handles before describing a subscription. The metadata path must keep Alice's and Bob's output
rows and their original event evidence. That does not require two identical metadata selections.
[Content identity](../../../../crates/fava-simple-groups/src/composition.rs#L96-L104) ·
[Parent and child event evidence](../../../../crates/fava/src/live_query/bind.rs#L156-L175) ·
[Group query requirements](../../../../docs/specs/protocols.md#L958-L973)

**Keep or cut.** If shared groups are common, have the ordinary query owner share one metadata read
for an equal group and relay selection while retaining distinct attributed rows. Preserve each
row's evidence and release the read after its last holder leaves. Measure logical subscriptions
as well as written relay requests. The source establishes two children. This review did not
measure their runtime cost or prove additional wire traffic.
