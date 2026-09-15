# relay-access Specification

## Purpose
Give apps and fava's own crates one handle per relay, where holding the handle is the demand for that relay's connection, and every NIP-01 verb on it reports what the relay actually said.

## Requirements

### Requirement: Holding a relay handle is the demand for that relay
The relay pool SHALL return a relay handle for a relay URL. While a handle, or any REQ, count, send or notice stream made from one, is alive, the pool SHALL keep that relay connected: connecting if needed and reconnecting after a drop. When the last of them is gone, the pool SHALL close the relay's connection. Handles for the same URL SHALL share one relay.

#### Scenario: Asking for a disconnected relay
- **WHEN** an app gets the handle for a relay that is not connected
- **THEN** the pool starts connecting to it

#### Scenario: A REQ outlives its handle
- **WHEN** an app makes a REQ from a relay handle and then drops the handle
- **THEN** the relay stays connected for as long as the REQ is alive

#### Scenario: Last user goes away
- **WHEN** the last handle for a relay is dropped and nothing made from it is alive
- **THEN** the relay's connection is closed

### Requirement: A relay handle says whether the relay is connected
A relay handle SHALL give a live value that is true while the relay's connection is open and false otherwise.

#### Scenario: Connection drops
- **WHEN** the connection to a connected relay drops
- **THEN** the handle's connected value becomes false, and true again once the relay reconnects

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

### Requirement: A REQ asks the relay only for what its open relay subscriptions do not cover
When a REQ is made, each of its filters SHALL be compared with the filters of the relay subscriptions open on that relay, pending or written. A set field is `ids`, `authors`, `kinds` or one single-letter tag. An open filter F SHALL cover a new filter N only as follows:
- If F and N are equal in every field, F covers all of N.
- If neither has `limit` or `search`, and F and N are equal in every field except the values of exactly one set field, which both list, F covers the values of that field they share. What is left of N is N with those values removed.
- Otherwise F covers none of N. A field F leaves unconstrained, a different `since` or `until`, or a second differing set field SHALL NOT count as covered.

The comparison SHALL run against open filters oldest first, each on what is left of N. The REQ SHALL hold a reference to every relay subscription that covered some of its filters. Only what is left SHALL be asked of the relay. A filter entirely covered SHALL add references and ask nothing.

#### Scenario: One more liked event
- **WHEN** a REQ for `ids: [A, B]` has been written and its relay subscription has sent EOSE, a REQ for `ids: [A, B, C]` is made on the same relay, and then the REQ for `ids: [A, B]` is dropped
- **THEN** the relay is asked only for C, and the relay subscription for A and B stays open
- **AND** the new REQ yields EOSE once both relay subscriptions have sent EOSE

#### Scenario: Covered by two relay subscriptions
- **WHEN** relay subscriptions for `ids: [A, B]` and `ids: [C]` were written one after another and are open, and a REQ for `ids: [B, C, D]` is made
- **THEN** the relay is asked only for `ids: [D]`, and the REQ holds all three relay subscriptions

#### Scenario: Entirely covered
- **WHEN** a relay subscription for kind 1 by Alice and Bob is open and has sent EOSE, and a REQ for kind 1 by Bob is made
- **THEN** nothing is written to the relay, and the REQ yields EOSE at once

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

### Requirement: A sent relay subscription is never replaced
Once a relay subscription has been written, its filters SHALL NOT change. It SHALL NOT be merged with another relay subscription, narrowed, or closed to be replaced. After a reconnect or a successful AUTH it SHALL be written again under its id with the same filters.

#### Scenario: Two answered REQs of one shape
- **WHEN** relay subscriptions for kind 0 by Alice and for kind 0 by Bob were written separately and both have sent EOSE
- **THEN** nothing more is written to the relay while both are held

#### Scenario: Fifty additions
- **WHEN** a REQ for one author's notes is replaced fifty times by a REQ adding one more author, each made before the previous one is dropped and each answered with EOSE
- **THEN** each new REQ asks the relay only for the added author, no relay subscription is closed or written again, and every author's note is in the event cache

