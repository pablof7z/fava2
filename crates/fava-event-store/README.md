# fava-event-store

The storage contract for Fava's event cache. An implementation saves batches
of already verified deliveries atomically, queries visible events in Nostr
event order, optionally restricts reads by source, and counts distinct matches
without applying filter limits.

## Adding a new engine

Implement the `EventStore` trait in a new crate, add it as a dev-dependency of
this crate, and invoke `conformance!(name, FixtureType)` in this crate's
`tests/conformance.rs` (where the SQLite store is invoked) to generate every
conformance case. Nothing else in Fava needs to change.

A fixture creates a fresh store with the supplied `ManualClock` and a unique
path, can reopen file-backed stores, and owns any store-specific teardown.
`conformance!(name, FixtureType)` generates each case as `name::case`.
