## RENAMED Requirements

### Requirement: A REQ hands what the relay sends to the event cache
- FROM: `A REQ streams what the relay sends`
- TO: `A REQ hands what the relay sends to the event cache`

## MODIFIED Requirements

### Requirement: A REQ hands what the relay sends to the event cache
A REQ SHALL forward to the event cache every event the relay sends for it, in the order the relay sent them. The event cache SHALL process each forwarded event as it sees fit; whether an event is stored, visible, or discarded is the event cache's decision, and is specified by the event cache, not by the REQ. A REQ SHALL NOT yield events; consumers SHALL read events from the event cache. A REQ SHALL yield only the relay's `EOSE` and the relay's `CLOSED` with its message, after which the REQ ends. `EOSE` SHALL be yielded only after every event the relay sent before it has been forwarded, so nothing from that REQ reaches a reader of the event cache later than the REQ's `EOSE`. An `EOSE` or `CLOSED` the relay sent on a connection SHALL NOT be yielded, or change any REQ's state, once that connection has dropped. A REQ SHALL NOT report connection steps.

#### Scenario: Events then EOSE
- **WHEN** a relay answers a REQ with events A and B, then `EOSE`
- **THEN** the event cache has received A and B when the REQ yields EOSE, and the REQ yields nothing else

#### Scenario: Relay closes the REQ
- **WHEN** the relay answers `CLOSED` with the message `restricted: members only`
- **THEN** the REQ yields Closed with that message and ends

#### Scenario: Relay requires authentication
- **WHEN** the relay closes a REQ with an `auth-required:` message and fava can authenticate
- **THEN** fava authenticates and sends the REQ again, and the REQ does not yield Closed

#### Scenario: Relay challenges without refusing
- **WHEN** a relay sends an AUTH challenge and fava's policy agrees to authenticate
- **THEN** fava authenticates, and sends every open REQ again so that events withheld from the unauthenticated connection are forwarded

#### Scenario: Connection drops and returns
- **WHEN** the connection drops while a REQ is open and the relay later reconnects
- **THEN** the REQ is sent again on the new connection, the relay's events are forwarded, and the REQ yields the new `EOSE`

#### Scenario: Reading what a relay already sent
- **WHEN** a REQ is made on a relay where a REQ with the same filters is open and has already sent `EOSE`
- **THEN** the new consumer reads the events the relay already sent from the event cache, and the new REQ yields `EOSE`

#### Scenario: A reply from a dropped connection
- **WHEN** a relay sends event A then `EOSE` for a REQ, the connection drops while A is still being forwarded to the cache, and the relay reconnects before that finishes
- **THEN** A is forwarded to the cache, the REQ does not yield that `EOSE`, and yields EOSE only once the relay sends `EOSE` on the new connection

#### Scenario: A reply handled while reconnecting
- **WHEN** a relay sends event A then `EOSE` for a REQ, the connection drops, and A has been forwarded to the cache before the relay reconnects
- **THEN** the REQ does not yield that `EOSE` while disconnected, and yields EOSE only once the relay sends `EOSE` on the new connection

#### Scenario: Many REQs on one relay subscription
- **WHEN** 1,000 REQs hold one relay subscription and the relay sends an event on it
- **THEN** the event is forwarded to the event cache once

### Requirement: Search asks the relay's NIP-50 search
A relay handle SHALL offer search: a REQ whose filters carry the given NIP-50 search text. Every result the relay sends SHALL be forwarded to the event cache, including results a local text match would not select, and the search SHALL record that each result answered that search on that relay. The search SHALL give its results from the event cache, as the events that answered it, without applying a local text match of its own.

#### Scenario: Relay ranks its own results
- **WHEN** an app searches a relay for `nostr clients` and the relay returns an event whose content does not contain that text
- **THEN** the search gives that event

## ADDED Requirements

### Requirement: Search asks the relay's NIP-50 search
A relay handle SHALL offer search: a REQ whose filters carry the given NIP-50 search text. Every result the relay sends SHALL be forwarded to the event cache, including results a local text match would not select, and the search SHALL record that each result answered that search on that relay. The search SHALL give its results from the event cache, as the events that answered it, without applying a local text match of its own.

#### Scenario: Relay ranks its own results
- **WHEN** an app searches a relay for `nostr clients` and the relay returns an event whose content does not contain that text
- **THEN** the search gives that event

## MODIFIED Requirements

### Requirement: REQs combine only while they wait to be sent
Each relay SHALL have one deadline for its pending relay subscriptions, set 5 milliseconds after the first REQ that made one pending and not moved by later REQs. Its pending relay subscriptions SHALL be written once the connection is ready and that deadline has passed. Until it is written, a pending relay subscription SHALL absorb what is left of a new REQ's filter when they are equal in every field except the values of one set field, taking the union of those values. Filters with `limit` or `search` SHALL combine only with an equal filter. A relay subscription whose last REQ is dropped before it is written SHALL NOT be written. Events the relay sends on a written relay subscription SHALL be forwarded to the event cache whatever they match; the cache decides what to do with them.

#### Scenario: Two profiles at once
- **WHEN** REQs for Alice's profile and for Bob's profile are made on a connected relay within one millisecond
- **THEN** one REQ for kind 0 by Alice and Bob is written

#### Scenario: A pending REQ takes the new values
- **WHEN** a REQ for `ids: [A, B]` is made, and before it is written a REQ for `ids: [A, B, C]` is made
- **THEN** one REQ for `ids: [A, B, C]` is written
- **AND** when the relay sends C on it, C is in the event cache

#### Scenario: Dropped before it is sent
- **WHEN** a REQ is made and dropped before 5 milliseconds have passed
- **THEN** nothing is written to the relay

#### Scenario: Made while disconnected
- **WHEN** REQs for Alice's and Bob's notes are made while the relay is connecting
- **THEN** one REQ for both authors is written once the connection is ready and 5 milliseconds have passed since the first of them
