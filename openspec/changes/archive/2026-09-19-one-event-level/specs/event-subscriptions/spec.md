## RENAMED Requirements

- FROM: `### Requirement: The event cache can be watched by filter`
- TO: `### Requirement: One event level answers every observation`
- FROM: `### Requirement: Unsigned publications appear at once and keep their identity`
- TO: `### Requirement: Every publication enters the event level at once and keeps its identity`

## MODIFIED Requirements

### Requirement: One event level answers every observation
Fava SHALL have one public event level for a set of filters. Public query SHALL
read it, count SHALL count it, watch SHALL follow a `Request` with both relay
work and routing disabled, and subscribe SHALL follow that Request while retaining
its resolved relay work. The
four operations SHALL use the same source admission, NIP-01 filter matching,
replacement and addressable winner selection, NIP-09 deletion effects, expiry
and ordering. Query, watch and subscribe SHALL apply each filter's limit; count
SHALL remove limits before the same reduction, as its count contract requires.
No operation SHALL have an accepted-only, publication-only, unsigned-only or
pending-only event path.

Every result SHALL be an `EventRecord` carrying one `Event` and its sources.
There SHALL be no public `Match` wrapper, signed or unsigned result variant, or
origin flag. A retained publication SHALL contribute `Source::Local`; a
retained accepted copy of the same id SHALL supply the Event and enrich that one
record rather than create another result. Signature bytes and sources MAY change
without changing the event id.

Query SHALL return the current records in Nostr Event order. Count SHALL return
the number of distinct current records and SHALL ignore filter limits. Watch and
subscribe SHALL start from the corresponding current records and then report
records that enter or change and the ids that leave. Opening a watch or
subscription SHALL lose no concurrent level change. A wake SHALL carry no event
truth of its own; the observer SHALL read the owner state or accepted-event
changes the wake announces. Nothing SHALL poll.

A watch SHALL place no route or relay demand, consult no router, and make no
network request, regardless of Fava's default Scope. It SHALL accept the same
public fixed and live filter inputs as subscribe. Its level input SHALL include
every Event retained by either owner, and its current results SHALL apply the
same reduction as query. A publication of an ephemeral kind SHALL therefore remain current while
its publication is retained; an incoming ephemeral Event retained by neither
owner MAY be emitted to an already-open watch or subscription but SHALL NOT
become current state for query, count or a later opening. When a retained Event
expires, every open watch and subscription holding it SHALL report its removal
so their current results remain equal to a fresh query.

#### Scenario: Four operations see one level
- **WHEN** Alice has one stored note and one admitted publication matching the same filters
- **THEN** query returns both records, count gives 2, and watch and subscribe open with those same two records

#### Scenario: Watching asks no relay
- **WHEN** an app opens a watch through a Scope that enables relay work and routing
- **THEN** no router is consulted, no relay demand is placed, and no connection is acquired for the watch

#### Scenario: A watch follows a live filter
- **WHEN** a watch Request takes ids from a live set and that set changes
- **THEN** the same relay-free Subscription follows the new ids without reopening

#### Scenario: Router metadata does not inherit app source defaults
- **WHEN** an app disables cache history or restricts admitted relays in its default Scope before installing a built-in metadata router
- **THEN** the router's public scoped watch still observes eligible stored and queued local metadata through one EventRecord level
- **AND** it opens no route, relay demand, connection or request

#### Scenario: A newer relay list replaces the old one
- **WHEN** the level holds Alice's kind-10002 list from Monday and her Tuesday list enters from either the publishing queue or accepted Events
- **THEN** query, count, watch and subscribe all use Tuesday's list and not Monday's

#### Scenario: An older version arrives late
- **WHEN** Alice's Tuesday list is current and her Monday list enters afterwards from either source
- **THEN** the level does not change

#### Scenario: Deletion
- **WHEN** a retained NIP-09 deletion applicable to a current note enters from either source
- **THEN** the note leaves query, count, watch and subscription results

#### Scenario: Accepted support prevents local resurrection
- **WHEN** a retained publication matches a caller filter but its author's retained accepted deletion targets it, or a different accepted Event is the current winner for its coordinate
- **THEN** the publication stays hidden even when that deletion or winning Event does not match the caller filter
- **AND** the support Event appears only when a caller filter independently matches it

