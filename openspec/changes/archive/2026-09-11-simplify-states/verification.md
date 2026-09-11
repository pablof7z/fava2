# Verification

All gates in `docs/testing.md` ran on one source state: the uncommitted working tree on top of `ad2edd6ea21dd2f4dbb996221b6c57a10190a8d8`. The tree's fingerprint (a hash of `git diff HEAD --binary` plus every untracked file) was `a22a48b2dc3af5a3d6356f896e13288cb3dfa964` before the first gate and after the last. The fixture executables came from `tools/bazelw build //:nostr-rs-relay //:verse-groups-relay //examples/crates/e2e-support:nip01-wire`, and `CARGO_INCREMENTAL=0` was set.

| Gate | Command | Result |
|---|---|---|
| Workspace tests, with the e2e fixtures | `tools/cargow nextest run --workspace --all-targets --locked --offline` | `273 tests run: 273 passed, 0 skipped` |
| Doctests | `tools/cargow test --workspace --doc --locked --offline` | exit 0 |
| Formatting | `tools/cargow fmt --all -- --check` | exit 0 |
| Clippy | `tools/cargow clippy --workspace --all-targets --locked --offline -- -D warnings` | exit 0 |
| Build parity | `tools/check-build-parity.sh` | exit 0 |
| Bazel | `tools/bazelw test //:all --nocache_test_results --repository_disable_download` | `Executed 40 out of 40 tests: 40 tests pass.` |

An earlier run, before the review fixes below, once reported `fava::autonomous_relay public_fava_api_round_trips_through_an_autonomous_relay` as leaky: it passed in 0.00 s but released its output handles after 1.014 s, past the 1 s `leak-timeout`. That test returns at once when `FAVA_TEST_RELAY_URL` is unset, as it is in the gates. Five isolated runs and a repeated full run passed.

## Review fixes

A review found that a delivery could be sent again after its answer was recorded, because a send leaves Publications' send map only after recording the answer, and the second answer then replaced the first. Now `start_send` checks, under the send lock, that the delivery is still `Waiting`, and `record_relay_outcome` changes only a `Waiting` delivery. Tests: `a_settled_delivery_is_not_sent_again` (fails without the check) and `a_settled_delivery_keeps_the_relays_first_answer`. The review also restored the check that shutting down a failed owner leaves its unrecorded delivery `Waiting`, and corrected the `fava-publications` README and `accounts.md`.

## Removal check

`git grep --untracked -nE 'MaterializationState|PublicationsCondition|SigningRequestPhase|SigningRequestEnd|Stopped' -- crates examples docs ':!docs/architecture/issues' ':!docs/architecture/resource-demand-plan.md'` returns nothing. `resource-demand-plan.md` is a historical record.

## Scenarios

- Signer arrives later: `fava-accounts` `wait_and_sign_fixes_author_and_resumes_when_signer_arrives`.
- Dropped connection during delivery: `fava-publications` `a_delivery_stays_waiting_through_a_dropped_connection_until_the_relay_answers`, which now settles with the relay's message.
- Refusal survives a restart: `fava-publications-redb` `a_relay_refusal_and_its_message_survive_a_reopen` (`blocked: spam`).
- Storage failure: `fava-publications` `failed_relay_outcome_progress_wakes_a_reentrant_publications_observer` and `fava` `ack_survives_failed_delivery_record_without_resend_or_false_nonacceptance` check that a later publish returns `PublishError::Failed`.
- `//examples/e2e/publish-as-account:e2e` checks each declined AUTH delivery is `Refused` with the relay's `auth-required:` message; `//examples/e2e/publication-progress:e2e` checks the refuse relay's exact message.
