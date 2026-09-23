# relay-access Specification

## Purpose
Give apps and fava's own crates stable relay handles whose connection-using operations create demand, while every NIP-01 verb reports what the relay actually said.

## Requirements

### Requirement: Connection use is the demand for a relay
The relay pool SHALL return one stable `Relay` for a relay URL and required
read-authentication account together. Two requests naming the same URL and
the same required account, including both naming no account, SHALL receive
the same relay and share its connection. Two requests naming the same URL
but different required accounts, or where one names an account and the
other names none, SHALL receive different relays, each with its own
connection. Merely holding or observing a `Relay` SHALL NOT demand its
WebSocket connection. An explicit `RelayConnection`, or any REQ, count, send,
or notice stream made from the relay, SHALL demand the connection:
connecting if needed and reconnecting after a drop. When the last connection
demand is gone, the relay SHALL close its WebSocket connection. Callers
asking for the same `(URL, required account)` pair SHALL share one relay and
its observations.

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

#### Scenario: Same account shares one connection
- **WHEN** two requests ask the pool for the same URL and the same required account
- **THEN** they receive the same relay

#### Scenario: No account is a distinct identity from an account
- **WHEN** one request asks the pool for a URL naming no required account and another asks for the same URL naming Alice
- **THEN** they receive different relays

#### Scenario: Different accounts are distinct identities
- **WHEN** two requests ask the pool for the same URL naming Alice and Bob respectively
- **THEN** they receive different relays, each connecting independently

### Requirement: A relay never authenticates as a different account than its required account
A relay with a required read-authentication account SHALL send AUTH on its
main connection only as that account. When the authentication policy
declines, the signer cannot sign for that account, or the policy names a
different account than required, the relay SHALL NOT send AUTH for that
attempt and SHALL end the REQs and counts actually refused with an
`auth-required:` message on that connection, the same way it ends them when
authentication is declined outright. It SHALL NOT authenticate as any other
account to keep that read work alive. In particular, a pending, unrefused send
from another author SHALL NOT select that author for main-connection AUTH: the
main connection SHALL authenticate as the required account regardless. When
such a send is later refused with `OK false auth-required:`, it SHALL use its
author connection if it remains eligible under the existing send-auth rules;
if that author has already been declined, the send SHALL end instead.

#### Scenario: Reads proceed once the required account authenticates
- **WHEN** a relay requiring Bob's account is challenged and the policy and signer produce Bob's AUTH
- **THEN** the relay sends AUTH as Bob and its waiting REQs proceed

#### Scenario: Declining ends the waiting reads without another identity
- **WHEN** a relay requiring Bob's account is challenged and the policy declines
- **THEN** no AUTH is sent, and the REQs and counts that were refused with `auth-required:` on that connection end with the relay's message

#### Scenario: An unsignable required account ends the waiting reads
- **WHEN** a relay requiring Bob's account is challenged, the policy names Bob, and the signer cannot produce Bob's AUTH event
- **THEN** no AUTH is sent, and the REQs and counts that were refused with `auth-required:` on that connection end with the relay's message

#### Scenario: A policy naming a different account is treated as no authentication
- **WHEN** a relay requiring Bob's account is challenged and the authentication policy names a different account
- **THEN** the relay sends no AUTH frame for that attempt, and the REQs and counts that were refused with `auth-required:` on that connection end the same way a decline ends them

#### Scenario: A challenge without a refusal does not end open reads
- **WHEN** a relay requiring Bob's account is challenged and a REQ on that connection has not been refused with an `auth-required:` message
- **THEN** the challenge, its decline, or its failure does not end that REQ

#### Scenario: A pending send from another author does not win the main identity
- **WHEN** a relay requires Bob's account, has an undeclined pending send from Carol on its main connection, and is challenged
- **THEN** the relay authenticates its main connection as Bob, not Carol; a merely pending or accepted send from Carol is not moved

#### Scenario: An eligible refused send from another author uses its author connection
- **WHEN** Bob's account has authenticated a relay's main connection and the relay then refuses Carol's pending send there with `OK false auth-required:`
- **THEN** if Carol has not already been declined under the existing send-auth rules, her send is routed onto its author connection and sent there; otherwise it ends

### Requirement: A relay says whether it is connected
A relay SHALL give one live value that is true while its WebSocket connection is open and false otherwise. Getting the relay, reading or holding this value, and awaiting its changes SHALL NOT demand a connection. The value SHALL remain the same value while the relay exists and SHALL close when the relay shuts down.

#### Scenario: Connection drops
- **WHEN** the connection to a connected relay drops
- **THEN** the relay's connected value becomes false, and true again once demanded reconnection succeeds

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

### Requirement: A REQ asks the relay only for what its open relay subscriptions do not cover
When a REQ is made, each of its filters SHALL be compared with the filters of the relay subscriptions open on that relay, pending or written. A set field is `ids`, `authors`, `kinds` or one single-letter tag. An open filter F SHALL cover a new filter N only as follows:
- If F and N are equal in every field, F covers all of N.
- If neither has `limit`, and F and N are equal in every field except the values of exactly one set field, which both list, F covers the values of that field they share. What is left of N is N with those values removed.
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
Each relay SHALL have one deadline for its pending relay subscriptions, set 5 milliseconds after the first REQ that made one pending and not moved by later REQs. Its pending relay subscriptions SHALL be written once the connection is ready and that deadline has passed. Until it is written, a pending relay subscription SHALL absorb what is left of a new REQ's filter when they are equal in every field except the values of one set field, taking the union of those values. Filters with `limit` SHALL combine only with an equal filter. A relay subscription whose last REQ is dropped before it is written SHALL NOT be written. Events the relay sends on a written relay subscription SHALL be forwarded to the event cache whatever they match; the cache decides what to do with them.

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

### Requirement: Relay notices are delivered, not treated as failures
A relay handle SHALL stream the text of each `NOTICE` the relay sends while the stream is held. A `NOTICE`, or a message of a type fava does not handle, SHALL NOT interrupt the connection or any REQ, count or send on it.

#### Scenario: Relay sends a notice
- **WHEN** a connected relay sends `NOTICE` with `rate limited`
- **THEN** the notice stream yields `rate limited`
- **AND** the connection and its open REQs stay open

#### Scenario: Relay sends an unknown message
- **WHEN** a connected relay sends a `NEG-MSG` message
- **THEN** it is ignored and the connection stays open

### Requirement: Relay pooling and relay execution stay separate
The relay pool SHALL own `(URL, required account)` membership, retain one
stable relay for each `(URL, required account)` pair it has returned, reuse
that relay, and stop the relays it created. Each relay SHALL own its
connection state, NIP-11 document, and protocol work for its `(URL, required
account)` identity. The pool SHALL create a missing relay through a
construction operation that receives only the URL, without receiving or
inspecting transport, event, authentication, timeout, document, or protocol
internals, then apply the required account, if any, to the resulting relay
before storing it under its `(URL, required account)` pair. Apps using the
Fava facade SHALL NOT construct or pass shared relay assembly plumbing.

#### Scenario: Two requests use one URL
- **WHEN** two callers ask the pool for the same relay URL and the same required account
- **THEN** they receive clones of one stable relay with one connection value and one document value

#### Scenario: A missing relay is created
- **WHEN** a caller asks the pool for a `(URL, required account)` pair it does not hold
- **THEN** the pool supplies only the URL to its relay-construction operation, applies the required account, if any, to the resulting relay, and stores it under the `(URL, required account)` pair without inspecting how it connects, authenticates, accepts events, or reads its document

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
