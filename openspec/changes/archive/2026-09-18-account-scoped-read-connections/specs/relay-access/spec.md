## MODIFIED Requirements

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

## ADDED Requirements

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
