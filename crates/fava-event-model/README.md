# fava-event-model

Shared event-cache values and rules that the `nostr` crate does not provide.

- `Source` and `EventRecord` retain where an event was received.
- `VerifiedEvent` is the only store input. Its constructor consumes an event
  and verifies its canonical id and signature before exposing it.
- `Retention` reports whether each verified batch input remains held after the
  whole transaction.
- `deletes` applies NIP-09 deletion authorship, event-id, coordinate, and time
  rules using `nostr`'s parsed tag iterators.
- `Clock`, `SystemClock`, and `ManualClock` provide the one time source shared
  by event ingestion and cache stores.

Storage traits and implementations live in the `fava-event-store*` crates.
