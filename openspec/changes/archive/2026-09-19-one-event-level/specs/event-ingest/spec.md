## MODIFIED Requirements

### Requirement: Only an event that will be ingested is verified
For the accepted-ingest path, Fava SHALL reject a recently seen ephemeral event
and an older or equal replaceable event before cryptographic verification
because neither can change an accepted fact. Every other input entering through
accepted ingestion that can be stored, emitted as an accepted occurrence, or
add an accepted source SHALL pass canonical-id verification and signature
verification before that effect. A known stored event SHALL therefore be
verified before a new relay source is recorded. A failed check SHALL change and
report no accepted fact for that input.

A publication admitted through the trusted publish operation SHALL contribute
its retained Event to the public event level with `Source::Local` before
signing, without entering accepted ingestion. Its all-zero signature SHALL
therefore neither be verified nor treated as accepted. It SHALL NOT be stored
in the accepted event store, sent to a relay, or gain a relay source until the
real-signature Event crosses the ordinary accepted-ingest and send boundaries.
Failure at that later boundary SHALL leave accepted facts unchanged without
removing the retained local publication Event. Ordinary replies and tags MAY
use an `EventTarget` for that local Event. A `RepostTarget` SHALL be constructed
only after canonical-id and signature verification because repost content may
embed the complete target Event.

#### Scenario: A queued builder is visible but not accepted
- **WHEN** the app admits an EventBuilder while its signer is unavailable
- **THEN** its all-zero-signature Event is visible with `Source::Local`
- **AND** it is not in accepted storage, has no relay source, and is sent to no relay

#### Scenario: Repost requires a verified target
- **WHEN** an app converts an all-zero or invalid `EventTarget` into a `RepostTarget`
- **THEN** conversion is refused and no repost publication is admitted

#### Scenario: A queued Event can still be referenced
- **WHEN** an app replies to an all-zero local Event through `EventTarget`
- **THEN** its ordinary event reference tags are constructed without treating it as a repost target

#### Scenario: The same note from five relays
- **WHEN** note N is accepted from relays R1 through R5 in turn
- **THEN** each relay occurrence is verified before its source is recorded, N is streamed once, and the stored N lists R1 through R5

#### Scenario: A forged signature
- **WHEN** N is already held and another relay sends the same id and body with an invalid signature
- **THEN** the occurrence is refused, its relay is not recorded as a source, N is not streamed again, and any separately retained local publication of N remains unchanged

#### Scenario: A stale replaceable
- **WHEN** Alice's profile from Tuesday is already the best known accepted version and her Monday profile arrives through accepted ingestion
- **THEN** the Monday profile is ignored without canonical-id or signature verification
