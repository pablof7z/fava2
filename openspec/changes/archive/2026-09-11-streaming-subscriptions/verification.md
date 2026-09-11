# Verification

All gates in `docs/testing.md` ran on one source state: the uncommitted working tree on top of `ad2edd6ea21dd2f4dbb996221b6c57a10190a8d8`. The tree's fingerprint (a hash of `git diff HEAD --binary` plus every untracked file) was `4a1d6d259a02a832061a3fa24db167d27e6d7bb9` both before the first gate and after the last. The fixture executables came from `tools/bazelw build //:nostr-rs-relay //:verse-groups-relay //examples/crates/e2e-support:nip01-wire`, and `CARGO_INCREMENTAL=0` was set.

| Gate | Command | Result |
|---|---|---|
| Workspace tests, with the e2e fixtures | `tools/cargow nextest run --workspace --all-targets --locked --offline` | `271 tests run: 271 passed, 0 skipped` |
| Doctests | `tools/cargow test --workspace --doc --locked --offline` | exit 0 |
| Formatting | `tools/cargow fmt --all -- --check` | exit 0 |
| Clippy | `tools/cargow clippy --workspace --all-targets --locked --offline -- -D warnings` | exit 0 |
| Build parity | `tools/check-build-parity.sh` | `20 production crates + 9 e2e apps + fixture inputs` |
| Bazel | `tools/bazelw test //:all --nocache_test_results --repository_disable_download` | `Executed 40 out of 40 tests: 40 tests pass.` |

The run before this one failed only the formatting gate, on two spots in `crates/fava-relay/src/{relay.rs,tests.rs}`. They were formatted and every gate was run again.

## Removal checks

- `git grep -nwE 'fava_queries|fava-queries|RelayReadPhase|RelayReadEnd|RelaySendEnd|RelayDocumentState|SourceRecord|InitialResponse|PendingProjection|relay_read|relay_send|relay_document' -- crates examples` returns nothing.
- `git grep -n 'Query<' -- crates examples` returns nothing.
- The same whole-word grep, plus `fava_relays|fava-relays`, over `docs`, the crate READMEs and `README.md` returns nothing. It excludes `docs/architecture/issues` and `docs/architecture/resource-demand-plan.md`, which are historical records.

## Found and fixed while migrating the examples

The example migrations exercised real relays and found these library gaps. Each fix has a test in `crates/fava-relay/src/tests.rs` or `crates/fava-subscriptions/tests/stream.rs`:

- NIP-11 was not fetched again for a relay that was asked for again after every handle had been dropped.
- A send that needed AUTH opened a second connection even when the relay's connection had no identity yet.
- Relays that quietly leave events out for unauthenticated connections: challenges are now answered when the policy agrees, and open REQs are sent again after AUTH.
- A declined author was moved to its own connection and the policy was asked again. Its sends are now refused, and the decline covers only that author.
- A replacement challenge was never answered.
- A relay's CLOSED made the subscription reopen the same REQ at once. The relay's message is now kept, including after its other REQs send EOSE.
