## Purpose

Define the production owner of verified Nostr event truth, including deterministic lifecycle, occurrence, query, revision, and expiry behavior used by downstream subscriptions.

## ADDED Requirements

### Requirement: Events has one verified acceptance door
Events SHALL accept signed Nostr events only through one owner transition. For a previously unknown id it SHALL verify the event id and Schnorr signature, refuse a bad id or signature, and otherwise retain the original event bytes even when protocol-specific content or tags are malformed or unknown.

#### Scenario: Accept a valid unknown event
- **WHEN** a signed event has a correct id and valid signature and its id is unknown
- **THEN** Events atomically records the event as accepted current truth and returns its `EventRecord`

#### Scenario: Refuse a bad id
- **WHEN** signed bytes claim an id that does not match their canonical event id
- **THEN** Events returns `BadId` and commits no Events state

#### Scenario: Refuse a bad signature
- **WHEN** a signed event id is correct but its Schnorr signature is invalid
- **THEN** Events returns `BadSignature` and commits no Events state

#### Scenario: Preserve malformed protocol material
- **WHEN** a valid signed event contains malformed or unknown protocol-specific fields
- **THEN** Events accepts it and preserves its raw content and tags without inventing a protocol failure

### Requirement: Repeat arrivals are idempotent and occurrences are factual
Events SHALL treat a repeat arrival of identical bytes under a known id as the same accepted event without repeating signature verification. It SHALL record a relay occurrence only when that relay actually delivered the event. A new unique occurrence SHALL be a revisioned Events change; a local acceptance or repeated occurrence SHALL add no relay occurrence.

#### Scenario: Repeat identical bytes locally
- **WHEN** identical bytes for a known event id are accepted again without a relay source
- **THEN** Events returns the existing record, performs no second signature verification, and advances no revision

#### Scenario: Same id carries different bytes
- **WHEN** different bytes claim an already known event id
- **THEN** Events returns `BadId` and leaves the existing record unchanged

#### Scenario: First delivery from a relay
- **WHEN** a relay delivers bytes for an already accepted event and that `(event id, relay)` occurrence is new
- **THEN** Events records the occurrence and advances its revision without rewriting the canonical event

#### Scenario: Repeat delivery from the same relay
- **WHEN** the same relay delivers an already recorded event occurrence again
- **THEN** Events changes no state and advances no revision

### Requirement: Visibility follows NIP-01 replacement and addressable coordinates
Events SHALL retain accepted versions while exposing only the current NIP-01 winner for each replaceable or addressable coordinate. Winner selection SHALL be independent of arrival order, and a winner change SHALL atomically retract the old visible winner and expose the new one.

#### Scenario: Newer replacement arrives second
- **WHEN** two valid replaceable events share a coordinate and the later arrival has the greater NIP-01 ordering key
- **THEN** queries expose only the later event as the current winner

#### Scenario: Older replacement arrives second
- **WHEN** the current winner is accepted before an older valid event for the same coordinate
- **THEN** the older arrival is retained but does not replace the visible winner

#### Scenario: Addressable coordinates differ by d tag
- **WHEN** two addressable events have the same author and kind but distinct usable `d` values
- **THEN** Events treats them as distinct coordinates with independent winners

### Requirement: Same-author deletions prevent resurrection
Events SHALL apply valid same-author deletion events to their targets or addressable coordinates and SHALL preserve the deletion fact so a later arrival cannot resurrect deleted state merely because it arrived later. A deletion SHALL NOT delete another author's event.

#### Scenario: Delete an accepted event by id
- **WHEN** an accepted deletion event names an accepted target from the same author
- **THEN** the target stops appearing in ordinary event queries in the same committed transition

#### Scenario: Target arrives after its deletion
- **WHEN** a valid same-author deletion is accepted before the named target arrives
- **THEN** the later target is retained as an accepted fact but never becomes visible

#### Scenario: Different author names a target
- **WHEN** a deletion event names an event authored by another key
- **THEN** that target's visibility is unchanged

### Requirement: Expiry is state-derived and clock-driven
Events SHALL derive at most one current absolute expiry wait from stored state. It SHALL expire events at the earliest usable NIP-40 `expiration` value without requiring later event traffic or polling, and SHALL perform the due-time decision atomically using a wall time supplied by Events.