#### Scenario: Accepted truth controls filtering for an equal claimed id
- **WHEN** a malformed publication copy matches a caller filter but a verified accepted Event with the same claimed id has a body that does not match it
- **THEN** the level uses the accepted body before filtering and omits that id
- **AND** the publication copy cannot enter output by shadowing the accepted body

#### Scenario: Expiration keeps live and snapshot reads equal
- **WHEN** a current note's expiration passes
- **THEN** a fresh query omits it and every open watch and subscription holding it reports its removal

#### Scenario: Opening while notes arrive
- **WHEN** 40 observations open while 200 matching notes enter the level
- **THEN** each observation's first readable current results contain all 200 notes exactly once

#### Scenario: Nothing polls
- **WHEN** no owner, deadline, request, route or relay edge occurs
- **THEN** an open observation performs no read

### Requirement: A subscription streams its results
Subscribing to filters SHALL give a subscription that follows the one event
level and yields first each current `EventRecord`, then, as they happen:

- each record that enters or changes;
- the id of each record that leaves;
- each relay the route asks, with the filters asked on it, when the route first asks it;
- the removal of a relay the route no longer asks;
- for each relay it reads from, EOSE once that relay has sent `EOSE` for every REQ the subscription has open on it;
- the relay's message when that relay sends `CLOSED`.

Each event id SHALL be yielded once per level change however many publication
entries or relays contribute it. Subscribing SHALL return with its current
records already readable and before asking any relay. A relay's EOSE SHALL be
yielded after every event that relay sent before its `EOSE`; a reader attached
after an EOSE or CLOSED answer SHALL still receive the corresponding current
EOSE or CLOSED item. Relays
SHALL contribute by accepting events into the same level; publications SHALL
contribute by entering the publishing queue. The event path SHALL be the same
one watch, query and count use.

#### Scenario: Cached first, then the network
- **WHEN** an app subscribes to Bob's notes, two are current, and relay R sends a third, then `EOSE`
- **THEN** the subscription yields the two current notes, then the third, then EOSE for R

#### Scenario: A publication is not a second result kind
- **WHEN** one current note came from a relay and another came from the publishing queue
- **THEN** the subscription yields both as `EventRecord` values through the same event item

#### Scenario: A relay joins the request
- **WHEN** a subscription reads relay1 with Alice's narrowed filter and the route later adds relay2 with Bob's narrowed filter
- **THEN** it yields relay2 with the filters asked there, and relay2's events and EOSE are yielded afterwards

#### Scenario: The route drops a relay
- **WHEN** the route no longer asks relay2 and no other covered author needs it
- **THEN** the subscription yields relay2's removal

#### Scenario: Two relays send the same event
- **WHEN** relays R and S both send note N
- **THEN** the subscription holds one record for N whose sources include R and S

#### Scenario: A result is replaced
- **WHEN** a subscription to Bob's profile holds his kind 0 and a newer kind 0 from Bob enters the level
- **THEN** the subscription yields the new profile and the removal of the old one

### Requirement: A subscription's current results can be read at any time
A subscription SHALL give its current results as a live value containing:

- exactly the `EventRecord` values a fresh query of the same event level and resolved source admission would return;
- for each relay its current request runs on, the filters asked on that relay and that relay's execution status:
  - **WaitingRelay**: the relay is not connected and its REQ is held until the relay connects;
  - **Asked**: its REQ has been sent on the open connection and the relay has not yet sent `EOSE` for every REQ the subscription has open on it;
  - **Eosed**: that relay has sent `EOSE` for every REQ the subscription has open on it;
  - **Closed**: the relay has sent `CLOSED` for those REQs and none remain open on it, with the relay's message;
- whether every relay the request runs on is Eosed or Closed, which SHALL be true when the request runs on no relay;
- the last failure reading the event level, until a later read succeeds.

A relay reported Eosed SHALL be reported WaitingRelay once its connection
drops, then Asked once its REQ is written on the reconnected relay. Event-level
changes SHALL NOT alter relay execution state, and relay execution changes SHALL
NOT create another event result path.

#### Scenario: Current results equal query
- **WHEN** query and a subscription use the same filters and resolved source admission
- **THEN** the subscription's current event records equal the query result at every read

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
- **THEN** R's status reads WaitingRelay
- **AND** reads Asked once its REQ is written after reconnecting
- **AND** reads Eosed again once R answers the re-sent REQ

