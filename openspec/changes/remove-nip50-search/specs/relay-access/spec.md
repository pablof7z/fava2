## REMOVED Requirements

### Requirement: Search asks the relay's NIP-50 search
**Reason**: Fava no longer offers a relay search entry point. `Relay::search()` and all search-provenance tracking types (`SearchProvenance`, `EventRecord.searches`, `Delivery.searches`) are removed. The `search` field of `nostr::Filter` remains as an upstream-crate representation and continues to function as a local content match via `Filter::match_event`; it is never forwarded to a relay.
**Migration**: Remove all calls to `Relay::search()`. Results previously obtained through relay search can be fetched via ordinary REQs; local matching on `filter.search` text is available through subscriptions and cache queries without any relay involvement.

## MODIFIED Requirements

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
