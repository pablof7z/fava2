## Purpose

Fix the single engine the daemon assembles, the dependency source it is built from, and the durable files it owns, so there is exactly one owner of accounts, events, subscriptions, publications and relay work.

## ADDED Requirements

### Requirement: The product depends on the engine through one declared source
The product SHALL depend on the engine through one declared dependency source and SHALL retain no package from the superseded engine. It SHALL NOT commit an absolute path dependency. A relative development path to the engine workspace is permitted while the engine has no publishable source; the evidence record SHALL name the exact engine revision the run was built against and SHALL state that the single-pinned-source obligation is unmet.

#### Scenario: Dependency manifest is inspected
- **WHEN** the committed dependency manifest is read
- **THEN** it names one dependency source for the engine, no superseded-engine package, and no absolute path dependency

#### Scenario: An absolute path dependency is introduced
- **WHEN** an absolute path dependency is present in any committed manifest
- **THEN** the source gate rejects the tree and the change cannot complete

#### Scenario: The slice reports its evidence
- **WHEN** the evidence record for this slice is written
- **THEN** it names the engine revision built against and records the pinned-source obligation as deliberately unmet rather than claiming it satisfied

### Requirement: The daemon assembles one engine with volatile events and durable publications
The daemon SHALL assemble exactly one engine, using a process-lifetime event store, a durable publication store, the local signers for the configured session and backend accounts, and the always-decline authentication policy. It SHALL assemble no router.

#### Scenario: Daemon starts
- **WHEN** the daemon starts
- **THEN** exactly one engine exists, its accepted events live for the process, its publications are durable, and no router is assembled

#### Scenario: A relay issues an authentication challenge
- **WHEN** the configured relay challenges any connection
- **THEN** the policy declines, no authentication frame is sent, and only the exact work blocked by that challenge stops

### Requirement: Durable engine state is contained by state reset
The product's state reset SHALL contain the durable publication store alongside the other host-local state it already removes. It SHALL NOT remove or rewrite a separately archived store belonging to the superseded engine.

#### Scenario: Operator resets daemon state
- **WHEN** the operator runs the state reset
- **THEN** the durable publication store is removed with the rest of the daemon's host-local state

#### Scenario: An archived superseded store is present
- **WHEN** the operator runs the state reset while a separately archived superseded store exists
- **THEN** that archived store is left untouched

### Requirement: Group protocol semantics belong to the engine's group package
Group identity, group queries, group state projection and group management construction SHALL come from the engine's group package. The product SHALL retain only its own profile, status, chat, reaction, attachment and lifecycle decoding.

#### Scenario: The product acts on a group
- **WHEN** the product reads group state or constructs group management work
- **THEN** that behavior comes from the engine's group package rather than a product-local reimplementation

#### Scenario: A subgroup is created
- **WHEN** the product creates a subgroup
- **THEN** it uses the settled parent/child metadata shape and no product-specific construction path
