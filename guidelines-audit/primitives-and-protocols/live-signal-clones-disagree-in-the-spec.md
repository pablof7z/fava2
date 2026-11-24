# The live-value spec tells readers opposite things about copied waits

**Confirmed documentation conflict.** One numbered assumption says a copied change wait starts
caught up, while another says the copy preserves a pending wake. The main change-signal section
and the code agree on the latter. A new wait made from a live value starts at the current value,
but copying an existing wait lets the two copies consume the same pending notification
independently. Copying a value view itself also starts it caught up.
[Conflicting assumption](../../docs/specs/live-values.md#L474) ·
[Main change-signal description](../../docs/specs/live-values.md#L501) ·
[Public example](../../crates/fava-live/src/lib.rs#L615) ·
[View copy](../../crates/fava-live/src/lib.rs#L841)

**Advice.** Document the current difference once in the main rules and link to it. A caller
copies this wait precisely when the point where it last heard about changes matters. Preserve
that behavior unless a later product decision changes it. This concerns principles I and III.
