# Unchanged publications are saved again

`fava-publications` keeps the relay's first answer and treats repeated stops as an unchanged
record. Both operations still call the store with the same record. The store call happens before
the owner compares state, so it can rewrite a JSON file or attempt to delete the same file again
while holding the records lock. A fresh run through the public interface with a counting store
recorded five saves for one admission, one refusal, a repeated refusal, one stop and another stop.
Saves two and three were equal, as were saves four and five. The live state already suppresses
wakes when the record stays the same. [First answer and stop](../../../../crates/fava-publications/src/lib.rs#L719-L772) ·
[Save and comparison](../../../../crates/fava-publications/src/lib.rs#L774-L806) ·
[JSON store](../../../../crates/publications-store/json/src/lib.rs#L51-L65)

**Advice.** Make the existing owner commit store writes only when its durable record changes.
Keep the rule that a later persistence failure can lose the write while delivery continues.
[Persistence rule](../../../../docs/specs/publications.md#L1647-L1679)
