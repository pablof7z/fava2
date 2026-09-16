## MODIFIED Requirements

### Requirement: A REQ hands what the relay sends to accepted-event ingest
A REQ SHALL forward every Event the relay sends for it to accepted-event ingest in relay order. It SHALL NOT yield Events; consumers SHALL observe Events through Fava observation.

A REQ SHALL own a current state with these explicit values:

- **WaitingRelay**: the relay is disconnected or the physical request is not yet written;
- **Asked**: every required physical request is written and at least one has not reached EOSE;
- **Eosed**: every required physical request has reached EOSE on the current connection; and
- **Closed(message)**: the relay closed required work and the demand has ended.

The REQ SHALL provide a change wake whose only meaning is to reread that current state. It SHALL move from Eosed to WaitingRelay or Asked when its connection drops. Eosed SHALL become current only after every Event sent before the contributing EOSE messages has completed accepted-event ingest. A reply from a dropped connection SHALL NOT change current state after that connection drops.

#### Scenario: Events then EOSE
- **WHEN** a relay answers a REQ with Events A and B, then EOSE
- **THEN** accepted-event ingest has completed A and B before the REQ state becomes Eosed

#### Scenario: Relay closes the REQ
- **WHEN** the relay answers CLOSED with `restricted: members only`
- **THEN** the REQ state becomes `Closed("restricted: members only")`

#### Scenario: Relay requires authentication
- **WHEN** the relay closes a REQ with an `auth-required:` message and Fava can authenticate
- **THEN** Fava authenticates and sends the REQ again
- **AND** the REQ does not become Closed for that reply

#### Scenario: Relay challenges without refusing
- **WHEN** a relay sends an AUTH challenge and Fava agrees to authenticate
- **THEN** Fava authenticates and sends every open REQ again
- **AND** their states reflect the resent work

#### Scenario: Connection drops and returns
- **WHEN** the connection drops while a REQ is Eosed and later reconnects
- **THEN** the REQ state leaves Eosed until its resent physical requests reach EOSE

#### Scenario: Reading what a relay already sent
- **WHEN** a REQ is made where existing physical work with the same filters has reached EOSE
- **THEN** accepted Events remain available through Fava observation
- **AND** the new REQ state is Eosed without another wire request

#### Scenario: A reply from a dropped connection
- **WHEN** a relay sends Event A then EOSE, the connection drops while A is still entering accepted-event ingest, and the relay reconnects first
- **THEN** A completes ingest
- **AND** the old EOSE does not make the REQ Eosed

#### Scenario: A reply handled while reconnecting
- **WHEN** a relay sends Event A then EOSE, A completes ingest, and the connection drops before the REQ publishes Eosed
- **THEN** the REQ does not become Eosed for the dropped connection

#### Scenario: Many REQs on one relay subscription
- **WHEN** 1,000 REQs hold one physical relay subscription and the relay sends an Event on it
- **THEN** that Event is forwarded to accepted-event ingest once

### Requirement: A REQ asks the relay only for what its open relay subscriptions do not cover
When a REQ is made, each of its filters SHALL be compared with the filters of the relay subscriptions open on that relay, pending or written. A set field is `ids`, `authors`, `kinds` or one single-letter tag. An open filter F SHALL cover a new filter N only as follows:
- If F and N are equal in every field, F covers all of N.
- If neither has `limit`, and F and N are equal in every field except the values of exactly one set field, which both list, F covers the values of that field they share. What is left of N is N with those values removed.
- Otherwise F covers none of N. A field F leaves unconstrained, a different `since` or `until`, or a second differing set field SHALL NOT count as covered.

The comparison SHALL run against open filters oldest first, each on what is left of N. The REQ SHALL hold a reference to every relay subscription that covered some of its filters. Only what is left SHALL be asked of the relay. A filter entirely covered SHALL add references and ask nothing.

#### Scenario: One more liked event
- **WHEN** a REQ for `ids: [A, B]` has been written and reached EOSE, a REQ for `ids: [A, B, C]` is made, and then the first REQ is dropped
- **THEN** the relay is asked only for C and the physical work for A and B stays open
- **AND** the new REQ state becomes Eosed once all physical work it holds has reached EOSE

#### Scenario: Covered by two relay subscriptions
- **WHEN** relay subscriptions for `ids: [A, B]` and `ids: [C]` are open and a REQ for `ids: [B, C, D]` is made
- **THEN** the relay is asked only for D and the REQ holds all three relay subscriptions

#### Scenario: Entirely covered
- **WHEN** a relay subscription for kind 1 by Alice and Bob is Eosed and a REQ for kind 1 by Bob is made
- **THEN** nothing is written and the new REQ state is Eosed

#### Scenario: A broader filter does not cover
- **WHEN** a relay subscription for kind 1 with no authors is open and a REQ for kind 1 by Alice is made
- **THEN** the relay is asked for kind 1 by Alice

#### Scenario: A different time range does not cover
- **WHEN** a relay subscription for kind 1 by Alice with no `since` is open and a REQ for kind 1 by Alice since yesterday is made
- **THEN** the relay is asked for the whole new filter

#### Scenario: Two fields differ
- **WHEN** a relay subscription for kind 1 by Alice is open and a REQ for kinds 1 and 7 by Alice and Bob is made
- **THEN** the relay is asked for the whole new filter

#### Scenario: A limit is covered only by an equal filter
- **WHEN** a relay subscription for kind 1 by Alice and Bob with `limit: 20` is open and a REQ for kind 1 by Alice with `limit: 20` is made
- **THEN** the relay is asked for the whole new filter

### Requirement: A relay subscription stays open while a REQ holds it
A REQ SHALL hold its physical relay subscriptions until the demand is dropped or becomes Closed. When the last REQ holding a written relay subscription releases it, Fava SHALL write CLOSE for it. A REQ SHALL become Eosed when every physical relay subscription it holds has reached EOSE on the current connection, including subscriptions that reached EOSE before the REQ was made. When the relay closes a physical relay subscription, every REQ holding it SHALL become Closed with the relay's message, release physical subscriptions held only for those demands, and stop retaining the relay connection.

#### Scenario: Shared until the last one leaves
- **WHEN** two REQs hold one physical relay subscription and the first is dropped
- **THEN** nothing is written
- **AND** CLOSE is written when the second is dropped

#### Scenario: EOSE waits for every held relay subscription
- **WHEN** a REQ holds one physical relay subscription that is Eosed and one that is Asked
- **THEN** its current state becomes Eosed only once the second reaches EOSE

#### Scenario: A CLOSED on a shared relay subscription
- **WHEN** two REQs share one physical relay subscription and the relay closes it with `rate-limited: slow down`
- **THEN** both REQs become Closed with that message
- **AND** physical subscriptions held only by those REQs are released
