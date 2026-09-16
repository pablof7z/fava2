## RENAMED Requirements

- FROM: `### Requirement: Filter set fields and extra relays can be live`
- TO: `### Requirement: Filter set fields can be live`

## MODIFIED Requirements

### Requirement: The event cache can be watched by filter
Fava SHALL let a caller watch filters through the same event observation used by subscriptions. A public watch SHALL start from every accepted Event and pre-signature publication Event that currently matches. After that it SHALL receive each matching Event that appears or improves, and the removal of each Event that stops matching. Opening a watch SHALL lose no change concurrent with its initial reads. Watching SHALL place no route or relay demand.

`fava-events` SHALL remain the accepted-event source. It SHALL neither retain nor accept a pre-signature Event merely because a public watch can observe it.

#### Scenario: A newer relay list replaces the old one
- **WHEN** a watch on kind 10002 starts from Alice's list from Monday, and Alice's list from Tuesday is accepted
- **THEN** the watch reports Tuesday's list and the removal of Monday's

#### Scenario: An older version arrives late
- **WHEN** Alice's list from Tuesday is watched and her list from Monday is accepted afterwards
- **THEN** the watch reports nothing

#### Scenario: Deletion
- **WHEN** a watched note is removed by its author's accepted NIP-09 deletion
- **THEN** the watch reports its removal

#### Scenario: Opening while notes arrive
- **WHEN** watches on Bob's notes open while accepted and pre-signature notes appear
- **THEN** each watch reaches the complete current matching set without losing a concurrent change

#### Scenario: Watching uses no relay
- **WHEN** an app opens a watch
- **THEN** routing is not consulted and no relay is acquired for it

### Requirement: A subscription streams its results
Subscribing to filters SHALL yield first each current matching `Event`, then each `Event` that starts matching or improves and the id of each Event that stops matching. Event payloads SHALL use `Event` for both accepted and pre-signature values; a pre-signature value SHALL carry the all-zero signature.

A subscription using relays SHALL also report each demanded relay with the filters demanded there, removal of that demand, EOSE after every REQ held for that relay has reached EOSE, and CLOSED with the relay's message. These relay facts SHALL come from routing and relay demands. Each Event SHALL be yielded once however many relays deliver it.

#### Scenario: Cached first, then the network
- **WHEN** an app subscribes to Bob's notes, two accepted notes currently match, and relay R delivers a third then EOSE
- **THEN** the subscription yields the two current notes, then the third, then EOSE for R

#### Scenario: A relay joins the request
- **WHEN** a subscription demands relay1 with Alice's narrowed filter and routing later adds relay2 with Bob's narrowed filter
- **THEN** the subscription reports relay2 with Bob's filters
- **AND** relay2's Events and EOSE follow from its retained demand

#### Scenario: The route drops a relay
- **WHEN** routing no longer demands relay2 and no other work retains that demand
- **THEN** the subscription reports relay2's removal

#### Scenario: Two relays send the same event
- **WHEN** relays R and S both deliver Event N
- **THEN** the subscription yields N once

#### Scenario: A result is replaced
- **WHEN** a subscription holds Bob's accepted profile and a newer accepted profile arrives
- **THEN** the subscription yields the new profile and removal of the old one

### Requirement: A subscription's current results can be read at any time
A subscription SHALL expose its complete current level: every current matching Event and, for each demanded relay, the filters demanded there and the relay demand's current waiting, asked, EOSE, or CLOSED result. It SHALL also expose whether every current relay demand has reached EOSE or CLOSED.

The subscription SHALL derive relay levels from the retained demands. It SHALL NOT infer protocol progress from messages it happened to observe.

#### Scenario: What was asked where
- **WHEN** routing demands Alice's narrowed filter on relay1 and Bob's narrowed filter on relay2
- **THEN** current results show both relays with their respective filters

#### Scenario: Waiting for relay R
- **WHEN** relay R has reached EOSE for every REQ retained by the demand
- **THEN** current results show R as EOSE

#### Scenario: Waiting for an offline relay
- **WHEN** relay R is disconnected while its demand remains
- **THEN** current results show R as waiting
- **AND** show R as asked once its REQ is sent

#### Scenario: Different relays in different states
- **WHEN** R has reached EOSE and S has been asked but has not answered
- **THEN** current results show R as EOSE and S as asked
- **AND** whole-subscription completion is false

#### Scenario: All stored events received
- **WHEN** every current relay demand has reached EOSE or CLOSED
- **THEN** whole-subscription completion is true

