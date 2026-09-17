> **Separate contract:** The existing main-spec sentence saying
> `exclusive_relays` intersects publication destinations derived from routing
> is stale. This delta does not revise that `WriteRelays` contract; its
> correction remains owned by the separate tracked `WriteRelays` change.

## MODIFIED Requirements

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
