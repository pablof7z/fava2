## ADDED Requirements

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

## MODIFIED Requirements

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
