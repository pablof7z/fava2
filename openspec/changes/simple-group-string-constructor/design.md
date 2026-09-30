## Context

`SimpleGroup::new` currently takes `SimpleGroupId` and `RelayUrl`. `SimpleGroupId` only stores a nonempty string, exposes `as_str` and Display, and has a one-variant error. The same wrapper appears in metadata parent/children fields, codecs, builders and example callers.

The workspace pins `nostr` 0.45.3. Its `RelayUrl::parse(&str)` owns URL parsing, accepted schemes and representation and already returns `nostr::error::Error`. Its existing generic error supports `ErrorKind::Invalid` with a static message. No new error type or URL converter is needed.

The user's existing group requirement is one ID across selected fixed relays, with each host's signed state surfaced separately. Current code stores one relay per value and does not meet that full requirement. This proposal fixes constructor inputs without adopting the current one-host implementation as the product definition.

## Goals / Non-Goals

**Goals:** Remove caller ceremony and the ID wrapper, keep protocol ID handling in simple-groups, and leave URL meaning entirely with `RelayUrl`.

**Non-Goals:** Multi-host implementation, subscription filter pairing, new URL policy, reference-format redesign or broader error cleanup.

## Decisions

### A1. Replace the constructor rather than add a second path

Proposed signature:

```rust
pub fn new(id: &str, relay: &str) -> Result<Self, nostr::error::Error>
```

It refuses `id.is_empty()` using the existing `nostr::error::Error` with `ErrorKind::Invalid`, stores `id.to_owned()`, and delegates `RelayUrl::parse(relay)?`. No trim, slash handling, URL validation or normalization happens before or after that call. The stored relay remains `RelayUrl`; the stored ID becomes `String`.

Returning the URL parser's existing error avoids a new one-off wrapper and preserves URL failure information. Reusing `ReferenceError` for arbitrary construction would assign a reference-decoding name to non-reference failures. A generic input trait, string-versus-parsed enum, old typed constructor or convenience alias adds a second public path without serving the user's goal.

### A2. Complete the ID wrapper removal

Delete `SimpleGroupId`, its Display implementation and `SimpleGroupIdError`. Change `SimpleGroup.id`, metadata parent/children and metadata-edit parent/children to `String`, `Option<String>` and `Vec<String>` respectively. The request implies these direct structural consequences: keeping wrappers in those fields would retain the same unwanted ceremony elsewhere.

Preserve existing decoder behavior: saved rows with empty IDs or invalid relay strings are skipped; reference decoding still reports `ReferenceError::InvalidGroupId` for an empty identifier; metadata decoding omits empty parent/child IDs. Group protocol code owns those ID rules. It does not add new validation for other malformed tags or metadata builder inputs.

Internal codecs that already hold a parsed `RelayUrl` retain that value directly instead of stringify-and-reparse. They use the same existing empty-ID predicate at their protocol decoding boundary; no new public typed constructor is introduced. This is direct value assembly, not a competing URL conversion policy.

### A3. Contract boundary and simplification measure

If string inputs had been required from day one, an ID type whose only effect is making callers prevalidate a string would not exist. Keep the group value itself because existing builders and reads use its protocol meaning. Remove two public wrapper/error types and the caller's separate ID construction and URL parsing; introduce zero new public types, dependencies or URL policy locations.

Examples, package tests and the simple-groups e2e app switch together. A call site already holding a typed relay can pass its textual representation to the public constructor, or preserve parsed values while reading protocol data internally. No backwards compatibility path remains.

## Risks / Trade-offs

- [Plain strings no longer enforce nonempty metadata IDs by type] → Preserve constructor and decoder behavior and add no new metadata validation the user did not ask for. Existing edit builders continue to encode supplied strings.
- [URL policy copied into the protocol crate] → Keep one call to the existing parser, compare accepted/rejected inputs with its direct behavior, and inspect the diff for local URL handling.
- [Caller update broadens into multi-host redesign] → Only constructor inputs and obsolete wrapper consequences change; the settled multi-host product requirement remains recorded as unmet.

## Migration Plan

Replace the constructor and ID-bearing fields, update direct consumers and codecs, then delete all wrapper references from source, tests and usage examples. There are no external consumers, aliases, deprecations, migration formats or runtime flags. This is planning only; implementation begins on a new apply request.
