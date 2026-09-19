## ADDED Requirements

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
