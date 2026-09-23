# Verification

Source: uncommitted working tree on top of `ad2edd6`, run on 2026-09-10 with the fixtures from `docs/testing.md` (`FAVA_E2E_ORDINARY_RELAY_BIN`, `FAVA_E2E_GROUP_RELAY_BIN`, `FAVA_E2E_NIP01_WIRE_BIN` exported from `tools/bazelw cquery`).

| Check | Result |
| --- | --- |
| `tools/cargow nextest run --workspace --all-targets --locked --offline` | 279/279 passed |
| `cargo test --workspace --doc` | all doctests passed |
| `cargo clippy --workspace --all-targets -- -D warnings` | no warnings |
| `cargo fmt --all -- --check` | clean |
| `tools/check-build-parity.sh` | 20 production crates + 9 e2e apps + fixture inputs in parity |
| `tools/bazelw test //:all --nocache_test_results --repository_disable_download` | 41 targets (3 new: `//crates/fava:routing`, `//crates/fava-router-fallback:fallback`, `//crates/fava-router-outbox:outbox`); 40 passed, `//examples/e2e/simple-groups:e2e` timed out once ("initial unqualified metadata exceeded fifteen seconds") |
| `tools/bazelw test //examples/e2e/simple-groups:e2e --nocache_test_results` | passed on rerun, then 4/4 with `--runs_per_test=4`; this app installs no routers |
| `openspec validate ordered-routers --strict` | valid |

Removal greps:

- `git grep -nE 'SupportingState|SupportingSubscription|SupportError|execution_clone|\.support\(' -- crates examples` — empty.
- `git grep -nE 'InitialCheck|Routers::fallback|install_routers|with_routing|execution_clone|RouterOutput|RoutePortion|SupportingState' -- docs crates examples openspec/changes/direct-resource-composition` — only the supersession note, the historical `direct-resource-composition/design.md:118`, and `Subscriptions::with_routing` (the Subscriptions constructor, not the removed `Fava::with_routing`).

Not regenerated: the relay-query-routing-explorer `RUN-LOCAL.log`, `RUN-PUBLIC.log` and `RUN-FAULT.log` captures still show the previous fallback-after-discovery output.
