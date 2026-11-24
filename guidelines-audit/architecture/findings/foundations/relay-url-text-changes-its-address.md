# A relay URL can change its address when rendered

**Reproduced through the public parser.** `RelayUrl` compares the parsed URL, but its display path
removes every trailing slash if the original text did not end in one. A URL parser treats
`/path/.` as `/path/`. Those two spellings become equal relay keys, while the first displays
as `/path` and the second as `/path/`. Parsing the first display text does not recover the
same key. [Parsing, display and equality](../../../../crates/fava-primitives/src/relay_url.rs#L26-L58)

This affects addresses beyond presentation. The relay pool uses the value to share relay handles.
The WebSocket adapter connects with the displayed string. Relay URL serialization likewise uses
that string. Which equal spelling created the handle can therefore change the path supplied
to the transport. The reproduction checked the two address values and strings without making a
connection. [Pool lookup](../../../../crates/fava-relay-pools/src/lib.rs#L98-L127) ·
[Socket address](../../../../crates/fava-transport-websocket/src/connection.rs#L270-L281) ·
[Serialization](../../../../crates/fava-primitives/src/relay_url.rs#L104-L114)

```rust
use fava_primitives::RelayUrl;

let a = RelayUrl::parse("wss://relay.example/path/.").unwrap();
let b = RelayUrl::parse("wss://relay.example/path/").unwrap();
assert_eq!(a, b);
assert_eq!(a.as_str(), "wss://relay.example/path");
assert_ne!(a, RelayUrl::parse(a.as_str()).unwrap());
```

**Keep or cut.** Keep URL identity and the address used to connect in `fava-primitives`.
The design's optional trailing slash for a bare host can remain a presentation choice if needed.
Preserve the normalized resource path for equality, serialization, and transport. The documented
root-slash equivalence gives no reason to trim a normalized non-root path.
[Relay URL design](../../../../docs/specs/primitives.md#L139-L140)
