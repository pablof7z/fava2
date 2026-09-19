# Scoped Fava Defaults Specification

## Purpose

Give every Fava operation one configurable default context and one independent
scoped snapshot, using plain relay URLs and the existing lifecycle owners.

## Requirements

### Requirement: Fava has shared mutable operation defaults

Fava SHALL maintain one resolved default context containing an optional account
override and `sources { relays, on_relays, exclusive_relays, cache, routing }`.
Initial defaults SHALL preserve ordinary behavior: no account override, relay
work enabled, no explicit or exclusive relays, cache enabled, and routing
enabled. Clones of one Fava SHALL share those defaults.

#### Scenario: Fava clones share defaults

- **WHEN** an app applies a Scope through one Fava clone
- **THEN** future ordinary operations through another clone use the resulting defaults

### Requirement: Scope is partial and FavaHandle captures a snapshot

A `Scope` SHALL change only fields it explicitly supplies. `Fava::apply`
SHALL atomically merge a partial Scope into the latest defaults, validate the
prospective resolved context, and replace the shared defaults only when that
context is valid. `Fava::scoped` SHALL atomically snapshot the latest defaults,
merge the partial Scope, validate the prospective resolved context, and return
an independent cloneable `FavaHandle` only when that context is valid.

Both methods SHALL return the same Scope validation error when the prospective
resolved context has `exclusive_relays` set and routing enabled. `Fava::scoped`
SHALL return that error before returning a handle or admitting any operation.
`Fava::apply` SHALL return that error without changing any shared default,
including valid unrelated fields supplied by the rejected Scope.

Nullable account and exclusive-relay fields SHALL distinguish inheritance from
explicitly clearing a value. A later successful `Fava::apply` SHALL affect
future ordinary operations and future handles, but SHALL NOT change an existing
handle or already admitted work.

#### Scenario: Concurrent unrelated changes are retained

- **WHEN** concurrent callers apply valid Scopes that change different fields
- **THEN** both changes appear in the defaults in a serial order

#### Scenario: Later apply does not retarget an existing handle

- **WHEN** a handle captures one resolved context
- **AND** a later `Fava::apply` successfully changes the defaults
- **THEN** the existing handle retains its original context
- **AND** a handle created afterward sees the changed defaults

#### Scenario: Scoped rejects the invalid resolved combination immediately

- **WHEN** the latest defaults and a partial Scope would resolve to
  `exclusive_relays` set and routing enabled
- **THEN** `Fava::scoped` returns the Scope validation error
- **AND** it returns no `FavaHandle`
- **AND** no scoped operation or routing work is admitted

#### Scenario: Apply rejects atomically

- **WHEN** a partial Scope would change one or more fields but its prospective
  resolved context has `exclusive_relays` set and routing enabled
- **THEN** `Fava::apply` returns the Scope validation error
- **AND** every shared default remains exactly as it was before the call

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

### Requirement: One publication input carries only the event

The app-facing publication input SHALL carry only the event the app supplies:
one unsigned `EventBuilder` or one already signed `Event`. It SHALL expose no
relay field, no relay constructor argument, and no relay-carrying conversion.
`publish` SHALL accept that input together with the operation's resolved
account and relay work, and SHALL NOT accept a second relay-selection value
that a scoped call could discard.

Each owner level SHALL expose exactly one relay-selecting publish door: the
Publications owner's `publish`, taking the event and one options value that
carries the decided relay work and account. The scoped facade's `publish` and
`Fava::publish` SHALL select no relays of their own; they SHALL project the
resolved `sources` into that options value the same way the facade already
projects them for subscribing. No second constructor, mode, account override,
or convenience variant SHALL select relays for a publication.

#### Scenario: A publication input cannot name relays

- **WHEN** code constructs a publication input with a relay set or a routed marker
- **THEN** compilation fails

#### Scenario: Scoped publication cannot silently drop a caller's destinations

- **WHEN** an app publishes the same event through the defaults and through a
  scoped handle whose resolved relay work differs
- **THEN** each publication's destinations are its own operation's resolved relay work
- **AND** no relay value travelling on the input is ignored, because the input carries none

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
### Requirement: Scoped account reuses existing account and AUTH ownership

A resolved account override SHALL use the existing Accounts identity. Signing
and unsigned publication SHALL use that account without changing the current
selection. Already signed Events SHALL retain their author and signature.

Subscription relay demand SHALL carry the scoped account as required read-AUTH
context. The existing policy SHALL still decide whether authentication occurs,
Relay SHALL still own connection state, and Accounts SHALL still sign. Demands
requiring different accounts SHALL not share an incompatible relay connection.

#### Scenario: Scoped signing leaves current account unchanged

- **WHEN** Alice is current and a scoped handle selects Bob to sign an EventBuilder
- **THEN** Bob signs that input
- **AND** Alice remains current

#### Scenario: Scoped subscription authenticates as its account

- **WHEN** a Bob-scoped subscription creates read work and the relay requires AUTH
- **AND** the existing policy permits Bob
- **THEN** that read connection authenticates as Bob

#### Scenario: Signed input retains its author

- **WHEN** an Event already signed by Alice is published through a Bob-scoped handle
- **THEN** the Event remains authored and signed by Alice

