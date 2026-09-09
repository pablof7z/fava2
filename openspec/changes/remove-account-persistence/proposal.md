## Why

Fava currently retains opaque app-owned bytes in `Accounts` and ships a redb crate that stores only those bytes, not complete account state. This creates two unsynchronized copies while still leaving signer restoration and current-account persistence to every app.

## What Changes

- **BREAKING** Remove opaque session payloads from the `fava-accounts` state and public API.
- **BREAKING** Remove the `fava-accounts-redb` crate and its workspace, Bazel, documentation, and test references.
- Keep `fava-accounts` as the live owner of known public keys, current selection, signer attachment, signer availability, signing, snapshots, and change notifications.
- Leave every durable account representation, storage medium, signer restoration format, migration, and failure policy to the app.
- Add no account storage trait, codec, bulk import API, compatibility alias, or replacement backend.

## Capabilities

### New Capabilities

- `accounts`: Defines the runtime-only account lifecycle and the app-owned reconstruction boundary.

### Modified Capabilities

None.

## Impact

- Removes `crates/fava-accounts-redb` and the `fava-accounts-redb` workspace dependency.
- Removes `session_payload`, `add_account_with_session`, `set_session_payload`, and `clear_session_payload` from `fava-accounts`.
- Simplifies account documentation and examples.
- Removes the account-payload persistence scenario from `fava-event-store-redb` tests.
- Existing consumers of the removed APIs must persist their own account keys and current selection, then reconstruct Fava with `add_account`, `select_account`, and `add_signer`.
