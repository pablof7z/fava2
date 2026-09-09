## Purpose

Define the first production Subscription path: a synchronously opened, retained raw-event handle whose complete current state follows Events without polling or missed transitions.

## ADDED Requirements

### Requirement: Raw-event subscription opening is synchronous and finite
Opening a raw-event Subscription SHALL perform no network I/O and SHALL return a retained handle synchronously after committing one complete initial Subscription revision from a coherent Events level. The caller SHALL NOT need to await global quiet or open an intermediate subscription.

#### Scenario: Open against current Events state
- **WHEN** an application opens a raw-event query
- **THEN** it immediately receives a handle whose `current()` value is the complete matching result for the captured Events revision

#### Scenario: Open an empty local query
- **WHEN** no current accepted event matches an explicitly local `From([])` query
- **THEN** opening returns immediately with a complete empty result rather than waiting for remote work

### Requirement: Opening cannot miss an Events transition
Subscriptions SHALL attach to the Events change signal before reading the Events revision used for initial evaluation. If Events advances during opening, the returned handle SHALL either include that committed state in its initial revision or retain a pending wake that causes a later complete Subscription transition.

#### Scenario: Event commits during opening
- **WHEN** Events commits a matching event between signal attachment and completion of the initial Subscription snapshot
- **THEN** the handle eventually exposes that event without reopening, polling, or requiring another Events change

### Requirement: A retained handle exposes level state and a wake-only edge
Each Subscription handle SHALL retain its immutable raw-event query and latest complete revision. `current()` SHALL return that complete level without waiting. `changed()` SHALL be optional, SHALL carry no state payload, and SHALL wake only after a newer complete Subscription revision is readable.

#### Scenario: Read without waiting
- **WHEN** an application calls `current()` on a retained handle
- **THEN** it receives the latest complete Subscription revision immediately

#### Scenario: Wait for a change
- **WHEN** a committed Events transition changes the handle's result or exposed event record
- **THEN** `changed()` wakes after `current()` can return the complete corresponding Subscription revision

#### Scenario: Events transition is irrelevant
- **WHEN** Events commits a transition that cannot change the handle's current result
- **THEN** the handle need not advance or wake

### Requirement: Retained raw results track the Events lifecycle
Without replacing its handle, a raw-event Subscription SHALL incrementally admit newly matching accepted events, reflect new relay occurrences, replace superseded winners, and retract events hidden by replacement, same-author deletion, or expiry.

#### Scenario: Matching event is accepted
- **WHEN** Events commits a newly visible event matching the retained query
- **THEN** the same handle advances to a complete result containing that event

#### Scenario: Relay occurrence changes an exposed record
- **WHEN** Events adds a relay occurrence to an event already returned by the retained query
- **THEN** the same handle advances and its current record exposes the new occurrence without duplicating the event

#### Scenario: Winner changes
- **WHEN** Events changes the current winner for a coordinate matched by the retained query
- **THEN** one complete Subscription revision removes the old winner and exposes the new winner

#### Scenario: Event is deleted or expires
- **WHEN** Events commits deletion or expiry that removes a matched event from current visibility
- **THEN** the same handle advances to a complete result without that event

### Requirement: Explicit source modes preserve distinct local result semantics
Each raw event selection in this slice SHALL use an explicit `ReadRelays::From` or `ReadRelays::OnlyFrom` value. `From(relays)` SHALL match every otherwise eligible accepted local event regardless of its occurrence set. `OnlyFrom(relays)` SHALL additionally require an occurrence at one of those exact relays. `From([])` SHALL be local-only and `OnlyFrom([])` SHALL match nothing. This slice SHALL create no Router or relay acquisition work from either mode.

#### Scenario: From includes an event learned elsewhere
- **WHEN** an event matches a `From([r1])` selection but its only recorded occurrence is `r2`
- **THEN** the event appears in the Subscription result

#### Scenario: OnlyFrom requires the exact source
- **WHEN** an event matches an `OnlyFrom([r1])` selection but has no occurrence at `r1`
- **THEN** the event does not appear until Events commits an occurrence at `r1`

#### Scenario: Empty explicit source sets differ
- **WHEN** equal filters are opened once with `From([])` and once with `OnlyFrom([])`
- **THEN** the first can expose matching local events, the second exposes none, and their result identities do not normalize together

#### Scenario: Explicit selection opens
- **WHEN** an application opens `From` or `OnlyFrom` in this slice
- **THEN** no Router, connection, wire request, timer, or polling loop is created

### Requirement: Incremental catch-up has a coherent rebuild fallback
Subscriptions SHALL consume Events affected-id and affected-coordinate descriptions for ordinary incremental transitions. If Events reports `SnapshotRequired`, Subscriptions SHALL rebuild from one coherent complete Events snapshot rather than guessing from partial history.

#### Scenario: Change descriptions cover the prior revision
- **WHEN** a retained handle's Events revision remains within the retained change window
- **THEN** Subscriptions reevaluates the affected current events and commits the resulting complete Subscription revision

#### Scenario: Change descriptions no longer cover the prior revision
- **WHEN** Events returns `SnapshotRequired` for a retained handle's prior source revision
- **THEN** Subscriptions rebuilds that handle from one coherent Events snapshot and commits a complete result

### Requirement: Subscription state remains derived and owner-local
Subscriptions SHALL own its handles, query retention, revisions, result membership, and change signals as rebuildable derived state. It SHALL NOT mutate Events, read the EventStore directly, copy event ownership, or make notification payloads authoritative.

#### Scenario: Drop one of two handles
- **WHEN** an application drops one retained handle while another compatible handle remains
- **THEN** the remaining handle continues to expose and receive its own complete current state

#### Scenario: Rebuild subscription state
- **WHEN** Subscriptions reconstructs its derived state from current Events snapshots
- **THEN** the result agrees with evaluating the retained query over Events-owned current truth

### Requirement: The slice supplies one runnable retained-handle proof
The project SHALL include a runnable scenario assembled through the same public Fava, Events, EventStore, Query, and Subscription APIs intended for downstream applications. The scenario SHALL use valid signed events and observable revisions and ids, and SHALL require no test-only mutation backdoor.

#### Scenario: Observe a complete lifecycle through one handle
- **WHEN** the scenario opens one retained raw-event handle, accepts matching valid events, records a qualifying occurrence, changes a replacement winner, applies a same-author deletion, and advances a controlled clock through expiry
- **THEN** the scenario rereads that same handle after wake-only signals and records the expected complete result revisions without reopening or polling

#### Scenario: Retain proof evidence
- **WHEN** the runnable scenario and focused tests pass
- **THEN** the evidence records exact source revision, toolchain commands, test results, scenario output, and observed event ids without claiming relay, restart-retention, Publications, external integration, or full-MVP completion
