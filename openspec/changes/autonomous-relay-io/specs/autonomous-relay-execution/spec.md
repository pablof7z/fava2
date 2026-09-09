## Purpose

provide retained relay reads, sends and document observations whose protocol work progresses autonomously and whose outcomes remain readable without exposing other owners' internals.

## ADDED Requirements

### Requirement: Retained concrete relay operations

retaining a concrete relay read or send SHALL cause its protocol work to progress without application-drained effects or caller-injected transport completions. another live view SHALL observe and retain the same operation rather than start another one.

#### Scenario: Read round trip
- **WHEN** a caller retains a read against a reachable relay
- **THEN** connection, REQ transmission, event processing and initial-response handling proceed without manual pumping

#### Scenario: Additional view
- **WHEN** a caller creates another live view of a retained send
- **THEN** it observes the same attempt and does not send another EVENT solely because it attached

### Requirement: Independent work and observation lifetimes

releasing the last read/work-retaining view SHALL end unnecessary work without stopping operations still retained by other callers. explicit relay-owner shutdown SHALL close outstanding operations despite retained views, leaving immutable final state without retaining transport resources.

#### Scenario: Independent retained operation remains useful
- **WHEN** one read is released while another read remains retained
- **THEN** the released read's connection ends without stopping the other read's operation

#### Scenario: Shutdown with views retained
- **WHEN** the relay owner shuts down with live views still held
- **THEN** network work and retry scheduling stop, observation closes, and final operation snapshots remain readable

### Requirement: No upstream-owner inspection

the relay owner SHALL receive concrete operation requests, not subscription/publication owners or callbacks that inspect their complete demand. consumers SHALL observe public operation/document snapshots, not mutable relay implementation state.

#### Scenario: Subscription changes its selected relays
- **WHEN** a subscription needs a different concrete read set
- **THEN** its retaining owner opens/releases relay operations rather than requiring Relays to inspect the subscription graph

### Requirement: Transport completion remains factual

transport operations SHALL distinguish enqueuing a frame, completing its socket write, and receiving a relay reply. connection and attempt identity SHALL prevent stale completions from changing current work. real and test transports SHALL obey the same asynchronous completion contract.

#### Scenario: No reply after a write
- **WHEN** a socket stops after a write without a confirmed relay answer
- **THEN** the send reports an unconfirmed outcome, not a fabricated refusal or acceptance

#### Scenario: Attributable interruption precedes retry
- **WHEN** connect, write, or receive fails on a retryable attempt
- **THEN** the public operation records that attempt, stage, and cause before close/backoff, independently of retained processed-response facts

#### Scenario: Bidirectional transport backpressure
- **WHEN** either the socket write or incoming delivery channel is blocked
- **THEN** the opposite direction can still progress and close cancels both blocked paths

### Requirement: Ordered acceptance and initial response

incoming events SHALL pass through the shared Events owner. EOSE SHALL remain an actual wire fact, and its attempt-attributed initial-response outcome SHALL be processed only after acceptance work preceding that ordered boundary completes. the acquisition phase SHALL remain independent of that outcome. invalid input and failed storage SHALL have distinguishable outcomes.

#### Scenario: EOSE arrives while acceptance is pending
- **WHEN** a relay sends EOSE before preceding acceptance work completes
- **THEN** the arrival is recorded but the read does not report successfully processed initial response yet

#### Scenario: Store acceptance fails
- **WHEN** preceding acceptance fails or has an uncertain commit
- **THEN** the read settles the processed initial response to its typed failure and does not report a successful empty response merely because EOSE arrived

#### Scenario: Live event follows EOSE
- **WHEN** a later live event's acceptance blocks or fails after EOSE
- **THEN** it neither delays nor changes the processed initial-response result because it follows the ordered boundary

#### Scenario: Reconnect after an unprocessed EOSE
- **WHEN** EOSE arrives with preceding acceptance pending and the connection ends before that acceptance settles
- **THEN** the exact superseded attempt remains distinguishable from the single retained attempt-attributed processed initial response

#### Scenario: Invalid event is rejected
- **WHEN** an incoming event fails protocol verification
- **THEN** it is not inserted into Events or query values, and its rejection is not confused with a storage failure

### Requirement: Explicit attempt-scoped authentication

authentication SHALL use explicitly supplied consent and signing access through the existing binding. NIP-42 events SHALL stay outside ordinary publication and event acceptance. replies from superseded connections or challenges SHALL not authorize current work.

the current AUTH event identity SHALL be established before its frame can be transmitted. acknowledgement correctness SHALL NOT depend on socket-write notification winning a scheduler race or on positive network round-trip time.

#### Scenario: Stale signing result
- **WHEN** an authentication signature arrives after its connection or challenge was replaced
- **THEN** it is discarded rather than used on the new attempt

#### Scenario: Authentication-required read resumes after acknowledgement
- **WHEN** a relay closes a REQ as authentication-required while explicitly allowed signing or AUTH acknowledgement is pending
- **THEN** the read waits for the positive `OK` naming the current AUTH event and resends its retained REQ without treating AUTH socket-write completion as acceptance

#### Scenario: Authentication-required send resumes after acknowledgement
- **WHEN** a relay rejects an EVENT as authentication-required during allowed negotiation
- **THEN** a positive current AUTH `OK` causes the exact EVENT to be resent and only the EVENT's later `OK` decides acceptance or refusal

#### Scenario: Superseded or refused acknowledgement
- **WHEN** an AUTH `OK` names a superseded challenge or negatively acknowledges the current AUTH event
- **THEN** the superseded acknowledgement is ignored and the current remote refusal remains distinct from local policy or signing failure

### Requirement: Readable retained relay documents

relay-document consumers SHALL obtain current document results and await changes through a public retained observation, without inspecting connection internals. missing, failed and successful fetch results SHALL remain distinguishable.

#### Scenario: Relay author lookup
- **WHEN** a query needs the relay's document-author declaration
- **THEN** it can retain the document operation and observe its factual result without a shared relay mutex

### Requirement: Terminal send state survives durable recording failure

the durable-delivery attachment SHALL retain each send outcome until its existing delivery-record operation confirms commitment. relay work SHALL not retire publication intent. an unrecorded in-memory outcome SHALL not be described as crash-durable.

#### Scenario: ACK precedes store failure
- **WHEN** the relay accepts an event but the delivery record cannot commit
- **THEN** the retained handle still reports acceptance and is not released as successfully recorded

#### Scenario: Destination commit precedes sending
- **WHEN** the publication integration is about to create a send
- **THEN** its existing durable destination/candidate admission must already have succeeded

### Requirement: Autonomous progress without polling or lock-held I/O

protocol progress SHALL be driven by I/O readiness, notifications and actual protocol/backoff deadlines. I/O, signing and store work SHALL not execute under owner state locks. a blocked acceptance on one connection SHALL not by itself prevent unrelated connections from progressing.

#### Scenario: Independent connections
- **WHEN** one connection's event acceptance is delayed
- **THEN** another connection can process its own protocol activity while ordering on the first remains intact

### Requirement: Remove the public pumping path

migrated callers SHALL retain operations and observe their state instead of draining effects, advancing relay clocks or injecting connection completions. the removed path SHALL not remain as a compatibility mode.

#### Scenario: Application integration
- **WHEN** an app subscribes and publishes through assembled Fava
- **THEN** it supplies no manual relay driver, while durable delivery recording still occurs through the existing publication operation
