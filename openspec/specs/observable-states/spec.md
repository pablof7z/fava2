# observable-states Specification

## Purpose
Report only what a caller acts on for signing requests and publications, keeping signing steps and owner internals private.

## Requirements

### Requirement: A signing request is waiting, signed or failed
An Accounts signing request SHALL give nothing while it waits for the signer or signs, then either the signed event or the signing error.

#### Scenario: Signer arrives later
- **WHEN** a signing request is made for Bob while Bob's signer is unavailable
- **THEN** it gives nothing until Bob's signer is added, and then gives the signed event

### Requirement: A publication shows its event and its deliveries
A publication SHALL expose its signed event once it exists, an error if signing or the event failed, and for each destination relay a delivery that is `Waiting`, `Accepted` with the relay's message, or `Refused` with the relay's message. A delivery SHALL stay `Waiting` until its relay accepts or refuses the event. Deliveries and their messages SHALL survive a restart.

#### Scenario: Dropped connection during delivery
- **WHEN** the connection to a destination relay dies after the EVENT was written
- **THEN** the delivery stays `Waiting` and becomes `Accepted` or `Refused` once the relay answers after reconnecting

#### Scenario: Refusal survives a restart
- **WHEN** a relay refuses a publication's event with `blocked: spam` and fava restarts
- **THEN** the delivery to that relay is still `Refused` with `blocked: spam`

#### Scenario: Storage failure
- **WHEN** the publication store fails to save
- **THEN** the call that needed the write returns the error; no separate owner-condition state exists
