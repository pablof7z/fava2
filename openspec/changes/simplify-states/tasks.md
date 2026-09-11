## 1. Accounts

- [x] 1.1 Make `SigningRequest` give `Option<Result<Event, SignError>>` and delete `SigningRequestPhase`/`SigningRequestEnd`; verify `tools/cargow nextest run -p fava-accounts` including signer-arrives-later.

## 2. Publications

- [x] 2.1 Replace `DeliveryState` with `Waiting / Accepted { message } / Refused { message }`, store the relay's message from `relay.send`, and change the stored format; verify tests for drop-after-write staying `Waiting` then settling, and a refusal with `blocked: spam` surviving a Redb reopen.
- [x] 2.2 Replace `MaterializationState` in the public API with `PublicationState::event()` and `error()`, keeping restart-resume private, and remove `PublicationsCondition`; verify `tools/cargow nextest run -p fava-publications -p fava-publications-redb -p fava`.

## 3. Examples and docs

- [x] 3.1 Migrate `publish-as-account` and `publication-progress` (and the other examples that used the removed states), and update `docs/architecture/API.md`, `publications.md` and `accounts.md`; verify both Bazel E2E targets pass and `git grep --untracked -nE 'MaterializationState|PublicationsCondition|SigningRequestPhase|SigningRequestEnd|Stopped' -- crates examples docs ':!docs/architecture/issues' ':!docs/architecture/resource-demand-plan.md'` returns nothing. `--untracked` covers the crates added by `streaming-subscriptions`; `resource-demand-plan.md` is a historical record.

## 4. Verification

- [x] 4.1 Run the gates in `docs/testing.md` on one source revision and record the revision and results in `verification.md`.
