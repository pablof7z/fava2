# Owner-transition public API regressions

This standalone spike exercises Fava owner transitions only through published
APIs and app-owned trait implementations. It does not patch production crates or
join the repository workspace.

The tests are positive contracts: every callback, destructor, and independent
transition is expected to return. Each liveness assertion is bounded by a
channel deadline. Exact channel handshakes create the tested interleavings; no
sleep, polling loop, or network is used.

Run offline with the machine-wide source cache and app-construction build
cache. `Cargo.toml` pins two otherwise-unused transitive packages because the
newest cached index entries are not available as complete offline sources.

```sh
CARGO_TARGET_DIR=../app-construction/target \
TMPDIR=../app-construction/target/tmp \
cargo test --offline --manifest-path Cargo.toml -- --test-threads=1
```

From the repository root, `spikes/owner-transitions/run.sh` supplies those
paths. See `REPORT.md` for the fault/evidence classification.

Raw executions and source fingerprints belong in `logs/`.
