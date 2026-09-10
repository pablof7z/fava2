## Purpose

Make durable publications directly consume routing, signing and relay outcomes while keeping ordinary repeated sending simple and preserving reliable progress.

## ADDED Requirements

### Requirement: Publication owns its complete resource lifetime
Each accepted publication SHALL directly retain its required routing, signing and relay publish operations. Durable admission SHALL precede external execution, and local accepted-event validation SHALL precede EVENT sending. Progress SHALL consume actual outcomes for the matching event and relay, not externally chosen delivery-state assignments.

#### Scenario: Unsigned routed publication
- **WHEN** an unsigned publication is durably accepted and routes arrive before its signer is available
- **THEN** destinations can be acquired durably while signing remains waiting
- **AND** signing completion and local acceptance enable its exact relay publishes without facade intervention

#### Scenario: Send ownership before routing migration
- **WHEN** a durably admitted, locally accepted publication receives destinations through the existing routing integration
- **THEN** Publications creates and observes its own relay publish handles
- **AND** no facade delivery worker, exported send-demand list or public delivery-state setter is needed

### Requirement: Relay prerequisites stay inside the relay resource
A retained relay publish SHALL manage connection readiness and permitted authentication without publication-owned retry callbacks. Authentication SHALL be qualified by current session, challenge and permitted identity. A newly satisfied authorization SHALL resume only still-needed blocked operations.

#### Scenario: Authentication-required response
- **WHEN** an EVENT requires authentication and signing capability later satisfies the permitted current challenge
- **THEN** the relay owner resumes the blocked publish and reports its ordinary outcome
- **AND** completed publishes and unrelated reads are not restarted

### Requirement: Repeated publication requires no special delivery semantics
The same event SHALL be publishable to the same relay again using ordinary send and event-ID response handling. The API SHALL NOT promise an independently fresh acknowledgment per local publication. It SHALL NOT require duplicate suppression, historical receipt reuse, shared-flight coordination or dedicated connection isolation for repeated events.

#### Scenario: Repeat after five milliseconds or five days
- **WHEN** a caller publishes the same event again after five milliseconds or five days
- **THEN** ordinary sending and receipt observation suffice, without a duplicate-publication subsystem
- **AND** ordinary active response dispatch still associates the event's answer with waiting callers

### Requirement: Outcome truth and policy belong to Publications
Positive acknowledgment, negative acknowledgment with reason, authentication blockage and lack of confirmation SHALL remain distinguishable from local release and shutdown. Publications SHALL own the durable consequence of these facts. For this ownership migration, the existing stop-after-unconfirmed policy SHALL remain behaviorally unchanged; changing automatic retry policy requires a separate change.

#### Scenario: Connection lost after EVENT submission
- **WHEN** transmission may have occurred but no conclusive acknowledgment is received
- **THEN** the relay reports uncertainty rather than success or rejection
- **AND** Publications applies the existing stopping policy itself, with no facade translation and no automatic resend caused by an unrelated wake
- **AND** the original relay outcome remains readable even when the durable delivery is stopped; this does not require new persisted reason fields

### Requirement: Durable results survive reconstruction without retained I/O
Existing durable publication data SHALL remain readable. Committed delivery results SHALL survive restart. Shutdown and release of observation handles SHALL NOT fabricate abandonment, and dropping a publication observation SHALL NOT cancel its durable intent.

#### Scenario: Accepted result persisted before restart
- **WHEN** a relay acceptance is recorded and the owners are restarted
- **THEN** that delivery remains accepted without a new send
- **AND** waiting durable work can reconstruct its retained dependencies

#### Scenario: Recording fails after receipt
- **WHEN** a receipt is observed but persistence fails or its commit is indeterminate
- **THEN** the owner exposes the storage failure rather than claiming durable success
- **AND** ending active connection demand does not erase the still-readable receipt or retain I/O merely to preserve it

### Requirement: Destination persistence contains no router taxonomy
Publications SHALL persist selected relay destinations without router identities, reason enums or ordinary/fallback classifications. Existing stored records SHALL remain readable; removing legacy reason metadata SHALL preserve intent, relay sets, event identities and delivery states. New writes SHALL omit that metadata.

#### Scenario: Old reason-bearing record is reopened
- **WHEN** a stored publication includes destination reason codes from the previous format
- **THEN** the decoder accepts and discards those reason fields without interpreting router kinds
- **AND** the next ordinary commit and reopen preserve the publication's destinations and progress without resending accepted deliveries or reviving stopped ones

#### Scenario: Reason-free record and failed write
- **WHEN** a new-format publication has no reason fields or a rewrite commit fails
- **THEN** missing reason fields are valid and the existing store failure/indeterminate outcome remains truthful
- **AND** no startup reset or success claim hides a failed commit
