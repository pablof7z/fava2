## ADDED Requirements

### Requirement: A REQ reports its current execution state
A REQ SHALL give its current execution state as one live value that can be read at any moment and that tells its readers whenever it changes. The state SHALL be exactly one of:

- **WaitingRelay**: a relay subscription the REQ holds is not written on the relay's current open connection — the relay is not connected, the pending deadline has not passed, or the connection dropped and the REQ has not been written again;
- **Asked**: every relay subscription the REQ holds is written on the relay's current open connection and not all of them have sent `EOSE` on it;
- **Eosed**: every relay subscription the REQ holds has sent `EOSE` on the relay's current open connection;
- **Closed**: the relay closed a relay subscription the REQ holds, with the relay's message.

The relay SHALL own this state and derive it from the relay subscriptions the REQ holds and the connection they are written on. Learning the state SHALL NOT require having observed the transition into it: a reader that arrives at any later moment SHALL read the same truth. A reader that is woken SHALL read the current state; intermediate states it did not wake for SHALL NOT be guaranteed to be readable individually. `Closed` SHALL be terminal: the state SHALL NOT change again, and the REQ SHALL hold no relay subscription after it. A `CLOSED` whose message fava answers with NIP-42 authentication SHALL NOT be reported as `Closed`. Reading or holding the state SHALL NOT demand the relay's connection beyond the demand the REQ already creates, and SHALL NOT change which relay subscriptions the REQ holds. The state value SHALL close when the REQ is dropped or the relay shuts down.

#### Scenario: Reading a REQ made while the relay is offline
- **WHEN** a REQ is made on a relay that is not connected
- **THEN** its state reads WaitingRelay
- **AND** reads Asked once the relay connects and the REQ has been written

#### Scenario: Waiting for the pending deadline
- **WHEN** a REQ is made on a connected relay and the 5 millisecond deadline for its pending relay subscription has not passed
- **THEN** its state reads WaitingRelay, and reads Asked once the REQ has been written

#### Scenario: Reading a REQ nobody watched
- **WHEN** a relay answers a REQ with `EOSE` and nothing reads that REQ's state until afterwards
- **THEN** the state reads Eosed

#### Scenario: Reading a REQ that was closed while unwatched
- **WHEN** a relay closes a REQ with `restricted: members only` and nothing reads that REQ's state until afterwards
- **THEN** the state reads Closed with that message and never changes again

#### Scenario: One relay subscription is still pending
- **WHEN** a REQ holds a written relay subscription that has sent `EOSE` and a relay subscription that has not been written yet
- **THEN** its state reads WaitingRelay

#### Scenario: A held relay subscription has not answered
- **WHEN** a REQ holds two written relay subscriptions and only one has sent `EOSE`
- **THEN** its state reads Asked, and reads Eosed once the second sends `EOSE`

#### Scenario: Connection drops after EOSE
- **WHEN** a REQ reads Eosed and the relay's connection drops
- **THEN** its state reads WaitingRelay
- **AND** reads Asked once the relay reconnects and the REQ has been written again, and Eosed again once the relay answers `EOSE`

#### Scenario: A change wakes a reader
- **WHEN** a reader awaits a change of a REQ whose state reads Asked, and the relay then sends `EOSE`
- **THEN** the reader is woken and reads Eosed

#### Scenario: EOSE and CLOSED arrive before the reader wakes
- **WHEN** a relay sends `EOSE` and then `CLOSED` with `rate-limited: slow down` for a REQ before the reader awaiting its changes runs
- **THEN** the reader reads Closed with that message

#### Scenario: Authentication is answered instead of closing
- **WHEN** the relay closes a REQ with an `auth-required:` message and fava can authenticate
- **THEN** the REQ's state does not read Closed, and reads Eosed once the re-sent REQ is answered with `EOSE`

#### Scenario: A REQ made on a relay that has shut down
- **WHEN** a REQ is made on a relay that has already shut down
- **THEN** its state value is closed

#### Scenario: The relay shuts down while the REQ is open
- **WHEN** a relay shuts down while a REQ on it reads Asked
- **THEN** that REQ's state value closes

## MODIFIED Requirements