#### Scenario: Event expires without later traffic
- **WHEN** a visible accepted event reaches its current expiry deadline and no other event arrives
- **THEN** Events commits its expiry, retracts it from current queries, advances the revision, and signals after the new state is readable

#### Scenario: Earlier deadline replaces the wait
- **WHEN** accepting an event creates an expiry deadline earlier than the current wait
- **THEN** Events replaces the wait with the earlier absolute deadline

#### Scenario: Unrelated commit leaves the deadline unchanged
- **WHEN** a transaction changes Events state but leaves the earliest deadline unchanged
- **THEN** Events keeps the current wait rather than restarting it

#### Scenario: Superseded wait completes
- **WHEN** a completion names a deadline that is not the current expiry wait
- **THEN** Events commits no expiry mutation, advances no revision, and emits no signal

#### Scenario: Successful due-time decision retains the same next deadline
- **WHEN** a consumed wait completes successfully and the next stored deadline has the same timestamp
- **THEN** Events installs a fresh wait for that deadline

#### Scenario: Nothing is due
- **WHEN** a current wait triggers but the Events-supplied wall time makes no event due
- **THEN** Events advances no revision, emits no signal, and derives a fresh next wait from stored state

### Requirement: Expiration parsing is tolerant and atomic on arrival
Events SHALL ignore malformed expiration rows, use the earliest value when several usable expiration rows exist, treat equality as due, and atomically store an already-due valid event with its expiry fact without ever making it query-visible.

#### Scenario: Malformed and usable expiration rows coexist
- **WHEN** a valid event contains malformed expiration rows and one usable future expiration row
- **THEN** Events preserves every row and schedules the usable deadline

#### Scenario: Multiple usable expiration rows exist
- **WHEN** a valid event contains several usable expiration values
- **THEN** the earliest value controls expiry

#### Scenario: Event is already due on arrival
- **WHEN** a valid new event's earliest usable expiration is less than or equal to the supplied acceptance wall time
- **THEN** Events stores the accepted and expired facts atomically and the event never enters a current query result

### Requirement: Events exposes complete revisioned query state
Events SHALL expose coherent snapshots identified by a monotonically increasing revision and complete NIP-01 filter evaluation over current visible events. Filters SHALL support ids, authors, kinds, inclusive time bounds, exact case-sensitive single-letter tag values, and accepted-result limits; every candidate SHALL satisfy every filter axis and source-occurrence constraint before counting toward a limit.

#### Scenario: Evaluate a compound filter
- **WHEN** a query combines author, kind, time, and exact single-letter tag constraints
- **THEN** every returned event satisfies every supplied axis and is a current visible event

#### Scenario: Apply a limit
- **WHEN** a query supplies a result limit
- **THEN** the limit counts accepted matches rather than candidate postings examined

#### Scenario: Evaluate an id-constrained filter
- **WHEN** a query names ids together with other filter axes
- **THEN** Events returns only named events that also satisfy every remaining axis and lifecycle rule

#### Scenario: Preserve repeated and valueless tags
- **WHEN** an event has repeated equal tag rows or a single-letter tag without a value
- **THEN** its raw tags remain unchanged, equal index contributions do not duplicate the event, and a valueless row cannot satisfy an exact-value filter

### Requirement: Events changes are readable before notification
After each non-empty committed mutation, Events SHALL expose a new complete current revision and an affected-id or affected-coordinate change description before emitting a wake-only signal. Failed or empty transitions SHALL expose no new revision and emit no signal.

#### Scenario: Commit changes current event truth
- **WHEN** acceptance, occurrence, replacement, deletion, or expiry commits a non-empty mutation
- **THEN** dependants awakened by the signal can immediately read the complete new Events revision and its affected facts

#### Scenario: Transition changes nothing
- **WHEN** an idempotent arrival, stale expiry completion, or empty due-time decision changes no Events state
- **THEN** Events advances no revision and emits no change signal

#### Scenario: Store transaction fails
- **WHEN** a fallible EventStore reports that an acceptance transaction did not commit
- **THEN** Events exposes no partial state and returns a store failure for that operation
