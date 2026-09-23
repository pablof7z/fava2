# event-subscriptions Specification

## Purpose
Let an app ask for events by filter and receive the ones it has, then everything that arrives or goes away — including its own publications before they are signed — while fava routes the request and keeps the right relays asked as the request changes.

## Requirements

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
When a subscription's request changes, it SHALL be routed again. Every REQ the
new request wants SHALL be held before any unwanted REQ is released, without a
waiting period between those operations. A REQ wanted by both requests SHALL
be kept rather than released and reacquired. A relay whose REQs changed SHALL
not read Eosed for the new request until those REQs receive EOSE.

#### Scenario: An author's relays change
- **WHEN** Dave is added to the authors and the new route adds Dave's write relay
- **THEN** Dave's REQ is held before REQs no longer wanted are released

#### Scenario: A REQ both requests want is kept
- **WHEN** a changed request still asks relay R for the same filter
- **THEN** R's REQ is not released and R is not reported as removed or re-added

#### Scenario: No timed handoff
- **WHEN** a request changes from relay R to relay S
- **THEN** S's REQ is held before R's is released and no timer separates them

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
When a subscription and every value derived from it are dropped, Fava SHALL
close its REQs, drop its route and stop watching its inputs. Release SHALL occur
with the last holder and SHALL NOT wait for a background task, timer or later
read.

#### Scenario: Leaving a screen
- **WHEN** an app drops the only subscription reading relay R
- **THEN** its REQs on R close and R's connection closes if nothing else holds it

#### Scenario: Nothing outlives the last holder
- **WHEN** the last holder is dropped
- **THEN** its route and every held REQ are released immediately

### Requirement: A subscription's relay work is the demand it holds
A subscription's relay work SHALL be exactly the demand it holds: one route for
its applied request and one REQ per relay-and-filter pair that request wants. A
subscription SHALL report no relay for which it holds no REQ, and a released
REQ SHALL NOT affect results afterwards. The whole-subscription completion flag
SHALL be false while held demand does not yet correspond to the applied request
and SHALL be true when no relay work is required.

#### Scenario: A released REQ cannot affect results
- **WHEN** a request releases relay R and R later answers the released REQ
- **THEN** the subscription never reports R from that answer

#### Scenario: The route has not answered the changed request
- **WHEN** a subscription's authors change and the new request has not yet been routed
- **THEN** the whole-subscription completion flag reads false

#### Scenario: No relay work
- **WHEN** a watch or subscription asks no relay
- **THEN** it reports no relay and its whole-subscription completion flag reads true

### Requirement: A relay's status is derived from its held REQs
A subscription SHALL derive each relay's status from the current states of the
REQs it holds on that relay. It SHALL report Closed when none remains open,
with the last close message; Eosed when every open REQ is Eosed; WaitingRelay
when every open REQ is WaitingRelay; and Asked otherwise. It SHALL read each
REQ state once for one fold. A disconnected relay SHALL therefore read
WaitingRelay until its REQs are written again, then Asked until all open REQs
are Eosed or Closed.

#### Scenario: Connection drops after EOSE
- **WHEN** relay R is Eosed and its connection drops
- **THEN** R reads WaitingRelay
- **AND** R reads Asked after its REQs are written on the reconnected relay
- **AND** R reads Eosed again after the re-sent REQs receive EOSE

#### Scenario: One REQ is Eosed and another is not written
- **WHEN** one held REQ on relay R is Eosed and another reads WaitingRelay
- **THEN** R reads Asked because its open REQs are in mixed states

#### Scenario: Every REQ is waiting
- **WHEN** every held REQ on relay R has not yet been written on its current connection
- **THEN** R reads WaitingRelay

#### Scenario: A relay refuses every REQ
- **WHEN** every held REQ on relay R is Closed
- **THEN** R reads Closed with the last close message

### Requirement: Relay stream items are changes of relay results
A subscription's relay items SHALL be the changes between the relay results it
last reported and its current relay results:

- a newly asked relay yields one addition with all filters asked there;
- a relay no longer asked yields one removal;
- a relay entering Eosed yields EOSE, and yields it again after leaving and
  re-entering Eosed; and
- each REQ entering Closed yields its close message, so two closed REQs may
  yield the same relay message twice.

A relay that remains asked SHALL NOT yield removal or another addition merely
because its filters changed. A reader attaching later SHALL receive additions,
EOSE and CLOSED corresponding to the relay results current at attachment.

#### Scenario: Two filters routed to one relay
- **WHEN** relay R is asked for Alice's and Bob's filters
- **THEN** R is yielded once with both filters

