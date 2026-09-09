# Publishing API contract spike

An isolated Rust workspace for proposed app-wide `publish_settings`, scoped publishing, fixed session authorship, and observable publish-queue item types. It is illustrative only; it is not linked to Fava production code.

Run from the repository root:

```sh
mkdir -p spikes/api-contract/publishing/.tmp
TMPDIR="$PWD/spikes/api-contract/publishing/.tmp" \
  cargo fmt --manifest-path spikes/api-contract/publishing/Cargo.toml --check
TMPDIR="$PWD/spikes/api-contract/publishing/.tmp" \
  cargo test --manifest-path spikes/api-contract/publishing/Cargo.toml
```

The model binds to `nostr = 0.45.3` and uses `EventBuilder`, `Event`, `Keys`, `PublicKey`, and `RelayUrl`. `REPORT.md` records the verified compiler result, proposed integration signatures, and excluded runtime behavior.
