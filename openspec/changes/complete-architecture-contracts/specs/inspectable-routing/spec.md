## Purpose

Provide inspectable, changing relay choices from pure Router contributions while retaining exact discovery inputs and keeping wire work outside Routing.

## ADDED Requirements

### Requirement: Router inputs and output retain exact attribution
Routing SHALL provide each configured Router only the complete states keyed by its own declared normalized queries. Each Route revision SHALL expose stable Router identity, exact supporting query revisions, target-attributed choices and every reason. Target resolution SHALL distinguish Unresolved, Chosen, KnownEmpty and AbsentFromSources independently from Settled or Unsettled progress.

#### Scenario: Two routers read different facts
- **WHEN** two Routers declare disjoint supporting queries and choose the same relay for different targets
- **THEN** each evaluates only its declared inputs and the Route retains both target/reason contributions with their exact input revisions

### Requirement: Explicit work and explicit support prevent recursive routing
Explicit read or publication relay sets, including empty sets, SHALL bypass every Router. Supporting queries SHALL use only explicit acquisition. Routing SHALL reject a routed supporting selection before opening it. Equivalent support and app queries SHALL share normal subscription demand with exact contributor membership.

#### Scenario: Invalid supporting query
- **WHEN** a Router declares any acquisition-bearing routed selection
- **THEN** its support is refused before recursive routing or partial subscription attachment can occur

#### Scenario: Shared support teardown
- **WHEN** two Routes and an app retain one normalized support query and one Route is released
- **THEN** only that Route's contributions disappear and the remaining users retain their source state and request

### Requirement: Read work replacement is atomic and identity preserving
A routed read SHALL retain one Route identity while its materialized work changes. Replacement SHALL expose one complete old or new work revision, acquire new support before releasing obsolete contributions, and ignore results for superseded work. Publication route work SHALL be immutable.

#### Scenario: Reactive author replacement
- **WHEN** a routed selection changes authors while new discovery inputs are being acquired
- **THEN** inspection retains the old complete Route until the new complete revision commits, with no false empty intermediate route
- **AND** a late old-work result cannot overwrite that revision

### Requirement: Outbox resolution uses accepted lists and exact source knowledge
Outbox routing SHALL read each relevant author's accepted kind-10002 winner through ordinary explicit indexer queries. Reads SHALL use author write relays; publications SHALL also use relevant recipients' read relays. A pending publication SHALL NOT select routing relays. Indexers SHALL NOT become destinations merely because they supply discovery.

#### Scenario: Resolution matrix
- **WHEN** accepted list and indexer states are evaluated
- **THEN** an applicable list is Chosen and a list with no applicable relay is KnownEmpty; progress is Unsettled while any required source is Pending and Settled otherwise
- **AND** without a list, any Pending source is Unresolved/Unsettled; nonempty all-Live sources are AbsentFromSources/Settled; no Pending and at least one Stopped is Unresolved/Settled; no sources is Unresolved/Unsettled
- **AND** a later accepted list can change every one of these current results without replacing the subscription

### Requirement: Router composition preserves usable choices
App relay choices SHALL be ordinary contributions for implicit reads and publications. Hint choices SHALL derive from supplied work or accepted occurrences read through ordinary local-only support. Fallback SHALL apply when ordinary choices are absent without waiting for discovery settlement. New ordinary choices SHALL replace current fallback choices without withdrawing destinations already acquired by Publications.

#### Scenario: Fallback while discovery waits
- **WHEN** ordinary discovery has no choice and remains Pending
- **THEN** fallback choices are immediately usable
- **AND WHEN** an ordinary choice arrives
- **THEN** the current Route switches choices while any previously committed publication destination remains in its ledger
