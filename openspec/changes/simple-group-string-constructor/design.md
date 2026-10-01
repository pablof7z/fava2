## Context

`SimpleGroup::new` currently takes `SimpleGroupId` and one `RelayUrl`. The ID wrapper adds preconstruction ceremony and also appears in metadata/edit fields. `hosts`, `scope`, `state_of` and the reference codec currently assume one host; reference decoding discards all but the first relay hint.

The workspace pins `nostr` 0.45.3. Its `RelayUrl::parse(&str)` owns URL parsing, accepted schemes and representation and already returns `nostr::error::Error`. Its existing generic error supports `ErrorKind::Invalid` with a static message. No new error type or URL converter is needed.

The user's correction is "so the api would then be simplegroup:new("id", ["relay1"]), right? always an array, right?". This aligns with the settled one-ID/multiple-selected-host requirement (2026-07-29), separate host states (same date), plain relay arrays and lower-layer canonicalization (2026-08-12), and fixed relays (2026-09-17). The earlier scalar-only proposal was wrong.

## Goals / Non-Goals

**Goals:** One constructor for one or more selected relays, one group ID, separate per-host state and all-host scope, without caller wrappers or protocol-owned URL policy.

**Non-Goals:** Cross-group filter-pairing repair, live relay mutation, a new reference or saved-list wire format, automatic merging of unrelated saved entries, or broader error cleanup.

## Decisions

### A1. Replace the constructor rather than add a second path

Proposed signature:

```rust
pub fn new<S: AsRef<str>>(
    id: &str,
    relays: impl IntoIterator<Item = S>,
) -> Result<Self, nostr::error::Error>
```

Use standard collection/string traits, not a new input trait or mixed-input DSL. Literal arrays and ordinary string collections take the same path. Store `id: String` and `relays: Vec<RelayUrl>`. Refuse an empty ID and an empty relay collection using the existing error's Invalid category; the latter preserves the user's already-decided at-least-one-host group value. Parse every string unchanged with `RelayUrl::parse`, which owns URL normalization. Retain the first occurrence of each parsed selected host in collection order, honoring the user's August 25 B1 choice. Constructor and reference decoding share this selected-host collection rule; no separate state-projection deduplication is needed.

Returning the URL parser's existing error avoids a new wrapper and preserves URL failure information. Reusing `ReferenceError` for ordinary construction would misname failures. A scalar overload, string-versus-parsed enum, custom input trait or compatibility constructor adds a second path without serving the request.

### A2. Complete the ID wrapper removal

Delete `SimpleGroupId`, its Display implementation and `SimpleGroupIdError`. Change `SimpleGroup.id`, metadata parent/children and metadata-edit parent/children to `String`, `Option<String>` and `Vec<String>` respectively. The request implies these direct structural consequences: keeping wrappers in those fields would retain the same unwanted ceremony elsewhere.

Preserve existing decoder behavior: saved rows with empty IDs or invalid relay strings are skipped; reference decoding still reports `ReferenceError::InvalidGroupId` for an empty identifier; metadata decoding omits empty parent/child IDs. Group protocol code owns those ID rules. It does not add new validation for other malformed tags or metadata builder inputs.

Internal codecs that already hold parsed URLs retain them directly rather than stringify-and-reparse. They preserve ID and at-least-one-hint rules at their protocol decoding boundary; no new public typed constructor is introduced.

### A3. Reconcile direct host consumers

Flatten each group's selected relays when building the host collection for reads or publication scope. Core relay work continues to deduplicate URLs where it already owns that behavior. Tagging still uses one ID; one publication carries the same event and `h` tag to every selected destination through the existing scope/publish path. No per-host event copy or group-specific publishing wrapper is needed.

`state_of` iterates each selected host and uses that host's live NIP-11 key plus the group ID to project its state separately. Keep `SimpleGroupState.group` as the selected context and add `relay: RelayUrl` to identify which host supplied that version (agent representation choice, required by separate host states). A host without a usable key or state is omitted independently. Do not merge divergent metadata or membership. Existing accepted-event and author selection semantics are retained.

### A4. Preserve existing wire formats and all reference hints

`SimpleGroupReference` keeps its existing relay-key hint, invite suffix and NIP-19 encoding. Encode all selected URLs as existing naddr relay hints; decode all hints rather than selecting only the first. The relay key remains a reference hint, not a claim that all hosts share an authoritative key; state reads discover each host's key independently.

Saved-group rows keep `["group", id, relay]`. Each valid row decodes to a group with a singleton relay collection. No rows are automatically combined by ID: doing so would invent a saved-context merge policy. Multiple-host construction remains explicit through the ordinary constructor, and saved/reference codecs introduce no new format or public adapter.

### A5. Smallest coherent replacement

If always-a-collection and multi-host context had been requirements from day one, one scalar host and a caller ID wrapper would not represent the product. Replace them directly, update examples and callers together, and introduce no new public types or URL policy locations. No compatibility path remains. Cross-group ID/host pairing in `events_in` is a separate known concern; this slice only flattens selected hosts, without treating that unrelated behavior as correct or fixed.

## Risks / Trade-offs

- [Plain strings no longer enforce nonempty metadata IDs by type] → Preserve constructor and decoder behavior and add no new metadata validation the user did not ask for. Existing edit builders continue to encode supplied strings.
- [URL policy copied into the protocol crate] → Keep one call to the existing parser, compare accepted/rejected inputs with its direct behavior, and inspect the diff for local URL handling.
- [Multi-host value paired with one-host state/reference code] → Reconcile host iteration, per-host results, scope and all reference hints in this same change.
- [Saved rows combined into an invented group context] → Keep each valid row a singleton selection; no automatic merge policy.

## Migration Plan

Replace the value and constructor, ID-bearing fields, direct host consumers and codecs; update examples and callers; then delete wrapper and scalar-host references from the affected API. No external consumers, aliases, deprecations, migration formats or runtime flags exist.
