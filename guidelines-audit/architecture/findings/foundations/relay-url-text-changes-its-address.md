---
audit_concern: Contract
audit_crates: ["fava-primitives"]
audit_subsystem: "Relay URL Normalization"
audit_violation: contract-mismatch
audit_summary: "A normalized relay URL can render as a different address and reparse to a different key."
audit_severity: High
---

# A relay URL can change its address when rendered

`RelayUrl` compares `/path/.` and `/path/` as equal, but renders the first as `/path`. Re-parsing
that text changes the key. The relay pool shares handles by that key, while WebSocket and
serialization use the rendered address. The parser reproduced the mismatch without opening a socket.

Preserve the normalized resource path for equality, serialization, and transport in
`fava-primitives`. A bare-host display may still omit its root slash.

```rust
use fava_primitives::RelayUrl;

let a = RelayUrl::parse("wss://relay.example/path/.").unwrap();
let b = RelayUrl::parse("wss://relay.example/path/").unwrap();
assert_eq!(a, b);
assert_eq!(a.as_str(), "wss://relay.example/path");
assert_ne!(a, RelayUrl::parse(a.as_str()).unwrap());
```

[Parsing, display and equality](../../../../crates/fava-primitives/src/relay_url.rs#L26-L58) ·
[Pool lookup](../../../../crates/fava-relay-pools/src/lib.rs#L98-L127) ·
[Socket address](../../../../crates/fava-transport-websocket/src/connection.rs#L270-L281) ·
[Serialization](../../../../crates/fava-primitives/src/relay_url.rs#L104-L114) ·
[Relay URL design](../../../../docs/specs/primitives.md#L139-L140)
