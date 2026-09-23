# event-ingest Specification

## Purpose

Define how fava ingests an event: a held copy goes to the store unverified, an event that isn't newer than the best known version of its coordinate is ignored, and anything worth ingesting is verified, saved and streamed to matching observers, together with the removals it causes.

## Requirements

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

### Requirement: Only a newer version of a coordinate is ingested
For a replaceable or addressable event, fava SHALL compare the event with the best known version of its coordinate in nostr's `Event` order: newest `created_at` first, then lowest id. fava SHALL remember best versions in a bounded memory and ask the store when that memory does not know one. An event that is not newer SHALL be ignored: not verified, not saved, not streamed. A newer event SHALL be verified, saved and streamed. fava SHALL also stream the removal of the version it replaces to every observer whose filters could match that version by its id, kind, author, `created_at` and `d` tag, even when the newer event does not match that observer's filters.

#### Scenario: A newer profile
- **WHEN** an observer on Alice's kind 0 holds her profile 1, and her newer profile 5 is accepted
- **THEN** the observer receives 5 and the removal of 1

#### Scenario: A new list that no longer matches
- **WHEN** an observer on kind 3 tagging Dave holds Alice's contact list naming Dave, and her newer list without Dave is accepted
- **THEN** the observer receives the removal of the old list and does not receive the new one

#### Scenario: An older profile arrives late
- **WHEN** Alice's profile 5 is the best known version and her older profile 1 is accepted
- **THEN** nothing is verified, saved or streamed

#### Scenario: A coordinate not in memory
- **WHEN** the store holds Alice's profile 5, fava's memory does not know her kind 0, and her older profile 1 is accepted
- **THEN** fava asks the store for her current kind 0 and ignores 1

#### Scenario: Two versions from two relays at once
- **WHEN** Alice's profiles from Monday and Tuesday are accepted at the same moment from two relays while an observer on her profile is open
- **THEN** the store holds only Tuesday's, and a subscription on her profile ends showing only Tuesday's, whatever order the two reach it in

### Requirement: Deletions stream the removals they cause
fava SHALL verify, save and stream a NIP-09 deletion. It SHALL stream the removal of each stored event the deletion names by id that the deletion's author wrote, and of each stored version of an address the deletion names that its author wrote with `created_at` at or before the deletion's, to the observers whose filters match that event. fava SHALL find these targets before the deletion is saved.

#### Scenario: Deleting a note
- **WHEN** an observer on Alice's notes holds note 2, and Alice's deletion naming note 2 is accepted
- **THEN** the observer receives the removal of note 2

#### Scenario: Someone else's deletion
- **WHEN** Mallory's deletion naming Alice's note 2 is accepted
- **THEN** no observer receives the removal of note 2

### Requirement: Other events are streamed after they are saved
fava SHALL save a non-replaceable, non-ephemeral event that it will ingest, and only then stream it to every observer whose filters match.

#### Scenario: A new note
- **WHEN** observers on Alice's notes and on `kinds:[1]` are open, and Alice's new note 6 is accepted
- **THEN** both observers receive note 6

### Requirement: Ephemeral events are streamed and never saved
fava SHALL verify an ephemeral event, stream it to matching observers once however many relays send it, and never save it.

#### Scenario: A typing indicator from three relays
- **WHEN** ephemeral event X is accepted from three relays in a row while an observer matches it
- **THEN** the observer receives X once and no store query returns X

### Requirement: One acceptance receives one occurrence batch
fava SHALL accept an ordered batch of typed events with exactly one source applying to the complete batch. It SHALL NOT repeat the source in a wrapper around each event. Local acceptance SHALL use the same operation with one event and the app as source. Relay acceptance SHALL use that operation directly; no relay-specific acceptance interface SHALL exist.

#### Scenario: One relay sends a burst
- **WHEN** relay R sends events A through J on one relay subscription
- **THEN** fava accepts one ordered batch A through J with source R carried once

#### Scenario: The app accepts one event
- **WHEN** the app accepts event A locally
- **THEN** fava runs the same acceptance operation for the one-event batch A with the app as source