#### Scenario: No relay work is complete
- **WHEN** a watch or relayless subscription has no relay entries
- **THEN** its whole-subscription completion flag reads true

#### Scenario: A relay refuses the request
- **WHEN** relay R answers `CLOSED` with `restricted: members only`
- **THEN** R's status reads Closed with that message

#### Scenario: A reader attaches after refusal
- **WHEN** relay R is already Closed with `restricted: members only` when a reader attaches
- **THEN** the reader receives R's addition and current CLOSED message after current event records

### Requirement: Every publication enters the event level at once and keeps its identity
Admitting a publication SHALL fix its author and `created_at`, calculate its
final event id, and put one `EventRecord` with `Source::Local` into the event
level before `publish` returns. `EventInput::Event` SHALL name the Event input;
there SHALL be no `EventInput::Signed` alias. An admitted builder that has no
signature SHALL use an all-zero signature. An input Event with a nonzero
signature SHALL keep its supplied Event unchanged. Any all-zero Event SHALL
follow the signing path. A builder or all-zero Event whose author has no
configured signer SHALL be refused before admission. Signing SHALL replace the
all-zero Event with the signer's returned Event only when its author, id and
body are unchanged.

Every retained publication SHALL remain a contributor to the event level
whether it is waiting for a signer, signed, accepted, refused by acceptance,
failed, terminal, stopped or ephemeral. Those conditions SHALL change
publication progress only. None SHALL decide event visibility, remove the local
source, or mint a second result. Publications have no removal operation, so an
admitted publication remains retained across restart. Multiple publications of
one event id SHALL still contribute one current record.

The complete level SHALL apply its ordinary Nostr rules without an origin term.
A queued replaceable or addressable Event MAY therefore win its coordinate, and
a queued NIP-09 deletion SHALL apply immediately. Signing failure or stopping
SHALL NOT reveal an older coordinate version or undo a deletion while the
publication remains retained.

#### Scenario: Offline publish
- **WHEN** Alice publishes a note while her signer is unavailable
- **THEN** query, count, watch and subscribe see one local record with the note's final id and an all-zero signature

#### Scenario: Signing updates the same record
- **WHEN** that note is signed
- **THEN** the same event-id record changes to the real signature without a removal or a second result

#### Scenario: Following someone offline
- **WHEN** Alice publishes a contact list adding Dave while her signer is unavailable
- **THEN** the all-zero-signature list participates immediately and hides the older current list under the ordinary coordinate rule

#### Scenario: Signing fails
- **WHEN** signing fails for an admitted publication
- **THEN** its publication reports the failure and its local event record remains in the level

#### Scenario: Event input uses the same path
- **WHEN** an app publishes an Event with a nonzero signature
- **THEN** it enters the same level through the same result shape with its supplied signature

#### Scenario: No signer refuses all-zero admission
- **WHEN** an app publishes a builder or all-zero Event for an author with no configured signer
- **THEN** publishing is refused and creates no publication or event-level record

#### Scenario: Failure does not hide caller intent
- **WHEN** signing or acceptance fails for an admitted publication
- **THEN** its publication reports the failure and its local event record remains in the level

#### Scenario: Stop ends work, not visibility
- **WHEN** an admitted publication is stopped
- **THEN** its signing, routing and sending work ends and its retained local event record remains in the level

#### Scenario: Acceptance enriches one record
- **WHEN** a queued Event is accepted and retained under the same id
- **THEN** the level still contains one record for that id, with no removal between the local and accepted facts

#### Scenario: Verified truth wins an equal claimed id
- **WHEN** a malformed publication Event and a verified accepted Event claim the same id
- **THEN** the one record uses the accepted-owner Event and unites their sources

#### Scenario: Queued deletion applies immediately
- **WHEN** Alice publishes a NIP-09 deletion of her current note while its signature is still all zero
- **THEN** the deletion is current and the note leaves all four observation results

#### Scenario: Ephemeral publication remains current
- **WHEN** the app publishes an ephemeral-kind Event
- **THEN** it remains in query, count, watch and subscription current results while the publication remains retained

#### Scenario: Restart preserves the level
- **WHEN** Fava restarts with retained publications awaiting signing, failed, accepted and stopped
- **THEN** every one contributes the same local event-id record it contributed before restart
