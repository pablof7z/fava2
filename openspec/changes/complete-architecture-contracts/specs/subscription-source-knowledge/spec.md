## Purpose

Expose what each subscription actually asked and learned from its current relays without turning wire progress into a claim of global completeness.

## ADDED Requirements

### Requirement: Every materialized selection has an inspectable source
The system SHALL expose one semantic source per current selection beside raw and typed results. It SHALL preserve relay mode, current relay-set progress and exact per-relay Pending, Live or Stopped state. Routed sources SHALL expose the existing retained Route; inspecting explicit sources SHALL create no Route or demand.

#### Scenario: Distinct empty states
- **WHEN** an app inspects a routed selection with zero choices, a local-only explicit selection, an empty occurrence-qualified selection and an absent reactive binding
- **THEN** it can distinguish all four: live Route with local matching, fixed local matching, impossible occurrence matching, and no source entry respectively

### Requirement: Source progress derives from exact current wire coverage
The system SHALL map Relays-owned request coverage and endings onto every covered semantic selection. Live SHALL mean EOSE for that exact coverage and SHALL retain later live delivery. Stopped SHALL preserve the exact relay or authentication ending. Connection loss SHALL reset unfinished coverage to Pending without restarting already stopped work; stale results SHALL change no replacement source.

#### Scenario: Late attachment to a live request
- **WHEN** a new selection attaches to an existing request after EOSE
- **THEN** it inherits Live only if that immutable request covered its demand and its initial result includes the accepted state populated by that request

#### Scenario: Stopped is not absent
- **WHEN** an indexer request ends with CLOSED or an authentication ending before establishing a list's absence
- **THEN** the source retains that exact ending and no empty result becomes proof of absence or global query failure

### Requirement: Relay-author qualification uses current Relays truth
The system SHALL derive document demand and observe current relay identity for each structural relay-author predicate. The actual Relays owner's document level SHALL admit or retract bound typed results. Missing identity SHALL leave matching raw events visible. Failed refresh SHALL retain a previously usable key; successful replacement without a usable key SHALL retract it.

#### Scenario: Stored group state becomes authoritative
- **WHEN** a host-occurring group-state event is already accepted and a demanded document load supplies its author's key
- **THEN** the unchanged ordinary subscription gains authoritative typed state without refetching the event
- **AND** a later successful key change retracts the old-author contribution and admits matching stored new-author state

#### Scenario: Honest document refresh triggers
- **WHEN** first relay-author demand, replacement connection or an explicit reload requests a document
- **THEN** Relays owns that load and its observable result
- **AND** no periodic refresh timer is required to keep query results current with known document state
