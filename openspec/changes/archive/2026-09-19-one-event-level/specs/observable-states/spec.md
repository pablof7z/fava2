## MODIFIED Requirements

### Requirement: A publication shows its event, destinations, and relay answers
A publication SHALL expose one Event from admission. Its author, `created_at`,
id, kind, tags and content SHALL be final. Its signature SHALL be all zero while
signing remains and SHALL become the real signature when signing succeeds. An
input Event with a nonzero signature SHALL keep its supplied Event unchanged;
an all-zero input Event SHALL use the same signing path as a builder. The Event
input SHALL be named `EventInput::Event`, with no `Signed` alias. A builder or
all-zero Event without a configured signer SHALL not be admitted. The signer's
returned Event SHALL replace the all-zero form only when its author, id and body
match. There SHALL be no separate unsigned value, projected value or optional
event created later.

A publication SHALL also expose an error if signing or event acceptance failed,
every destination relay, and each `Accepted` or `Refused` answer actually
received from a destination relay with the relay's message. Signing failure,
acceptance failure, acceptance, terminal delivery and stopping SHALL change
those publication facts without removing or replacing its Event. A destination
with no answer SHALL be understood as waiting; waiting SHALL NOT be stored as a
separate state. A relay answer SHALL NOT repeat the relay URL or the
publication's immutable event id inside its map value. The Event, destinations,
answers, errors and stopped fact SHALL survive restart.

#### Scenario: Event exists before signing
- **WHEN** an EventBuilder is admitted while its signer is unavailable
- **THEN** the publication exposes its final Event with an all-zero signature

#### Scenario: No signer means no publication
- **WHEN** a builder or all-zero Event names an author with no configured signer
- **THEN** publication admission fails and no publication state is created

#### Scenario: Signing changes only the signature
- **WHEN** that builder is signed
- **THEN** the publication exposes the same Event id and body with the real signature

#### Scenario: Failure retains the event
- **WHEN** signing or event acceptance fails
- **THEN** the publication exposes the error and continues exposing the same Event

#### Scenario: Stop retains the event
- **WHEN** a publication is stopped
- **THEN** its work ends and it continues exposing the same Event, destinations and received answers

#### Scenario: Dropped connection during delivery
- **WHEN** the connection to destination relay R dies after the EVENT was written and before R answers
- **THEN** R remains a destination with no answer, and sending resumes after reconnecting unless the publication was stopped

#### Scenario: Refusal survives a restart
- **WHEN** relay R refuses a publication's event with `blocked: spam` and Fava restarts
- **THEN** R remains a destination and its answer remains `Refused` with `blocked: spam`

#### Scenario: Every destination answers
- **WHEN** every destination relay has answered Accepted or Refused
- **THEN** the publication is terminal, derived from the complete destination set and answer map

#### Scenario: Storage failure
- **WHEN** the publication store fails to save
- **THEN** the call that needed the write returns the error; no separate owner-condition state exists
