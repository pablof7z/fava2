## Purpose

Make retained subscription handles the only shape in which the product reads relay-derived truth, so no mirror, snapshot drain or notification payload becomes a second owner of what the engine already owns.

## ADDED Requirements

### Requirement: Product reads come from retained handles
The product SHALL hold retained subscription handles for the relay-derived state it displays or acts on. Each reader SHALL read that handle's complete current snapshot. The product SHALL NOT maintain a relay-derived mirror, a row-transition log, a recent-rows buffer or any other durable copy of relay truth.

#### Scenario: A reader serves a request
- **WHEN** a reader answers a request for relay-derived state
- **THEN** it reads one complete current snapshot from a retained handle

#### Scenario: The engine accepts new events
- **WHEN** the engine accepts events that affect a retained handle
- **THEN** the next read of that handle observes the complete new current state without the handle being reopened

#### Scenario: Relay-derived state is searched for in durable product storage
- **WHEN** the product's durable storage is inspected
- **THEN** it contains no groups, profiles, statuses, messages or reactions derived from a relay

### Requirement: A wake never carries state
The product SHALL treat every change notification as a wake only and SHALL reread a complete current snapshot in response. It SHALL NOT derive state from a notification payload or from the difference between two notifications.

#### Scenario: A handle wakes its consumer
- **WHEN** a retained handle signals that it changed
- **THEN** the consumer rereads that handle's complete current snapshot rather than consuming the notification as data

#### Scenario: Several changes coalesce into one wake
- **WHEN** more than one engine change occurs before the consumer reads
- **THEN** the single reread observes the latest complete current state and nothing is missed

### Requirement: One-time local effects are driven by durable product claims
The worker that performs one-time local effects in response to relay-derived state SHALL reread complete snapshots and SHALL decide whether an effect already happened from the product's own durable arrival and claim records. It SHALL NOT infer one-time effects from notification order or from its own in-memory history.

#### Scenario: The worker sees an item it has already acted on
- **WHEN** a reread exposes an item whose durable claim already exists
- **THEN** the worker performs no second effect

#### Scenario: The worker restarts mid-stream
- **WHEN** the daemon restarts and the worker rereads current snapshots
- **THEN** every unclaimed item is acted on exactly once and every claimed item is skipped
