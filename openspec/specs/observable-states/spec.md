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
### Requirement: A caller can stop a publication
A publication handle SHALL offer `stop()`, which stops that publication. Every
send for which no relay answer exists SHALL end and release its relay demand. No
new signing, route, or send work SHALL start for it. Its destination URLs and
existing relay answers SHALL remain unchanged; an unanswered destination SHALL
remain represented only by the absence of an answer. Nothing SHALL be rolled
back, resent, retried, or fabricated. Retained `routing` SHALL distinguish an
open routed destination set from a fixed set. A publication SHALL be terminal
only when its destination set is closed by `!routing || stopped` and it is
stopped, its event failed, or every destination has answered. A stopped
publication SHALL be terminal, retain its Event in the public event level, and
still be stopped after restart. Calling `stop()` again SHALL change nothing. A
failed or shut-down owner SHALL be returned as the error.

#### Scenario: One relay answered, two had not
- **WHEN** a publication to three relays has one accepted answer and is stopped
- **THEN** it keeps all three destinations and the one accepted answer
- **AND** the two unanswered destinations receive no further send and it is terminal

#### Scenario: Stopped before signing
- **WHEN** a publication awaiting its signer is stopped
- **THEN** it never sends and is terminal
- **AND** its all-zero-signature Event remains current in the public event level

#### Scenario: Stopped routed publication
- **WHEN** routing learns another relay after a routed publication is stopped
- **THEN** that destination is not added and the stopped route retains no demand

#### Scenario: A relay answers after stop
- **WHEN** a relay answers after stop ended its send task
- **THEN** no answer is recorded and the destination remains unanswered

#### Scenario: Restart
- **WHEN** a stopped publication is reopened
- **THEN** it remains terminal with the same destinations and answers and sends nothing

### Requirement: A publication has one change signal for its own changes, and it ends when the owner stops
A publication handle SHALL offer exactly one way to wait for its own retained
state to change and SHALL NOT expose a raw change channel. The wait SHALL report
true for an unreported change to that publication and false after the owner has
stopped once the handle has reported its final state. A change to another
publication SHALL NOT end the wait. Each cloned handle SHALL track its own last
reported revision. Owner stop SHALL wake waiters, and a committed change SHALL not
be hidden by a later owner failure.

#### Scenario: Store failure while waiting
- **WHEN** the store fails while a caller waits and no publication change is pending
- **THEN** the wait ends and reports false

#### Scenario: Committed answer before failure
- **WHEN** a relay answer commits and another operation then fails the owner
- **THEN** the first wait reports true and the answer is readable
- **AND** the next wait reports false

#### Scenario: Another publication changes
- **WHEN** publication B changes while a caller waits on publication A
- **THEN** A's wait does not end

#### Scenario: Two clones
- **WHEN** two clones wait and their publication changes
- **THEN** both report true without consuming the other's report
