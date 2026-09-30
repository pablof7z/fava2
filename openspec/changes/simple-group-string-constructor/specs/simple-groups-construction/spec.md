## Purpose

Let callers construct simple-group values from ordinary strings while keeping relay URL conversion under the existing URL owner's policy.

## ADDED Requirements

### Requirement: Simple group construction accepts ordinary strings

The constructor SHALL accept a group ID string and a relay URL string without requiring callers to first construct an ID wrapper or parse a relay URL. It SHALL retain the group ID exactly as supplied and refuse an empty ID, preserving the existing nonempty-ID behavior. The public `SimpleGroupId` and `SimpleGroupIdError` SHALL be removed rather than kept as compatibility paths. Group IDs in group metadata and edits SHALL use ordinary strings as well.

#### Scenario: Construct with literals
- **WHEN** a caller supplies `"group1"` and `"wss://relay2.com/"`
- **THEN** construction succeeds through one constructor call with no prior ID or relay conversion by the caller
- **AND** the stored ID is exactly `"group1"`

#### Scenario: Preserve ID text
- **WHEN** a caller supplies a nonempty ID with case, punctuation or whitespace
- **THEN** the ID is retained without trimming, folding or reinterpretation

#### Scenario: Empty ID remains refused
- **WHEN** a caller supplies an empty ID and a valid relay string
- **THEN** construction returns an error and no group value

#### Scenario: IDs in metadata remain plain values
- **WHEN** a caller supplies parent or child group IDs in a metadata edit
- **THEN** the values are ordinary strings and need no ID wrapper construction
- **AND** decoding continues to omit empty parent or child IDs as before

### Requirement: URL conversion stays with its existing owner

Construction SHALL delegate the supplied relay string unchanged to the existing relay URL parser. Its acceptance, normalization and rejection SHALL be exactly that parser's behavior, with no simple-groups-specific scheme checks, slash rewriting, host normalization, prevalidation or URL policy. Construction SHALL report URL parsing errors through the parser's existing error type without an added group-specific error wrapper.

#### Scenario: Parser-equivalent conversion
- **WHEN** a nonempty ID is supplied with any relay string accepted by the existing parser
- **THEN** the constructor's relay value equals the value obtained by parsing that string directly

#### Scenario: Invalid URL
- **WHEN** a nonempty ID is supplied with a relay string rejected by the existing parser
- **THEN** construction returns the parser's error through its existing error type

### Requirement: Constructor simplification preserves existing group operations

The constructor change SHALL preserve saved-group and shareable-reference encoding/decoding, exact `h` and `d` ID text, metadata building/decoding, and existing read/publish scope behavior. It SHALL NOT turn this constructor change into a change to subscription pairing or group host selection. The settled product requirement that a group context can select several fixed relays with separate host states SHALL remain in force; this change SHALL NOT define groups as necessarily single-host.

#### Scenario: Existing codecs retain identity
- **WHEN** a constructed group is encoded in a saved-group row or shareable reference and decoded again
- **THEN** its ID text and relay identity are preserved under the existing codec rules

#### Scenario: Existing operations keep their meaning
- **WHEN** a caller replaces the old two-step construction with the string constructor
- **THEN** existing operations receive the same group ID and parsed relay value
- **AND** their filter, tagging and relay scope behavior remains unchanged
