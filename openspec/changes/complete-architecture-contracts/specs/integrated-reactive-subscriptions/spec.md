## Purpose

Let an application retain one ordinary subscription whose complete current answer and acquisition follow all dependencies, including accepted local publications.

## ADDED Requirements

### Requirement: One subscription lifecycle for all query shapes
The system SHALL open raw, projected, reactive and local-first queries through the ordinary subscribe operation. Opening SHALL be synchronous, finite and network-free, attach dependency signals before reading initial levels, and return a complete committed subscription revision. Reading current state SHALL return a committed level without recomputing across independently changing owners or waiting for global quiescence.

#### Scenario: Dependency changes during opening
- **WHEN** an owner advances after the subscription captured its initial level
- **THEN** the returned handle exposes its complete initial revision and subsequently advances from the retained wake without missing the change

#### Scenario: Typed and raw observation
- **WHEN** a protocol query is opened through ordinary subscribe
- **THEN** the same handle exposes typed results, underlying generic matches and source knowledge without an additional subscription lifecycle

### Requirement: Closed plans drive all dependent acquisition
The system SHALL materialize semantic read demand for nested inputs and final selections of the same closed plan. Account roots, tolerant scalar and same-row extraction, compatible set operations, and typed bindings for ids, authors, indexed tag values and fixed or bound relay modes SHALL remain structurally inspectable. Empty bindings SHALL produce no selection rather than an unbounded filter. Each nested selection SHALL retain its own relay mode.

#### Scenario: Followed authors change
- **WHEN** an unchanged final subscription derives group references from followed authors and the current follow list changes
- **THEN** the nested bookmark reads and host-bound state reads enter or retract with the corresponding complete values, without app-managed intermediate reads

#### Scenario: Binding validation and empty values
- **WHEN** a binding uses a scalar incompatible with its target
- **THEN** construction refuses that plan before demand exists
- **AND WHEN** a valid binding has no current values
- **THEN** it produces no final demand or result

### Requirement: Pending publications participate in the same plan
The system SHALL derive pending matches and reactive values from durable Publications state wherever their materialized fields satisfy the query. Pending matches SHALL retain publication identity and SHALL NOT claim verification or relay occurrence. On Events acceptance the system SHALL expose one accepted match with every correlated publication identity and suppress overlapping pending matches.

#### Scenario: Offline reactive update
- **WHEN** a durably accepted unsigned list update changes fields consumed by a local-first reactive plan
- **THEN** the same subscription reflects the update before signing or network delivery
- **AND** an occurrence-qualified selection excludes it until Events records the required occurrence

#### Scenario: Multiple publications promote to one event
- **WHEN** two publication identities name the same accepted signed event during the acceptance handoff
- **THEN** one accepted match carries both identities and contributes each logical reactive value once
- **AND** later deletion, replacement or expiry does not resurrect a retired pending projection

### Requirement: Contributions retain correlation and shared work
The system SHALL retain complete binding values and exact contributor membership. Removing one contributor SHALL preserve work still needed by another. The last removal SHALL retract uniquely dependent demand without a grace timer. Typed projections SHALL receive one bound match per matching value/event pair, while raw matches remain deduplicated.

#### Scenario: Same group id at two relays
- **WHEN** one accepted event qualifies for two distinct group-id/relay bindings
- **THEN** the projection receives two distinct bound matches and the raw view exposes the event once
- **AND** removing one binding leaves the other's result and demand intact

### Requirement: Selective changes preserve complete matching
The system SHALL incrementally update affected selection and result membership for ordinary Events changes, including occurrence-only changes and lifecycle retractions. When retained change history is insufficient it SHALL rebuild from one coherent snapshot. Optimization SHALL never exclude a matching filter branch or lose a bound contribution.

#### Scenario: Selective occurrence update
- **WHEN** a known event gains the relay occurrence required by one selection
- **THEN** that selection gains the match while unrelated selective branches need not be reevaluated
- **AND** the result equals complete predicate evaluation over the current accepted snapshot
