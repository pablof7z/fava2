# Validate `fava-router-hints` Restoration

Run from the repository root with Bazel and the repository's Rust toolchain available.
These checks are for the implementation phase.

```sh
tools/bazelw test //crates/routers/hints:tests //crates/routers/hints:doc
tools/bazelw build //...
cargo test -p fava-router-hints
```

1. **Publication hints & parent provenance**: Store a parent event seen on `wss://parent.example` in `EventStore`. Route a reply with `["e", parent.id, "wss://hint.example"]` and `["a", coord, "wss://addr.example"]`, and verify `RelayHints` returns all three relays with empty `filters`, empty `covers`, and `finished: true`. Verify a NIP-22 `kind:1111` comment also picks `E`/`A` hints and `E` cache provenance, while a `kind:1` event ignores uppercase `E`/`A`.
2. **Pending intentions excluded**: Call `cache.set_intended_relays(parent.id, [wss://pending.example])` on an event with zero confirmed relays and verify `RelayHints` emits no destination for it.
3. **Read provenance & snapshot semantics**: Route reads naming `ids`, `#e`, `#q`, and `#E` for cached events and verify the seen relays receive the read's filters with empty `covers` and `finished: true`. Record a new relay for the same event while the route is open and verify the open route stays unchanged (`changes()` is `None`) while a newly opened route includes the new relay.
4. **Superseded replaceable ID & scope independence**: Supersede a replaceable event `V1` (seen on `wss://old.example`) with a newer version `V2` and verify routing a read/reply referencing `V1.id` still yields `wss://old.example`. Verify `RelayHints` ignores any active `Fava` scope restriction.
5. **Composition & zero cycle**: Install `[RelayHints::build(), FallbackRouter::build([])]` in `Fava::builder(...).routers([...]).build()?`, confirm `fava.router::<RelayHints>().is_some()`, confirm `FallbackRouter` still covers uncovered publication authors/recipients, and confirm dropping `Fava` releases all resources cleanly.
