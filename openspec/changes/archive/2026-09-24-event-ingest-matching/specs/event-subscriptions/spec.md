## ADDED Requirements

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
