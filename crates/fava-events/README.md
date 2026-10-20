# fava-events

Interprets incoming events: replacement, deletion and expiry. Relay and Publications hand over
ordinary admitted records and continue without waiting for cache reads or observation updates.

This README describes the target design. The current implementation still processes `accept`
inline under a global mutation lock and calls the broad `read_facts` method. Those paths are to
be replaced; the Rust code has not changed. [Events](../../docs/specs/events.md) separates the
user's requirements from the numbered design assumptions.

## Processing

One Events-owned worker processes incoming records and due expirations. This is the proposed
mechanism for keeping producers free while preserving decision order, not a requirement for
SQLite batching. Fava connects callbacks; it owns no forwarding worker. Events does not wait
to accumulate a batch, and observation-oriented coalescing belongs to Observations.

For each incoming record:

1. Tell the cache about the body and its event–relay associations. Do not first ask whether the
   body exists or retrieve the relays previously associated with it. The cache merges same-ID
   signature upgrades and additive relay information without erasing anything already known.
2. For a replaceable/addressable event, ask only for the coordinate's best-known rank: event ID
   and `created_at`. Events compares it with the incoming rank and tells the cache which version
   is current. The adapter can answer from its own coordinate LRU, falling back on storage on a
   miss; an unknown answer is distinct from an empty coordinate.
3. Check deletion metadata by the incoming ID and author, and by coordinate and creation time
   where applicable. The proposed minimum is an exact indexed lookup, not a scan of deletion
   events or a database round trip for every ordinary event.
4. For a deletion event, retrieve only its named targets or the affected coordinate versions.
   Events checks authorship and the coordinate time bound. Tell the cache which IDs are deleted
   and record the author-scoped target metadata needed when a target arrives later. The cache
   stores these decisions; it does not reinterpret the incoming deletion event.
5. Apply expiry, make resolved cache changes logically visible, then report changes to
   Observations. Physical writes may follow later. A later decision sees prior accepted changes
   even while they remain unflushed.

The ordinary path performs no body-existence read, relay-history read or broad `EventFacts`
read. A duplicate still supplies its association update; merging it is idempotent. `created_at`
never changes because another copy arrived. A missing signature can become present for the same
ID, and an intended relay never replaces an observed timestamp.

## Deletions and live views

For an ID deletion, the proposed exact metadata key is the target ID plus deleter author. Alice
can mark Alice's event deleted; the same request cannot delete Bob's event. Remembering a request
before its target arrives is useful even when the target body is absent. Coordinate deletions
also retain their time cutoff, so they do not delete a newer version.

Prefer a cheap in-memory negative check to delaying every ordinary arrival. If deletion knowledge
is cold, an event may appear briefly while a targeted check completes; a discovered deletion
then retracts it. Forgetting an acceleration entry does not itself mean that a retained deletion
request has ceased to exist. Bloom filters and shortened fingerprints are possible later adapter
optimizations, not mandatory machinery or permission to delete a different author's event.

Observations matches and applies Events-resolved author-scoped deletion effects to bodies it
already holds, including ones evicted from the cache. It does not reinterpret incoming deletion
events or need a second copy of all deletion events. Deleting one of 20 held records leaves 19; it does
not fetch another merely to fill the limit. Future matching arrivals still update the view.

## Reads and ephemeral records

Events passes seed filters to the required cache and unfinished Publications. It supplies
candidates with only the targeted relationship decisions needed for those candidates; no broad
`EventFacts` envelope survives. Observations owns matching, relay admission, order and limits.
Stored matches never suppress explicitly requested relay work.

Ephemeral records take the same live interpretation and delivery path, including same-ID
upgrades, deletion and expiry. The logical cache skips their bodies and event–relay associations
before pending physical writes; no adapter retains an ephemeral record. A live view can retain
its body without creating a second cache or a separate ephemeral API.

The target adds no public queue configuration, drain receipt, flush barrier or lifecycle API.
Worker ownership follows Events' existing shared owner; its concrete implementation belongs to
the implementation change.
