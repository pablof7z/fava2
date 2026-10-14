# fava-accounts

`fava-accounts` owns the application's known Nostr accounts, the current
account selection, and the attachment of a signer to an account. It is the one
place that decides whether an event may be signed as a selected public key.

## Responsibilities and owned state

It retains public keys, attached signers and their availability, the current
account, and one shared immutable snapshot for that complete live level. A signer
implementation remains application-owned: this crate attaches the signature it
returns to the finalized event payload, but never persists secret material or chooses an
application's account storage or login policy.

## Attach a signer and sign as the selected account

```rust
use std::sync::Arc;

use fava_accounts::Accounts;
use fava_signer_local::LocalSigner;
use nostr::prelude::{EventBuilder, Keys, Kind};

let accounts = Accounts::new();
let account = accounts
    .add_signer(Arc::new(LocalSigner::new(Keys::generate())))
    .expect("local signer attaches");
accounts.select_account(account).expect("attached account is known");

let event = accounts
    .sign(EventBuilder::new(Kind::TextNote, "hello"), None)
    .expect("selected local signer signs");
assert_eq!(event.pubkey, account);
```

`sign` can instead receive `Some(account)` for one explicit signing operation;
that does not change the retained current selection.

## Observe the current account level

```rust
# use std::sync::Arc;
# use fava_accounts::Accounts;
# use fava_signer_local::LocalSigner;
# use nostr::prelude::Keys;
# #[tokio::main]
# async fn main() -> Result<(), Box<dyn std::error::Error>> {
# let accounts = Accounts::new();
# let account = accounts.add_signer(Arc::new(LocalSigner::new(Keys::generate())))?;
let direct = accounts.snapshot();
let mut live = accounts.live();

accounts.select_account(account)?;
live.changed().await?;
let observed = live.snapshot();

assert_eq!(observed.current(), Some(account));
assert_eq!(direct.revision().get() + 1, observed.revision().get());
# Ok(())
# }
```

Both reads return `Arc<AccountsSnapshot>`. Snapshot reads do not consume wake
notifications, and each live view has its own cursor. `fava_live::Closed` means
the Accounts producer is gone; the final shared snapshot remains readable.
Signer implementations and signing access are never part of the snapshot.

## Reconstruct an account and reattach a signer

```rust
# use std::sync::Arc;
# use fava_accounts::Accounts;
# use fava_signer_local::LocalSigner;
# use nostr::prelude::Keys;
# let keys = Keys::generate();
# let public_key = keys.public_key();
# let app_reconstructed_signer = Arc::new(LocalSigner::new(keys));
let accounts = Accounts::new();
accounts
    .add_account(public_key)
    .expect("new recovered account is accepted");
accounts
    .select_account(public_key)
    .expect("recovered account is known");

assert!(!accounts.snapshot().account(public_key).unwrap().can_sign());
accounts
    .add_signer(app_reconstructed_signer)
    .expect("accounts are open");
assert!(accounts.snapshot().account(public_key).unwrap().can_sign());
```

Applications persist public keys, the current selection, signer restoration
data, and any login values in their own storage. On startup they reconstruct
this live owner with `add_account`, `select_account`, and signer attachment.

## Boundary

This crate does not own event acceptance, publication intent, relay delivery,
private-key storage, or network authentication policy. Other owners keep their
existing observation and fallible store-read contracts until a separate bounded
migration defines them.