#### Scenario: Two REQs on one relay are refused
- **WHEN** two held REQs on R close with `restricted: members only`
- **THEN** the subscription yields that close message twice

#### Scenario: EOSE after reconnect
- **WHEN** R yielded EOSE, disconnected, and later answers the re-sent REQs with EOSE
- **THEN** the subscription yields EOSE for R again

#### Scenario: A relay's filters change without leaving
- **WHEN** the applied request changes R's filters but still asks R
- **THEN** no removal or addition is yielded and current results contain the new filters

#### Scenario: A late reader sees current relay results
- **WHEN** a reader attaches while R is Eosed and S is Asked
- **THEN** it receives both relay additions and R's current EOSE

### Requirement: Matching an accepted event does not grow with unrelated observations
Matching an accepted Event to open accepted Watches SHALL examine only Watches
whose filters name that Event's id, author, kind or one of its tag values, or
that name none of those fields. Filters whose reusable candidate predicates are
equal SHALL be checked once. The set of Watches changed SHALL equal a linear
check of every Watch's complete filters. Replacement and deletion removals SHALL
reach Watches that held the removed record even when the causing Event does not
match their filters.

#### Scenario: Ten thousand profile watches
- **WHEN** 10,000 accepted Watches each follow one different author's kind 0 and one of those authors publishes a note
- **THEN** one complete filter is checked and no Watch receives the note

#### Scenario: Ten thousand identical filters
- **WHEN** 10,000 accepted Watches share the same filter and a matching Event is accepted
- **THEN** the reusable filter predicate is checked once and all 10,000 Watches receive the Event

#### Scenario: Removal caused outside the filter
- **WHEN** a Watch holds Bob's note and Bob's accepted deletion removes it without itself matching the Watch filter
- **THEN** the Watch reports the note's removal

### Requirement: Identical observations share their work
Observations with identical result and relay-work inputs SHALL share one combined
opening and one immutable current value while each reader yields its own items.
The sharing identity SHALL include filters, resolved `Scope` and `Sources`, route
and relay request inputs, and the identities of the Events and Publications
owners. Mutable inputs SHALL compare by owner identity, not by coincidentally
equal current values. Concurrent equal openings SHALL create one shared opening.
When its last holder is dropped, no work SHALL remain for it.

#### Scenario: Ten thousand identical subscriptions
- **WHEN** 10,000 subscriptions over the same owners and request observe Bob's notes and Bob's note N enters
- **THEN** N is applied to their shared current value once
- **AND** each reader yields N once

#### Scenario: Equal values from different owners
- **WHEN** two observations currently have equal mutable inputs owned by different values and one owner changes
- **THEN** only the observation using that owner changes

#### Scenario: Two identical subscriptions made at once
- **WHEN** two identical subscriptions are opened concurrently
- **THEN** they share one combined opening and one set of relay REQs

### Requirement: A stalled reader does not affect another reader
A reader that stops reading SHALL NOT delay accepted ingest or change the items
or order yielded to another reader. It SHALL retain at most one unread event
transition per id. A later change or removal for that id SHALL replace its unread
transition; an id that enters and leaves before the reader reads it SHALL yield
no event item. Relay EOSE and CLOSED items SHALL all be retained in order.
Current results SHALL remain the source of truth.

#### Scenario: One stalled subscription
- **WHEN** subscriptions A and B share Bob's notes and profile, B stops reading, and 1,000 notes, replacements and deletions enter
- **THEN** A yields the same items in the same order as when B is absent

#### Scenario: A reader falls behind
- **WHEN** a reader has yielded Bob's profile P0 and stops while 1,000 newer profiles enter
- **THEN** on resuming it yields the removal of P0 and Bob's current profile, without the 999 superseded profiles

#### Scenario: A seeded record leaves before it is read
- **WHEN** a reader is created while note N is current and N leaves before the reader reads its first item
- **THEN** the reader yields no event item for N

### Requirement: Accepted updates cost what changed
An accepted Watch addition or removal SHALL update combined observation results
with work proportional to the changed accepted records and affected coordinate
groups, not the total current result count. Reading current results SHALL share
the immutable value already built. A Publications owner edge MAY rescan retained
publications; accepted Watch churn SHALL NOT rescan them.

#### Scenario: One new note in a large feed
- **WHEN** an observation holds 10,000 records and one matching accepted note enters
- **THEN** the accepted update touches that note and its affected reduction group, not every current record

#### Scenario: Reading repeatedly
- **WHEN** an app reads current results after every change
- **THEN** each read shares the value already built rather than copying all records
