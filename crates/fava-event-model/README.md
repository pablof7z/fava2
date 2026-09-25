# fava-event-model

Shared event-cache values and rules that the `nostr` crate does not provide.

- `EventRecord` carries one current Event and all of its sources.
  `Source::Local` means the Event was supplied through the publishing queue or
  accepted directly by the app; relay sources retain their exact URL.
- `VerifiedEvent` is the only store input. `new` consumes an event and
  verifies its canonical id and signature; `from_held` wraps the record a store
  already holds, unchecked, so a copy of a held event adds its source without
  being verified again.
- `deletes` applies NIP-09 deletion authorship, event-id, coordinate, and time
  rules using `nostr`'s parsed tag iterators.
- `Clock`, `SystemClock`, and `ManualClock` provide the one time source shared
  by event ingestion and cache stores.

Storage traits and implementations live in the `fava-event-store*` crates.
