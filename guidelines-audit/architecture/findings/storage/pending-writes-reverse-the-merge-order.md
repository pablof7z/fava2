# A pending write reverses the shared merge order

**Confirmed from source for the cache contract.** `fava-event-model::merge` keeps the existing
event body unless it lacks a signature and the incoming copy has one. fava-event-store-memory
uses that order. fava-event-store-sqlite also preserves its first nonempty signature. Pending
writes call the shared rule with the newer contribution as the existing record and the older one
as the incoming record. When both copies already have different signatures, the result depends
on whether the first write has reached the backend.
[Shared merge rule](../../../../crates/fava-event-model/src/lib.rs#L88-L95) ·
[Pending merge](../../../../crates/fava-event-store/src/lib.rs#L167-L188) ·
[Merge with stored data](../../../../crates/fava-event-store/src/lib.rs#L340-L352) ·
[Memory implementation](../../../../crates/event-store/memory/src/lib.rs#L44-L52) ·
[SQLite implementation](../../../../crates/event-store/sqlite/src/records.rs#L31-L48)

For two pending copies with signatures A and B and no stored row, the pending record keeps B.
Once the first stored row has A, merging the pending contribution into it keeps A. This path was
traced through the cache interface. The regular relay input can decline a different signature when
it already knows a signed copy. No ordinary app case reaching both signed contributions was
reproduced by this audit.
[Ordinary relay input](../../../../crates/fava-events/src/verify.rs#L10-L32)

**Keep or cut.** Keep the same old-then-new merge rule for pending and physical records. Fence any
future policy about multiple valid signatures at the event owner. A gated writer case can check
the same output immediately before and after the first write commits without adding another merge
representation.
