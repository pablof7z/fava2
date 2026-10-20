# fava-event-store

The required logical event cache and its physical backend contract. It owns received-data
visibility, additive storage updates and targeted metadata access. fava-events owns Nostr decisions.

## Query records and read facts

The current `EventCache` interface exposes:

```text
fn query(&self, filters: &[nostr::Filter]) -> Vec<fava_event_model::EventRecord>
fn read_facts(&self, lookup: &fava_event_model::EventLookup)
    -> Option<fava_event_model::EventFacts>
fn write(&self, update: CacheWrite)
```

`query` returns matching stored records, including accepted updates awaiting physical writes.
`read_facts` supplies named event bodies, coordinate winners and deletion facts. `Some(facts)`
means the lookup succeeded, even when every collection is empty; `None` means it failed. The
cache records failures in its own diagnostics. Physical `StoreBackend` methods retain their
`Result` return values.

```rust,ignore
let records = cache.query(&filters);
match cache.read_facts(&lookup) {
    Some(facts) => println!("{} known coordinate versions", facts.latest_versions.len()),
    None => println!("cache fact lookup failed"),
}
```

The current implementation carries `EventFacts` and scans pending writes. The sections below
describe the separate targeted-metadata and indexing design in
[fava-event-store](../../docs/specs/event-store.md); that wider work remains to be implemented.

## Writes

fava-events submits a body and whichever event–relay associations this arrival supplies, without
first reading the old body or relay set. Applying the same update again is harmless. The cache
preserves a known signature when an unsigned copy arrives, upgrades an unsigned body when a
signature becomes available, and unions relay associations. An intended destination never erases
an observed relay time; another arrival never changes the event's `created_at`.

fava-events separately supplies its resolved coordinate winner, author-scoped deletion metadata and
explicit deleted/expired IDs. The cache stores those instructions, rather than ranking bodies or
reapplying a deletion event. Physical write order cannot demote an accepted winner.

The cache makes an accepted update readable before physical persistence. Pending state is
indexed by event ID and coordinate; targeted reads do not search the write queue. An earlier
physical completion cannot remove a newer pending update for the same key. Matching reads also
include relevant pending data, without a fava-events-owned mirror or second filter engine.

## Targeted reads

- Matching records for supplied filters.
- The best-known rank for a requested coordinate: ID and `created_at`, not an entire profile.
- Named bodies/metadata needed to interpret a deletion, restricted to its targets.
- Deletion metadata for a requested ID/author or coordinate/time, not every known deletion.

Adapter-local LRUs can accelerate ranks and metadata. The proposed minimum deletion check uses
exact indexed keys; a cold or evicted acceleration entry may require a targeted backing read.
Brief visibility pending that check is acceptable, followed by retraction when needed. A hot-LRU
miss must not be described as proof that no deletion exists. Bloom filters and fingerprints are
optional later optimizations, not part of the required contract.

fava-event-store-memory and fava-event-store-sqlite remain the two physical adapters. Their retention,
write scheduling and encoding stay inside the cache boundary. fava-event-store-sqlite owns transaction grouping;
its preferred batch size does not determine fava-events processing.

## Preserved behavior

Ephemeral bodies and associations are excluded at the logical cache write boundary before
enqueueing or invoking a backend. Other valid removals or metadata in the same submission still
apply.

Backend failures remain cache diagnostics. A failed record query returns an empty vector;
a failed fact lookup returns `None`. Logical visibility is independent of physical persistence
and the adapter's retention policy.
