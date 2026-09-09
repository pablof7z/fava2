## Purpose

provide one query language and one retained execution path for application answers and the supporting reads used to choose relay destinations.

## ADDED Requirements

### Requirement: One query language

applications and routing policies SHALL describe supporting reads with the same query language and receive the same query result semantics. constructing a query SHALL not create network work. routing calculations SHALL depend only on their supplied request and current supporting answers.

#### Scenario: Shared supporting read
- **WHEN** an application and two retained routes request an equivalent explicit-relay query
- **THEN** they share retained evaluation and eligible network work without a router-only read path
- **AND** dropping one consumer leaves the others active

### Requirement: Explicit acquisition bypasses routing

explicit relay sets SHALL bypass every router, including empty sets. local-only reads SHALL still return matching accepted local events.

#### Scenario: Empty explicit publication destinations
- **WHEN** a publication supplies an explicit empty relay set
- **THEN** no router runs and no network send is created by fallback configuration

### Requirement: Result restrictions remain distinct from acquisition

explicit acquisition relays SHALL not restrict locally accepted results unless the query requests an occurrence restriction. occurrence-restricted queries SHALL exclude pending unsigned publications. relay-author-qualified queries SHALL use current relay identity and preserve an unknown identity as unresolved rather than empty. malformed tag values SHALL be ignored while understood values continue to participate.

#### Scenario: Local result outside requested relays
- **WHEN** an accepted matching event was observed elsewhere and a query asks to acquire from a chosen relay without an occurrence restriction
- **THEN** the local event remains visible

#### Scenario: Restricted pending result
- **WHEN** a pending publication matches a query's event predicates but the query requires an occurrence on a particular relay
- **THEN** it is not presented as an event observed on that relay

#### Scenario: Unknown relay author
- **WHEN** a relay-author-qualified query has no current relay public key
- **THEN** it reports unresolved source knowledge rather than established absence

#### Scenario: Partially readable tags
- **WHEN** a value expression encounters valid values alongside malformed or unrelated tags
- **THEN** it extracts the understood values without rejecting the event

### Requirement: Retained routing uses one lifecycle

reads and publications SHALL use the same retained routing execution and composition semantics. publication route descriptions SHALL be fixed at intent acceptance before signing and SHALL remain immutable; their lifetime SHALL be independent of app read subscriptions. applications SHALL be able to inspect chosen destinations, reasons, supporting answers, progress, and failures. an initial settled result SHALL remain capable of changing when its inputs change.

#### Scenario: Relay list changes
- **WHEN** a retained supporting relay-list query changes
- **THEN** its dependent routes recalculate automatically and expose the updated destinations
- **AND** no application progress call is required

### Requirement: Routing uncertainty is explicit

routing SHALL retain stable router attribution, each router's exact declared input revisions, target-specific contributions, and every destination reason. routing SHALL distinguish unresolved work, chosen destinations, established empty destinations, and absence of usable answers from queried sources. source failure SHALL not be reported as established emptiness. fallback choices SHALL apply only while ordinary contributions contain no chosen destination. recipient read relays SHALL be distinguishable from author write relays in destination reasons.

#### Scenario: Fallback while lookup is unresolved
- **WHEN** ordinary routing has no chosen destination and an indexer lookup remains pending
- **THEN** configured fallback destinations can be selected without reporting that the indexer lookup completed

#### Scenario: Inbox delivery
- **WHEN** routing selects a recipient's read relay for delivery
- **THEN** its reason identifies inbox delivery rather than author outbox discovery

### Requirement: Accepted discovery answers

relay-list routing SHALL use accepted kind-10002 winners, not pending publications. reads SHALL choose author write relays; publication delivery SHALL additionally choose recipient read relays. indexers SHALL not become destinations merely because they supplied a list. supporting local occurrence reads SHALL use explicit empty acquisition.

#### Scenario: Pending relay-list edit
- **WHEN** an unsigned relay-list publication differs from the current accepted list
- **THEN** discovery continues using the accepted list until event acceptance changes the winner

### Requirement: Complete readable state and notifications

retained query and route handles SHALL expose a complete current snapshot and change notifications. attaching an observer SHALL not require replay. coalesced notifications SHALL not lose the ability to read current truth. a snapshot SHALL identify the input revisions it represents; separate owners SHALL not imply a global atomic snapshot.

#### Scenario: Change during observer attachment
- **WHEN** an observer subscribes to changes and reads current state while an update occurs
- **THEN** it observes the update either in that snapshot or through a subsequent notification without a lost wake

### Requirement: Explicit dependency failures and cancellation

supporting reads SHALL execute through the ordinary retained query path but SHALL use explicit acquisition, including explicit empty sets for local-only reads. any routed supporting selection SHALL be refused before attaching work; this flat limitation removes recursive discovery machinery. explicit app reads and publications, including empty sets, SHALL bypass routers. replacing retained work SHALL preserve its identity and keep the previous complete state if preparation fails. releasing the last consumer SHALL release otherwise unreferenced supporting work.

#### Scenario: Circular relay discovery
- **WHEN** a router declares a supporting selection with routed acquisition
- **THEN** preparation refuses it before opening supporting work and starts no partial replacement work

#### Scenario: Failed replacement
- **WHEN** preparing a replacement query or route fails
- **THEN** its previous complete state and shared work remain valid

### Requirement: Local-first publication integration

pending publication results SHALL preserve publication identity through materialization. accepted events SHALL replace their pending representation without duplicate displayed entries. routing changes SHALL update current route inspection while previously acquired durable publication destinations remain recorded. publication integration SHALL progress from owner notifications, not app-driven reconciliation. acquired destinations SHALL commit durably before any associated network send becomes eligible.

#### Scenario: Pending publication becomes accepted
- **WHEN** a matching pending publication materializes into an accepted event
- **THEN** a retained query replaces the pending entry with the accepted event without duplicate identity or a caller refresh

#### Scenario: Unconfirmed destination cannot send
- **WHEN** recording a newly selected destination has not committed successfully
- **THEN** no associated relay send is created even if signing and routing have completed

#### Scenario: Destination no longer selected
- **WHEN** a publication route stops selecting a previously acquired destination
- **THEN** route inspection reflects the new choice while the publication retains the acquired destination and its delivery history
