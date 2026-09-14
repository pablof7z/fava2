# fava-event-store

The storage contract for Fava's event cache. An implementation saves batches
of already verified deliveries atomically, queries visible events in Nostr
event order, optionally restricts reads by source, and counts distinct matches
without applying filter limits.

`tests/conformance.rs` defines the shared suite for store implementations. A
fixture creates a fresh store with the supplied `ManualClock` and unique path,
can reopen file-backed stores, and owns any store-specific teardown. Invoke
`conformance!(name, FixtureType)` in that test binary to generate every case as
`name::case`.
