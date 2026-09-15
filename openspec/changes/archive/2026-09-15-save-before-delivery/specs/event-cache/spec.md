## ADDED Requirements

### Requirement: A store says exactly whether it holds an event
A store SHALL answer exactly whether it holds an event id.

#### Scenario: A saved note
- **WHEN** a store saves note N
- **THEN** it answers that it holds N, including after the store file is closed and reopened

#### Scenario: A replaced note
- **WHEN** a store holds Alice's profile from Monday and saves her profile from Tuesday
- **THEN** it answers that it does not hold Monday's profile

#### Scenario: An expired note
- **WHEN** a store holds note N and N's expiration passes by the store's clock
- **THEN** it answers that it does not hold N

#### Scenario: A note never saved
- **WHEN** a store is asked about note M, which it never saved
- **THEN** it answers that it does not hold M

## MODIFIED Requirements

### Requirement: A save stores a batch of deliveries
A store SHALL save a batch of deliveries in one transaction, in order, completely or not at all. Each delivery is an event and its source: a relay, or the app itself. A delivery's event SHALL have been verified unless the store already holds that event. A save of an event the store already holds SHALL record the delivery's source. A store SHALL record every source of each event it keeps. A later event in a batch SHALL be able to replace or delete an earlier one.

#### Scenario: A note and its deletion in one batch
- **WHEN** one batch holds Alice's note and, after it, her deletion of that note
- **THEN** the note is not returned

#### Scenario: The store fails
- **WHEN** the store fails to write a batch
- **THEN** no event of the batch is stored and the caller gets the error

#### Scenario: A copy of a held note
- **WHEN** a store holds note N received from relay R and saves N received from relay S
- **THEN** it keeps one N whose sources are R and S
