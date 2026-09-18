## MODIFIED Requirements

### Requirement: Source configuration resolves predictably

`sources.relays` SHALL control whether an operation has relay work: whether a
read operation creates relay REQs, and whether a publish has a delivery path.
`sources.on_relays` SHALL be a set of plain `RelayUrl` values naming relays on
which the operation explicitly creates work. `sources.routing` SHALL control
whether routers may add relay URLs.

When a Scope supplies `exclusive_relays` but omits `on_relays`, that
exclusive URL set SHALL also become its `on_relays` value. Supplying both
SHALL keep them independent. Supplying either relay field while omitting
`routing` in that Scope SHALL resolve routing to false; an explicit routing
value SHALL win during merge.

A prospective resolved context SHALL be invalid when its
`exclusive_relays` value is set, including to an empty set, and its routing
value is true. The prohibition SHALL apply regardless of the resolved
`relays` or `on_relays` values. Clearing `exclusive_relays` SHALL permit
routing. Supplying `on_relays` without `exclusive_relays` SHALL remain valid
with either routing value.

When relay work is disabled, a valid read operation SHALL create no REQ
demand regardless of relay or routing values. A publish under a valid context
with relay work disabled SHALL be refused with `PublishError::NoDeliveryPath`
as the requirement "Publish refuses work with no delivery path" defines,
regardless of relay or routing values; it SHALL NOT be admitted as a
publication without delivery. Relay-disabled resolution SHALL stay valid for
every operation; the refusal belongs to the publish, not to Scope resolution.
When enabled, active relay work SHALL be `on_relays` union router-selected
URLs when routing is enabled.

#### Scenario: Exclusive relays are sufficient by themselves

- **WHEN** a Scope supplies `exclusive_relays = [relay1]` and omits `on_relays` and `routing`
- **THEN** its resolved `on_relays` contains relay1
- **AND** its resolved routing value is false

#### Scenario: Explicit and exclusive relays differ

- **WHEN** a Scope supplies `on_relays = [relay1]` and `exclusive_relays = [relay1, relay2]`
- **THEN** the two resolved values remain distinct

#### Scenario: Routing augments explicit relays

- **WHEN** a Scope supplies `on_relays = [relay1]` and `routing = true` without setting `exclusive_relays`
- **THEN** the resolved context is valid
- **AND** active relay work includes relay1 and router-selected URLs

#### Scenario: Explicit routing conflicts with inherited exclusivity

- **WHEN** current defaults have `exclusive_relays = [relay1]` and routing false
- **AND** a partial Scope supplies `routing = true` without clearing `exclusive_relays`
- **THEN** the prospective resolved context is invalid

#### Scenario: Merged partial Scopes reject inherited exclusivity plus explicit routing

- **WHEN** an outer partial Scope supplies `exclusive_relays = [relay1]` and omits routing
- **AND** an inner partial Scope supplies `routing = true` without changing `exclusive_relays`
- **AND** the inner Scope is merged over the outer Scope and resolved
- **THEN** resolution returns the Scope validation error

#### Scenario: Explicit exclusivity with omitted routing overrides inherited routing

- **WHEN** current defaults have routing enabled and no exclusive relay set
- **AND** a partial Scope supplies `exclusive_relays = [relay1]` and omits routing
- **THEN** the partial Scope normalizes routing to false
- **AND** the prospective resolved context is valid with routing disabled

#### Scenario: Clearing exclusivity permits routing

- **WHEN** current defaults have `exclusive_relays = [relay1]` and routing false
- **AND** a partial Scope clears `exclusive_relays` and supplies `routing = true`
- **THEN** the resolved context is valid
- **AND** routing is enabled

#### Scenario: Relay work is disabled

- **WHEN** a valid read operation resolves `relays = false`
- **THEN** it creates no REQ demand
- **AND** the resolved context stays valid

#### Scenario: Disabled relay work refuses a publish

- **WHEN** a valid context resolves `relays = false` with any `on_relays` and any routing value
- **AND** an event is published under it
- **THEN** the publish returns `PublishError::NoDeliveryPath`
- **AND** no publication is admitted and no publication delivery is created

#### Scenario: Disabled relay work does not excuse the invalid combination

- **WHEN** a prospective resolved context has relay work disabled,
  `exclusive_relays` set, and routing enabled
- **THEN** the prospective resolved context is invalid

### Requirement: Publication destinations are the resolved relay work

A publication SHALL take its destinations from the resolved `sources` of the
operation that created it, using the same fields every other operation uses:
`relays`, `on_relays`, and `routing`. Publication SHALL introduce no
relay-selection vocabulary of its own: no type, enum, mode, input field, or
alias that names destinations in terms other than those resolved `sources`
fields. A value that carries the already resolved `relays`, `on_relays`,
`routing`, and account from the facade to the owner is that vocabulary, not a
second one.

A publication SHALL be admitted only when it has a delivery path, as the
requirement "Publish refuses work with no delivery path" defines. An admitted
publication's initial destinations SHALL be exactly the resolved `on_relays`,
and the publication SHALL be routed exactly when `routing` resolves true.

A routed publication SHALL keep acquiring router-selected relay URLs into the
same retained destination set. A routed publication with an empty resolved
`on_relays` SHALL be admitted with no destination, as a valid publication
awaiting router selection, and SHALL NOT produce a publish error. An
unrouted publication SHALL acquire no destination after admission; its
destination set SHALL stay exactly as admitted and SHALL never be empty.

Retained publication state SHALL persist whether the publication is routed,
alongside its destinations and answers. It SHALL NOT persist any other
relay-selection value, and SHALL NOT re-derive destinations from scope fields
after admission.

