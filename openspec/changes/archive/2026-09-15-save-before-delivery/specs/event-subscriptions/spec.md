## MODIFIED Requirements

### Requirement: The event cache can be watched by filter
fava SHALL let a caller watch filters. A watch SHALL start from every stored event that currently matches. After that it SHALL receive each matching event fava ingests, and the removal of each event a newer version replaces or a deletion removes. Watches SHALL belong to `fava-events`, never to the store. Opening a watch SHALL lose no event accepted at the same time. When an event's expiration passes while a watch is open, later openings SHALL NOT include it, and the open watch SHALL NOT report it as removed. Watching SHALL NOT make any network request.

#### Scenario: A newer relay list replaces the old one
- **WHEN** a watch on kind 10002 started from Alice's list from Monday, and Alice's list from Tuesday is accepted
- **THEN** the watch reports Tuesday's list and the removal of Monday's

#### Scenario: An older version arrives late
- **WHEN** Alice's list from Tuesday is watched and her list from Monday is accepted afterwards
- **THEN** the watch reports nothing

#### Scenario: Deletion
- **WHEN** a watched note is deleted by its author's NIP-09 deletion
- **THEN** the watch reports its removal

#### Scenario: Opening while notes arrive
- **WHEN** 40 watches on Bob's notes open while 200 of Bob's notes are being accepted
- **THEN** each watch, with its opening matches and queued changes applied by id, holds all 200 notes
