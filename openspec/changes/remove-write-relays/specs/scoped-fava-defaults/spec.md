## REMOVED Requirements

### Requirement: Exclusive relays constrain reads and publications
**Reason**: The requirement bound two unrelated rules under one name. Its read
rule stands and is re-added as "Exclusive relays constrain admitted event
sources". Its publication rule — that `exclusive_relays` intersects
destinations derived from explicit relays and routing — is removed. For routed
work it is unreachable, because this capability already rejects a resolved
context that has `exclusive_relays` set while routing is enabled. For fixed
destinations it is live behavior and it is wrong: it silently narrows a relay
set the caller specified, contradicting the decision that caller-specified
relay sets stay fixed, and it makes a read-admission constraint act as a
write-selection input.
**Migration**: An operation that resolves `exclusive_relays` together with
`on_relays` values outside that set now publishes to every resolved
`on_relays` URL instead of to their intersection. A caller that wants a
narrower destination set supplies that set as `on_relays`. Read admission is
unchanged; no caller action is needed for query, count, watch, or subscribe.

## ADDED Requirements

### Requirement: Exclusive relays constrain admitted event sources

For query, count, watch, and subscribe, `exclusive_relays` SHALL admit a
signed Event only when its retained sources include at least one listed relay
URL. A local-only Event SHALL not satisfy an exclusive relay constraint. A
multi-source Event SHALL match when at least one relay source matches.

`exclusive_relays` SHALL NOT add, remove, filter, or intersect any publication
destination. It is a constraint on which retained Events an operation admits,
not a relay-selection input for writes.

#### Scenario: Active demand differs from admitted sources

- **WHEN** a subscription resolves `on_relays = [relay1]`, `exclusive_relays = [relay1, relay2]`, and routing false
- **THEN** it creates REQ demand only on relay1
- **AND** it admits matching Events retained from relay1 or relay2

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

When `relays` resolves false, the publication SHALL be created with no
destination, SHALL be unrouted, and SHALL create no delivery. When `relays`
resolves true, the publication's initial destinations SHALL be exactly the
resolved `on_relays`, and the publication SHALL be routed exactly when
`routing` resolves true.

A routed publication SHALL keep acquiring router-selected relay URLs into the
same retained destination set. An unrouted publication SHALL acquire no
destination after admission; its destination set SHALL stay exactly as
admitted. An empty destination set SHALL be admitted rather than refused, and
SHALL NOT produce a publication error.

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
- **THEN** that publication starts with no destination and is routed
- **AND** it acquires every relay URL the router selects

#### Scenario: Disabled relay work publishes nowhere

- **WHEN** an operation resolves `relays = false` with any `on_relays` and any routing value
- **AND** it publishes an event
- **THEN** the publication is admitted with no destination, is not routed, and creates no delivery
- **AND** no router is consulted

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

#### Scenario: A group contributes a tag and a destination separately

- **WHEN** an app applies a simple group to an unsigned event
- **THEN** the returned event carries that group's `h` tag exactly once
- **AND** the group's scope resolves `on_relays` to the group's host relay with routing false
- **AND** publishing the event under that scope makes the host relay a destination

#### Scenario: No groups require no relay

- **WHEN** an app asks the helper for the scope of an empty group set
- **THEN** the resolved `on_relays` is empty and routing is false
- **AND** publishing under that scope creates no destination

#### Scenario: Several groups unite their host relays

- **WHEN** an app asks one helper call for the scope of two groups on different host relays
- **THEN** the resolved `on_relays` contains both host relays

#### Scenario: Applying a group twice adds one tag

- **WHEN** an app applies the same group to an unsigned event twice
- **THEN** the event carries that group's `h` tag exactly once
