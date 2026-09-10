## Purpose

Extend Accounts with observable wait-and-sign requests for publications, authentication and other callers without embedding their workflows.

## ADDED Requirements

### Requirement: A signing request fixes its event and author
Accounts SHALL own the wait-and-sign operation and return an observable request handle. The request SHALL identify the unsigned event and exact signing author and report the corresponding signed event or rejection/failure. Signing SHALL NOT publish the event, persist publication intent, select routes or authenticate a connection.

#### Scenario: Signature-only consumer
- **WHEN** a caller requests a signature for an event as Bob
- **THEN** it observes a signed event for that exact input or a rejection/failure
- **AND** no publication, relay operation or authentication exchange is created by signing

### Requirement: Missing capability remains waiting
Temporary absence of the required signer SHALL keep the signing request waiting. Signer availability SHALL resume the existing request without caller polling. Changes to ambient account selection SHALL NOT change the request's author.

#### Scenario: Bob's signer arrives later
- **WHEN** a Bob signing request is retained without Bob's signer and Alice becomes the selected account
- **THEN** it remains a Bob request
- **AND** adding Bob's signer allows it to complete without a replacement request

### Requirement: Publication and authentication use the same signing owner
Publication and relay-authentication consumers SHALL use Accounts' same signing-request capability and existing signature validation, without a separate signing owner or crate. Authentication challenge construction, consent and response interpretation SHALL remain the relay consumer's responsibility.

#### Scenario: Authentication signature without publication side effects
- **WHEN** a relay requests a signature for its current permitted authentication challenge
- **THEN** signing produces only the signed artifact
- **AND** the relay validates current relevance before using it, without creating an ordinary publication or accepted application event

### Requirement: Request release and independent progress
Slow signing SHALL NOT block unrelated requests or state observation. Releasing a request SHALL withdraw future work; a late completion SHALL NOT revive a released request or authorize work for a replacement challenge.

#### Scenario: Slow Alice and ready Bob
- **WHEN** Alice's signer is blocked and Bob's independent signing request is satisfiable
- **THEN** Bob completes without waiting for Alice
- **AND** releasing Alice's request prevents a late result from restoring its work
