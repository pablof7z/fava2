## MODIFIED Requirements

### Requirement: Exclusive relays constrain admitted event sources

For query, count, watch and subscribe, `exclusive_relays` SHALL apply to the same event level. A matching event SHALL qualify when either its actual sources include at least one listed relay URL, or a retained local publication of that event has at least one listed relay among its intended destinations. `Source::Local` alone SHALL NOT qualify. Without `exclusive_relays`, ordinary local visibility SHALL remain unchanged.

Intended publication destinations SHALL NOT be reported as `Source::Relay`. Signing, local acceptance, delivery success, failure and stopping SHALL NOT independently change destination-based qualification while the event and destinations remain retained. Multiple retained publications of the same event SHALL contribute the union of their destinations, and the result SHALL contain that event only once.

Reads SHALL reflect newly acquired publication destinations even when the event body and actual source set have not changed. A routed publication awaiting destinations, or an event accepted locally without matching retained publication intent, SHALL NOT qualify through `Source::Local`; actual matching relay provenance SHALL still qualify. An explicitly empty exclusive set SHALL admit no events. Disabling cache or relay work SHALL NOT waive this membership rule or disable qualifying retained publication visibility.

Write-side behavior SHALL remain the current resolved scope behavior: when publishing with `exclusive_relays` set, intended explicit destinations SHALL be `on_relays` intersected with `exclusive_relays`. This reconciles stale wording in this requirement; the change introduces no new write behavior.

#### Scenario: Active demand differs from admitted sources
- **WHEN** a subscription resolves `on_relays = [relay1]`, `exclusive_relays = [relay1, relay2]`, and routing false
- **THEN** it creates REQ demand only on relay1
- **AND** it admits matching records whose actual sources include relay1 or relay2

#### Scenario: Local publication to the selected relay is optimistic
- **WHEN** a matching retained publication intends delivery to relay1 and a read resolves `exclusive_relays = [relay1]`
- **THEN** query, count, watch and subscribe include it before signing, local acceptance or relay acceptance
- **AND** its intent alone adds no relay provenance

#### Scenario: A queued local record follows the same source rule
- **WHEN** a matching publication intends delivery only to relay2, has no actual source from relay1, and a read resolves `exclusive_relays = [relay1]`
- **THEN** query, count, watch and subscribe exclude it

#### Scenario: Route acquires a selected destination
- **WHEN** an active exclusive-relay read excludes a matching routed publication with no matching destination
- **AND** the publication acquires a listed relay as a durable destination
- **THEN** the read includes the event without waiting for its body, signature or actual sources to change

#### Scenario: Bare local acceptance supplies no destination intent
- **WHEN** an event has only local provenance and no retained publication with a destination in the read's exclusive set
- **THEN** the exclusive read excludes it
- **AND** an unrestricted read retains ordinary local visibility

#### Scenario: Multiple publications and actual relay provenance
- **WHEN** two retained publications of the same matching event target relay1 and relay2 respectively
- **THEN** exclusive reads of either relay include the event once
- **AND** a matching actual source from relay3 independently qualifies it for an exclusive relay3 read

#### Scenario: Retained intent survives lifecycle changes
- **WHEN** a qualifying retained publication is signed, locally accepted, answered by its relay, fails, or is stopped without losing its retained event or destinations
- **THEN** those changes alone do not remove it from the exclusive read

#### Scenario: Passive no-cache read still observes qualifying publication
- **WHEN** an exclusive read has cache and relay work disabled and a matching retained publication intends delivery to a listed relay
- **THEN** it includes the publication under the same destination rule and creates no relay demand

#### Scenario: Empty exclusive set
- **WHEN** a read has an explicitly empty exclusive set
- **THEN** no local or relay contribution qualifies

#### Scenario: Exclusive relays do not filter publication destinations
- **GIVEN** this older scenario's title described stale behavior; its corrected outcome preserves the current write contract
- **WHEN** an operation resolves `on_relays = [relay1, relay3]`, `exclusive_relays = [relay1, relay2]`, and routing false
- **AND** it publishes an event
- **THEN** the publication's destinations are exactly relay1

### Requirement: Publication destinations are the resolved relay work

A publication SHALL take its destinations from the resolved `sources` of the
operation that created it, using `relays`, `on_relays`, `exclusive_relays`, and
`routing`. Publication SHALL introduce no relay-selection vocabulary of its
own: no type, enum, mode, input field, or alias that names destinations in terms
other than those resolved `sources` fields. A value carrying the already
resolved account and relay work from the facade to the owner is that vocabulary,
not a second one.

A publication SHALL be admitted only when it has a delivery path, as the
requirement "Publish refuses work with no delivery path" defines. Without
`exclusive_relays`, an admitted publication's initial destinations SHALL be
exactly the resolved `on_relays`. With `exclusive_relays` set, its initial
destinations SHALL be the intersection of resolved `on_relays` and
`exclusive_relays`; an empty intersection SHALL return
`PublishError::NoDeliveryPath` before admission. The publication SHALL be routed
exactly when `routing` resolves true; the existing Scope contract prohibits
exclusivity together with routing.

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
- **WHEN** an operation resolves `relays = true`, `on_relays = [relay1, relay2]`, no exclusive set, and routing false
- **AND** it publishes an event
- **THEN** that publication's destinations are exactly relay1 and relay2
- **AND** it is not routed
- **AND** no later router selection adds a destination to it

#### Scenario: Exclusive destinations preserve the current intersection
- **WHEN** an operation resolves `relays = true`, `on_relays = [relay1, relay3]`, `exclusive_relays = [relay1, relay2]`, and routing false
- **AND** it publishes an event
- **THEN** its retained destinations are exactly relay1

#### Scenario: Empty exclusive intersection refuses publication
- **WHEN** an operation resolves `relays = true`, `on_relays = [relay3]`, `exclusive_relays = [relay1]`, and routing false
- **AND** it publishes an event
- **THEN** the publish returns `PublishError::NoDeliveryPath` before admission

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