Whether a publication is terminal remains the `observable-states` contract.
This requirement fixes only which destinations exist and whether more can
arrive; it states no terminality rule.

#### Scenario: Explicit destinations are exactly the resolved on-relays

- **WHEN** an operation resolves `relays = true`, `on_relays = [relay1, relay2]`, and routing false
- **AND** it publishes an event
- **THEN** that publication's destinations are exactly relay1 and relay2
- **AND** it is not routed
- **AND** no later router selection adds a destination to it

#### Scenario: Routing adds to the resolved on-relays

- **WHEN** an operation resolves `relays = true`, `on_relays = [relay1]`, and routing true
- **AND** it publishes an event
- **AND** the router later selects relay2
- **THEN** that publication's destinations are relay1 and then relay1 and relay2
- **AND** it stays routed, so a later router selection can add another

#### Scenario: Routed publication with no explicit relays starts empty

- **WHEN** an operation resolves `relays = true`, empty `on_relays`, and routing true
- **AND** it publishes an event
- **THEN** that publication is admitted with no destination and is routed
- **AND** it acquires every relay URL the router selects

#### Scenario: Disabled relay work publishes nowhere

- **WHEN** an operation resolves `relays = false` with any `on_relays` and any routing value
- **AND** it publishes an event
- **THEN** the publish returns `PublishError::NoDeliveryPath`
- **AND** no publication exists, the publication store is unchanged, and no signer, router, or relay connection was used

#### Scenario: Routed state survives restart

- **WHEN** a routed publication is retained and the app restarts
- **THEN** the reloaded publication is still routed and still holds its acquired destinations
- **AND** an unrouted publication reloads unrouted with its exact destinations

### Requirement: Protocol helpers contribute destinations as Scope

A protocol helper that requires a publication to reach particular relays SHALL
express that requirement as a `Scope` the app applies or scopes with, and SHALL
express any event contribution separately as a transform of the unsigned event.
A helper SHALL NOT return a publication input that carries relays, and SHALL
NOT coerce routed work into fixed work.

A helper whose relay requirement composes over several protocol values SHALL
take those values together and return one `Scope` whose `on_relays` is their
union, because merging separate `Scope` values replaces `on_relays` rather than
uniting it.

A helper SHALL NOT invent a delivery path its protocol values do not supply.
When those values require no relay, the helper's `Scope` SHALL say exactly
that, and SHALL NOT add a relay or enable routing to make a publication under
it admissible.

#### Scenario: A group contributes a tag and a destination separately

- **WHEN** an app applies a simple group to an unsigned event
- **THEN** the returned event carries that group's `h` tag exactly once
- **AND** the group's scope resolves `on_relays` to the group's host relay with routing false
- **AND** publishing the event under that scope makes the host relay a destination

#### Scenario: No groups require no relay

- **WHEN** an app asks the helper for the scope of an empty group set
- **THEN** the resolved `on_relays` is empty and routing is false
- **AND** publishing under that scope returns `PublishError::NoDeliveryPath`
- **AND** no publication is created

#### Scenario: Several groups unite their host relays

- **WHEN** an app asks one helper call for the scope of two groups on different host relays
- **THEN** the resolved `on_relays` contains both host relays

#### Scenario: Applying a group twice adds one tag

- **WHEN** an app applies the same group to an unsigned event twice
- **THEN** the event carries that group's `h` tag exactly once

## ADDED Requirements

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
refused publish SHALL have no owner, store, signer, Event, Route, relay, or
observer effect: no owner transition or condition change, no store commit or
revision change, no publication, no signing, no Event acceptance, no pending
publication Event, no change notification or pending-publication wake, no
router consultation or Route, and no relay connection or delivery. The refusal
SHALL be the same through the Publications owner, the scoped facade, and the
ordinary facade after the default Scope is applied. Nothing SHALL substitute a
relay, enable routing, or otherwise change the caller's relay work to make the
publish admissible.

Retained publication state SHALL contain no unrouted publication without a
destination. A persisted record in that shape SHALL fail to load as a store
failure rather than be admitted.

#### Scenario: Unrouted work with no relay is refused

- **WHEN** an operation resolves `relays = true`, empty `on_relays`, and routing false
- **AND** it publishes an unsigned event for an account with an available signer
- **THEN** the publish returns `PublishError::NoDeliveryPath` carrying the attempted id
- **AND** the event is not signed, no Event is accepted, and no pending publication Event is observable

#### Scenario: Routed-empty work is admitted

- **WHEN** an operation resolves `relays = true`, empty `on_relays`, and routing true
- **AND** it publishes an event
- **THEN** the publish succeeds with a routed publication that has no destination yet

#### Scenario: The missing path is reported before other publish errors

- **WHEN** an operation with no delivery path publishes an unsigned event while the publication owner is closed, while it has failed, while no account is selected, or while the selected account has no signer
- **THEN** the publish returns `PublishError::NoDeliveryPath` rather than the closed, failed-owner, missing-account, or missing-signer error

#### Scenario: The ordinary facade refuses after the defaults are applied

- **WHEN** an app applies a Scope whose resolution has relay work disabled, or relay work enabled with empty `on_relays` and routing false
- **AND** it publishes through the ordinary facade with no scoped handle
- **THEN** the publish returns `PublishError::NoDeliveryPath`
- **AND** no publication is created

#### Scenario: A persisted path-less publication does not load

- **WHEN** a persisted publication store holds an unrouted publication with no destination
- **THEN** opening the publication owner on that store fails with a store failure
- **AND** the stored bytes are unchanged