### Requirement: A relay subscription stays open while a REQ holds it
A REQ SHALL hold its relay subscriptions until it is dropped or ends. When the last REQ holding a written relay subscription lets go, fava SHALL write `CLOSE` for it. A REQ SHALL yield `EOSE` once, on each connection, when every relay subscription it holds has sent `EOSE` on that connection, counting relay subscriptions that sent it before the REQ was made. When the relay closes a relay subscription, every REQ holding it SHALL yield Closed with the relay's message and end, and the relay subscriptions only those REQs held SHALL be closed.

#### Scenario: Shared until the last one leaves
- **WHEN** two REQs hold one relay subscription and the first is dropped
- **THEN** nothing is written, and `CLOSE` is written when the second is dropped

#### Scenario: EOSE waits for every held relay subscription
- **WHEN** a REQ holds a relay subscription that has sent EOSE and one that has not
- **THEN** it yields EOSE only once the second sends EOSE

#### Scenario: A CLOSED on a shared relay subscription
- **WHEN** a REQ for `ids: [A, B]` is written, a REQ for `ids: [B, C]` is made after that and written as `ids: [C]`, so both hold the relay subscription for `ids: [A, B]`, and the relay closes it with `rate-limited: slow down`
- **THEN** both REQs yield Closed with that message and end, and `CLOSE` is written for the relay subscription for `ids: [C]`

### Requirement: Count asks the relay's NIP-45 count
A relay handle SHALL offer count for filters, giving the relay's count and whether the relay marked it approximate, or the relay's `CLOSED` message. If the connection drops before the answer, the count SHALL be asked again when the relay reconnects. If no answer arrives within the reply timeout, it SHALL give an error saying no answer arrived.

#### Scenario: Relay counts
- **WHEN** an app counts kind-7 events tagging event X and the relay answers `{"count": 12}`
- **THEN** the count gives 12, not approximate

#### Scenario: Relay does not answer COUNT
- **WHEN** a relay never answers a COUNT
- **THEN** after the reply timeout the count gives an error saying no answer arrived

### Requirement: A send settles only on the relay's answer
Sending an event SHALL settle only when the relay answers `OK`: accepted, or refused, each with the relay's message. While the send is alive it SHALL NOT settle for any other reason.

#### Scenario: Connection dies after the event was written
- **WHEN** the EVENT was written and the connection dies before the relay answered
- **THEN** the send stays unsettled and the same EVENT is written again when the relay reconnects

#### Scenario: Relay never answers
- **WHEN** the EVENT was written and no answer arrives within the reply timeout
- **THEN** the send stays unsettled and the EVENT is written again

#### Scenario: Relay refuses
- **WHEN** the relay answers `OK` false with `blocked: spam`
- **THEN** the send is refused with `blocked: spam`

#### Scenario: Authentication cannot be completed
- **WHEN** the relay answers `auth-required:` and fava's policy declines to authenticate, signing fails, or the relay rejects the AUTH
- **THEN** the send is refused with the relay's message

### Requirement: A relay handle gives the relay's NIP-11 document
A relay handle SHALL give the relay's NIP-11 document as a live value: nothing while it is first being fetched, then the document or the reason it could not be fetched, including when the relay serves none. The document SHALL be fetched when first asked for and again each time the relay connects anew, and never on a timer. A later fetch that cannot reach the relay SHALL keep the document already fetched. Holding the document SHALL NOT keep the relay connected. No other crate SHALL fetch or define NIP-11 documents.

#### Scenario: Relay without a document
- **WHEN** a relay serves no NIP-11 document
- **THEN** its handle gives the reason instead of a document

#### Scenario: Key changes across a reconnect
- **WHEN** a relay's document changes its `self` key and the relay then reconnects
- **THEN** the handle's document shows the new key

### Requirement: Relay notices are delivered, not treated as failures
A relay handle SHALL stream the text of each `NOTICE` the relay sends while the stream is held. A `NOTICE`, or a message of a type fava does not handle, SHALL NOT interrupt the connection or any REQ, count or send on it.

#### Scenario: Relay sends a notice
- **WHEN** a connected relay sends `NOTICE` with `rate limited`
- **THEN** the notice stream yields `rate limited`
- **AND** the connection and its open REQs stay open

#### Scenario: Relay sends an unknown message
- **WHEN** a connected relay sends a `NEG-MSG` message
- **THEN** it is ignored and the connection stays open
