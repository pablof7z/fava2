# The feed must copy every field of a library filter

**Source-confirmed change cost.** fava-feed turns a filter described by an existing relay request
back into a live filter by listing each field and calling its setter. It repeats the shared
filter's fields in code outside the filter owner. If an optional field is ever added, normal
subscriptions can gain it while feed pages silently omit it.
[Per-field copy in fava-feed](../../crates/fava-feed/src/lib.rs#L414)
[Shared filter fields](../../crates/fava-primitives/src/filter.rs#L8)
[Live filter owner](../../crates/fava/src/filter.rs)

The current copy handles the fields present in the inspected version. The risk is the extra
place that has to change when a field changes. The feed's legitimate choices are the time range,
limit and relay it wants for the page.

**Advice.** When simplifying page updates, look for a single owner-provided way to start a live
filter from a complete description. Keep the feed's page adjustments local and remove the field
copy if the replacement path makes it unnecessary. This serves principles II and IV.