### Requirement: Ordinary and scoped calls use one operation behavior

Each operation exposed on Fava and FavaHandle SHALL execute through the same
handle implementation. Equivalent resolved contexts SHALL produce equivalent
behavior whether invoked ordinarily or through `scoped`.

The operations are sign, publish, query, count, watch, and subscribe. Sign uses
account; publish uses account and relay destination fields; query and count use
cache and exclusive sources; watch uses cache and exclusive sources; subscribe
uses account and all source fields.

#### Scenario: Equivalent publication

- **WHEN** defaults and a scoped handle resolve to the same context
- **THEN** ordinary and scoped publication with the same input behave equivalently

#### Scenario: Equivalent subscription

- **WHEN** defaults and a scoped handle resolve to the same context
- **THEN** ordinary and scoped subscription with the same request behave equivalently

### Requirement: Scoped is the only contextual Fava facade

Fava SHALL expose `scoped(scope)` and `apply(scope)` but SHALL NOT expose
field-specific contextual shorthand. The old `with_account` and `to`
wrappers and public `Request::from`/`only_from` selectors SHALL be removed
without compatibility aliases.

Subscription filters, their reactive fields, and event references SHALL remain
request inputs rather than Scope fields. `FavaHandle` SHALL NOT expose apply,
shutdown, or field-specific contextual modifiers. A protocol helper that
already owns reactive relay state MAY project it directly into the lower
Subscriptions owner; that lower-owner lifecycle seam SHALL NOT become another
Fava contextual facade or restore selectors on Request.

#### Scenario: Legacy contextual calls do not compile

- **WHEN** code calls a removed wrapper, request selector, or shorthand
- **THEN** compilation fails

#### Scenario: Scoped handle cannot mutate shared defaults

- **WHEN** code calls `apply` on a `FavaHandle`
- **THEN** compilation fails

### Requirement: Normalized Scope patches retain only resulting values

Each supplied `Scope` SHALL be normalized once from only the fields in that
Scope. The normalized result SHALL be applied as an ordinary partial patch:
each present field SHALL replace the corresponding resolved value and each
absent field SHALL leave the corresponding resolved value unchanged.

Fava SHALL retain only the resulting field values. It SHALL NOT retain whether
a value was explicit or derived, and a later patch SHALL NOT inspect earlier
Scopes to undo a prior write. Clearing `exclusive_relays` SHALL NOT
automatically clear a previously derived `on_relays` value or restore a
previous routing value. A caller that wants different values SHALL explicitly
supply those desired values in a Scope.

#### Scenario: Clearing exclusivity retains earlier normalized values

- **WHEN** a caller first applies a Scope with `exclusive_relays = [relay1]` and omits `on_relays` and `routing`
- **AND** the caller later applies a Scope that clears `exclusive_relays` and omits `on_relays` and `routing`
- **THEN** `exclusive_relays` is unset
- **AND** `on_relays` still contains relay1
- **AND** routing is still false

#### Scenario: Later exclusive-only normalization overwrites prior explicit values

- **WHEN** resolved values have explicit `on_relays = [relay1]`, routing true, and no exclusive relay set
- **AND** a later Scope supplies only `exclusive_relays = [relay2]`
- **THEN** `exclusive_relays` contains relay2
- **AND** the normalized patch replaces `on_relays` with relay2
- **AND** the normalized patch replaces routing with false

#### Scenario: Caller explicitly resets all affected values

- **WHEN** defaults contain `exclusive_relays = [relay1]`, `on_relays = [relay1]`, and routing false
- **AND** a caller applies one Scope that clears `exclusive_relays`, supplies an empty `on_relays`, and supplies routing true
- **THEN** `exclusive_relays` is unset
- **AND** `on_relays` is empty
- **AND** routing is true

#### Scenario: Reset values can be spread over ordered later Scopes

- **WHEN** resolved values contain `exclusive_relays = [relay1]`, `on_relays = [relay1]`, and routing false
- **AND** one later Scope clears only `exclusive_relays`
- **AND** a following Scope supplies only an empty `on_relays`
- **AND** a final Scope supplies only routing true
- **THEN** `exclusive_relays` is unset
- **AND** `on_relays` is empty
- **AND** routing is true

#### Scenario: On-relays-only normalization resets routing to false

- **WHEN** resolved values have no exclusive relay set, retain `on_relays = [relay1]`, and have routing false
- **AND** one Scope supplies only routing true
- **AND** a later Scope supplies only an empty `on_relays`
- **THEN** `on_relays` is empty
- **AND** routing is false
- **AND** a caller that wants empty `on_relays` with routing true supplies both values in the same Scope

#### Scenario: Routing-only after clear retains prior on-relays

- **WHEN** a caller applies an exclusive-only Scope for relay1 and later clears only `exclusive_relays`
- **AND** a following Scope supplies only routing true
- **THEN** `exclusive_relays` is unset
- **AND** `on_relays` still contains relay1
- **AND** routing is true

#### Scenario: Equal values have equal future behavior

- **WHEN** two resolved contexts contain the same field values but one value was explicit and the other was derived by normalization
- **AND** the same later Scope is applied to both contexts
- **THEN** both resulting contexts contain the same field values
