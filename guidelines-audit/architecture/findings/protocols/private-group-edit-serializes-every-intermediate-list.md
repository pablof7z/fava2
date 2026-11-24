# One private group edit serializes every intermediate list

**Confirmed repeated work.** Saving or removing one private group with several selected relays
means editing one list row per relay. `fava-simple-groups` calls a single-row primitive for each
relay. After every row change `fava-nip51` clones the whole current set of private rows and
serializes it as the pending plaintext. The next row overwrites that plaintext. If three new
relay rows are added to a list of ten rows, three full plaintexts are built, with eleven,
twelve, and thirteen rows. Only the third reaches the signer. The code does not re-encrypt each
intermediate list. [Group private edits](../../../../crates/fava-simple-groups/src/list.rs#L38-L51) ·
[List private edits](../../../../crates/fava-nip51/src/lib.rs#L132-L168) ·
[Pending content replacement](../../../../crates/fava-event-builder/src/lib.rs#L569-L587)

**Keep or cut.** Keep the protocol's one-row-per-relay representation and shared row matching.
Stage one plaintext per logical batch inside `fava-nip51`. Confirm that the batch applies the same
ordered changes and preserves unreadable rows. Give the typed group edit no copy of list matching,
JSON handling or encryption policy. The extra encodes are shown by source. No profile shows their
effect on the normal small-list case.
[Saved-group row design](../../../../docs/specs/protocols.md#L1298-L1304) ·
[Private row order and preservation](../../../../docs/specs/nip51.md#L151-L185)
