## MODIFIED Requirements

### Requirement: Destination persistence contains no router taxonomy
Publications SHALL persist selected relay destinations as URL values and actual
relay answers as values keyed by URL. The retained representation SHALL contain
no router identity, reason field, ordinary/fallback classification, duplicated
destination URL, or per-destination event id. Publications SHALL NOT accept or
interpret destination reason data from an earlier stored format.

#### Scenario: Routed destination is reopened
- **WHEN** a routed publication acquires a relay destination and the store reopens
- **THEN** the same destination URL and any actual relay answer are recovered
- **AND** no router taxonomy or inferred waiting value is stored

#### Scenario: Former layout
- **WHEN** opening a former publication layout fails
- **THEN** the stored bytes remain unchanged and no compatibility decoder runs
