## MODIFIED Requirements

### Requirement: Exclusive relays constrain admitted event sources
For query, count, watch, and subscribe, `exclusive_relays` SHALL apply to the
same event level and admit an `EventRecord` only when its sources include at
least one listed relay URL. A record contributed only by the publishing queue
SHALL carry `Source::Local` and SHALL not satisfy an exclusive relay constraint.
A multi-source record SHALL match when at least one relay source matches. The
rule SHALL NOT inspect whether an Event is signed, accepted, queued, failed or
stopped.

`exclusive_relays` SHALL NOT affect any publication destination. It is a
constraint on which event records an operation admits, not a relay-selection
input for writes.

#### Scenario: Active demand differs from admitted sources
- **WHEN** a subscription resolves `on_relays = [relay1]`, `exclusive_relays = [relay1, relay2]`, and routing false
- **THEN** it creates REQ demand only on relay1
- **AND** it admits matching records whose sources include relay1 or relay2

#### Scenario: A queued local record follows the same source rule
- **WHEN** a matching publication is in the publishing queue with only `Source::Local` and an operation resolves `exclusive_relays = [relay1]`
- **THEN** query, count, watch and subscribe all exclude that record

#### Scenario: Exclusive relays do not filter publication destinations
- **WHEN** an operation resolves `on_relays = [relay1, relay3]`, `exclusive_relays = [relay1, relay2]`, and routing false
- **AND** it publishes an event
- **THEN** that publication's destinations are exactly relay1 and relay3

### Requirement: Publish refuses work with no delivery path
A publish SHALL have a delivery path: resolved `relays` true, and either a
non-empty resolved `on_relays` or resolved `routing` true. Fava SHALL have no
local-only publication.

A publish without a delivery path SHALL return
`PublishError::NoDeliveryPath { id: PublicationId }`, a variant distinct from
every other `PublishError` variant, when resolved `relays` is false, whatever
`on_relays` and `routing` resolve to, or when resolved `relays` is true,
`on_relays` is empty, and `routing` is false. `id` SHALL be the attempted
publication id, allocated before the check like the id every other
`PublishError` variant carries; it SHALL name nothing retained.

The refusal SHALL be decided from the resolved relay work alone, as the first
admissibility check after that id is allocated. It SHALL therefore be returned
instead of the closed, failed-owner, missing-account, or missing-signer error
when any of those conditions also holds.

Allocating the attempted id SHALL be the only step a refused publish takes. A
refused publish SHALL have no owner, store, signer, Event, event-level, Route,
relay, or observer effect: no owner transition or condition change, no store
commit or revision change, no publication, no queued `EventRecord`, no signing,
no Event acceptance, no event-level change wake, no router consultation or
Route, and no relay connection or delivery. The refusal SHALL be the same
through the Publications owner, the scoped facade, and the ordinary facade
after the default Scope is applied. Nothing SHALL substitute a relay, enable
routing, or otherwise change the caller's relay work to make the publish
admissible.

Retained publication state SHALL contain no unrouted publication without a
destination. A persisted record in that shape SHALL fail to load as a store
failure rather than be admitted.

#### Scenario: Unrouted work with no relay is refused
- **WHEN** an operation resolves `relays = true`, empty `on_relays`, and routing false
- **AND** it publishes an event for an account with a configured signer
- **THEN** the publish returns `PublishError::NoDeliveryPath` carrying the attempted id
- **AND** no publication or event-level record exists and no observer is woken

#### Scenario: Routed-empty work is admitted
- **WHEN** an operation resolves `relays = true`, empty `on_relays`, and routing true
- **AND** it publishes an event
- **THEN** the publish succeeds with a routed publication that has no destination yet
- **AND** its local EventRecord enters the event level before the call returns

#### Scenario: The missing path is reported before other publish errors
- **WHEN** an operation with no delivery path publishes a builder while the publication owner is closed, while it has failed, while no account is selected, or while the selected account has no signer
- **THEN** the publish returns `PublishError::NoDeliveryPath` rather than the closed, failed-owner, missing-account, or missing-signer error

#### Scenario: The ordinary facade refuses after the defaults are applied
- **WHEN** an app applies a Scope whose resolution has relay work disabled, or relay work enabled with empty `on_relays`, and routing false
- **AND** it publishes through the ordinary facade with no scoped handle
- **THEN** the publish returns `PublishError::NoDeliveryPath`
- **AND** no publication or event-level record is created

#### Scenario: A persisted path-less publication does not load
- **WHEN** a persisted publication store holds an unrouted publication with no destination
- **THEN** opening the publication owner on that store fails with a store failure
- **AND** the stored bytes are unchanged

### Requirement: Cache controls history, not future observation
When `sources.cache` is true, query, count, watch, and subscribe SHALL admit
eligible stored history into the one event level. When false, they SHALL omit
stored history selected by the caller's filters: query and count SHALL still
read matching retained publication records, and watch and subscribe SHALL open
with those same records and register for future level changes without a
historical event-store query for caller-result filters.

A cache-free opening SHALL still read retained accepted support needed to reduce
a publication correctly: its exact accepted copy, its unrestricted accepted
coordinate winner, and applicable retained accepted NIP-09 deletions. Support
records SHALL affect equal-id precedence, replacement and deletion but SHALL
NOT enter output unless an independently retained publication contributes that
id or the caller observation receives the accepted Event after opening.
Disabling cache history SHALL neither remove publishing-queue records nor create
or suppress relay work. Future Events accepted by another operation and future
publications admitted by the app SHALL remain observable subject to filters and
the exclusive relay constraint.

#### Scenario: Cache-free query still sees the publishing queue
- **WHEN** a matching publication is retained and query resolves cache false
- **THEN** query returns its local EventRecord and no stored-history record
- **AND** count counts that same current level

#### Scenario: Cache-free support still prevents resurrection
- **WHEN** a cache-free observation includes a retained publication whose accepted copy, accepted coordinate winner, or applicable accepted deletion is already stored
- **THEN** the opening reads that support and reduces the publication against it
- **AND** it does not emit the support record unless another output rule admits it

#### Scenario: History-free relayless subscription observes another operation
- **WHEN** a subscription resolves cache false, relay work false, and `exclusive_relays = [relay1, relay2]`
- **AND** another operation causes a new matching Event from relay2 to be accepted
- **THEN** the first subscription emits that Event
- **AND** it performs no historical query for caller-result filters and places no relay demand

#### Scenario: Expanded filters do not backfill history
- **WHEN** a history-disabled observation expands a filter
- **THEN** older stored matches are not loaded
- **AND** matching level entries added afterward are observed