### Requirement: A REQ hands what the relay sends to the event cache
A REQ SHALL hand every event the relay sends for it directly to the app's one event owner, in the order the relay sent them. Events queued together from one relay subscription SHALL be handed over as one batch carrying that relay source once. No relay-specific cache, acceptor, or event-store interface SHALL exist. Whether an event is stored, visible, or discarded is solely the event owner's decision. A REQ SHALL NOT yield events, and SHALL NOT yield items of any kind; consumers SHALL read events from the event owner and read what the relay answered from the REQ's current state. The relay's `EOSE` and the relay's `CLOSED` with its message SHALL reach consumers only as that state. The state SHALL read Eosed only after every event the relay sent before that `EOSE` has been processed by the event owner. An `EOSE` or `CLOSED` the relay sent on a connection SHALL NOT change any REQ's state once that connection has dropped. A REQ SHALL NOT report connection steps.

#### Scenario: Events then EOSE
- **WHEN** a relay answers a REQ with events A and B, then `EOSE`
- **THEN** the event owner has processed the A/B batch from that relay by the time the REQ's state reads Eosed, and the REQ reports no event of its own

#### Scenario: Many REQs on one relay subscription
- **WHEN** 1,000 REQs hold one relay subscription and the relay sends an event on it
- **THEN** the event is handed to the event owner once

#### Scenario: Relay closes the REQ
- **WHEN** the relay answers `CLOSED` with the message `restricted: members only`
- **THEN** the REQ's state reads Closed with that message and never changes again

#### Scenario: Relay requires authentication
- **WHEN** the relay closes a REQ with an `auth-required:` message and fava can authenticate
- **THEN** fava authenticates and sends the REQ again, and the REQ's state does not read Closed

#### Scenario: Relay challenges without refusing
- **WHEN** a relay sends an AUTH challenge and fava's policy agrees to authenticate
- **THEN** fava authenticates and sends every open REQ again so events withheld from the unauthenticated connection are processed

#### Scenario: Connection drops and returns
- **WHEN** the connection drops while a REQ is open and the relay later reconnects
- **THEN** the REQ is sent again on the new connection, the relay's events are processed, and the REQ's state reads Eosed again once the relay answers `EOSE`

#### Scenario: Reading what a relay already sent
- **WHEN** a REQ is made on a relay where a REQ with the same filters is open and has already sent `EOSE`
- **THEN** the new consumer reads the events the relay already sent from the event owner, and the new REQ's state reads Eosed

#### Scenario: A reply from a dropped connection
- **WHEN** a relay sends event A then `EOSE` for a REQ, the connection drops while A is still being processed, and the relay reconnects before that finishes
- **THEN** A finishes through the one event owner, that `EOSE` does not make the REQ's state read Eosed, and the state reads Eosed only after the relay sends `EOSE` on the new connection

#### Scenario: A reply handled while reconnecting
- **WHEN** a relay sends event A then `EOSE` for a REQ, the connection drops, and A has been processed before the relay reconnects
- **THEN** the REQ's state does not read Eosed while disconnected, and reads Eosed only once the relay sends `EOSE` on the new connection

### Requirement: A relay subscription stays open while a REQ holds it
A REQ SHALL hold its relay subscriptions until it is dropped or its state reads Closed. When the last REQ holding a written relay subscription lets go, fava SHALL write `CLOSE` for it. A REQ's state SHALL read Eosed when every relay subscription it holds has sent `EOSE` on the relay's current connection, counting relay subscriptions that sent it before the REQ was made. When the relay closes a relay subscription, every REQ holding it SHALL read Closed with the relay's message and hold nothing further, and the relay subscriptions only those REQs held SHALL be closed.

#### Scenario: Shared until the last one leaves
- **WHEN** two REQs hold one relay subscription and the first is dropped
- **THEN** nothing is written, and `CLOSE` is written when the second is dropped

#### Scenario: EOSE waits for every held relay subscription
- **WHEN** a REQ holds a relay subscription that has sent EOSE and one that has not
- **THEN** its state reads Eosed only once the second sends EOSE

#### Scenario: A CLOSED on a shared relay subscription
- **WHEN** a REQ for `ids: [A, B]` is written, a REQ for `ids: [B, C]` is made after that and written as `ids: [C]`, so both hold the relay subscription for `ids: [A, B]`, and the relay closes it with `rate-limited: slow down`
- **THEN** both REQs' states read Closed with that message, and `CLOSE` is written for the relay subscription for `ids: [C]`
