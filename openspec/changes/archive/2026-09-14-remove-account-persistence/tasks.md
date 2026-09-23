## 1. Runtime Accounts

- [x] 1.1 Remove opaque session payload state, accessors, and mutators from `fava-accounts`, make `add_account` insert public-key-only state directly, and verify account snapshots and signing behavior remain covered by crate tests.
- [x] 1.2 Replace payload restoration tests and README examples with explicit `add_account`, selection, and signer reattachment examples, then verify no removed payload identifier remains under `crates/fava-accounts`.

## 2. Delete Account Storage

- [x] 2.1 Delete `crates/fava-accounts-redb` and remove its Cargo workspace dependency and Bazel registration, then verify workspace metadata contains no `fava-accounts-redb` package.
- [x] 2.2 Remove the account-redb dependency and restoration scenario from `fava-event-store-redb` while retaining its event durability tests, then verify that crate's tests pass.

## 3. Documentation

- [x] 3.1 Update account and persistence architecture documents to state that Fava owns only live account state and apps reconstruct it explicitly, then verify no documentation promises account storage or opaque session payloads.

## 4. Verification

- [x] 4.1 Run Rust formatting and the complete Cargo workspace test suite successfully.
- [x] 4.2 Run all registered Bazel tests successfully.
- [x] 4.3 Validate `remove-account-persistence` strictly and search the repository to prove `fava-accounts-redb`, `session_payload`, `add_account_with_session`, `set_session_payload`, and `clear_session_payload` are absent outside historical change artifacts.
