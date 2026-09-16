## RENAMED Requirements

- FROM: `### Requirement: Holding a relay handle is the demand for that relay`
- TO: `### Requirement: Connection use is the demand for a relay`
- FROM: `### Requirement: A relay handle says whether the relay is connected`
- TO: `### Requirement: A relay says whether it is connected`
- FROM: `### Requirement: A relay handle gives the relay's NIP-11 document`
- TO: `### Requirement: A relay gives its NIP-11 document`

## MODIFIED Requirements

### Requirement: Connection use is the demand for a relay
The relay pool SHALL return one stable `Relay` for a relay URL. Merely holding or observing a `Relay` SHALL NOT demand its WebSocket connection. An explicit `RelayConnection`, or any REQ, count, send, or notice stream made from the relay, SHALL demand the connection: connecting if needed and reconnecting after a drop. When the last connection demand is gone, the relay SHALL close its WebSocket connection. Callers asking for the same URL SHALL share one relay and its observations.

#### Scenario: Asking for a disconnected relay
- **WHEN** an app gets a relay that has no connection demand
- **THEN** no WebSocket connection is opened

#### Scenario: A REQ outlives its handle
- **WHEN** an app makes a REQ from a relay and then drops that relay clone
- **THEN** the relay stays connected for as long as the REQ is alive

#### Scenario: Last user goes away
- **WHEN** the last explicit connection and connection-using operation for a relay is dropped
- **THEN** the relay's WebSocket connection is closed while the relay and its observations remain

#### Scenario: Explicit connection demand
- **WHEN** an app takes an explicit connection from a disconnected relay
- **THEN** the relay connects and remains demanded until that connection is dropped

### Requirement: A relay says whether it is connected
A relay SHALL give one live value that is true while its WebSocket connection is open and false otherwise. Getting the relay, reading or holding this value, and awaiting its changes SHALL NOT demand a connection. The value SHALL remain the same value while the relay exists and SHALL close when the relay shuts down.

#### Scenario: Connection drops
- **WHEN** the connection to a connected relay drops
- **THEN** the relay's connected value becomes false, and true again once demanded reconnection succeeds

### Requirement: A relay gives its NIP-11 document
A relay SHALL give its NIP-11 document as one live value: nothing while it is first being fetched, then the document or the reason it could not be fetched, including when the relay serves none. The relay SHALL own the value and fetch lifecycle. The document SHALL be fetched when first asked for and again each time the relay connects anew, and never on a timer. A later fetch that cannot reach the relay SHALL keep the document already fetched. Getting the relay, asking for the document, and holding the document SHALL NOT demand a WebSocket connection. No other crate SHALL fetch or define NIP-11 documents.

#### Scenario: Relay without a document
- **WHEN** a relay serves no NIP-11 document
- **THEN** the relay gives the reason instead of a document

#### Scenario: Key changes across a reconnect
- **WHEN** a relay's document changes its `self` key and the relay then reconnects
- **THEN** the relay's document shows the new key

#### Scenario: Reading a document without connecting
- **WHEN** an app asks a relay for its document and creates no connection demand
- **THEN** the relay fetches and gives the document without opening a WebSocket connection

### Requirement: A REQ hands what the relay sends to the event cache
A REQ SHALL hand every event the relay sends for it directly to the app's one event owner, in the order the relay sent them. Events queued together from one relay subscription SHALL be handed over as one batch carrying that relay source once. No relay-specific cache, acceptor, or event-store interface SHALL exist. Whether an event is stored, visible, or discarded is solely the event owner's decision. A REQ SHALL NOT yield events; consumers SHALL read events from the event owner. A REQ SHALL yield only the relay's `EOSE` and the relay's `CLOSED` with its message, after which the REQ ends. `EOSE` SHALL be yielded only after every event the relay sent before it has been processed by the event owner. An `EOSE` or `CLOSED` the relay sent on a connection SHALL NOT be yielded, or change any REQ's state, once that connection has dropped. A REQ SHALL NOT report connection steps.

#### Scenario: Events then EOSE
- **WHEN** a relay answers a REQ with events A and B, then `EOSE`
- **THEN** the event owner has processed the A/B batch from that relay when the REQ yields EOSE, and the REQ yields nothing else

