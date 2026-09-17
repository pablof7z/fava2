# event-subscriptions Specification

## Purpose
Let an app ask for events by filter and receive the ones it has, then everything that arrives or goes away — including its own publications before they are signed — while fava routes the request and keeps the right relays asked as the request changes.

## Requirements

### Requirement: The event cache can be watched by filter
fava SHALL let a caller watch filters. A watch SHALL start from every stored event that currently matches. After that it SHALL receive each matching event fava ingests, and the removal of each event a newer version replaces or a deletion removes. Watches SHALL belong to `fava-events`, never to the store. Opening a watch SHALL lose no event accepted at the same time. When an event's expiration passes while a watch is open, later openings SHALL NOT include it, and the open watch SHALL NOT report it as removed. Watching SHALL NOT make any network request.

#### Scenario: A newer relay list replaces the old one
- **WHEN** a watch on kind 10002 started from Alice's list from Monday, and Alice's list from Tuesday is accepted
- **THEN** the watch reports Tuesday's list and the removal of Monday's

#### Scenario: An older version arrives late
- **WHEN** Alice's list from Tuesday is watched and her list from Monday is accepted afterwards
- **THEN** the watch reports nothing

#### Scenario: Deletion
- **WHEN** a watched note is deleted by its author's NIP-09 deletion
- **THEN** the watch reports its removal

#### Scenario: Opening while notes arrive
- **WHEN** 40 watches on Bob's notes open while 200 of Bob's notes are being accepted
- **THEN** each watch, with its opening matches and queued changes applied by id, holds all 200 notes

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

### Requirement: Filter set fields can be live and relay inputs are fixed
A subscription's filters SHALL accept live sets for `ids`, `authors`, `kinds` and single-letter tags. When a live set changes, the subscription SHALL yield the matches that the new values add and the removal of the matches that the removed values drop, and SHALL ask relays for the added values. A live set that is empty SHALL match nothing and open no REQ.

A subscription SHALL accept caller-specified relay URLs only as a plain fixed set captured when the work starts. The fixed set SHALL augment router-selected URLs when routing is enabled, or be the only relay input when routing is disabled. No Fava API SHALL accept a live relay set. Later changes to the caller's source collection SHALL NOT retarget existing work; the caller SHALL start a new operation to use different explicit relay URLs. Router-owned route changes SHALL retain add-only semantics while a route is held: newly selected URLs SHALL be added, earlier router selections SHALL remain, and the captured explicit set SHALL remain unchanged. Explicit relay selection SHALL decide which relays are asked, not which cached events match.

#### Scenario: Following Dave
- **WHEN** a subscription to kind-7 reactions takes its authors from the live set of people Alice follows, and Alice follows Dave
- **THEN** the subscription yields Dave's cached reactions and asks Dave's relays for his reactions

#### Scenario: Unfollowing Eve
- **WHEN** Alice unfollows Eve
- **THEN** the subscription yields the removal of each of Eve's reactions

#### Scenario: Reading only from group hosts
- **WHEN** a subscription starts reading only from a fixed set of its groups' hosts containing H
- **THEN** H is asked, no router is consulted, and no other relay is asked
- **AND** later changes to the caller's group collection do not retarget the subscription

#### Scenario: Nothing liked yet
- **WHEN** a subscription's `ids` come from a live set that is empty
- **THEN** it matches nothing and no relay is asked

### Requirement: A changed request is routed again
When a subscription's request changes, it SHALL be routed again as a new request. The subscription SHALL open the REQs the new route needs before closing the REQs it no longer needs. For a relay whose REQs changed, the subscription SHALL report that relay as not having sent EOSE until it sends `EOSE` for the new REQs.

#### Scenario: An author's relays change
- **WHEN** Dave is added to a subscription's authors and the route for the new request adds Dave's write relay
- **THEN** a REQ on Dave's write relay is opened
- **AND** REQs on relays that the new route no longer uses are closed after the new REQs are open

### Requirement: Per-event mappings count contributions
Mapping each event of a subscription to a set of values SHALL keep a value while at least one current event maps to it, and SHALL drop it when the last such event stops matching.

#### Scenario: Two people liked the same event
- **WHEN** Carol and Bob both reacted `+` to event X, the liked set is mapped from their reactions, and Carol's reaction stops matching
- **THEN** X stays in the liked set until Bob's reaction also stops matching

### Requirement: Protocol crates return live values
Follow lists and NIP-29 saved-group lists SHALL be offered as live values built from subscriptions, and composing those lists SHALL follow every change of their inputs. A relay-dependent NIP-29 operation over a group set SHALL accept a plain fixed group set, derive its group filters and host relay URLs when the operation starts, and SHALL NOT follow later group or host changes. A caller with a live group list SHALL snapshot that list and start new work when it wants a changed set.

Results of the fixed-group operation SHALL remain live as matching events arrive or disappear, relay results change, or the fixed hosts' NIP-11 documents change. Relay-authored group state SHALL be built only from events authored by the host relay's current NIP-11 `self` key.

#### Scenario: Switching accounts in the group feed
- **WHEN** an app derives follows and saved groups from the current account, starts group-state work from a snapshot of Alice's groups, and the current account switches from Alice to Bob
- **THEN** the follow list and saved-group list become Bob's with no app code reacting to the switch
- **AND** the existing group-state work remains on Alice's captured groups until the app starts new work from a snapshot of Bob's groups

#### Scenario: The host's key changes
- **WHEN** the host relay's document changes from key A to key B
- **THEN** the group's state is built from events authored by key B and no longer from events by key A

### Requirement: Dropping a subscription releases its work
When a subscription and every value derived from it are dropped, fava SHALL close its REQs, drop its route and stop watching its inputs.

#### Scenario: Leaving a screen
- **WHEN** an app drops the only subscription reading relay R
- **THEN** its REQs on R are closed, and R's connection is closed if nothing else holds it
