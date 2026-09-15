## MODIFIED Requirements

### Requirement: A subscription streams its results
Subscribing to filters SHALL give a subscription that yields first each current match, then, as they happen:

- each event that starts matching;
- the id of each event that stops matching;
- each relay the route asks, with the filters asked on it, when the route first asks it;
- the removal of a relay the route no longer asks;
- for each relay it reads from, EOSE once that relay has sent `EOSE` for every REQ the subscription has open on it;
- the relay's message when that relay sends `CLOSED`.

Each event SHALL be yielded once however many relays send it. A relay's EOSE SHALL be yielded after every event that relay sent before its `EOSE`. Matches SHALL come from the event cache and from the app's unsigned publications. Relays SHALL contribute by storing events in the cache.

#### Scenario: Cached first, then the network
- **WHEN** an app subscribes to Bob's notes, two are cached, and relay R sends a third, then `EOSE`
- **THEN** the subscription yields the two cached notes, then the third, then EOSE for R

#### Scenario: A relay joins the request
- **WHEN** a subscription reads relay1 with Alice's narrowed filter and the route later adds relay2 with Bob's narrowed filter
- **THEN** the subscription yields relay2 with the filters asked there, and relay2's events and EOSE are yielded afterwards

#### Scenario: The route drops a relay
- **WHEN** the route no longer asks relay2 and no other covered author needs it
- **THEN** the subscription yields relay2's removal

#### Scenario: Two relays send the same event
- **WHEN** relays R and S both send note N
- **THEN** the subscription yields N once

#### Scenario: A result is replaced
- **WHEN** a subscription to Bob's profile holds his kind 0 and a newer kind 0 from Bob is stored
- **THEN** the subscription yields the new profile and the removal of the old one

### Requirement: A subscription's current results can be read at any time
A subscription SHALL give its current results as a live value:

- every current match;
- for each relay its current request runs on, the filters asked on that relay and that relay's execution status:
  - **WaitingRelay**: the relay is not connected and its REQ is held until the relay connects;
  - **Asked**: its REQ has been sent on the open connection and the relay has not yet sent `EOSE` for every REQ the subscription has open on it;
  - **Eosed**: that relay has sent `EOSE` for every REQ the subscription has open on it;
  - **Closed**: the relay has sent `CLOSED` for those REQs and none remain open on it, with the relay's message;
- whether every relay the request runs on is Eosed or Closed, so an app can know when the subscription as a whole has finished its stored events;
- the last failure reading the event cache, until a later read succeeds.

A relay reported Eosed SHALL be reported Asked again once its connection drops, because its REQ is sent again when the relay reconnects.

#### Scenario: What was asked where
- **WHEN** a subscription to `kinds: [0], authors: [alice, bob]` routes alice to relay1 and bob to relay2
- **THEN** the current results list relay1 with the filters asked on relay1 and relay2 with the filters asked on relay2

#### Scenario: Waiting for relay R
- **WHEN** an app wants to know whether relay R has sent everything it had stored
- **THEN** it reads R's status as Eosed from the subscription's current results

#### Scenario: Waiting for an offline relay
- **WHEN** an app subscribes and relay R is not connected
- **THEN** R's status reads WaitingRelay
- **AND** R's status reads Asked once R connects and its REQ has been sent

#### Scenario: Different relays in different states
- **WHEN** relay R has sent `EOSE` and relay S was asked but has not answered
- **THEN** the current results report R as Eosed and S as Asked
- **AND** the whole-subscription flag reads false

#### Scenario: All stored events received
- **WHEN** every relay the subscription's request runs on has sent `EOSE`, or has Closed with nothing left open
- **THEN** the whole-subscription flag reads true

#### Scenario: Connection drops after EOSE
- **WHEN** relay R is Eosed and its connection drops
- **THEN** R's status reads Asked
- **AND** reads Eosed again once R reconnects and answers its re-sent REQ

#### Scenario: A relay refuses the request
- **WHEN** relay R answers `CLOSED` with `restricted: members only`
- **THEN** R's status reads Closed with that message