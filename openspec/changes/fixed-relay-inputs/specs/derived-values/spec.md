## MODIFIED Requirements

### Requirement: Values can be fixed, mapped, combined and collected
Live values SHALL be creatable from a fixed value, mapped by a function, combined pairwise, and collected from a live list of live values into a live list of their current values.

#### Scenario: A fixed set used where a live set is expected
- **WHEN** an app passes a fixed set of public keys where a live set is expected
- **THEN** it behaves as a live set that never changes
