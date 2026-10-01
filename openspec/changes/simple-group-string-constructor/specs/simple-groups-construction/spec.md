## Purpose

Let callers construct one simple-group context from an ID string and a fixed collection of relay strings, keeping URL conversion under its existing owner and each host's state separate.

## ADDED Requirements

### Requirement: Simple group construction accepts ordinary strings

The constructor SHALL accept a group ID string and a collection of relay URL strings, always a collection even for one relay, without requiring callers to first construct an ID wrapper or parse relay URLs. One and several relays SHALL use the same constructor; there SHALL be no scalar-relay overload. It SHALL retain the group ID exactly as supplied and refuse an empty ID or empty relay collection, preserving the settled nonempty-ID and at-least-one-host requirements. The public `SimpleGroupId` and `SimpleGroupIdError` SHALL be removed rather than kept as compatibility paths. Group IDs in metadata and edits SHALL use ordinary strings as well.

#### Scenario: Construct with literals
- **WHEN** a caller supplies `"group1"` and `["wss://relay2.com/"]`
- **THEN** construction succeeds through one constructor call with no prior ID or relay conversion by the caller
- **AND** the stored ID is exactly `"group1"`

#### Scenario: Several hosts use the same constructor
- **WHEN** a caller supplies `"group1"` and `["wss://relay1.com/", "wss://relay2.com/"]`
- **THEN** one group context selects both fixed hosts for that same ID
- **AND** the caller needs no per-host group values or relay input wrapper

#### Scenario: Empty relay collection remains refused
- **WHEN** a caller supplies a nonempty ID and an empty relay collection
- **THEN** construction returns an error and no group context

#### Scenario: Preserve ID text
- **WHEN** a caller supplies a nonempty ID with case, punctuation or whitespace
- **THEN** the ID is retained without trimming, folding or reinterpretation

#### Scenario: Empty ID remains refused
- **WHEN** a caller supplies an empty ID and a nonempty collection of valid relay strings
- **THEN** construction returns an error and no group value

#### Scenario: IDs in metadata remain plain values
- **WHEN** a caller supplies parent or child group IDs in a metadata edit
- **THEN** the values are ordinary strings and need no ID wrapper construction
- **AND** decoding continues to omit empty parent or child IDs as before

### Requirement: URL conversion stays with its existing owner

Construction SHALL delegate each supplied relay string unchanged to the existing relay URL parser. Acceptance, normalization and rejection SHALL be exactly that parser's behavior, with no simple-groups-specific scheme checks, slash rewriting, host normalization, prevalidation or URL policy. The selected-host collection SHALL retain the first occurrence of each parsed URL using the parser's existing equality, as already requested. Construction SHALL report URL parsing errors through the parser's existing error type without an added group-specific error wrapper.

#### Scenario: Parser-equivalent conversion
- **WHEN** a nonempty ID is supplied with a nonempty collection of strings accepted by the existing parser
- **THEN** each stored relay value equals the value obtained by parsing its supplied string directly
- **AND** each distinct selected host appears once in first-occurrence order

#### Scenario: Invalid URL
- **WHEN** a nonempty ID is supplied with a collection containing a relay string rejected by the existing parser
- **THEN** construction returns the parser's error through its existing error type

### Requirement: Constructor simplification preserves existing group operations

The group context SHALL contain one ID and its selected fixed relay collection. Group reads and publication scope SHALL use all selected hosts through existing Fava primitives. Applying that group to an event SHALL use its one exact `h` ID, and publishing under its group scope SHALL target the same event to every selected host. No live host changes or group-specific publishing mechanism SHALL be introduced. The constructor change SHALL preserve exact `h` and `d` ID text and metadata building/decoding. Cross-group filter pairing is separate from this collection change.

#### Scenario: Existing codecs retain identity
- **WHEN** a selected multi-host group is encoded in a shareable reference and decoded again
- **THEN** its ID text and all relay hints are preserved using the existing reference format
- **AND** the reference's relay key remains a hint, not a shared authority for every host

#### Scenario: Saved rows retain their existing meaning
- **WHEN** a valid saved-group row `["group", id, relay]` is read
- **THEN** it produces a group selection with that ID and a singleton relay collection
- **AND** separate rows are not automatically merged by ID

#### Scenario: Existing operations keep their meaning
- **WHEN** a caller replaces old single-host construction with a singleton relay-string array
- **THEN** existing operations receive the same group ID and parsed relay value
- **AND** their filter, tagging and relay scope behavior remains unchanged

#### Scenario: Publication targets every selected host
- **WHEN** an event is tagged for a group selecting relay1 and relay2 and published using its group scope
- **THEN** the same event carries that group ID and targets both selected hosts without routing to unselected hosts

### Requirement: Selected hosts retain separate state

State reads SHALL surface each selected host's state separately, identifying the host for each result and using that host's current NIP-11 key as the authoritative author. Different hosts' metadata or membership SHALL NOT be combined into an invented common state. A host with no usable key or state SHALL be omitted independently; other selected hosts SHALL remain readable. Host selection SHALL stay fixed for the operation, while each selected host's key and state remain live.

#### Scenario: Divergent metadata
- **WHEN** the same group ID on two selected hosts has different metadata signed by their respective keys
- **THEN** the app receives both host-identified versions and can surface the difference

#### Scenario: One selected host is unavailable
- **WHEN** one selected host has no usable key or state and another has usable state
- **THEN** the unavailable host is omitted without dropping the other host's result

#### Scenario: Host key changes
- **WHEN** a selected host's NIP-11 key changes
- **THEN** that host's projected state follows its new key independently of other selected hosts
