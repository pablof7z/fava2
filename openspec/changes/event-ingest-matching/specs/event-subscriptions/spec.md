## MODIFIED Requirements

### Requirement: A subscription streams its results
Subscribing to filters SHALL give a subscription that yields first each current match, then, as they happen:
- each event that starts matching;
- the id of each event that stops matching;
- each relay the route asks, with the filters asked on it, when the route first asks it;
- the removal of a relay the route no longer asks;
- for each relay it reads from, EOSE once that relay has sent `EOSE` for every REQ the subscription has open on it;
- the relay's message when that relay sends `CLOSED`.

Each event SHALL be yielded once however many relays send it. A relay's EOSE SHALL be yielded after every event that relay sent before its `EOSE`. Matches SHALL come from the event cache and from the app's unsigned publications. Relays SHALL contribute by storing events in the cache. When subscribing returns, the subscription's current results SHALL already hold the matching cached events, and no relay SHALL have been asked for it yet. A reader that starts after a relay answered SHALL yield, right after the current matches, that relay's EOSE and CLOSED message as the current results show them. A reader SHALL yield a relay's EOSE each time that relay's EOSE starts showing in the current results, and the relay's message each time it sends `CLOSED`.

#### Scenario: Cached first, then the network
- **WHEN** an app subscribes to Bob's notes, two are cached, and relay R sends a third, then `EOSE`
- **THEN** the subscription's current results hold the two cached notes when subscribing returns
- **AND** the subscription yields the two cached notes, then the third, then EOSE for R

#### Scenario: A relay joins the request
- **WHEN** a subscription reads relay1 with Alice's narrowed filter and the route later adds relay2 with Bob's narrowed filter
- **THEN** the subscription yields relay2 with the filters asked there, and relay2's events and EOSE are yielded afterwards

#### Scenario: The route drops a relay
- **WHEN** the route no longer asks relay2 and no other covered author needs it
- **THEN** the subscription yields relay2's removal

#### Scenario: Two relays send the same event
- **WHEN** relays R and S both send note N
- **THEN** the subscription yields N once

#### Scenario: Five relays and a hundred subscriptions
- **WHEN** 100 subscriptions match note N and five relays send N, then EOSE
- **THEN** each subscription yields N exactly once

#### Scenario: A result is replaced
- **WHEN** a subscription to Bob's profile holds his kind 0 and a newer kind 0 from Bob is stored
- **THEN** the subscription yields the new profile and the removal of the old one

#### Scenario: A reader created after a relay answered
- **WHEN** relay R has sent a note and EOSE, the subscription's current results show R's EOSE, and only then does the app start reading the subscription's items
- **THEN** it yields the note, then EOSE for R
- **AND** it yields no second EOSE for R while R's EOSE keeps showing

### Requirement: A changed request is routed again
When a subscription's request changes, it SHALL be routed again as a new request. The subscription SHALL open the REQs the new route needs before closing the REQs it no longer needs. A relay's EOSE and CLOSED message in the subscription's current results SHALL describe only the REQs of the request its current matches reflect. The changed request's cached matches SHALL show in the current results at the same moment every relay's EOSE and CLOSED message is reset. From that moment each relay SHALL show no EOSE and no CLOSED message until the subscription has put the new request's REQs in place; a REQ the new request keeps unchanged SHALL keep the EOSE and CLOSED it already received. For a relay whose REQs changed, the subscription SHALL report that relay as not having sent EOSE until it sends `EOSE` for the new REQs. An EOSE or CLOSED sent for a REQ the new request no longer needs SHALL be ignored: it SHALL NOT show in the results and SHALL NOT be yielded.

#### Scenario: An author's relays change
- **WHEN** Dave is added to a subscription's authors and the route for the new request adds Dave's write relay
- **THEN** a REQ on Dave's write relay is opened
- **AND** REQs on relays that the new route no longer uses are closed after the new REQs are open

#### Scenario: Results read right after the request changes
- **WHEN** a subscription reads Alice's notes from relay R, R has sent EOSE for them, and the subscription's authors change to Bob, whose note is cached
- **THEN** its current results, read before R answers the REQ for Bob's notes, show Bob's note and show R without EOSE

#### Scenario: A late EOSE for a replaced REQ
- **WHEN** the subscription's authors change from Bob to Carol before R answers the REQ for Bob's notes, and R then sends EOSE for that REQ
- **THEN** the results show R without EOSE and no EOSE for R is yielded
- **AND** once R sends EOSE for the REQ for Carol's notes, the results show R with EOSE and the subscription yields EOSE for R

## ADDED Requirements

### Requirement: Growing a live set never removes a match
When a live set of a subscription's filters gains values, the subscription SHALL NOT remove any current match, whatever the filter's `limit`. A filter's `limit` SHALL apply to the cached matches of the added values. The cache SHALL be queried only for the added values.

