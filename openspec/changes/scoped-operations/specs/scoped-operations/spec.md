## Purpose

Give every Fava operation one predictable way to carry account, relay, and source attributes while keeping application shutdown ownership explicit.

## ADDED Requirements

### Requirement: One scoped value carries operation attributes
Fava SHALL expose a cloneable `FavaHandle` created by `scoped(attributes)`. Every operation available through a scoped handle SHALL have the same app-facing arguments and behavior as the ordinary Fava operation, except for the attributes the handle carries. `Fava` SHALL use the default attributes.

The app-facing API SHALL NOT expose `NetworkPolicy`, `VisibilityPolicy`, or `CachePolicy`. Relay use, explicit relays, admitted sources, and account selection SHALL be ordinary scoped attributes.

#### Scenario: Ordinary and scoped subscription
- **WHEN** an app calls `fava.subscribe(filters)` and `fava.scoped(attributes).subscribe(filters)`
- **THEN** both calls perform the same subscription operation
- **AND** only the second call applies `attributes`

#### Scenario: One handle is reused
- **WHEN** an app retains `fava.scoped(attributes)` and calls `subscribe`, `publish`, and `sign` through it
- **THEN** each operation receives the same attributes

### Requirement: Concise modifiers construct the same attributes
`account(account)`, `via(relays)`, `only(relays)`, `no_relays()`, and `local_only()` SHALL return `FavaHandle`. Each SHALL be exactly shorthand for `scoped` with the corresponding attributes; it SHALL NOT select another operation path or return another wrapper type.

`via(relays)` SHALL select those relays without restricting results by source. `only(relays)` SHALL select those relays and admit results from them plus locally accepted Events. `no_relays()` SHALL set `use_relays` false without changing source admission. `local_only()` SHALL admit only locally accepted Events without changing relay use.

#### Scenario: Concise and explicit forms are equal
- **WHEN** one operation uses `fava.only([r]).account(bob)` and another uses `fava.scoped` with the same relay, source, and account attributes
- **THEN** both operations have identical behavior

#### Scenario: Only without relay use
- **WHEN** an app calls `fava.only([r]).no_relays().subscribe(filters)`
- **THEN** no relay demand is placed
- **AND** accepted matches from R or the local source remain visible

#### Scenario: Via an empty set
- **WHEN** an app subscribes through `fava.via([])`
- **THEN** no relay demand is placed because there is no selected relay
- **AND** accepted matching Events remain visible without source restriction

#### Scenario: Publish to an empty set
- **WHEN** an app publishes through `fava.via([])`
- **THEN** publication fails with the empty-destinations error rather than becoming a local publication

### Requirement: Scoped accounts affect signing without rewriting signed Events
An Event that needs signing SHALL use the scoped account, or the current account when none is scoped. An already signed Event SHALL retain its author and signature. Relay work created by an operation with a scoped account SHALL carry that account when relay authentication requires one.

#### Scenario: Scoped signing
- **WHEN** Alice is current and an unsigned note is published through `fava.account(bob)`
- **THEN** Bob signs the note
- **AND** Alice remains current

#### Scenario: Signed input is unchanged
- **WHEN** an Event signed by Alice is published through `fava.account(bob)`
- **THEN** its author and signature remain Alice's

### Requirement: Public watch is relay-disabled subscription behavior
`watch(filters)` SHALL return the same `Subscription` shape and use the same event observation as `subscribe(filters)`, while placing no route or relay demand. It SHALL include accepted matching Events and matching pre-signature Events from Publications. The accepted-event-only watch SHALL remain internal rather than being re-exported as the app's watch result.

#### Scenario: Watch and no-relay subscription
- **WHEN** an app opens `fava.watch(filters)` and `fava.no_relays().subscribe(filters)`
- **THEN** both expose the same current Events and subsequent Event changes
- **AND** neither consults routing or acquires a relay

### Requirement: Scoped query and count use source attributes
The app-facing `query(filters)` and `count(filters)` SHALL take no source argument and SHALL read the same combined current Events used to open watch and subscribe, including matching Publications Events. A scoped handle SHALL apply its source attributes; ordinary Fava SHALL admit every source. Query SHALL return each visible id once after same-id and replaceable merging; count SHALL count that same result.

#### Scenario: Query only one relay
- **WHEN** an app queries through `fava.only([r])`
- **THEN** the result includes matching accepted Events known from R or the local source and matching Publications Events
- **AND** excludes accepted matches known only from other relays

#### Scenario: Query agrees with watch opening
- **WHEN** no owner changes while an app queries filters and opens a watch for those filters
- **THEN** query returns exactly the Events in the watch's initial current level
- **AND** count equals their number

### Requirement: Only Fava owns application shutdown
`Fava` SHALL be the unique application-lifecycle owner and SHALL NOT implement `Clone`. `FavaHandle` SHALL implement `Clone`, SHALL expose no shutdown operation, and SHALL not keep the application running after `Fava` shuts down. Operations through a retained handle after shutdown SHALL fail as closed.

#### Scenario: Temporary handle ends
- **WHEN** a temporary scoped handle is dropped after starting an operation
- **THEN** the application remains running

#### Scenario: Fava shuts down
- **WHEN** `Fava` shuts down while cloned handles remain
- **THEN** application owners and relay connections stop
- **AND** later operations through those handles fail as closed

#### Scenario: Lifecycle is visible in Rust
- **WHEN** code attempts to clone `Fava` or shut down through `FavaHandle`
- **THEN** it does not compile
