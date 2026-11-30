# Validate `012-event-builder-repost-and-threads`

Run from the repository root with Bazel and the repository's Rust toolchain available.
These checks are for the implementation phase.

```sh
tools/bazelw test \
  //crates/fava-primitives:tests //crates/fava-primitives:doc \
  //crates/fava-event-builder:tests //crates/fava-event-builder:bdd //crates/fava-event-builder:doc \
  //crates/fava:tests //crates/fava:doc
tools/bazelw build --config=uniffi //crates/fava-event-builder:lib
cargo test -p fava-primitives -p fava-event-builder -p fava
```

1. **NIP-18 reposts & anti-threading**: Verify `crates/fava-event-builder/tests/features/repost.feature` passes for kind `1` (kind `6`, no `k`), addressable kind `30023` (kind `16`, 2-cell `a`, `e`, `p`, `k`), replaceable kind `10002` (kind `16`, `a` with empty `d`), regular kind `1063`, NIP-10 reply target (no `root`/`reply` markers, no forwarded `p` tags), NIP-22 kind `1111` comment target (no uppercase root tags), NIP-70 `["-"]` target (empty `content`), and unsigned target (empty `content`).
2. **Malformed NIP-22 parents**: Verify `crates/fava-event-builder/tests/features/reply_comment.feature` keeps every existing scenario green and passes new scenarios for duplicate `E`, duplicate `K`, `E`+`I` conflict, `A`+`I` conflict, and `A`+`E` with a redundant second `E`.
3. **Thread reading & reply filter**: Verify unit tests in `crates/fava-event-builder/src/tests.rs` confirm `ThreadRoot::of`, `ThreadParent::of`, and `reply_filter` agree with `EventBuilder::reply` and `fava_primitives::matches_filter` across kind `1` (marked and positional), kind `1111`, replaceable/addressable, and regular targets.
4. **`FilterSnapshot` -> `Filter` round-trip**: Verify `crates/fava/src/filter_tests.rs` confirms `Filter::from(snapshot)` round-trips all fields (including empty `matches_nothing()` sets) and passes `reply_filter(&event)` directly into `fava.subscribe(...)` and `fava.query(...)`.
5. **Untouched boundaries**: Confirm `Content::__mention` (`crates/fava-event-builder/src/lib.rs:165-207`) and `content_mentions.feature` remain unchanged (no delegation of `Target::Event` to `Nip19::encode_event`, no unilateral A11/A15 reversal).
6. **Doc consistency**: Confirm `docs/notes/wanted-capabilities.md`, `docs/specs/boundaries.md`, `docs/specs/publications.md`, and `docs/specs/event-builder.md` agree on `fava-event-builder` owning `reply` and `repost` and `fava-simple-groups` owning saved-group lists (`10009`).
