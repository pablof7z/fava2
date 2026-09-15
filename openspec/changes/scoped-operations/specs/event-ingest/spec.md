## ADDED Requirements

### Requirement: Watches apply live source visibility
A watch SHALL receive a live, resolved source-visibility input. It SHALL admit an event when at least one known delivery source is admitted, and it SHALL follow visibility revisions for as long as the watch is alive. When visibility narrows, it SHALL remove held events known only from newly disallowed sources. When visibility expands, its opening SHALL query and admit newly visible matches without duplicating held events.

`Source::Local` SHALL identify an event accepted through the application's local acceptance or publication path, regardless of its author.

#### Scenario: A known note later arrives from an admitted relay
- **WHEN** a watch restricted to host H excludes note N received only from S, and H later delivers N
- **THEN** the watch admits N when H delivers it

#### Scenario: A host is removed from a live visibility set
- **WHEN** a watch restricted to hosts H and K holds note N received only from K, and K is removed
- **THEN** the watch reports that N stopped being visible

#### Scenario: Locally accepted event has a foreign author
- **WHEN** a local-only watch matches an event authored by Alice that the app accepted locally
- **THEN** the watch admits the event

### Requirement: Cache admission is explicit per compatible acceptance path
Every accepted batch SHALL carry resolved cache-admission intent. `fava-events` SHALL deliver accepted events to matching watches regardless of that intent, and SHALL give the cache sink only batches whose acceptance path permits caching. This rule SHALL cover regular, replaceable, addressable, and deletion events.

Physical relay work that serves both cache-using and cache-off logical operations MAY accept with caching enabled only when those logical operations are replay-compatible and the batch answers cache-using work. A cache-off logical operation SHALL NOT gain its required complete replay merely by joining already-progressed cache-using work.

#### Scenario: Only cache-off work requested an event
- **WHEN** relay R sends a note solely in answer to cache-off relay work
- **THEN** matching watches receive the accepted note
- **AND** the cache sink does not receive it

#### Scenario: Cache-using compatible work also requested an event
- **WHEN** a relay batch answers replay-compatible cache-using and cache-off logical work
- **THEN** matching watches receive the accepted events
- **AND** the cache sink may receive the batch because cache-using work requested it

#### Scenario: Cache-off replacement does not update storage
- **WHEN** Bob's older profile is cached and a newer profile is received solely for cache-off work
- **THEN** matching live watches may show the newer profile
- **AND** the cache retains the older profile until cache-using work accepts the newer one
