# Publication

## Ownership

- `fava-publications` owns draft admission, signing and retry sequencing, per-relay delivery state, and published receipts. `fava-routing` chooses targets, `fava-relay` performs each send, and `fava-events` owns event admission. [Publication source](../../../crates/fava-publications/src/lib.rs) · [Signing](../../../crates/fava-publications/src/lib.rs#L1098-L1123) · [Scope and delivery](../../../crates/fava-publications/src/lib.rs#L790-L881)
- `fava-publications-store-json` persists and recovers publication records. `fava-publications-store-memory` holds the same records in memory. Neither adapter chooses retries. [JSON recovery](../../../crates/publications-store/json/src/lib.rs#L103-L125) · [Memory adapter](../../../crates/publications-store/memory/src/lib.rs)

## Design issues

- [Retry can use an acceptance the publication did not record](../findings/publication/retry-uses-a-second-answer-fact.md)
- [One routing answer is saved in two parts](../findings/publication/one-routing-answer-is-committed-in-two-parts.md)
- [A publication callback can block its own reader](../findings/publication/publication-callback-can-block-its-own-reader.md)
- [Routine publication updates walk unrelated history](../findings/publication/publication-projections-walk-unrelated-history.md)
- [Unchanged publications are saved again](../findings/publication/unchanged-publications-are-saved-again.md)
- [Reopening schedules work for finished receipts](../findings/publication/reopening-schedules-work-for-finished-receipts.md)
- [Sending copies the event once per destination](../findings/publication/sending-copies-the-event-record-for-each-destination.md)
- [Delivery reconsiders every target after each answer](../findings/publication/delivery-reconsiders-every-target-after-each-answer.md)
- [Reading a publication record from Swift copies its retained receipt](../findings/publication/swift-record-reads-copy-the-receipt.md)
