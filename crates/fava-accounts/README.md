# fava-accounts

`fava-accounts` owns known Nostr accounts, the current account, attached signers and one asynchronous
signing operation. Callers supply a builder or an already-finalized unsigned event and await the
signed event.

## How it works

`sign` fixes the event and its author, then waits for that author's signer to be attached and
available. Account changes wake pending operations. The signer's blocking call runs in Tokio's
blocking pool, so a slow signer leaves other operations free to proceed.

The signer returns only a signature string. `fava-accounts` parses it into the event's typed
signature field and attaches it to the same event. The signer's result is trusted; event fields,
IDs and signatures are not reverified.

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

`FavaAccounts` clones share the same accounts and signing work. `Default` is equivalent to `new()`.

## Sign an event

`sign(SigningInput)` returns an owned, sendable future yielding `Result<nostr::prelude::Event,
SignError>`. Poll or await it within a Tokio runtime. Its two inputs cover event construction and
an event whose identity is already fixed:

- `SigningInput::Builder { builder, account }` resolves `Some(key)` or, for `None`, the current
  account, then finalizes the builder once.
- `SigningInput::Event(unsigned)` takes an already-finalized `nostr::prelude::UnsignedEvent`
  whose ID is set. It keeps the supplied fields and author, passing the existing ID through
  without rebuilding the event or calculating that ID again.

The author and event are fixed before the future is returned. Later account selection cannot
retarget the operation. An unknown account, an unattached signer or an unavailable signer leaves
the operation waiting, with no timeout, until attachment and availability permit signing.

```rust
# use fava_accounts::{FavaAccounts, SigningInput};
# use nostr::prelude::{EventBuilder, Kind};
# async fn example(accounts: &FavaAccounts) -> Result<(), fava_accounts::SignError> {
let event = accounts.sign(SigningInput::Builder {
    builder: EventBuilder::new(Kind::TextNote, "hello"),
    account: None,
}).await?;
println!("{} signed {}", event.pubkey, event.id);
# Ok(())
# }
```

Keeping the future retains its wait; dropping it releases unfinished work. A blocking signer
call already in progress may finish, but its abandoned result is discarded.

## Sign an already-finalized event

```rust
# use fava_accounts::{FavaAccounts, SignError, SigningInput};
# use nostr::prelude::{Event, UnsignedEvent};
# async fn example(accounts: &FavaAccounts, unsigned: UnsignedEvent) -> Result<Event, SignError> {
let id = unsigned.id.expect("the supplied event is already finalized");
let signed = accounts.sign(SigningInput::Event(unsigned)).await?;
assert_eq!(signed.id, id);
# Ok(signed)
# }
```

## Supply a signer and update availability

An application implements `Signer: Send + Sync + 'static`:

```rust
# use std::sync::Mutex;
# use fava_accounts::{Signer, SignerAvailability, SignerError};
# use nostr::prelude::{Keys, PublicKey, UnsignedEvent};

struct ApplicationSigner {
    keys: Keys,
    available: Mutex<bool>,
}

impl Signer for ApplicationSigner {
    fn public_key(&self) -> PublicKey { self.keys.public_key() }

    fn availability(&self) -> SignerAvailability {
        if *self.available.lock().unwrap() {
            SignerAvailability::Available
        } else {
            SignerAvailability::Unavailable
        }
    }

    fn sign(&self, event: UnsignedEvent) -> Result<String, SignerError> {
        Ok(self.keys.sign_schnorr(event.id.unwrap().as_bytes()).to_string())
    }
}
```

The signer is retained privately. Availability is sampled when attached and when
`refresh_signer_availability(key)` is called. An application calls that method after its signer
changes availability; pending signing operations then reconsider the new value.

```rust
# use fava_accounts::FavaAccounts;
# use nostr::prelude::PublicKey;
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
`SignError::NoCurrentAccount` means a builder requested the current account while none was
selected. `SignError::Signer(SignerError)` carries a signer failure or a returned signature string
that cannot fill the typed signature field. These errors implement `Display` and `std::error::Error`.
