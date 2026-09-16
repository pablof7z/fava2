# observable-states Specification

## Purpose
Report only what a caller acts on for signing requests and publications, keeping signing steps and owner internals private.

## Requirements

### Requirement: A signing request is waiting, signed or failed
An Accounts signing request SHALL give nothing while it waits for the signer or signs, then either the signed event or the signing error.

#### Scenario: Signer arrives later
- **WHEN** a signing request is made for Bob while Bob's signer is unavailable
- **THEN** it gives nothing until Bob's signer is added, and then gives the signed event

### Requirement: A publication shows its event, destinations, and relay answers
A publication SHALL expose its one signed event once it exists, an error if signing or event acceptance failed, every destination relay, and each `Accepted` or `Refused` answer actually received from a destination relay with the relay's message. A destination with no answer SHALL be understood as waiting; waiting SHALL NOT be stored as a separate state. A relay answer SHALL NOT repeat the relay URL or the publication's immutable event id inside its map value. Destinations and answers SHALL survive restart.

#### Scenario: Dropped connection during delivery
- **WHEN** the connection to destination relay R dies after the EVENT was written and before R answers
- **THEN** R remains a destination with no answer, and sending resumes after reconnecting

#### Scenario: Refusal survives a restart
- **WHEN** relay R refuses a publication's event with `blocked: spam` and fava restarts
- **THEN** R remains a destination and its answer remains `Refused` with `blocked: spam`

#### Scenario: Every destination answers
- **WHEN** every destination relay has answered Accepted or Refused
- **THEN** the publication is terminal, derived from the complete destination set and answer map

#### Scenario: Storage failure
- **WHEN** the publication store fails to save
- **THEN** the call that needed the write returns the error; no separate owner-condition state exists
