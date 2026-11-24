# A SQLite removal reconstructs the entire event

**Confirmed from source.** To remove a stored event, fava-event-store-sqlite needs its internal row
number and the name/value pairs in its tag index. It selects every event column and rebuilds an
`Event`, decoding the public key, timestamp, signature, content, and tags. It then creates a general
prepared matcher so it can enumerate the index keys. No remaining part of removal uses the other
decoded event fields. Expiry, a resolved deletion, and stopping an unpublished event all use this
same removal code.
[Full rebuild](../../../../crates/event-store/sqlite/src/records.rs#L233-L281) ·
[Index key extraction](../../../../crates/fava-primitives/src/filter.rs#L246-L275) ·
[Write and stop callers](../../../../crates/event-store/sqlite/src/lib.rs#L237-L263)

The current design explicitly avoids a second `event_seq` index for tag rows, so skipping tag
reconstruction entirely has a tradeoff. This finding concerns the extra reconstruction even under
that choice. It does not establish that an added index would be faster overall.
[Physical storage design](../../../../docs/specs/event-store.md#L1347-L1363)

**Keep or cut.** Read the sequence number and tag data needed to remove index entries. Share the
existing definition of an indexable tag with insertion and matching. Leave the choice of tag
indexes inside fava-event-store-sqlite and compare full ingest and removal costs before adding one.
