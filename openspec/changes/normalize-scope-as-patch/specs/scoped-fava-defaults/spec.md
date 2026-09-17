## ADDED Requirements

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
