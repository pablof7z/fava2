## Purpose

Give read and publication consumers a live, growing list of selected relays and exact filter fragments, while routers own discovery and the engine owns combination and fallback.

## ADDED Requirements

### Requirement: Consumers use one engine without knowing its routers
Read and publication consumers SHALL directly use the same routing engine and observe selected relays with exact filters where applicable. Consumer Route observations SHALL NOT expose router count, identities, ordinary/fallback roles, discovery bookkeeping or reason classifications. Installing a custom router SHALL NOT require a consumer change. Routing SHALL define the router contract and engine without importing concrete router crates or Subscriptions; the query evaluator SHALL remain in Subscriptions.

#### Scenario: Another router is installed
- **WHEN** the app installs an additional router and it supplies a useful destination
- **THEN** Publications and Subscriptions receive the selected route through their existing engine instance
- **AND** neither consumer changes its logic or storage format to recognize that router

### Requirement: Routers own live discovery
The router contract SHALL allow router-owned I/O and live request results; pure calculation SHALL NOT be mandatory. Each router SHALL own any discovery subscriptions it starts. It SHALL report accumulated candidates and per-portion initial-check progress to the engine. The engine SHALL combine these outputs rather than perform router-specific lookups itself. Router lookup execution SHALL reuse the existing Subscriptions evaluator and accepted event truth, without treating pending publications as accepted discovery data.

#### Scenario: Outbox looks up Bob
- **WHEN** Outbox needs Bob's kind-10002 list
- **THEN** Outbox owns a fixed-indexer subscription and reports its resulting routes and check progress to the engine
- **AND** the engine performs no relay-list lookup and Publications receives no discovery bookkeeping

### Requirement: Fallback waits for successful empty checks per portion
For both reads and publications, the engine SHALL allow fallback for an uncovered person/request portion only after all applicable ordinary router checks have successfully finished without a usable route. Checking, failed and successfully finished SHALL remain distinct. A non-applicable router SHALL finish its check without candidates. Consumer code SHALL NOT decide fallback timing.

#### Scenario: One router has finished Bob and another is still checking
- **WHEN** one ordinary router finishes Bob without a route and another applicable router is still checking or has failed
- **THEN** the engine supplies no fallback for Bob
- **AND** a completed Alice check does not change Bob's eligibility

#### Scenario: Publication fallback after successful recovery
- **WHEN** ordinary discovery for a publication's Bob portion fails, then later finishes successfully without a usable route
- **THEN** Bob fallback is blocked during the failure and becomes available only after all applicable ordinary checks have successfully finished
- **AND** Publications only sees the resulting destination addition

### Requirement: Selected routes grow while the request stays live
The engine SHALL select bounded subsets of candidates and preserve exact per-relay fragments. Useful hits SHALL become available before unrelated checks finish. Once selected, fallback SHALL remain alongside later ordinary routes for the same live request. Cache result delivery SHALL NOT wait for routing.

#### Scenario: Alice discovered before Bob
- **WHEN** a kinds-0 query for Alice and Bob has cached Alice metadata, Alice routes to relay 2 and Bob's route is not yet known
- **THEN** cached results are observable immediately and Alice's fragment becomes demand on relay 2 without waiting for Bob
- **AND** a later Bob route to relay 1 carries Bob's fragment, not the original Alice/Bob filter

#### Scenario: Bob's relay list arrives after fallback
- **WHEN** Bob's ordinary checks finish successfully without a route, fallback starts, and live discovery later receives his list
- **THEN** the engine adds Bob's ordinary route without removing the fallback assignment
- **AND** the router's post-EOSE discovery remains live until its request is released

### Requirement: Discovery never recursively routes
Router-owned lookups SHALL use cache/local or explicit fixed-relay sources and SHALL reject routed acquisition before it starts, including dynamically created descendants. This restriction SHALL use the existing evaluator rather than a second query engine.

#### Scenario: A later query branch asks for a routed source
- **WHEN** a router lookup develops a dynamic child requiring automatic routing
- **THEN** that child creates no routed demand
- **AND** the check is reported as failed rather than successfully empty