#### Scenario: Connection drops after EOSE
- **WHEN** relay R had reached EOSE and its connection reconnects
- **THEN** its retained demand reports waiting or asked until the resent REQ reaches EOSE again

#### Scenario: A relay refuses the request
- **WHEN** relay R answers CLOSED with `restricted: members only`
- **THEN** its demand reports CLOSED with that message

### Requirement: Unsigned publications appear at once and keep their identity
Publishing SHALL fix the Event's `created_at` before signing when necessary so its id is stable. Publications SHALL retain the pre-signature value as an `Event` with the all-zero signature and SHALL answer filtered current reads with it. A matching subscription SHALL expose that Event immediately.

After signing, the signed Event with the same id SHALL be accepted, verified, and made observable before Publications removes the pre-signature value. The accepted signed Event SHALL win over a Publications Event with the same id, and the subscription SHALL yield the signed Event without an intervening removal. This same-id rule SHALL be distinct from replaceable ordering across different ids.

If signing fails, Publications SHALL remove the pre-signature Event and wake observations. A pre-signature replaceable or addressable Event MAY hide the accepted version it would replace only in the observation. A pre-signature deletion SHALL have no deletion effect.

#### Scenario: Offline publish
- **WHEN** Alice publishes a note while her signer is unavailable and a matching subscription is open
- **THEN** the subscription yields an Event with the final id and an all-zero signature
- **AND** once signed, yields the signed Event with that same id and no intervening removal

#### Scenario: Observation opens after publication
- **WHEN** a matching publication already awaits signing when a subscription opens
- **THEN** the subscription obtains it from Publications' filtered current answer

#### Scenario: Following someone offline
- **WHEN** Alice publishes a contact list adding Dave while signing is unavailable
- **THEN** a matching subscription shows the pre-signature list and hides the older accepted list
- **AND** signing promotes the same id without an intervening removal

#### Scenario: Signing fails
- **WHEN** a pre-signature replaceable Event hides an older accepted version and signing fails
- **THEN** the pre-signature Event is removed
- **AND** the older accepted version appears again

#### Scenario: Deletion awaits signing
- **WHEN** a pre-signature deletion names an accepted note
- **THEN** the deletion Event may appear to a matching filter
- **AND** the note is not removed until the signed deletion is accepted

### Requirement: Filter set fields can be live
A subscription's filters SHALL accept live sets for `ids`, `authors`, `kinds`, and single-letter tags. When a live set changes, the subscription SHALL yield matches added by the new values and removals caused by removed values. A live set that is empty SHALL match nothing and place no relay demand.

Relay selection SHALL come from scoped attributes rather than `Request`. `Request::from`, `Request::only_from`, and `Where` SHALL be removed. A live relay set supplied through `via` or `only` SHALL revise the relay demands without making every scoped attribute live.

#### Scenario: Following Dave
- **WHEN** a subscription to kind-7 reactions takes authors from a live followed set and Dave is added
- **THEN** it yields Dave's current reactions and revises its relay demands for Dave's reactions

#### Scenario: Unfollowing Eve
- **WHEN** Eve is removed from a live author set
- **THEN** the subscription reports removal of each of Eve's Events that no longer matches

#### Scenario: Reading only from group hosts
- **WHEN** a subscription uses `only(hosts)` with a live host set and H is added
- **THEN** H is demanded, no router is consulted, and no other relay is demanded for that subscription

#### Scenario: Nothing liked yet
- **WHEN** a subscription's ids come from an empty live set
- **THEN** it matches nothing and places no relay demand

### Requirement: A changed request is routed again
When routed subscription filters change, routing SHALL recompute the route. Required route and relay demands SHALL be retained before obsolete demands are released when necessary to avoid an avoidable gap. Each route's filters SHALL become the filters demanded from its relay.

#### Scenario: An author's relays change
- **WHEN** Dave is added to a subscription's authors and routing adds Dave's write relay
- **THEN** that relay receives a demand carrying Dave's narrowed filters
- **AND** obsolete demands are released after required demands exist

### Requirement: Dropping a subscription releases its work
When a subscription and every value derived from it are dropped, Fava SHALL stop its event observation and release its route and relay demands. Routing and relays SHALL perform the resulting route, REQ, and connection cleanup.

#### Scenario: Leaving a screen
- **WHEN** an app drops the final subscription demanding relay R
- **THEN** its demand on R is released
- **AND** R closes the physical REQs and connection no other demand retains
