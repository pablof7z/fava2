## Purpose

Let applications reference complete values and construct replies or reposts without rebuilding protocol rows, while retaining one ordinary event builder and raw-tag escape hatch.

## ADDED Requirements

### Requirement: One tagging operation accepts typed and raw values
The ordinary builder's tagging operation SHALL accept public keys, complete accepted event references with optional markers, protocol values and explicit raw rows. Typed values SHALL contribute their applicable reference rows through the same primitive. Raw rows SHALL remain exact, and adding typed rows SHALL NOT normalize, delete or reorder unrelated existing rows.

#### Scenario: Mixed typed and unknown material
- **WHEN** an app tags a public key and an accepted addressable event beside an existing unknown raw row
- **THEN** the builder supplies the applicable exact-event, author and coordinate references while preserving the unknown row exactly

### Requirement: References derive only from their complete targets
Typed event references SHALL use complete target identity, author, kind, addressability and available occurrence or explicitly supplied hint information. Bare event ids SHALL NOT stand in for complete typed events. Hint selection SHALL NOT consult Routing or unrelated app relay configuration. Multiple-occurrence preference remains unspecified by this capability; every selected hint SHALL have justified target provenance.

#### Scenario: Target-derived hint
- **WHEN** a target has one accepted relay occurrence or an explicit hint
- **THEN** its typed reference can use that information without another read or routing operation
- **AND** a target without a justified hint never acquires a fabricated relay

### Requirement: Reply construction derives threading from the accepted target
A reply constructor SHALL return the ordinary builder, choosing kind 1 for kind-1 targets and kind 1111 for other targets. It SHALL derive the applicable NIP-10 or NIP-22 root, parent, author, kind, marker and carried references from the accepted target. It SHALL NOT accept a separate caller-supplied thread position that can contradict that target.

#### Scenario: Reply to an existing comment
- **WHEN** an app replies to an accepted kind-1111 comment
- **THEN** the ordinary builder retains its root scope, names the exact parent with the applicable lower-case references, and leaves the app to set content rather than reconstruct threading

### Requirement: Repost construction derives kind and body from the target
A repost constructor SHALL return the ordinary builder, choosing kind 6 for kind-1 targets and kind 16 otherwise, and constructing the applicable NIP-18 body and reference rows through the same tagging primitive. Quoting, deletion and list membership SHALL remain separate operations. Where the protocol requires a hint the constructor SHALL require justified target hint material rather than silently emitting an invalid reference.

#### Scenario: Repost a complete non-note target
- **WHEN** an app supplies a complete non-kind-1 signed target with the required hint material
- **THEN** the builder selects kind 16 and constructs the applicable body, event/coordinate, kind and author references without app serialization

### Requirement: Protocol construction has no runtime lifecycle
Typed tagging, replies, reposts and protocol extensions SHALL produce the same ordinary builder without network I/O, subscription acquisition, signing, publication, runtime registration or a wrapper builder. Accounts and Publications SHALL consume that complete builder through their existing boundaries.

#### Scenario: Construction is inert
- **WHEN** an app composes a reply or repost and applies an additional protocol extension
- **THEN** it still holds the ordinary builder and no owner state or external effect has changed
