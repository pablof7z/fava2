## Purpose

let routers declare ordinary typed supporting queries and calculate attributed destinations without owning their execution or deciding when a publication is complete.

## ADDED Requirements

### Requirement: Pure typed declaration and calculation

a router SHALL declare supporting queries using the ordinary typed query language and calculate a contribution from supplied `QueryResult<T>` values. declaration and calculation SHALL not open subscriptions, read stores, start tasks or require a running executor. unfinished and failed inputs SHALL occupy their corresponding declared result slots.

#### Scenario: Calculation without a runtime
- **WHEN** a router receives a request and the results of its declared supporting queries outside an executor
- **THEN** it can calculate its contribution without acquiring additional state

#### Scenario: Custom typed input
- **WHEN** a custom router declares a typed projection as a supporting query
- **THEN** it receives that typed result without an application-visible value schema or a private reader

### Requirement: One request vocabulary for reads and publications

reads and publications SHALL use the same declaration/calculation operations. their request values SHALL preserve their distinct immutable inputs without importing retained subscription or publication objects.

#### Scenario: Two request purposes
- **WHEN** the same router receives a read request and a publication request
- **THEN** it uses the same operations while retaining the actual filters/hints or author/kind/tags/recipients appropriate to each request

### Requirement: Attributed destination composition

composition SHALL select ordinary destinations when any exist for the request, otherwise fallback destinations. equal selected relays SHALL merge their reasons without losing contributing router identities. contributor proposals SHALL remain distinct from the final selected destination set.

#### Scenario: Ordinary contribution suppresses fallback
- **WHEN** an ordinary router chooses a relay and a fallback router proposes another
- **THEN** the selected set uses the ordinary choice and inspection does not present the suppressed fallback as selected

#### Scenario: Shared destination
- **WHEN** two selected contributions choose the same relay for different reasons
- **THEN** the selected set contains that relay once with both attributions

### Requirement: Source outcomes are not absence claims

an accepted list with no applicable relay SHALL remain distinct from a list not seen in completed responses. unfinished, refused, interrupted or failed local reads SHALL not become successful empty answers. EOSE SHALL not be treated as proof of a relay's complete matching contents.

#### Scenario: List versus response emptiness
- **WHEN** one target has an accepted list with no applicable relay and another has no list in its processed responses
- **THEN** the contributions distinguish those situations and retain the response history

#### Scenario: Failed lookup with fallback delivery
- **WHEN** a supporting lookup fails and fallback destinations are available
- **THEN** composition may select fallback without erasing the failed lookup or declaring successful discovery

### Requirement: Retained execution has one owner

Subscriptions SHALL retain and execute supporting queries through its ordinary query path, observe changes and recompute contributions. routing calculation SHALL not own handles, timers or recomputation tasks. obsolete evaluations SHALL not replace newer retained results.

#### Scenario: Supporting query changes
- **WHEN** a retained supporting result changes
- **THEN** its retaining owner supplies the new result to the pure router without a second routing executor

### Requirement: Finite supporting acquisition and explicit bypass

this first contract SHALL require explicit or local-only acquisition for router supporting queries, rejecting recursive routed support before opening it. explicit final relay selections SHALL bypass routers without relaxing the app's existing empty-selection restrictions.

#### Scenario: Recursive support rejected before execution
- **WHEN** a router declares support that requires another automatic route
- **THEN** the retaining owner rejects the declaration before starting supporting work

#### Scenario: Empty publication selection remains invalid
- **WHEN** an app explicitly chooses no publication relays
- **THEN** the app-boundary error is preserved and bypassing routers does not turn the request into a successful publication

### Requirement: Selection does not decide completion

pure routing SHALL report contributions, selected destinations and source outcomes without an aggregate publication-completion decision or a mandatory successful-discovery requirement. any retained initial-work accounting SHALL remain distinct from the app's delivery policy.

#### Scenario: Selected destinations with unfinished support
- **WHEN** some destinations are known while other supporting work is unfinished
- **THEN** those destinations remain available alongside the unfinished outcomes, without a pure routing function retiring or stopping the publication

### Requirement: No compatibility routing vocabulary

routing vocabulary SHALL have one definition in routing, query/result vocabulary one definition in queries, and retained route execution one owner in subscriptions. migrated public imports SHALL not be maintained through compatibility re-exports.

#### Scenario: Consumers use the defining crate
- **WHEN** a consumer is migrated
- **THEN** it imports routing values from routing and query values from queries without an alias through subscriptions
