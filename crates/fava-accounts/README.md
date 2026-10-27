# fava-accounts

`fava-accounts` owns known Nostr accounts, the current account, attached signers and one asynchronous
signing operation. Callers pass a finalized event and await the same event with its signature.

## How it works

`sign(account, event)` finds the signer of the named `account` and waits for it to be attached and
available. Account changes wake pending operations. The signer's blocking call runs in Tokio's blocking pool,
so a slow signer leaves other operations free to proceed.

The signer returns a `Signature` over `event.id`. `fava-accounts` sets it as `event.sig` on the
same event. The signer's result is trusted; event fields, IDs and signatures are not reverified. A
`Signer` refuses an event whose `pubkey` is not its own; `fava-accounts` does not compare them.

## Create accounts and attach a signer

`FavaAccounts::new()` starts with no known or current account. `add_signer(Arc<dyn Signer>)`
attaches an application-supplied signer and returns its public key, adding that account if needed.
`select_account(key)` makes a known account current.

```rust
# use std::sync::Arc;
# use fava_accounts::{FavaAccounts, Signer};
# fn example(signer: Arc<dyn Signer>) -> Result<(), fava_accounts::AccountError> {
let accounts = FavaAccounts::new();
let account = accounts.add_signer(signer);
accounts.select_account(account)?;
assert_eq!(accounts.current_account(), Some(account));
# Ok(())
# }
```

`FavaAccounts` clones share account state. `Default` is equivalent to `new()`.

## Sign an event

`sign(account, event)` takes an `Option<PublicKey>` and a `fava_primitives::Event` (built with
`EventBuilder::finalize(pubkey)`, so `sig` is `None`) and returns an owned, sendable future yielding
`Result<Event, SignError>`. Poll or await it within a Tokio runtime. The signer is the one attached
for `account`; neither `event.pubkey` nor the current account substitutes. `None` resolves to
`SignError::NoAccount`.

The event is fixed before the future is returned: it keeps its id and every field, and the result
differs only in `sig`. A named account that is unknown, has no attached signer or has an
unavailable signer leaves the operation waiting, with no timeout, until attachment and availability
permit signing.

```rust
# use fava_accounts::{FavaAccounts, SignError};
# use fava_event_builder::EventBuilder;
# use fava_primitives::{Kind, PublicKey};
# async fn example(accounts: &FavaAccounts, author: PublicKey) -> Result<(), SignError> {
let event = EventBuilder::new().kind(Kind::TEXT_NOTE).content("hello").finalize(author).unwrap();
let signed = accounts.sign(Some(author), event).await?;
assert!(signed.sig.is_some());
println!("{} signed {}", signed.pubkey, signed.id);
# Ok(())
# }
```

Keeping the future retains its wait; dropping it releases unfinished work. A blocking signer
call already in progress may finish, but its abandoned result is discarded.

## Supply a signer and update availability

An application implements `Signer: Send + Sync + 'static`:

```rust
# use std::sync::Mutex;
# use fava_accounts::{Signer, SignerAvailability, SignerError};
# use fava_primitives::{Event, PublicKey, Signature};

struct ApplicationSigner {
    public_key: PublicKey,
    available: Mutex<bool>,
}

impl Signer for ApplicationSigner {
    fn public_key(&self) -> PublicKey { self.public_key }

    fn availability(&self) -> SignerAvailability {
        if *self.available.lock().unwrap() {
            SignerAvailability::Available
        } else {
            SignerAvailability::Unavailable
        }
    }

    fn sign(&self, event: &Event) -> Result<Signature, SignerError> {
        // Produce the BIP-340 signature over `event.id` with the application's own key custody.
        Err(SignerError::new(format!("cannot sign {}", event.id)))
    }
}
```

The signer is retained privately. Availability is sampled when attached and when
`refresh_signer_availability(key)` is called. An application calls that method after its signer
changes availability; pending signing operations then reconsider the new value.

```rust
# use fava_accounts::FavaAccounts;
# use fava_primitives::PublicKey;
# fn example(accounts: &FavaAccounts, account: PublicKey) -> Result<(), fava_accounts::AccountError> {
accounts.refresh_signer_availability(account)?;
# Ok(())
# }
```

## Read and change accounts

`snapshot()` returns `Arc<AccountsSnapshot>`: its revision, current key and accounts in public-key
order. `live()` supplies the same complete snapshots through `fava_live::Live`; a change wakes
the reader to reread them. `account(key)` finds one account. Each account exposes its key, last
reported signer availability and `can_sign()`.

```rust
# use fava_accounts::FavaAccounts;
# async fn example(accounts: &FavaAccounts) -> Result<(), fava_live::Closed> {
let mut changes = accounts.live();
changes.changed().await?;
for account in changes.snapshot().accounts() {
    println!("{}: {:?}", account.public_key(), account.signer_availability());
}
# Ok(())
# }
```

`add_account(key)` records a known key without a signer. Reattaching through `add_signer`
replaces that key's signer. `clear_current_account()` clears selection; `remove_account(key)`
also drops its signer attachment and clears selection if that key was current. Selecting the
already-current account or adding an already-known key leaves the revision unchanged.

## Reconstruct accounts on startup

Account state lives in memory. The application stores the public keys, selected key and
signer-restoration data it needs, then supplies them through the same account methods on startup.

```rust
# use std::sync::Arc;
# use fava_accounts::{FavaAccounts, Signer};
# fn example(signer: Arc<dyn Signer>) -> Result<(), fava_accounts::AccountError> {
let accounts = FavaAccounts::new();
let account = signer.public_key();
accounts.add_account(account);
accounts.select_account(account)?;
accounts.add_signer(signer);
# Ok(())
# }
```

## Errors

`AccountError::UnknownAccount(key)` comes from removing, selecting or refreshing an unknown key.
`SignError::NoAccount` means no account was named to sign with. `SignError::Signer(SignerError)`
carries a signer failure, including a refusal of an event another key authored. These errors implement `Display` and
`std::error::Error`.
