# fava-accounts

Keeps the Nostr accounts an application can act as, the current account, and the signer attached to
each. `sign(account, event)` is an async call: it returns the same event with its signature once
the named account has an available signer.

- Many accounts, one optional current account, each with at most one signer.
- Signers are application-supplied through the `Signer` trait.
- Signing waits for a signer that is not yet attached or not yet available, then proceeds. The
  signer's blocking call runs on Tokio's blocking pool, so a slow signer leaves other operations
  free.
- Account state is a complete snapshot you read at any time and re-read after each change.

State is in memory only; the application persists what it needs and re-adds it on startup.

## Accounts and signers

`FavaAccounts::new()` starts with no accounts and no current account; clones share one state.

```rust
# use std::sync::Arc;
# use fava_accounts::{FavaAccounts, Signer};
# fn example(signer: Arc<dyn Signer>, saved_key: fava_primitives::PublicKey) -> Result<(), fava_accounts::AccountError> {
let accounts = FavaAccounts::new();
let account = accounts.add_signer(signer); // returns the signer's public key
accounts.add_account(saved_key);           // known key, no signer yet
accounts.select_account(account)?;
assert_eq!(accounts.current_account(), Some(account));
# Ok(())
# }
```

- `add_signer(Arc<dyn Signer>)` adds the signer's account if new and attaches the signer,
  replacing any earlier one for that key.
- `add_account(key)` records a key without a signer.
- `select_account(key)` makes a known account current; `clear_current_account()` clears it.
- `remove_account(key)` drops the account and its signer, and clears the selection if it was
  current.
- `select_account`, `remove_account` and `refresh_signer_availability` return
  `AccountError::UnknownAccount(key)` for an unknown key.
- Selecting the already-current account or adding an already-known key changes nothing and does
  not advance the revision.

## Sign an event

`sign(account, event)` takes an `Option<PublicKey>` and a finalized `fava_primitives::Event`. It
returns an owned, `Send + 'static` future of `Result<Event, SignError>`;
await it within a Tokio runtime.

```rust
# use fava_accounts::{FavaAccounts, SignError};
# use fava_primitives::{Event, PublicKey};
# async fn example(accounts: &FavaAccounts, event: Event) -> Result<(), SignError> {
let signed = accounts.sign(accounts.current_account(), event).await?;
println!("{} signed {}", signed.pubkey, signed.id);
# Ok(())
# }
```

- **You supply** the account and a finalized event. The signer used is the one attached to that
  account; `event.pubkey` and the current account never substitute for it. `None` resolves to
  `SignError::NoAccount`, so pass `current_account()` to sign as the current account.
- **You receive** your event unchanged except for `sig`.
- **Waiting:** a named account that is unknown, has no signer, or has an unavailable signer leaves
  the future pending, with no timeout, until a signer is attached and available. Dropping the
  future ends the wait; a blocking signer call already running may finish and its result is
  discarded.
- **Trust:** the signer's signature is set as returned. The event's id and signature are not
  verified and `event.pubkey` is not compared with the account. Signer failures arrive as `SignError::Signer(SignerError)`.

## Provide a signer

A signer implements `Signer: Send + Sync + 'static`:

- `public_key(&self) -> PublicKey` is the account identity.
- `availability(&self) -> SignerAvailability` reports `Available` or `Unavailable`.
- `sign(&self, event: &Event) -> Result<Signature, SignerError>` may block. It returns the BIP-340
  signature over `event.id`. Implementers must return `Err` for an event whose `pubkey` is not
  their own `public_key()`; `fava-accounts` does not check.

Availability is read when the signer is attached and when you call
`refresh_signer_availability(key)`; it is not polled. Call it whenever the signer's availability
changes, and pending `sign` calls re-check:

```rust
# use fava_accounts::FavaAccounts;
# use fava_primitives::PublicKey;
# fn on_signer_unlocked(accounts: &FavaAccounts, account: PublicKey) -> Result<(), fava_accounts::AccountError> {
accounts.refresh_signer_availability(account)?;
# Ok(())
# }
```

## Read accounts

`snapshot()` returns the latest complete state as `Arc<AccountsSnapshot>`: `revision()`,
`current()`, and `accounts()` in public-key order (`account(key)` finds one). Each `Account` has
`public_key()`, the signer's last reported `signer_availability()` (`None` without a signer), and
`can_sign()`.

`live()` returns a `fava_live::Live<AccountsSnapshot>` view that starts at the current state.
`changed().await` completes when the state has changed since the view last woke; several changes
before you read give one wake, so re-read `snapshot()` for the latest state rather than expecting
one wake per change. A common loop reads once, then re-reads on each wake:

```rust
# use fava_accounts::FavaAccounts;
# async fn example(accounts: &FavaAccounts) -> Result<(), fava_live::Closed> {
let mut live = accounts.live();
loop {
    for account in live.snapshot().accounts() {
        println!("{}: can sign = {}", account.public_key(), account.can_sign());
    }
    live.changed().await?;
}
# }
```
