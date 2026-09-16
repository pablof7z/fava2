## Context

`wire::decode` in `crates/fava-relay/src/wire.rs` is the sole entry point for all inbound relay frames. Every websocket message from a relay passes through it.

The current path for an EVENT frame:

1. `serde_json::from_str::<JsonValue>(text)` — builds a full `Value::Array` containing `Value::String` (kind), `Value::String` (subscription_id), and a nested `Value::Object` (the entire event).
2. `values.get(2).cloned()` — clones the event object sub-tree, producing a second copy.
3. `serde_json::from_value(cloned)` — deserializes the clone into `nostr::Event`.

The fix uses `serde_json::value::RawValue`. `serde_json::from_str` carries its `'de` lifetime through `Deserialize<'de>`, so `Vec<&'de RawValue>` borrows each element's JSON substring directly from `text` — no copy, no `Box`. The frame elements are pointers into `text`'s bytes. Deserializing a typed field calls `serde_json::from_str(raw.get())` from that borrowed slice, producing only the final owned value.

## Goals / Non-Goals

**Goals:**
- `wire::decode` builds no `JsonValue::Array` wrapping the entire frame.
- EVENT's event member goes directly from raw JSON to `nostr::Event` with no intermediate owned `JsonValue` and no `.cloned()`.
- All existing observable behavior is preserved: frame dispatch, unknown-frame `Ok(None)`, error messages on malformed frames.

**Non-Goals:**
- Changing `encode`.
- Eliminating `JsonValue` entirely — the COUNT answer's two-field object is small and still parsed as `JsonValue` for `.get("count")` / `.get("approximate")`.
- Touching `RelayContext`, `EventAcceptor`, `Delivery`, event verification, storage, or queries.

## Decisions

- **Use `Vec<&RawValue>` for the top-level parse.** `serde_json::from_str`'s `'de` lifetime flows through `Deserialize<'de>`, so each element borrows its JSON substring directly from `text` with no per-element allocation. The alternative was a custom visitor; `RawValue` is the idiomatic serde_json approach and requires only the `raw_value` feature with no extra dependencies.
- **Parse COUNT answer as `JsonValue`.** It is a two-field object (`count: u64`, `approximate: bool`). Parsing it as `JsonValue` is one small local allocation, not a full-frame tree. Defining a private struct with `serde::Deserialize` would add `serde` as a direct dependency.
- **Add the feature only to `fava-relay/Cargo.toml`.** The workspace serde_json entry has no features. Cargo's feature unification allows individual crates to add features without touching the workspace entry.
- **Error messages for non-string kind and empty array.** Both produce "frame has no string kind" via `and_then(|raw| serde_json::from_str(raw.get()).ok()).ok_or_else(...)`. The text differs from the old "frame has no string kind" only in that an empty-array input now hits the same message as a non-string first element; both are equally broken frames.

## Risks / Trade-offs

- [Error messages change slightly for malformed non-EVENT frames] → No test asserts on the exact text of malformed-frame errors. The observable contract (is an `Err`) is preserved.
