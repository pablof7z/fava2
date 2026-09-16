## RENAMED Requirements

- FROM: `### Requirement: A save stores a batch of deliveries`
- TO: `### Requirement: A save stores one verified event batch`

## MODIFIED Requirements

### Requirement: A save stores one verified event batch
A store SHALL save an ordered batch of verified events in one transaction, completely or not at all. The call SHALL carry one source that applies to the whole batch. A save of an event the store already holds SHALL record the batch's source. A store SHALL record every source of each event it keeps. A later event in a batch SHALL be able to replace or delete an earlier one.

The store SHALL return one retention result per input, in input order. `Held` and `Dropped` SHALL describe whether that input event is held after every event in the transaction has been applied, not whether an insert happened temporarily. Only the event owner SHALL construct verified events, and only the event owner SHALL call the store.

#### Scenario: A note and its deletion in one batch
- **WHEN** one batch holds Alice's note and, after it, her deletion of that note
- **THEN** the note's result is Dropped, the deletion's result reflects its own final retention, and the note is not returned

#### Scenario: The store fails
- **WHEN** the store fails to write a batch
- **THEN** no event or source from the batch is stored and the caller gets the error

#### Scenario: A copy of a held note
- **WHEN** a store holds verified note N received from relay R and saves a verified N from relay S
- **THEN** it keeps one N whose sources are R and S and reports N Held

## ADDED Requirements

### Requirement: One store contract crosses the event-owner boundary
The event owner SHALL hide the concrete event-store implementation from relay, subscription, publication, and facade types. Store operations SHALL report one store-operation error type that preserves the backend error as its cause. Constructing or opening a concrete store MAY still report its concrete construction error.

#### Scenario: Two store implementations
- **WHEN** two event-store implementations satisfy the store contract
- **THEN** either can be installed into the same event-owner type without changing the types of the relay pool, relay, subscriptions, publications, or app facade

#### Scenario: A backend operation fails
- **WHEN** the installed store fails a save or query with a backend error
- **THEN** the caller receives the common store-operation error and can inspect the backend error as its cause