#### Scenario: Many REQs on one relay subscription
- **WHEN** 1,000 REQs hold one relay subscription and the relay sends an event on it
- **THEN** the event is handed to the event owner once

#### Scenario: Relay closes the REQ
- **WHEN** the relay answers `CLOSED` with the message `restricted: members only`
- **THEN** the REQ yields Closed with that message and ends

#### Scenario: Relay requires authentication
- **WHEN** the relay closes a REQ with an `auth-required:` message and fava can authenticate
- **THEN** fava authenticates and sends the REQ again, and the REQ does not yield Closed

#### Scenario: Relay challenges without refusing
- **WHEN** a relay sends an AUTH challenge and fava's policy agrees to authenticate
- **THEN** fava authenticates and sends every open REQ again so events withheld from the unauthenticated connection are processed

#### Scenario: Connection drops and returns
- **WHEN** the connection drops while a REQ is open and the relay later reconnects
- **THEN** the REQ is sent again on the new connection, the relay's events are processed, and the REQ yields the new `EOSE`

#### Scenario: Reading what a relay already sent
- **WHEN** a REQ is made on a relay where a REQ with the same filters is open and has already sent `EOSE`
- **THEN** the new consumer reads the events the relay already sent from the event owner, and the new REQ yields `EOSE`

#### Scenario: A reply from a dropped connection
- **WHEN** a relay sends event A then `EOSE` for a REQ, the connection drops while A is still being processed, and the relay reconnects before that finishes
- **THEN** A finishes through the one event owner, the REQ does not yield that `EOSE`, and it yields EOSE only after the relay sends `EOSE` on the new connection

#### Scenario: A reply handled while reconnecting
- **WHEN** a relay sends event A then `EOSE` for a REQ, the connection drops, and A has been processed before the relay reconnects
- **THEN** the REQ does not yield that `EOSE` while disconnected, and yields EOSE only once the relay sends `EOSE` on the new connection

## ADDED Requirements

### Requirement: Relay pooling and relay execution stay separate
The relay pool SHALL own URL membership, retain one stable relay for each URL it has returned, reuse that relay, and stop the relays it created. Each relay SHALL own its URL's connection state, NIP-11 document, and protocol work. The pool SHALL create a missing relay through a construction operation without receiving or inspecting transport, event, authentication, timeout, document, or protocol internals. Apps using the Fava facade SHALL NOT construct or pass shared relay assembly plumbing.

#### Scenario: Two requests use one URL
- **WHEN** two callers ask the pool for the same relay URL
- **THEN** they receive clones of one stable relay with one connection value and one document value

#### Scenario: A missing relay is created
- **WHEN** a caller asks the pool for a URL it does not hold
- **THEN** the pool supplies only the URL to its relay-construction operation and stores the resulting relay without inspecting how it connects, authenticates, accepts events, or reads its document

#### Scenario: Observation survives connection release
- **WHEN** the last connection demand for relay R ends while a caller holds R's connection or document observation
- **THEN** the same relay retains that observation, reports no open connection, and updates it when R is next demanded

#### Scenario: The app shuts down
- **WHEN** the Fava owner shuts down
- **THEN** the pool prevents new relay acquisition, stops every relay it created, waits until their work has ended, and each relay closes its own observations

### Requirement: A relay receives only its own dependencies
A relay SHALL receive the transport, event owner, authentication choices, reply timeout, and other immutable or scoped values its own work uses. One relay SHALL own its connection state and tasks, request state, sends, counts, notices, authentication exchange, and NIP-11 document and fetch lifecycle. No object SHALL group these values merely because every relay was built by the same app.

#### Scenario: Two relays authenticate independently
- **WHEN** two relays issue different authentication challenges concurrently
- **THEN** each relay resolves its own protocol exchange using the shared capabilities it was given, without reading mutable protocol state from the other relay

#### Scenario: One relay's connection demand ends
- **WHEN** the final connection demand for relay R ends while relay S remains demanded
- **THEN** R ends its connection work, retains its individual observations, and S is unaffected
