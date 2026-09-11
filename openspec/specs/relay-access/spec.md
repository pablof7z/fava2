# relay-access Specification

## Purpose
Give apps and fava's own crates one handle per relay, where holding the handle is the demand for that relay's connection, and every NIP-01 verb on it reports what the relay actually said.

## Requirements

### Requirement: Holding a relay handle is the demand for that relay
The relay pool SHALL return a relay handle for a relay URL. While a handle, or any REQ, search, count, send or notice stream made from one, is alive, the pool SHALL keep that relay connected: connecting if needed and reconnecting after a drop. When the last of them is gone, the pool SHALL close the relay's connection. Handles for the same URL SHALL share one relay.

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

### Requirement: A REQ streams what the relay sends
A REQ SHALL yield, in the order the relay sent them, each event the relay sends for it, the relay's `EOSE`, and the relay's `CLOSED` with its message, after which the REQ ends. Each event SHALL be offered to the event cache before it is yielded, so a reader of the cache sees it no later than the REQ's reader. `EOSE` SHALL be yielded only after every event sent before it has been offered to the cache. Events with an invalid signature or that do not match the REQ's filters SHALL NOT be stored or yielded. A REQ SHALL NOT report connection steps.

#### Scenario: Events then EOSE
- **WHEN** a relay answers a REQ with events A and B, then `EOSE`
- **THEN** the REQ yields A, B, then EOSE
- **AND** A and B are in the event cache when each is yielded

#### Scenario: Relay closes the REQ
- **WHEN** the relay answers `CLOSED` with the message `restricted: members only`
- **THEN** the REQ yields Closed with that message and ends

#### Scenario: Relay requires authentication
- **WHEN** the relay closes a REQ with an `auth-required:` message and fava can authenticate
- **THEN** fava authenticates and sends the REQ again, and the REQ does not yield Closed

#### Scenario: Relay challenges without refusing
- **WHEN** a relay sends an AUTH challenge and fava's policy agrees to authenticate
- **THEN** fava authenticates, and sends every open REQ again so that events kept from an unauthenticated connection arrive

#### Scenario: Connection drops and returns
- **WHEN** the connection drops while a REQ is open and the relay later reconnects
- **THEN** the REQ is sent again on the new connection and keeps yielding what the relay sends, including events it sends again and a new EOSE

#### Scenario: Joining a REQ already answered
- **WHEN** a REQ is made on a relay where a REQ with the same filters is open and has already sent `EOSE`
- **THEN** the new REQ yields the matching events that relay already sent, then EOSE, then whatever the relay sends next

### Requirement: A growing REQ does not fetch again what the relay already sent
When a REQ is made whose filters only add values to a set field (`ids`, `authors`, `kinds`, or a tag) of a REQ open on the same connection, the relay SHALL be asked only for the added values, and the new REQ SHALL yield the events already received for the other values. The number of REQs open on a connection SHALL NOT grow with the number of such changes.

#### Scenario: One more liked event
- **WHEN** a REQ for `ids: [A, B]` has sent EOSE and a REQ for `ids: [A, B, C]` is made on the same relay, after which the first is dropped
- **THEN** the relay is asked only for C
- **AND** the new REQ yields A and B, then C when the relay sends it, then EOSE

### Requirement: Search asks the relay's NIP-50 search
A relay handle SHALL offer search: a REQ whose filters carry the given NIP-50 search text. It SHALL yield what the relay sends, as a REQ does, including results that a local text match would not select.

#### Scenario: Relay ranks its own results
- **WHEN** an app searches a relay for `nostr clients` and the relay returns an event whose content does not contain that text
- **THEN** the search yields that event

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