#### Scenario: One malformed event in a batch
- **WHEN** one event in a relay batch fails canonical-id or signature verification and the others pass
- **THEN** that event alone is refused and cannot affect the valid events' ordered store transaction

### Requirement: Transactional retention alone gates emission
After applying a verified batch atomically, the store SHALL report whether each input event is held or dropped in the final state produced by the complete batch. fava SHALL emit only planned additions whose corresponding final result is held. It SHALL NOT ask the store again whether an input survived.

#### Scenario: An event is deleted later in its batch
- **WHEN** one verified batch contains note N followed by its author's deletion of N
- **THEN** the transaction reports N dropped, no observer receives N as an addition, and the deletion's retained result is reported independently

#### Scenario: A store rejects the transaction
- **WHEN** the store fails to apply a verified batch
- **THEN** none of the batch is retained or emitted and every affected acceptance result reports the store failure

### Requirement: fava-events keeps no event bodies
For each observer, `fava-events` SHALL keep only its filters and the changes it has not yet read. It SHALL NOT keep the events an observer was given, including the matches returned when the observer opened.

#### Scenario: Two observers of the same profile
- **WHEN** two observers on Alice's kind 0 are open and her profile 5 is accepted
- **THEN** each receives 5, and `fava-events` holds no copy of 5 once both have read it

### Requirement: Every attributable accepted copy is verified independently
Every accepted Event occurrence that may add a source SHALL verify its canonical
id and signature before attribution, retention or delivery. An occurrence that
can change no accepted-owner fact MAY skip verification. One invalid occurrence
in a batch SHALL be refused without refusing independent valid occurrences.

#### Scenario: The same note from five relays
- **WHEN** note N is accepted from relays R1 through R5 in turn
- **THEN** every occurrence is verified before attribution, and the stored N lists R1 through R5

#### Scenario: A forged signature
- **WHEN** a new event with an invalid signature is accepted
- **THEN** it is refused, no store query returns it, and no watch reports it

#### Scenario: Five relays at once
- **WHEN** note N, not yet stored, is accepted from five relays at the same moment while 100 watches match it
- **THEN** each watch reports N exactly once, and the stored N lists all five relays as sources

#### Scenario: One forged event in a burst
- **WHEN** a relay's burst of six notes, one with a bad signature, is accepted together
- **THEN** the five valid notes are saved and delivered, and only the forged one is refused

### Requirement: Delivery reaches every holder once and waits on no observer
`fava-events` SHALL deliver each held event to each watch whose filters match it exactly once, however many relays send it, with work that grows with the number of watches that receive it rather than with the number of open watches. Delivery SHALL NOT wait for any watch to be drained, and draining or reading a watch SHALL NOT wait for delivery to other watches. A watch's queued changes SHALL be the difference between what it held when last drained and what it holds now, so a watch that is not drained SHALL keep at most one queued change per Event it held then or holds now.

#### Scenario: Ten thousand holders
- **WHEN** 10,000 watches share a filter, 10,000 other watches follow other authors' profiles, and one note matching the shared filter is accepted
- **THEN** exactly 10,000 changes are queued, one to each watch sharing the filter and none to the others

### Requirement: Events accepted together are saved in order and delivered by bounded batch
Events accepted together SHALL be saved in the order given. Relay ingress SHALL bound each acceptance batch so a watch receives the first events of a large burst without waiting for the whole burst to be verified and saved.

#### Scenario: The first event of a large burst
- **WHEN** a relay's burst of 1,000 notes is accepted and only the first matches a watch
- **THEN** the watch is woken with the first note before the burst's last note is saved

### Requirement: The facade accepts events only as the app's own
An event app code accepts through the facade SHALL be recorded with the app itself as its only source. The facade SHALL offer no way to record a relay as the source of an event; relay sources SHALL come only from events relays send.

#### Scenario: An app accepts an event
- **WHEN** app code accepts a signed note through the facade
- **THEN** the stored note lists the app itself as its only source, and no relay
