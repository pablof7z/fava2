## Purpose

Allow consumers to retain needed resources and observe their results without application or facade orchestration of domain progress.

## ADDED Requirements

### Requirement: Owners progress without a facade runtime
Directly constructed Accounts, Routing, Publications and Relays SHALL progress through their public resource operations without an application pump, facade background worker, externally supplied next-state assignment or duplicate demand representation.

#### Scenario: Publication without top-level assembly
- **WHEN** a caller constructs the required owners and publishes an event without constructing the application facade
- **THEN** routing, signing when needed, delivery and durable progress proceed through their dependency handles
- **AND** the caller only expresses intent and observes results

### Requirement: Retention and readiness are independent
Retaining an operation SHALL establish its required resource demand immediately. The resource owner SHALL decide when prerequisites permit execution. A change notification SHALL prompt observation of current state, not authorize duplicate work by itself.

#### Scenario: Disconnected publication
- **WHEN** a still-needed publish operation targets a disconnected relay
- **THEN** connection demand starts connection establishment without caller readiness callbacks
- **AND** the operation sends when its prerequisites become satisfied without another publish call

#### Scenario: Repeated readiness notifications
- **WHEN** the same ready state is observed repeatedly after an operation has completed
- **THEN** no additional wire operation is created by those notifications

### Requirement: Results expose meaningful facts rather than required worker choreography
Consumers SHALL be able to observe readiness, results and relevant failure information without managing connection, signing-job or write phases. Missing data, failed acquisition, uncertain delivery and successful completion SHALL remain distinguishable where they change consumer behavior.

#### Scenario: No result versus failed acquisition
- **WHEN** one lookup finishes without a value and another fails
- **THEN** observations distinguish their outcomes without requiring the consumer to interpret internal worker phases

### Requirement: Releasing resources preserves unrelated demand and final observations
Removing a consumer SHALL release only its retained work. Final immutable observations SHALL remain readable without retaining active execution. Owner shutdown completion SHALL include owned tasks and actual in-flight blocking work, not merely cancellation requests.

#### Scenario: Shutdown with readable final values
- **WHEN** owners are shut down and independent storage-retaining handles are dropped
- **THEN** awaiting shutdown permits immediate reopening of their durable stores
- **AND** retained immutable results remain readable without reconnecting or retaining those stores

### Requirement: Accepted event truth has one owner
Network event acceptance SHALL enter the accepted-event owner once per acquired frame, independently of the number of consumers sharing acquisition. Consumer results SHALL derive from accepted truth rather than per-relay replay caches or facade-owned event copies.

#### Scenario: Shared acquisition supplies independent queries
- **WHEN** multiple logical queries share one physical relay read
- **THEN** one acquired frame enters acceptance once and each query independently derives its matching results
