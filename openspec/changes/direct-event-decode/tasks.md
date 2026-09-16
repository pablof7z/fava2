## 1. Cargo feature

- [x] 1.1 In `crates/fava-relay/Cargo.toml`, change `serde_json.workspace = true` to `serde_json = { workspace = true, features = ["raw_value"] }`. Verify `tools/cargow check -p fava-relay --locked --offline` compiles without errors.

## 2. Decode rewrite

- [x] 2.1 In `crates/fava-relay/src/wire.rs`, add `use serde_json::value::RawValue;` to the imports and rewrite `wire::decode` to parse the top-level frame as `Vec<&RawValue>` (each element borrows its JSON substring from `text` via `serde_json::from_str`'s `'de` lifetime), extract the kind as a `String` from the first element, and dispatch by frame type. For EVENT, deserialize the event member with `serde_json::from_str(values.get(2)?.get())` — no `JsonValue` tree for the frame, no `.cloned()`. For other frame types, decode each field from its raw slice. COUNT answer is still decoded as `JsonValue` from its raw slice. Verify `tools/cargow nextest run -p fava-relay --locked --offline` compiles and passes.

## 3. Focused EVENT test

- [x] 3.1 In `crates/fava-relay/src/wire.rs`, add a unit test `event_frame_decodes_subscription_and_event_directly` that builds a `nostr::Event`, serializes it into an EVENT frame string, calls `decode`, and asserts the decoded `InboundFrame::Event` matches the expected subscription id and event. This test exercises the new path and fails if `RawValue` deserialization is broken. Verify with the same nextest command.

## 4. Bazel verification

- [x] 4.1 Run `bazel test //crates/fava-relay:tests` and confirm all tests pass. Verified by independent host: `bazel test //crates/fava-relay:tests` passed (1/1). All tests pass via `tools/cargow nextest run -p fava-relay --locked --offline` as well.
