# Saving a profile rebuilds its JSON for each field that needs a tag

**Confirmed repeated work.** `fava-profile` accepts profiles with only JSON content. Converting
one to `EventBuilder` parses the entire object, checks each key, then calls `get` and `set` for
each key that lacks a matching tag. For a JSON-only profile both calls independently parse that
same whole object. `set` then writes it out, searches the list of tags, and appends a tag. A
profile with eight JSON fields and no tags therefore parses its object seventeen times and writes
it eight times just to prepare one event. This count assumes non-null JSON fields. A profile
whose relevant encodings already agree
avoids the per-key work.
[Field lookup and write](../../../../crates/fava-profile/src/lib.rs#L207-L240) ·
[Exit synchronization](../../../../crates/fava-profile/src/lib.rs#L247-L269) ·
[Profile synchronization policy](../../../../docs/specs/profile.md#L114-L120)

**Keep or cut.** Keep one profile-specific precedence rule for reading and writing. Reconcile
the values in one parsed object and write the object once when needed, while keeping the current
order and untouched-row policy. `Profile::name_to_show` already reads both display keys from one
parse. The event builder still owns creating the event. Counts here follow the source and do
not measure app latency.
[Name lookup](../../../../crates/fava-profile/src/lib.rs#L272-L299) ·
[Conversion to a generic event draft](../../../../crates/fava-profile/src/lib.rs#L141-L146)
