## MODIFIED Requirements

### Requirement: Only an event that can change nothing skips verification
Accepting a recently seen ephemeral event or an older or equal replaceable event SHALL skip cryptographic verification because it can change no retained fact or app-visible result. Every other event, including a copy of an event the store already holds that may add a source, SHALL verify its canonical id and signature first. An invalid event SHALL be refused without saving, source attribution, or delivery. An invalid event accepted together with others SHALL be refused alone.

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

## ADDED Requirements

### Requirement: Delivery reaches every holder once and waits on no observer
`fava-events` SHALL deliver each held event to each watch whose filters match it exactly once, however many relays send it, with work that grows with the number of watches that receive it rather than with the number of open watches. Delivery SHALL NOT wait for any watch to be drained, and draining or reading a watch SHALL NOT wait for delivery to other watches. A watch's pending changes SHALL be the difference between what it held when last drained and what it holds now, so a watch that is not drained SHALL keep at most one pending change per event it held then or holds now.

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
