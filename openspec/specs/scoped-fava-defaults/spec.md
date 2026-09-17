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

`sources.relays` SHALL control whether an operation creates relay REQs or
publication delivery. `sources.on_relays` SHALL be a set of plain
`RelayUrl` values naming relays on which the operation explicitly creates
work. `sources.routing` SHALL control whether routers may add relay URLs.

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

When relay work is disabled, a valid operation SHALL create neither REQ demand
nor publication delivery regardless of relay or routing values. When enabled,
active relay work SHALL be `on_relays` union router-selected URLs when routing
is enabled.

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

- **WHEN** a valid operation resolves `relays = false`
- **THEN** it creates no REQ demand or publication delivery

#### Scenario: Disabled relay work does not excuse the invalid combination

- **WHEN** a prospective resolved context has relay work disabled,
  `exclusive_relays` set, and routing enabled
- **THEN** the prospective resolved context is invalid

### Requirement: Exclusive relays constrain reads and publications

For query, count, watch, and subscribe, `exclusive_relays` SHALL admit a
signed Event only when its retained sources include at least one listed relay
URL. A local-only Event SHALL not satisfy an exclusive relay constraint. A
multi-source Event SHALL match when at least one relay source matches.

For publication, `exclusive_relays` SHALL intersect destinations derived
from explicit relays and routing.

#### Scenario: Active demand differs from admitted sources

- **WHEN** a subscription resolves `on_relays = [relay1]`, `exclusive_relays = [relay1, relay2]`, and routing false
- **THEN** it creates REQ demand only on relay1
- **AND** it admits matching Events retained from relay1 or relay2

#### Scenario: Publication destinations are constrained

- **WHEN** publication work contains URLs inside and outside `exclusive_relays`
- **THEN** delivery is created only for URLs in the exclusive set

### Requirement: Cache controls history, not future observation

When `sources.cache` is true, query, count, watch, and subscribe SHALL include
eligible stored matches. When false, query and count SHALL return no stored
matches, while watch and subscribe SHALL register for future accepted-event
changes without an opening or refilter history query.

Disabling cache history SHALL NOT create or suppress relay work. Future Events
accepted by another operation SHALL remain observable subject to filters and
the exclusive relay constraint.

#### Scenario: History-free relayless subscription observes another operation

- **WHEN** a subscription resolves cache false, relay work false, and `exclusive_relays = [relay1, relay2]`
- **AND** another operation causes a new matching Event from relay2 to be accepted
- **THEN** the first subscription emits that Event
- **AND** it performs no historical query or relay demand

#### Scenario: Expanded filters do not backfill history

- **WHEN** a history-disabled observation expands a filter
- **THEN** older stored matches are not loaded
- **AND** matching Events accepted afterward are observed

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
