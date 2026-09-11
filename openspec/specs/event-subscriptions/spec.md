# event-subscriptions Specification

## Purpose
Let an app ask for events by filter and receive the ones it has, then everything that arrives or goes away — including its own publications before they are signed — while fava routes the request and keeps the right relays asked as the request changes.

## Requirements

### Requirement: The event cache can be watched by filter
The event cache SHALL let a caller watch filters: first every stored event that currently matches, then each matching event that becomes visible and the id of each watched event that stops being visible — because it was deleted, expired, or replaced by a newer version. An event that arrives already superseded SHALL NOT be reported. Watching SHALL NOT make any network request.

#### Scenario: A newer relay list replaces the old one
- **WHEN** a watch on kind 10002 holds Alice's list from Monday and Alice's list from Tuesday is stored
- **THEN** the watch reports Tuesday's list and the removal of Monday's

#### Scenario: An older version arrives late
- **WHEN** Alice's list from Tuesday is watched and her list from Monday is stored afterwards
- **THEN** the watch reports nothing

#### Scenario: Deletion
- **WHEN** a watched note is deleted by its author's NIP-09 deletion
- **THEN** the watch reports its removal

### Requirement: A subscription streams its results
Subscribing to filters SHALL give a subscription that yields first each current match, then, as they happen:
- each event that starts matching;
- the id of each event that stops matching;
- for each relay it reads from, EOSE once that relay has sent `EOSE` for every REQ the subscription has open on it;
- the relay's message when that relay sends `CLOSED`.

Each event SHALL be yielded once however many relays send it. A relay's EOSE SHALL be yielded after every event that relay sent before its `EOSE`. Matches SHALL come from the event cache and from the app's unsigned publications. Relays SHALL contribute by storing events in the cache.

#### Scenario: Cached first, then the network
- **WHEN** an app subscribes to Bob's notes, two are cached, and relay R sends a third, then `EOSE`
- **THEN** the subscription yields the two cached notes, then the third, then EOSE for R

#### Scenario: Two relays send the same event
- **WHEN** relays R and S both send note N
- **THEN** the subscription yields N once

#### Scenario: A result is replaced
- **WHEN** a subscription to Bob's profile holds his kind 0 and a newer kind 0 from Bob is stored
- **THEN** the subscription yields the new profile and the removal of the old one

### Requirement: A subscription's current results can be read at any time
A subscription SHALL give its current results as a live value: every current match; for each relay it reads from, whether that relay has sent EOSE for the current request and the message of its `CLOSED`, if any; and the last failure reading the event cache, until a later read succeeds.

#### Scenario: Waiting for relay R
- **WHEN** an app wants to know whether relay R has sent everything it had stored
- **THEN** it reads R's EOSE flag from the subscription's current results

### Requirement: Unsigned publications appear at once and keep their identity
Publishing SHALL fix the event's `created_at` when the input has none, so the event id is known before signing. A publication that is not yet signed and matches a subscription SHALL appear in it at once as an unsigned event with that id. When it is signed, the subscription SHALL yield the signed event with the same id, without yielding its removal. If signing fails, the subscription SHALL yield its removal. An unsigned replaceable or addressable event SHALL hide the stored version it would replace from subscriptions, without changing the stored events. An unsigned deletion SHALL take effect once it is signed and stored.

#### Scenario: Offline publish
- **WHEN** Alice publishes a note while her signer is unavailable and a subscription to her notes is open
- **THEN** the subscription yields the note as unsigned, with its event id
- **AND** once her signer is available and the note is signed, the subscription yields the signed note with the same id

#### Scenario: Following someone offline
- **WHEN** Alice, offline, publishes a contact list adding Dave, and a subscription to her contact list is open
- **THEN** the subscription shows the new unsigned list and no longer shows the stored one

#### Scenario: Signing fails
- **WHEN** an unsigned publication shown in a subscription fails to sign
- **THEN** the subscription yields its removal, and a stored version it had hidden shows again

### Requirement: Filter set fields and extra relays can be live
A subscription's filters SHALL accept live sets for `ids`, `authors`, `kinds` and single-letter tags. A subscription SHALL accept a live set of relays to read from in addition to routing, or a live set of relays to read from instead of routing. Either choice decides which relays are asked, not which cached events match. When a live set changes, the subscription SHALL yield the matches that the new values add and the removal of the matches that the removed values drop, and SHALL ask relays for the added values. A live set that is empty SHALL match nothing and open no REQ.

#### Scenario: Following Dave
- **WHEN** a subscription to kind-7 reactions takes its authors from the live set of people Alice follows, and Alice follows Dave
- **THEN** the subscription yields Dave's cached reactions and asks Dave's relays for his reactions

#### Scenario: Unfollowing Eve
- **WHEN** Alice unfollows Eve
- **THEN** the subscription yields the removal of each of Eve's reactions

#### Scenario: Reading only from group hosts
- **WHEN** a subscription reads only from the live set of its groups' hosts and a group on host H is added
- **THEN** H is asked, no router is consulted, and no other relay is asked

#### Scenario: Nothing liked yet
- **WHEN** a subscription's `ids` come from a live set that is empty
- **THEN** it matches nothing and no relay is asked

### Requirement: A changed request is routed again
When a subscription's request changes, it SHALL be routed again as a new request. The subscription SHALL open the REQs the new route needs before closing the REQs it no longer needs. For a relay whose REQs changed, the subscription SHALL report that relay as not having sent EOSE until it sends `EOSE` for the new REQs.

#### Scenario: An author's relays change
- **WHEN** Dave is added to a subscription's authors and the route for the new request adds Dave's write relay
- **THEN** a REQ on Dave's write relay is opened
- **AND** REQs on relays that the new route no longer uses are closed after the new REQs are open

### Requirement: Search is answered by relays, not by subscriptions
Subscribing with a filter that carries NIP-50 search text SHALL be refused with an error naming search. Search SHALL go through a relay handle.

#### Scenario: Subscribing with search
- **WHEN** an app subscribes with a filter whose search text is `nostr`
- **THEN** the subscription is refused with an error naming search

### Requirement: Per-event mappings count contributions
Mapping each event of a subscription to a set of values SHALL keep a value while at least one current event maps to it, and SHALL drop it when the last such event stops matching.

#### Scenario: Two people liked the same event
- **WHEN** Carol and Bob both reacted `+` to event X, the liked set is mapped from their reactions, and Carol's reaction stops matching
- **THEN** X stays in the liked set until Bob's reaction also stops matching

### Requirement: Protocol crates return live values
Follow lists and NIP-29 groups SHALL be offered as live values built from subscriptions, and composing them SHALL follow every change of their inputs. Relay-authored group state SHALL be built only from events authored by the host relay's current NIP-11 `self` key.

#### Scenario: Switching accounts in the group feed
- **WHEN** an app shows the state of the groups saved by the people the current account follows, and the current account switches from Alice to Bob
- **THEN** the shown group states become those for Bob's follows, with no app code reacting to the switch

#### Scenario: The host's key changes
- **WHEN** the host relay's document changes from key A to key B
- **THEN** the group's state is built from events authored by key B and no longer from events by key A

### Requirement: Dropping a subscription releases its work
When a subscription and every value derived from it are dropped, fava SHALL close its REQs, drop its route and stop watching its inputs.

#### Scenario: Leaving a screen
- **WHEN** an app drops the only subscription reading relay R
- **THEN** its REQs on R are closed, and R's connection is closed if nothing else holds it
