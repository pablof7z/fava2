## Purpose

Define the required storage boundary beneath Events so accepted-event truth is coherent and replaceable without exposing a database as an application or protocol API.

## ADDED Requirements

### Requirement: Every Events owner has one explicit store
The system SHALL require an application-supplied `EventStore` when constructing Events. It SHALL provide no hidden default store, store-free Events construction, or second event-ingress path that bypasses that owner and store.

#### Scenario: Construct Events with a store
- **WHEN** an application constructs Events with an `EventStore`
- **THEN** all accepted-event state for that Events instance is read and changed through that store

#### Scenario: Omit the store
- **WHEN** an application attempts to construct Events without an `EventStore`
- **THEN** the production construction API provides no valid construction path

### Requirement: Store reads are coherent
The `EventStore` SHALL expose one coherent read operation over a single committed Events revision. That read SHALL make available the accepted event facts, relay occurrences, lifecycle state, current replacement winners, ordered query data, earliest unprocessed usable expiry deadline, and retained change descriptions needed by Events.

#### Scenario: Read after a committed transition
- **WHEN** an Events transaction commits event, occurrence, lifecycle, index, revision, and change-description facts
- **THEN** the next store read observes all of those facts at the same committed revision

#### Scenario: Read while another transition is pending
- **WHEN** a store read overlaps a transition that has not committed
- **THEN** the read returns one coherent committed revision and never a mixture of pre-transition and post-transition facts

### Requirement: Store transactions apply one Events decision atomically
The `EventStore` SHALL expose one atomic transaction operation that runs an Events-supplied decision against one coherent read and commits either the complete resulting domain mutation or nothing. The store SHALL NOT independently decide event validity, replacement, deletion, expiry, or protocol meaning.

#### Scenario: Commit a complete event decision
- **WHEN** Events supplies a decision that adds or changes event facts, affected indexes, the next revision, and its change description
- **THEN** the transaction makes the complete decision visible atomically

#### Scenario: Decision makes no mutation
- **WHEN** the Events-supplied decision produces no state change
- **THEN** the transaction commits no mutation and advances no Events revision

#### Scenario: Transaction does not commit
- **WHEN** an EventStore transaction does not report success
- **THEN** no part of the proposed Events mutation is visible from the store

### Requirement: Change history has an explicit snapshot fallback
The store SHALL retain bounded Events change descriptions independently from accepted event facts. A request starting before the retained change window SHALL return `SnapshotRequired` rather than an incomplete change set.

#### Scenario: Requested changes remain retained
- **WHEN** a consumer requests changes after a revision still covered by retained descriptions
- **THEN** the store returns every committed affected id and coordinate after that revision in order

#### Scenario: Requested changes were truncated
- **WHEN** a consumer requests changes after a revision older than the retained description window
- **THEN** the store returns `SnapshotRequired` and does not present a partial change set as complete

### Requirement: MemoryEventStore is a fresh process-lifetime implementation
`MemoryEventStore` SHALL start empty, retain every accepted event fact until its process ends, provide no capacity or eviction operation, and return no operational read or transaction failure. Truncating bounded change descriptions SHALL NOT evict canonical events, relay occurrences, replacement state, deletion state, or expiry state.

#### Scenario: Start a fresh memory store
- **WHEN** an application constructs a new `MemoryEventStore`
- **THEN** its coherent read contains no accepted event facts and begins at the initial revision

#### Scenario: Exceed the retained change window
- **WHEN** enough transactions commit to truncate early change descriptions
- **THEN** every accepted event and lifecycle fact remains queryable while an old incremental-change request returns `SnapshotRequired`

#### Scenario: Use ordinary memory-store operations
- **WHEN** Events reads or transacts against a valid `MemoryEventStore`
- **THEN** the operation has no I/O, capacity-refusal, or protocol-validation failure result

#### Scenario: Construct a new store after process-local state is discarded
- **WHEN** an application replaces a prior `MemoryEventStore` with a newly constructed instance
- **THEN** the new store starts empty and makes no restart-retention claim

### Requirement: The store is not an application query or notification surface
Applications, protocol packages, and Subscriptions SHALL obtain accepted-event truth through Events public state. The store SHALL emit no owner change signal and SHALL expose no protocol-specific operation.

#### Scenario: A transaction commits
- **WHEN** an EventStore transaction successfully commits
- **THEN** Events publishes its new readable current level and only then wakes dependants

#### Scenario: A subscription reads events
- **WHEN** Subscriptions evaluates or rebuilds a result
- **THEN** it reads an Events snapshot or Events change description rather than querying the EventStore directly
