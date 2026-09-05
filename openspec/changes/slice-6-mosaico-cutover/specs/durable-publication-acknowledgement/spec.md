## Purpose

Define what the product promises a caller when it publishes: which account acted, when the work became durable, and what an acknowledgement is allowed to claim about the relay.

## ADDED Requirements

### Requirement: Every publication names its exact account
The product SHALL name the exact session or backend account for every publication it creates rather than relying on whichever account is current. Naming an account for one publication SHALL NOT change which account is current.

#### Scenario: Two sessions publish concurrently
- **WHEN** two sessions publish at the same time
- **THEN** each event is signed by its own named account and neither changes the current account

#### Scenario: An already signed event is published
- **WHEN** the product publishes an event that already carries a valid signature
- **THEN** the event is accepted unchanged, no signer is invoked, and its author and id are preserved exactly

### Requirement: Acceptance is durable before it is reported
A publication call SHALL return acceptance only after the accepted intent, its named account or fixed author, and its exact destination are durable. Dropping the returned handle SHALL NOT cancel the durable publication.

#### Scenario: A publication is accepted
- **WHEN** a publication call returns acceptance
- **THEN** the accepted intent survives an immediate process restart and resumes from its durable state

#### Scenario: The caller drops its handle
- **WHEN** the caller drops the handle a publication returned
- **THEN** the durable publication continues toward its destination

### Requirement: Acknowledgement reports only exact relay acceptance
A request that promises relay acknowledgement SHALL wait for the publication's terminal level and SHALL report success only from acceptance by every destination in its fixed set, or from the exact accepted delivery for the destination it names. Relay silence, connection loss, a result naming another relay, or a result naming another event id SHALL NOT settle it.

#### Scenario: The relay accepts the event
- **WHEN** the configured relay accepts the published event
- **THEN** the request reports success together with that relay, event id and exact outcome

#### Scenario: The relay refuses the event
- **WHEN** the configured relay refuses the published event
- **THEN** the request reports that exact refusal and does not report success

#### Scenario: The relay stays silent
- **WHEN** the configured relay neither accepts nor refuses the event
- **THEN** the request remains unsettled and reports neither success nor failure

#### Scenario: A result names another relay or event
- **WHEN** a result arrives qualified by a relay or event id other than the publication's own
- **THEN** it settles nothing

### Requirement: Upload authorization signs without publishing
Authorization for a media upload SHALL be produced by direct signing with the named account. It SHALL create no publication, no accepted event and no relay work.

#### Scenario: The product authorizes an upload
- **WHEN** the product signs an upload authorization
- **THEN** the caller receives the signed authorization and no publication, accepted event or relay work exists as a result
