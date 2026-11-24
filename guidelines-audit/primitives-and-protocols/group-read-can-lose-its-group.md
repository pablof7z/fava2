# A group read can lose the group it was asked to read

**Confirmed by source.** `group.content_subscribe` is described as a subscription with the group's
ID and relay collection supplied. It passes the ID filter to an unrestricted caller function and
uses whatever filter that function returns. The selected relays are added afterward, while the
group ID is never restored. The caller can also replace the group setting with a list of group
IDs because the filter matches any of the supplied values for that tag.
[Group read design](../../docs/specs/protocols.md#L1263) ·
[Group operation](../../crates/fava-simple-groups/src/reads.rs#L17) ·
[Group condition setter](../../crates/fava/src/filter.rs#L354)

For example, a pizza-group read can return pasta-group messages from the same relay when the caller
supplies a fresh filter for notes instead of changing the supplied filter. The same operation is
used to make sources for a merged group feed.
[Feed-source construction](../../crates/fava-simple-groups/src/composition.rs#L96)

**Advice.** Decide whether the operation promises one group's content or is an escape hatch for
arbitrary relay requests. If it promises one group, keep the group condition with the group owner
while letting callers choose the other fields. Use the ordinary subscription builder underneath.
If unrestricted requests are intended, keep them in the ordinary subscription operation and make
the distinction visible. This concerns principles II and III.