### Requirement: Startup and release have no ownership cycles
The configured router SHALL hold non-owning Subscriptions access, including through active support handles and task captures. Releasing the final Route handle SHALL stop its router requests and release their discovery subscriptions without canceling unrelated consumers. Owner shutdown SHALL release engine/router work and leave final values readable without active resources. Requests awaiting router installation SHALL wait, not treat missing configuration as successful empty discovery.

#### Scenario: Recovered publication waits for installation
- **WHEN** Publications reconstructs a routed intent before the app finishes installing routers
- **THEN** its Route waits without triggering fallback
- **AND** installing the router set activates the same request without another publish or a second engine

#### Scenario: Route dropped while discovery is live
- **WHEN** the last Route handle is dropped during initial discovery or after EOSE
- **THEN** its router work and support claims are released even if the configured router stays installed
- **AND** another Route or app subscription sharing acquisition remains active

#### Scenario: Owners dropped with active discovery
- **WHEN** public owner lifetimes end while router discovery is active
- **THEN** weak back-references and release completion permit those owners and resources to be destroyed
- **AND** pending async work cannot preserve a cycle or revive closed work

### Requirement: Notifications carry no cross-owner mutation
A router SHALL publish its own current value; the engine SHALL wake, reread it and publish its own Route value. No owner SHALL call another owner, notify foreign observers or destroy foreign resources while holding its transition lock. Coalesced notifications SHALL preserve accumulated routes and check completion; obsolete work SHALL NOT update a released or replacement request.

#### Scenario: Route and completion arrive before the engine wakes
- **WHEN** a router adds Alice's route and finishes Bob's check before the engine processes a notification
- **THEN** the engine rereads a value containing both facts
- **AND** neither fact is lost and reentrant observation does not deadlock

### Requirement: Relay-local grouping keeps the original deadline
Compatible unsent filter demands SHALL group at the relay owner with the first arrival's deadline. Connection demand SHALL begin independently. Deadline expiry SHALL seal the group; ready sealed work SHALL execute immediately when connected. Sent filters SHALL NOT be widened, shrunk or replaced to optimize later demands.

#### Scenario: Bob arrives five milliseconds later
- **WHEN** Alice's kind-0 demand arrives at time zero and Bob's compatible demand arrives five milliseconds later on a connected relay with a twenty-millisecond grouping window
- **THEN** one Alice/Bob REQ is sent at twenty milliseconds
- **AND** Bob does not extend the deadline

#### Scenario: Connection completes after grouping
- **WHEN** the same demands start disconnected and the connection becomes ready at eighty milliseconds
- **THEN** connection establishment begins at time zero and the sealed group sends at eighty milliseconds without another grouping delay

#### Scenario: Bob arrives five seconds later
- **WHEN** Alice's REQ has already been sent and uncovered Bob demand arrives five seconds later
- **THEN** Bob starts or joins another pending group on the compatible connection without closing or rewriting Alice's REQ

### Requirement: Active coverage preserves independent consumers and source history
A compatible active read whose filters provably cover a new demand SHALL accept that consumer without a new REQ. Consumer results SHALL remain narrow. Initial-response history SHALL remain attributed to its actual provider and attempt; EOSE SHALL NOT end a live read or become a freshly completed response for a late joiner.

#### Scenario: Alice joins Alice and Carol
- **WHEN** an Alice-only query joins an active unbounded Alice/Carol kind-0 REQ
- **THEN** it derives Alice-only results from accepted cache and shares existing acquisition and response history
- **AND** the wire filter remains unchanged until the final consumer releases it

### Requirement: Sharing preserves filter and access constraints
Fragmentation and grouping SHALL preserve native filter bounds, source restrictions and compatible access. The initial implementation SHALL limit merging to author unions with other fields equal and no response limit, and SHALL retain limited filters indivisibly. Retained fallback SHALL NOT imply unlimited relay fanout.

#### Scenario: Limited coverage cannot prove Alice was acquired
- **WHEN** a limited broad Alice/Carol filter could have returned only Carol
- **THEN** author containment alone does not satisfy an Alice-only historical acquisition requirement
