## Why

The publication codec must not preserve obsolete router-reason fields or a decoder
for formats the current model cannot otherwise read. `separate-relay-event-ownership`
replaces destination records entirely, so this change is rewritten as a compatible
prohibition rather than a field-level edit to the superseded codec.

## What Changes

- The retained publication format stores destination URLs and relay answers only.
- No encoder, decoder, test, helper, or documentation accepts destination reasons.
- No legacy decoder or compatibility representation is added.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `publication-owned-execution`: retained destinations contain no router taxonomy.

## Impact

Implementation and preservation proof are owned by
`separate-relay-event-ownership`; this change remains a compatible archive-order
delta and must not restore the previous destination-record layout.
