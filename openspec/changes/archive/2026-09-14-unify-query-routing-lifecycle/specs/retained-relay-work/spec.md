## Purpose

allow callers to retain concrete relay reads and sends while connection, authentication, protocol progress, and cancellation proceed without application pumping.

## ADDED Requirements

### Requirement: Concrete retained network work

callers SHALL request reads with concrete relay destinations and event filters, and sends with concrete destinations and signed events. retained work SHALL expose current state and change notifications. relays SHALL not interpret reactive query expressions or choose routing policy. compatible reads SHALL share network work without conflating consumer lifetimes.

#### Scenario: Two consumers share a read
- **WHEN** two consumers retain compatible reads on one relay and one releases its handle
- **THEN** the other's read continues and its current state remains readable

### Requirement: Autonomous physical execution

the assembled library SHALL execute connection attempts, frame transmission, incoming frames, relay-document fetching, authentication, and event acceptance without app-drained effects or recurring checks. deadlines and reconnect backoff SHALL be driven by actual protocol work or failures, not periodic reconciliation.

#### Scenario: Real relay round trip
- **WHEN** an application retains a read against a reachable relay
- **THEN** the library connects, sends the request, accepts returned valid events, and advances the read state without manual completion callbacks

#### Scenario: No work remains
- **WHEN** the last network demand is released
- **THEN** unnecessary work and its reconnect deadlines cease

### Requirement: Network progress has explicit meaning

read state SHALL distinguish waiting for a connection, waiting for authentication, initial results, live operation after initial completion, and termination with its reason. send state SHALL distinguish waiting, authentication, awaiting acknowledgement, acceptance, refusal, and transport failure. reconnect SHALL not change the logical retained-work identity; late completions from replaced attempts SHALL not change current work.

#### Scenario: Lost socket before acknowledgement
- **WHEN** a send loses its connection before an acknowledgement arrives
- **THEN** its state does not claim acceptance or relay refusal and exposes the transport failure and any subsequent retry progress

#### Scenario: Stale authentication reply
- **WHEN** a signing completion belongs to a replaced connection or challenge
- **THEN** it cannot authenticate or unblock work on the current connection

### Requirement: Authentication belongs to relay work

relay authentication SHALL construct the protocol-specific unsigned event and use the account signing operation. application consent SHALL remain an explicit decision. authentication state SHALL be readable by a newly attached observer and SHALL not depend on having received an earlier notification.

#### Scenario: Late authentication observer
- **WHEN** an observer attaches after authentication has completed
- **THEN** it reads the current authentication outcome without replaying messages

### Requirement: Accepted event truth is singular

incoming events SHALL pass through event acceptance before appearing as accepted query results. network notifications SHALL not act as a second event database. initial-result completion SHALL not report convergence before preceding incoming events have completed acceptance.

#### Scenario: Initial completion follows event frames
- **WHEN** a relay sends event frames followed by initial-result completion while acceptance is still in progress
- **THEN** the subscription does not report converged initial results until those acceptance operations finish

### Requirement: Durable acknowledgement ordering

a relay send acknowledgement SHALL remain available until publication integration has durably recorded its outcome. transport acknowledgements SHALL not be confused with publication-store commits. a storage failure SHALL remain visible rather than silently discarding the acknowledgement. releasing transient work SHALL not erase publication intent or delivery history.

#### Scenario: Store fails after relay acceptance
- **WHEN** a relay accepts an event but the delivery record cannot be committed
- **THEN** publication failure remains visible and the unrecorded acknowledgement is not silently discarded

### Requirement: Uniform observation and shutdown

relay work SHALL expose complete snapshots and independently subscribable change notifications with the same attachment guarantees as queries and routes. dropping the final consumer SHALL cancel otherwise unneeded work, with no strong-reference task cycle retaining it. owner shutdown SHALL close notification channels and prevent new physical work.

#### Scenario: Observer misses several notifications
- **WHEN** an observer resumes after several relay transitions
- **THEN** it can read the complete latest state without reconstructing missed transitions

#### Scenario: Last handle dropped during connection attempt
- **WHEN** the last consumer drops work while its connection attempt is pending
- **THEN** a late connection completion cannot resurrect canceled work
