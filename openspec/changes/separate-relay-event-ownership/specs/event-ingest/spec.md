## MODIFIED Requirements

### Requirement: Only an event that will be ingested is verified
fava SHALL reject a recently seen ephemeral event and an older or equal replaceable event before cryptographic verification because neither can change a retained fact or an app-visible result. Every other event that can be stored, streamed, or add a source SHALL pass canonical-id verification and signature verification before that effect. A known stored event SHALL therefore be verified before a new source is recorded. A failed check SHALL change and report nothing for that event.

#### Scenario: The same note from five relays
- **WHEN** note N is accepted from relays R1 through R5 in turn
- **THEN** each relay occurrence is verified before its source is recorded, N is streamed once, and the stored N lists R1 through R5

#### Scenario: A forged signature
- **WHEN** N is already held and another relay sends the same id and body with an invalid signature
- **THEN** the occurrence is refused, its relay is not recorded as a source, and N is not streamed again

#### Scenario: A stale replaceable
- **WHEN** Alice's profile from Tuesday is already the best known version and her Monday profile arrives
- **THEN** the Monday profile is ignored without canonical-id or signature verification

## ADDED Requirements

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
