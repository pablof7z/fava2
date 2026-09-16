## MODIFIED Requirements

### Requirement: Connection use is the demand for a relay
The relay pool SHALL return one stable `Relay` for a relay URL. Merely holding or
observing a `Relay` SHALL NOT demand its WebSocket connection. An explicit
connection, or any live REQ, count, send, or notice operation made from the relay,
SHALL demand the connection until that demand ends. The final demand ending SHALL
close only that relay's connection while its identity and observations remain.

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

#### Scenario: Observation without connection
- **WHEN** an app gets a relay and observes its connection state
- **THEN** no WebSocket connection is opened

#### Scenario: Operation outlives relay clone
- **WHEN** an app starts a REQ and drops the relay clone used to start it
- **THEN** the relay remains demanded until the REQ ends

### Requirement: A relay exposes demand-free per-URL observations
Each stable `Relay` SHALL own one connection observation and one NIP-11 document
observation for its URL. Reading or retaining either SHALL NOT demand a WebSocket
connection. NIP-11 fetch SHALL work without WebSocket demand. The observations
SHALL survive connection-demand cycles and SHALL close when that relay shuts down.
No pool-level door SHALL duplicate either observation.

#### Scenario: Document without WebSocket
- **WHEN** an app asks a disconnected relay for its NIP-11 document
- **THEN** the document is fetched without opening a WebSocket connection

#### Scenario: Shutdown
- **WHEN** the relay pool shuts down
- **THEN** every retained relay stops, is awaited, and closes its observations