#### Scenario: Following someone with a limited feed
- **WHEN** a subscription with `limit` 20 holds 20 notes from Alice's follows and Alice follows Dave, who has 30 cached notes
- **THEN** the subscription yields Dave's newest 20 cached notes and removes none of the 20 it held

### Requirement: Matching an event does not grow with unrelated observers
Matching an accepted event to open watches SHALL examine only watches whose filters name that event's id, author, kind or one of its tag values, or that name none of these fields. Watches whose filters differ only in `limit`, `since` or `until` SHALL be matched with one filter check for all of them. The set of watches an event is delivered to SHALL be exactly the set a check of every watch's filters would give.

#### Scenario: Ten thousand profile watches
- **WHEN** 10,000 watches each follow one different author's kind 0 and one of those authors publishes a note
- **THEN** one filter is checked and no watch receives the note

#### Scenario: Ten thousand identical filters
- **WHEN** 10,000 watches share the same filter and a matching event is accepted
- **THEN** the filter is checked once and all 10,000 watches receive the event

#### Scenario: A huge author list
- **WHEN** one watch follows 50,000 authors and an event by an author outside the list is accepted
- **THEN** no filter is checked

#### Scenario: Live feeds opened at different times
- **WHEN** 1,000 watches on kind 1, each with `since` set to the second it opened, are open and a new note is accepted
- **THEN** one filter is checked and every watch whose `since` the note meets receives it

### Requirement: Identical subscriptions share their work
Subscriptions with identical requests SHALL share one watch, one set of results and one set of REQs, while each yields its own items. Two requests SHALL be identical when their filters, where they ask, their event references and their unsigned publications are equal. A live input that can no longer change SHALL count as equal to another such input with an equal value; a live input that can still change SHALL count as equal only to the same live input, never because their current values are equal. A subscription that shares SHALL return holding the shared results' current matches. When the last subscription sharing a request is dropped, nothing SHALL be kept for that request. Each sharing subscription SHALL yield every item it would yield alone. An accepted event SHALL be applied to shared results once, however many subscriptions share them.

#### Scenario: Ten thousand identical subscriptions
- **WHEN** 10,000 subscriptions to Bob's notes are open and Bob's note N is accepted
- **THEN** N is applied to their shared results once
- **AND** each of the 10,000 subscriptions yields N once

#### Scenario: Equal values from different live inputs
- **WHEN** subscriptions A and B take their authors from two different live sets that both hold Alice, and A's live set changes to Bob
- **THEN** A's results change to Bob's notes and B's still show Alice's

#### Scenario: Two identical subscriptions made at once
- **WHEN** two identical subscriptions to Bob's notes are made at the same moment from two threads
- **THEN** they share one set of results, and one set of REQs is opened for them

### Requirement: A reader that stops reading does not affect other readers
A subscription reader that stops reading SHALL NOT change the items, or their order, that any other reader yields, whether of the same subscription or another, and SHALL NOT delay the acceptance of events. Such a reader SHALL keep at most one unread item per event: a later event or removal for an event whose item it has not read SHALL replace that item, and an event that starts and stops matching before the reader reads it, including an event it was seeded with, SHALL NOT be yielded. Items for different events SHALL NOT be merged, so a failed signing still yields the removal and the version it had hidden. Its relays' EOSE and CLOSED items SHALL all be kept, in order. The scenarios "One stalled subscription", "A reader falls behind" and "A seeded match removed before it is read" are pending the removal decision (`event-ingest-matching` design decision 3).

#### Scenario: One stalled subscription
- **WHEN** subscriptions A and B both read Bob's notes and profile, B's reader stops after its first item, and 1,000 of Bob's notes, profile replacements and deletions are accepted
- **THEN** A yields the same items, in the same order, as when B is not open

#### Scenario: A reader falls behind
- **WHEN** a reader has yielded Bob's profile P0 and stops reading, while the app reads the subscription's current results after each of 1,000 newer profiles of Bob's
- **THEN** once the reader resumes, it yields the removal of P0 and Bob's newest profile, and nothing for the 999 in between

#### Scenario: A seeded match removed before it is read
- **WHEN** a reader is created while Bob's note N is a current match, and N is deleted before the reader reads its first item
- **THEN** the reader yields nothing for N

### Requirement: A subscription update costs what changed
When a subscription's inputs change, it SHALL update its results with work proportional to the changed events and unsigned publications, not to the number of current results. Reading a subscription's current results SHALL NOT copy them. A subscription whose live inputs did not change SHALL NOT rebuild its request.

#### Scenario: One new note in a large feed
- **WHEN** a subscription holds 10,000 results and one matching note is accepted
- **THEN** it yields the note, and the update touches that note and no other result

#### Scenario: Reading repeatedly
- **WHEN** an app reads a subscription's results after every change
- **THEN** each read shares the results already built rather than copying them
