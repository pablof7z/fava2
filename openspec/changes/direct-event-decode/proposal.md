## Why

`wire::decode` currently calls `serde_json::from_str::<JsonValue>(text)` for every inbound relay frame, building a complete generic `serde_json::Value` tree for the entire message. For an EVENT frame it then clones the event subtree with `.cloned()` before passing it to `serde_json::from_value` to produce a `nostr::Event`. Every EVENT therefore allocates two full representations of the event JSON before the typed value exists.

## What Changes

- Replace the top-level parse in `wire::decode` with `Vec<&serde_json::value::RawValue>`. Each element borrows its JSON substring directly from `text` — no copy, no per-element allocation.
- Dispatch by frame type on the first element's string value.
- For EVENT, deserialize the event member directly into `nostr::Event` via `serde_json::from_str(raw.get())`. No intermediate `JsonValue`, no `.cloned()`.
- For other frame types, decode each field directly from its raw slice (strings, booleans, event ids). The COUNT answer object is small and fixed-schema; it is still parsed as `JsonValue` for field access.
- Enable the `raw_value` feature for `serde_json` in `fava-relay/Cargo.toml`.
- Add a focused unit test in `wire.rs` that decodes a constructed EVENT frame and asserts on `subscription_id` and `event`.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

None. All observable decode behavior — known frame dispatch, unknown-frame `Ok(None)`, malformed-frame errors, subscription ids, EVENT values — is preserved.

## Impact

- Code: `crates/fava-relay/src/wire.rs` (decode function and one new test) and `crates/fava-relay/Cargo.toml` (feature flag).
- No public API, dependency version, or build-file change.
