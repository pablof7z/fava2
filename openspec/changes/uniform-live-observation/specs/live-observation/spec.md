## Purpose

provide independent observation of a current in-memory value, with explicit closure and readable retained snapshots, without polling or retaining the producing owner.

## ADDED Requirements

### Requirement: Current immutable value

a value and its live views SHALL expose the same current immutable snapshot. reading SHALL NOT start work or consume notifications, and the returned snapshot SHALL NOT hold a lock that prevents the producer from updating another value.

#### Scenario: Retained snapshot does not block publishing
- **WHEN** a caller retains a snapshot while the producer sets a replacement
- **THEN** the producer proceeds, the retained snapshot remains unchanged, and a new read sees the replacement

### Requirement: Independent attachment and cursors

each live attachment or cloned live view SHALL have an independent cursor. attachment SHALL precede the first possible snapshot read. previously set state SHALL remain readable without replay.

#### Scenario: Independent readers
- **WHEN** one of two live readers consumes a notification
- **THEN** the other reader's cursor is unaffected

#### Scenario: Attachment race
- **WHEN** a update occurs between attachment and the first snapshot read
- **THEN** it is visible in that read or a subsequent notification and read

### Requirement: Coalesced observation

notifications SHALL indicate that current state should be reread, not carry the authoritative state. updates MAY coalesce. reads SHALL not regress within the same value's history; a wake SHALL NOT imply that the caller has not already read its associated revision.

#### Scenario: Read precedes notification consumption
- **WHEN** a reader attaches, a new value is set, the reader reads it, and then consumes the pending notification
- **THEN** its next snapshot may contain the same revision without violating the contract

#### Scenario: Coalesced publications
- **WHEN** several updates occur before a reader resumes
- **THEN** one wake may represent them and the reader can obtain the latest value

### Requirement: Readable closure independent of producer lifetime

closure SHALL be a readable fact and an eventual distinguishable result from awaiting changes. readers SHALL NOT keep the producer alive. after closure, readers SHALL retain the final value, and further publication SHALL not occur.

#### Scenario: Producer closes with readers retained
- **WHEN** the producer closes or its last owning reference is dropped while readers remain
- **THEN** the readers report closure and can still read the final value without retaining producer resources

#### Scenario: Final unseen value
- **WHEN** a value is set immediately before closure
- **THEN** a reader may receive that pending change before closure, and closure does not hide the final value

#### Scenario: Attach after closure
- **WHEN** a live view is obtained or cloned from a closed value
- **THEN** closure and the final value are readable without waiting for a historical signal

### Requirement: Cancellation-safe waiting without polling

waiting for a change SHALL use producer notification, not periodic checking. cancelling an unfinished wait SHALL NOT consume a future update. snapshot reads and callback execution SHALL not expose writer-blocking borrowed guards to callers.

#### Scenario: Cancelled wait
- **WHEN** a pending change wait is cancelled and the producer later publishes
- **THEN** a subsequent wait can observe that update

### Requirement: Observation retains existing work only when specified

a work-retaining live view SHALL retain the existing registration, not start another operation. explicit shutdown SHALL end work despite retained views, and the retained readable value SHALL not keep the closed execution or storage resources alive.

#### Scenario: Existing registration
- **WHEN** a work handle creates two live views
- **THEN** both observe and retain the same registration with separate cursors rather than opening two more operations

### Requirement: Memory-backed production integration

the existing account owner's public snapshot observation SHALL use this contract while preserving its selected-key, signing and availability behavior. idempotent inputs that do not change its public state SHALL not invent a new owner revision. migrated observation entry points SHALL have no compatibility aliases.

#### Scenario: Availability changes
- **WHEN** the owner records a signing-availability change
- **THEN** direct and live snapshots expose the same new public state without exposing or retaining private signing access

### Requirement: No implied store guarantee

this foundation SHALL NOT change fallible store-read contracts or fabricate a successful final store snapshot. owners not included in this bounded migration SHALL retain their existing behavior until their own integration is specified.

#### Scenario: Store read still fails honestly
- **WHEN** the existing Events store cannot provide its snapshot
- **THEN** this change does not turn that failure into an empty or purportedly current cached success
