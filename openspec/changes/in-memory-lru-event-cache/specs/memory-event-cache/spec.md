## Purpose

Provide a disposable in-memory events cache for tests and experiments, retaining records in one configurable LRU and forgetting entries completely when they leave it.

## Requested

> it might be useful to have a events cache adapter that's in memory just for testing stuff mostly? with like keeping events in a configurable LRU? thoughts?

> no, it only has an LRU, stop expanding the fucking scope! KISSS!

2026-10-09, current Codex conversation; exact UTC time and session attribution unavailable. The latter correction limits the proposed adapter to the LRU itself.

## Assumptions

- A1. The proposed capacity is a positive record count supplied at construction.
- A2. The proposed successful-access policy promotes writes, returned record reads, named support reads and successful membership checks. Counts and scans do not promote entries.
- A3. The proposed adapter follows the current physical storage contract; selection stays with the event owner.

## ADDED Requirements

### Requirement: One configurable LRU holds the cache

The in-memory adapter SHALL retain its event records in one LRU with a caller-configured capacity. It SHALL have no unbounded mode or retained event bookkeeping outside that LRU. A write exceeding capacity SHALL evict the least recently used entry completely.

#### Scenario: Capacity pressure
- **WHEN** a capacity-two cache receives A and B, A is successfully accessed, and C is written
- **THEN** A and C remain and B is absent from reads, counts and membership checks

### Requirement: Removal and eviction forget support

The adapter SHALL derive all named event bodies, relay facts, deletion support and coordinate support from entries currently in its LRU. Removing or evicting an entry SHALL leave no retained facts about that entry in the adapter.

#### Scenario: Deletion support leaves the cache
- **WHEN** a cached deletion event is evicted or removed
- **THEN** subsequent named reads contain no deletion support derived from that event

#### Scenario: Coordinate support leaves the cache
- **WHEN** the only cached record for a coordinate is evicted or removed
- **THEN** subsequent named reads contain no support for that coordinate

### Requirement: The adapter composes through the physical cache contract

The adapter SHALL provide the existing physical record write, filter read, named read, count, membership and removal operations. Cloned handles SHALL share the same LRU. Record writes SHALL preserve a held signed body and merge relay facts for the same id. Filter reads SHALL return distinct retained matches in newest-created-at/lowest-id order using the shared filter semantics. Count SHALL report retained entry count. The adapter SHALL leave event usefulness and selection to the existing event owner.

#### Scenario: Same-id update through shared handles
- **WHEN** one handle writes a signed record and a cloned handle writes the same id with additional relay facts
- **THEN** either handle reads one signed record with the combined relay facts and counts one entry

#### Scenario: Existing cache runtime
- **WHEN** the adapter is installed in the existing cache runtime
- **THEN** the runtime uses its ordinary read and queued-write contracts without an adapter-specific path

### Requirement: Recency reflects successful access

Writes, returned record reads, named reads of contributing records and successful membership checks SHALL promote the accessed entries. Counts, misses, candidate scans and removals SHALL NOT promote retained entries. A record read or named read contributing multiple entries SHALL promote each once in newest-created-at/lowest-id order.

#### Scenario: Counting does not refresh entries
- **WHEN** A is older in recency than B, a count or a missed lookup occurs, and writing C exceeds capacity
- **THEN** A is evicted

#### Scenario: Reading matches does not refresh unmatched entries
- **WHEN** A is older in recency than B, a filter returns only A, and writing C exceeds capacity
- **THEN** B is evicted
